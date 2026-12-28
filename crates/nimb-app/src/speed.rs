//! The speed test: when it may start, what it has found and what was found before.
//!
//! It never starts by itself. While its page is closed and no test runs, nothing here does
//! anything. A test that has begun goes on behind a closed panel, and its result waits.

use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nimb_core::{
    calendar::date::Moment,
    files,
    speed::{Choices, Grade, Judged, Network, Number, Past, Reading, Record, Task, telling},
};
use nimb_system::speed::{End, Line, LineWatch, SpeedTest, TESTS};
use nimb_ui::{
    Panel, Speed as Page, SpeedDetail, SpeedGrade, SpeedMark, SpeedMoment, SpeedNetwork,
    SpeedNumber, SpeedPast, SpeedState, SpeedTask, System,
};
use slint::{ComponentHandle, ModelRc, Timer};

use crate::{
    calendar,
    modules::{lock, report},
};

const FILE: &str = "speed.toml";
const MEGABYTE: u64 = 1_000_000;
/// The numbers still grow until then, so what a shorter test has taken says little.
const TELLING: Duration = Duration::from_secs(3);
/// More strokes than the widest graph has.
const STROKES: usize = 160;

/// Changes the choices of the user.
type Edit = Rc<dyn Fn(&dyn Fn(&mut Choices))>;

pub struct Speed {
    panel: slint::Weak<Panel>,
    folder: Option<PathBuf>,
    edit: RefCell<Option<Edit>>,
    choices: RefCell<Choices>,
    enabled: Cell<bool>,
    /// The page is in front, perhaps before the module has begun.
    in_front: Cell<bool>,
    shown: Cell<bool>,
    /// Read when the page is opened for the first time.
    past: RefCell<Option<Past>>,
    /// Which line leads out. The system tells it on another thread.
    told: Arc<Mutex<Told>>,
    watch: RefCell<Option<LineWatch>>,
    test: RefCell<Option<Running>>,
    /// What the page explains, unless there is nothing yet.
    result: Cell<Option<Record>>,
    chosen: Cell<Option<usize>>,
    /// The result has come while nobody looked.
    waits: Cell<bool>,
}

#[derive(Clone, Default, PartialEq)]
enum Told {
    #[default]
    Nothing,
    Offline,
    Line(Line),
}

struct Running {
    test: SpeedTest,
    line: Option<Line>,
    changed: bool,
    seconds: u32,
    start: Instant,
    /// The newest one first.
    downs: Vec<f32>,
    ups: Vec<f32>,
}

impl Speed {
    /// `folder` is where the results are kept.
    pub fn new(panel: &Panel, folder: Option<PathBuf>) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            folder,
            edit: RefCell::default(),
            choices: RefCell::default(),
            enabled: Cell::default(),
            in_front: Cell::default(),
            shown: Cell::default(),
            past: RefCell::default(),
            told: Arc::default(),
            watch: RefCell::default(),
            test: RefCell::default(),
            result: Cell::default(),
            chosen: Cell::default(),
            waits: Cell::default(),
        });
        let page = panel.global::<Page>();
        page.set_available(TESTS);
        panel.global::<System>().set_tests(TESTS);
        let on = |act: fn(&Self)| {
            let weak = Rc::downgrade(&this);
            move || {
                if let Some(this) = weak.upgrade() {
                    act(&this);
                }
            }
        };
        page.on_start(on(Self::start));
        page.on_confirm(on(Self::confirm));
        page.on_cancel(on(Self::leave));
        page.on_leave_past(on(Self::leave));
        page.on_stop(on(|this| {
            if let Some(running) = &*this.test.borrow() {
                running.test.stop();
            }
        }));
        page.on_news(on(Self::update));
        // Later, because the row that goes is still handling the press.
        let later = |act: fn(&Self, usize)| {
            let weak = Rc::downgrade(&this);
            move |index: i32| {
                let weak = weak.clone();
                Timer::single_shot(Duration::ZERO, move || {
                    if let (Some(this), Ok(index)) = (weak.upgrade(), index.try_into()) {
                        act(&this, index);
                    }
                });
            }
        };
        page.on_open_past(later(Self::open_past));
        page.on_remove_past(later(|this, index| this.change_past(|past| past.remove(index))));
        let clear = later(|this, _| this.change_past(|past| past.records.clear()));
        page.on_clear_past(move || clear(0));
        let weak = Rc::downgrade(&this);
        page.on_choose(move |index| {
            if let Some(this) = weak.upgrade() {
                this.chosen.set(index.try_into().ok());
                this.show_grades();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_pick_limit(move |megabytes| {
            let edit = weak.upgrade().and_then(|this| this.edit.borrow().clone());
            if let (Some(edit), Ok(megabytes)) = (edit, megabytes.try_into()) {
                edit(&|choices| choices.most = megabytes);
            }
        });
        this
    }

    pub fn on_edit(&self, edit: impl Fn(&dyn Fn(&mut Choices)) + 'static) {
        self.edit.replace(Some(Rc::new(edit)));
    }

    pub fn apply(&self, enabled: bool, choices: &Choices) {
        self.enabled.set(enabled);
        self.choices.replace(choices.clone());
        if !enabled {
            self.test.replace(None);
            self.set_state(SpeedState::Ready);
        }
        let kept = choices.kept as usize;
        if self.past.borrow().as_ref().is_some_and(|past| past.records.len() > kept) {
            self.change_past(|past| past.records.truncate(kept));
        }
        if self.shown.get() {
            self.show_all();
        }
        self.set_shown(self.in_front.get());
    }

    pub fn set_shown(&self, in_front: bool) {
        self.in_front.set(in_front);
        let shown = in_front && self.enabled.get() && TESTS;
        if self.shown.replace(shown) == shown {
            return;
        }
        if shown {
            self.read_past();
            self.watch();
            if !self.waits.take() && self.test.borrow().is_none() {
                self.result.set(None);
                self.set_state(SpeedState::Ready);
            }
            self.show_all();
            self.update();
        } else {
            if let Some(panel) = self.panel.upgrade() {
                panel.global::<Page>().set_listing(false);
            }
            self.rest();
        }
    }

    /// The page is worth being kept open for the next time.
    pub fn is_wanted(&self) -> bool {
        self.test.borrow().is_some() || self.waits.get()
    }

    fn watch(&self) {
        if self.watch.borrow().is_some() {
            return;
        }
        let (told, panel) = (self.told.clone(), self.panel.clone());
        self.watch.replace(LineWatch::new(move |line| {
            *lock(&told) = line.map_or(Told::Offline, Told::Line);
            tell(&panel);
        }));
    }

    /// Nobody looks and nothing runs, so nobody has to know about the line.
    fn rest(&self) {
        if !self.shown.get() && self.test.borrow().is_none() {
            self.watch.replace(None);
            *lock(&self.told) = Told::Nothing;
        }
    }

    fn line(&self) -> Option<Line> {
        if let Told::Line(line) = &*lock(&self.told) { Some(line.clone()) } else { None }
    }

    fn is_offline(&self) -> bool {
        *lock(&self.told) == Told::Offline
    }

    fn network(&self) -> Network {
        self.line().map(|line| line.network).unwrap_or_default()
    }

    fn plan(&self) -> (u32, u32) {
        let past = self.past.borrow();
        let none = Past::default();
        self.choices.borrow().plan(past.as_ref().unwrap_or(&none), self.network())
    }

    fn start(&self) {
        if self.test.borrow().is_some() {
            return;
        }
        let known = self.past.borrow().as_ref().is_some_and(|past| past.known);
        let dear = self.line().is_some_and(|line| line.metered);
        if self.is_offline() {
            self.set_state(SpeedState::Offline);
        } else if !known || dear || self.choices.borrow().always_asks {
            self.set_state(SpeedState::Asking);
        } else {
            self.run();
        }
    }

    fn confirm(&self) {
        self.change_past(|past| past.known = true);
        self.run();
    }

    fn leave(&self) {
        self.result.set(None);
        self.set_state(SpeedState::Ready);
        self.update();
    }

    fn run(&self) {
        let (seconds, _) = self.plan();
        let most = u64::from(self.choices.borrow().megabytes()) * MEGABYTE;
        let panel = self.panel.clone();
        let started = SpeedTest::start(seconds, most, move || tell(&panel));
        let Some(test) = report("start the speed test", started) else {
            return self.set_state(SpeedState::Silent);
        };
        self.result.set(None);
        self.test.replace(Some(Running {
            test,
            line: self.line(),
            changed: false,
            seconds,
            start: Instant::now(),
            downs: Vec::new(),
            ups: Vec::new(),
        }));
        self.set_state(SpeedState::Running);
        self.update();
    }

    /// The test or the line has something new.
    fn update(&self) {
        let ended = {
            let mut test = self.test.borrow_mut();
            let Some(running) = &mut *test else {
                drop(test);
                return self.show_line();
            };
            if *lock(&self.told) != Told::Nothing && self.line() != running.line {
                if running.line.is_none() && !self.is_offline() {
                    // The system has told it only now.
                    running.line = self.line();
                } else if !running.changed {
                    running.changed = true;
                    running.test.stop();
                }
            }
            let progress = running.test.look();
            running.note(progress.down, progress.up);
            self.show_running(running);
            progress.end.map(|end| (end, progress.spent))
        };
        let Some((end, spent)) = ended else { return };
        let Some(running) = self.test.take() else { return };
        self.finish(&running, end, spent);
        self.rest();
    }

    fn finish(&self, running: &Running, end: End, spent: u64) {
        let line = running.line.as_ref();
        let network = line.map(|line| line.network).unwrap_or_default();
        let took = running.start.elapsed();
        let state = match end {
            _ if running.changed && self.is_offline() => SpeedState::Offline,
            _ if running.changed => SpeedState::Changed,
            End::Done(reading) => {
                let at = calendar::seconds().try_into().unwrap_or_default();
                let vpn = line.is_some_and(|line| line.vpn);
                let record = Record { at, network, vpn, reading, spent };
                let kept = self.choices.borrow().kept as usize;
                self.change_past(|past| past.add(record, kept));
                self.result.set(Some(record));
                self.chosen.set(None);
                SpeedState::Done
            }
            End::Stopped => SpeedState::Stopped,
            End::Failed if self.is_offline() => SpeedState::Offline,
            End::Failed => SpeedState::Silent,
        };
        if state == SpeedState::Done || (state == SpeedState::Stopped && took >= TELLING) {
            let seconds = if state == SpeedState::Done {
                f64::from(running.seconds)
            } else {
                took.as_secs_f64()
            };
            self.change_past(|past| past.learn(network, spent, seconds));
        }
        self.waits.set(!self.shown.get());
        self.set_state(state);
        self.show_all();
    }

    fn open_past(&self, index: usize) {
        let record = self.past.borrow().as_ref().and_then(|past| past.records.get(index).copied());
        if let Some(record) = record.filter(|_| self.test.borrow().is_none()) {
            self.result.set(Some(record));
            self.chosen.set(None);
            self.set_state(SpeedState::Done);
            if let Some(panel) = self.panel.upgrade() {
                panel.global::<Page>().set_recalled(true);
            }
            self.show_result();
        }
    }

    fn path(&self) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(FILE))
    }

    fn read_past(&self) {
        if self.past.borrow().is_some() {
            return;
        }
        let read = self.path().map(fs::read_to_string);
        let text = match read {
            Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => None,
            Some(read) => report("read the speed tests", read),
            None => None,
        };
        // A file that makes no sense is replaced by the next change.
        let past = text.and_then(|text| Past::parse(&text)).unwrap_or_default();
        self.past.replace(Some(past));
    }

    fn change_past(&self, change: impl FnOnce(&mut Past)) {
        self.read_past();
        let text = {
            let mut past = self.past.borrow_mut();
            let past = past.get_or_insert_default();
            let before = past.clone();
            change(past);
            (*past != before).then(|| past.text())
        };
        if let (Some(text), Some(path)) = (text, self.path()) {
            report("remember the speed tests", files::write_atomic(&path, text.as_bytes()));
        }
        self.show_past();
    }

    fn set_state(&self, state: SpeedState) {
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_state(state);
            page.set_recalled(false);
        }
    }

    fn show_all(&self) {
        self.show_choices();
        self.show_past();
        self.show_line();
        self.show_result();
    }

    fn show_choices(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.global::<Page>();
        let choices = self.choices.borrow();
        page.set_bytes(choices.bytes);
        page.set_limit(count(choices.megabytes()));
    }

    /// The line that the next test would measure.
    fn show_line(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.global::<Page>();
        if self.test.borrow().is_some() {
            return;
        }
        match page.get_state() {
            SpeedState::Ready | SpeedState::Asking if self.is_offline() => {
                page.set_state(SpeedState::Offline);
            }
            SpeedState::Offline if self.line().is_some() => page.set_state(SpeedState::Ready),
            _ => {}
        }
        if page.get_state() != SpeedState::Done {
            let line = self.line();
            page.set_network(network(self.network()));
            page.set_vpn(line.is_some_and(|line| line.vpn));
        }
        let (seconds, megabytes) = self.plan();
        page.set_seconds(count(seconds));
        page.set_plan(count(megabytes));
    }

    fn show_running(&self, running: &Running) {
        let Some(panel) = self.panel.upgrade().filter(|_| self.shown.get()) else { return };
        let page = panel.global::<Page>();
        let progress = running.test.look();
        let elapsed = running.start.elapsed().as_secs_f32();
        let whole = running.seconds as f32;
        page.set_seconds(count(running.seconds));
        page.set_elapsed(elapsed.min(whole) as i32);
        page.set_progress((elapsed / whole.max(1.0)).min(1.0));
        page.set_down(number(progress.down));
        page.set_up(number(progress.up));
        page.set_idle(-1.0);
        page.set_loaded(number(progress.loaded));
        page.set_spent(megabytes(progress.spent));
        page.set_downs(ModelRc::from(&*strokes(&running.downs)));
        page.set_ups(ModelRc::from(&*strokes(&running.ups)));
    }

    fn show_result(&self) {
        let (Some(panel), Some(record)) = (self.panel.upgrade(), self.result.get()) else { return };
        let page = panel.global::<Page>();
        let reading = record.reading;
        page.set_network(network(record.network));
        page.set_vpn(record.vpn);
        page.set_down(reading.down as f32);
        page.set_up(reading.up as f32);
        page.set_idle(number(reading.idle));
        page.set_loaded(number(reading.loaded));
        page.set_spent(megabytes(record.spent));
        page.set_at(moment(record.at, calendar::now()));
        page.set_file_time(reading.file_time().min(f64::from(i32::MAX)) as i32);
        self.show_grades();
    }

    fn show_grades(&self) {
        let (Some(panel), Some(record)) = (self.panel.upgrade(), self.result.get()) else { return };
        let page = panel.global::<Page>();
        let choices = self.choices.borrow();
        let tasks: Vec<_> = choices.tasks().collect();
        let task = self.chosen.get().and_then(|index| tasks.get(index));
        page.set_chosen(task.and(self.chosen.get()).map_or(-1, |index| index as i32));
        let judged = task.map(|task| task.judge(&record.reading).1).unwrap_or_default();
        page.set_details(ModelRc::from(&*telling(&judged).map(detail).collect::<Vec<_>>()));
        page.set_marks(marks(&choices, &record.reading));
    }

    fn show_past(&self) {
        let Some(panel) = self.panel.upgrade().filter(|_| self.shown.get()) else { return };
        let now = calendar::now();
        let choices = self.choices.borrow();
        let past = self.past.borrow();
        let line = |record: &Record| SpeedPast {
            at: moment(record.at, now),
            network: network(record.network),
            vpn: record.vpn,
            down: record.reading.down as f32,
            up: record.reading.up as f32,
            idle: number(record.reading.idle),
            loaded: number(record.reading.loaded),
            marks: marks(&choices, &record.reading),
        };
        let lines: Vec<_> = past.iter().flat_map(|past| past.records.iter().map(line)).collect();
        panel.global::<Page>().set_past(ModelRc::from(&*lines));
    }
}

impl Running {
    fn note(&mut self, down: Option<f64>, up: Option<f64>) {
        for (list, value) in [(&mut self.downs, down), (&mut self.ups, up)] {
            if let Some(value) = value {
                list.insert(0, value as f32);
                list.truncate(STROKES);
            }
        }
    }
}

/// Comes from other threads. It fails only when the event loop has ended.
fn tell(panel: &slint::Weak<Panel>) {
    let _ = panel.upgrade_in_event_loop(|panel| panel.global::<Page>().invoke_news());
}

fn count(number: u32) -> i32 {
    number.try_into().unwrap_or(i32::MAX)
}

fn number(value: Option<f64>) -> f32 {
    value.map_or(-1.0, |value| value as f32)
}

fn megabytes(bytes: u64) -> i32 {
    bytes.div_ceil(MEGABYTE).try_into().unwrap_or(i32::MAX)
}

/// The highest one is as high as the graph.
fn strokes(values: &[f32]) -> Vec<f32> {
    let most = values.iter().copied().fold(f32::MIN_POSITIVE, f32::max);
    values.iter().map(|value| value / most).collect()
}

fn moment(at: u64, now: Moment) -> SpeedMoment {
    let moment = Moment::at(at.try_into().unwrap_or(i64::MAX), calendar::offset);
    let away = Moment::new(now.date, 0).since(Moment::new(moment.date, 0)) / (24 * 60);
    SpeedMoment {
        away: away.try_into().unwrap_or(i32::MAX),
        month: moment.date.month().into(),
        day: moment.date.day().into(),
        time: moment.clock().into(),
    }
}

fn marks(choices: &Choices, reading: &Reading) -> ModelRc<SpeedMark> {
    let mark = |task: Task| SpeedMark { task: name(task), grade: grade(task.judge(reading).0) };
    ModelRc::from(&*choices.tasks().map(mark).collect::<Vec<_>>())
}

fn detail(judged: &Judged) -> SpeedDetail {
    SpeedDetail {
        number: match judged.number {
            Number::Down => SpeedNumber::Down,
            Number::Up => SpeedNumber::Up,
            Number::Idle => SpeedNumber::Idle,
            Number::Loaded => SpeedNumber::Loaded,
            Number::Jitter => SpeedNumber::Jitter,
            Number::Loss => SpeedNumber::Loss,
        },
        value: number(judged.value),
        wanted: judged.wanted as f32,
        grade: judged.grade.map_or(SpeedGrade::Nothing, grade),
    }
}

fn grade(grade: Grade) -> SpeedGrade {
    match grade {
        Grade::Poor => SpeedGrade::Poor,
        Grade::Fair => SpeedGrade::Fair,
        Grade::Good => SpeedGrade::Good,
    }
}

pub fn name(task: Task) -> SpeedTask {
    match task {
        Task::Mail => SpeedTask::Mail,
        Task::Photos => SpeedTask::Photos,
        Task::Hd => SpeedTask::Hd,
        Task::Uhd => SpeedTask::Uhd,
        Task::Calls => SpeedTask::Calls,
        Task::Games => SpeedTask::Games,
        Task::Files => SpeedTask::Files,
        Task::Cloud => SpeedTask::Cloud,
    }
}

fn network(network: Network) -> SpeedNetwork {
    match network {
        Network::Wifi => SpeedNetwork::Wifi,
        Network::Cable => SpeedNetwork::Cable,
        Network::Phone => SpeedNetwork::Phone,
        Network::Other => SpeedNetwork::Other,
    }
}

#[cfg(test)]
mod tests {
    use nimb_core::calendar::date::Date;

    use super::*;

    #[test]
    fn a_test_is_named_by_its_day() {
        let now = Moment::at(1_798_500_000, calendar::offset);
        let same = moment(1_798_500_000, now);
        assert_eq!((same.away, same.time.as_str()), (0, now.clock().as_str()));
        // Midnight counts, and not a whole day.
        let morning = Moment::new(now.date, 5).seconds(calendar::offset);
        let before = moment((morning - 600).try_into().unwrap_or_default(), now);
        assert_eq!((before.away, before.time.as_str()), (1, "23:55"));
        let date = Date::from_days(0);
        assert_eq!(moment(0, Moment::new(date, 0)).time.len(), 5);
    }

    #[test]
    fn a_graph_reaches_its_upper_edge() {
        assert_eq!(strokes(&[50.0, 200.0]), [0.25, 1.0]);
        assert_eq!(strokes(&[]), [0.0; 0]);
        assert_eq!(strokes(&[0.0]), [0.0]);
    }

    #[test]
    fn a_hidden_task_gets_no_mark() {
        use slint::Model;
        let mut choices = Choices::default();
        let reading = Reading { down: 450.0, up: 100.0, idle: Some(54.0), ..Reading::default() };
        choices.set_shown(Task::Mail, false);
        let marks = marks(&choices, &reading);
        assert_eq!(marks.row_count(), 7);
        let games = marks.iter().find(|mark| mark.task == SpeedTask::Games);
        assert_eq!(games.map(|mark| mark.grade), Some(SpeedGrade::Fair));
    }

    #[test]
    fn what_was_not_measured_says_so() {
        let (_, judged) = Task::Games.judge(&Reading { idle: Some(54.0), ..Reading::default() });
        let details: Vec<_> = telling(&judged).map(detail).collect();
        assert_eq!((details[0].number, details[0].value), (SpeedNumber::Idle, 54.0));
        assert_eq!((details[1].value, details[1].grade), (-1.0, SpeedGrade::Nothing));
    }
}
