//! The calendar page and the reminder before an event.
//!
//! The calendars are open only while somebody needs them: the page is in front, or an event is
//! still to be reminded of. The system tells about changes, so nothing is asked regularly, and
//! there is one alarm for the next event and none without one. What stands in the calendars stays
//! in the memory of this process.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::RangeInclusive,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nimb_calendar::{
    Access, Answer, Order, Problem, Service, System,
    holidays::{self as files, Loaded},
};
use nimb_controls::alarm::Alarm;
use nimb_core::calendar::{
    Calendar as Choices,
    countries::Country,
    date::{Date, Moment, clock},
    draft::Draft,
    event::{Event, Reminded, Repeat, Source, Span, after_day, of_day},
    holidays::{Holiday, between},
    month::Grid,
    phrase,
};
use nimb_limits::usage::local_offset;
use nimb_shell::Permission;
use nimb_ui::{
    Calendar as Page, CalendarAccess, CalendarDay, CalendarDraft, CalendarLine, CalendarProblem,
    CalendarRepeat, CalendarSource, Panel,
};
use slint::{Color, ComponentHandle, ModelRc, Timer};

use crate::modules::{report, tell};

/// "Later" shows what comes in this many days.
const AHEAD: i64 = 31;
/// And not more than this.
const MOST: usize = 20;
/// After the network did not answer, the next opening of the page does not ask it again so soon.
const PAUSE: Duration = Duration::from_secs(3600);
/// An alarm can come a moment before its time.
const EARLY: i64 = 1;
/// Several events can begin at the same minute. Nobody reads more banners than this.
const MOST_REMINDERS: usize = 3;
/// Two reminders of the same event are not further apart than this.
const SAME_TIME: Duration = Duration::from_secs(120);
const FOLDER: &str = "holidays";

/// What came from other threads since the interface looked.
enum News {
    Answer(Answer),
    /// The user has answered the question of the system.
    Asked,
    /// The time for a reminder has come.
    Ring,
    /// Of this country, and whether their names are in Russian.
    Holidays(&'static str, bool, Loaded),
    /// Every country was tried.
    Loaded,
}

/// The events of these days, both ends included.
struct Known {
    days: RangeInclusive<Date>,
    events: Vec<Event>,
}

/// The next events to remind of. All of them begin together.
struct Next {
    /// In seconds, because the wall clock may be another one by then, for example after a flight.
    begins: i64,
    start: Moment,
    events: Vec<Event>,
}

impl Next {
    /// What the clock says at that second where the events were read, and the minutes that are
    /// left.
    fn now(&self, seconds: i64) -> (Moment, u32) {
        let now = self.start.plus((seconds - self.begins).div_euclid(60));
        (now, self.start.since(now).try_into().unwrap_or(0))
    }
}

/// Whether it has reminded.
type Reminder = Box<dyn Fn(&Event, u32) -> bool>;

pub struct Calendar {
    panel: slint::Weak<Panel>,
    system: Arc<dyn System>,
    /// Where the holidays are stored.
    folder: Option<PathBuf>,
    news: Arc<Mutex<Vec<News>>>,
    enabled: Cell<bool>,
    /// The page is in front.
    shown: Cell<bool>,
    /// The settings about it are open, and they show the calendars.
    watched: Cell<bool>,
    reminds: Cell<bool>,
    russian: Cell<bool>,
    /// The language and the region of the user, such as `en-GB`.
    language: RefCell<String>,
    choices: RefCell<Choices>,
    /// Only while somebody needs the calendars.
    service: RefCell<Option<Service>>,
    chosen: Cell<Date>,
    month: Cell<Date>,
    sources: RefCell<Vec<Source>>,
    known: RefCell<Option<Known>>,
    holidays: RefCell<HashMap<&'static str, Loaded>>,
    /// There is never more than one thread for them.
    loading: Cell<bool>,
    tried: Cell<Option<Instant>>,
    /// The events of the lines on the page, by their number.
    lines: RefCell<Vec<Event>>,
    draft: RefCell<Option<Draft>>,
    problem: Cell<Option<Problem>>,
    next: RefCell<Option<Next>>,
    /// An order to store something is on its way, and a second press must not repeat it.
    storing: Cell<bool>,
    alarm: RefCell<Option<Alarm>>,
    reminded: RefCell<Reminded>,
    remind: RefCell<Option<Reminder>>,
    /// The titles of these events, and when it was.
    told: RefCell<Vec<(String, Instant)>>,
}

impl Calendar {
    pub fn new(panel: &Panel, folder: Option<PathBuf>, system: Arc<dyn System>) -> Rc<Self> {
        let today = now().date;
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            system,
            folder: folder.map(|folder| folder.join(FOLDER)),
            news: Arc::default(),
            enabled: Cell::default(),
            shown: Cell::default(),
            watched: Cell::default(),
            reminds: Cell::default(),
            russian: Cell::default(),
            language: RefCell::default(),
            choices: RefCell::default(),
            service: RefCell::default(),
            chosen: Cell::new(today),
            month: Cell::new(today.first_of_month()),
            sources: RefCell::default(),
            known: RefCell::default(),
            holidays: RefCell::default(),
            loading: Cell::default(),
            tried: Cell::default(),
            lines: RefCell::default(),
            draft: RefCell::default(),
            problem: Cell::default(),
            next: RefCell::default(),
            storing: Cell::default(),
            alarm: RefCell::default(),
            reminded: RefCell::default(),
            remind: RefCell::default(),
            told: RefCell::default(),
        });
        this.connect(&panel.global());
        this
    }

    fn connect(self: &Rc<Self>, page: &Page) {
        let on = |action: fn(&Rc<Self>)| {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(this) = weak.upgrade() {
                    action(&this);
                }
            }
        };
        page.on_outdated(on(Self::take));
        page.on_go_today(on(|this| this.choose(now().date)));
        page.on_add(on(|this| this.begin(None)));
        page.on_close(on(|this| this.close()));
        page.on_join_draft(on(|this| {
            join(this.draft.borrow().as_ref().map(|draft| &draft.event));
        }));
        page.on_refresh_holidays(on(|this| {
            this.tried.take();
            this.load_holidays();
        }));
        page.on_open_permission(|| {
            if !nimb_shell::open_permission(Permission::Calendars) {
                nimb_core::log_error!("cannot open the system settings");
            }
        });
        page.on_allow({
            let weak = Rc::downgrade(self);
            move || {
                let weak = weak.clone();
                // Later, because the question waits for an answer in the middle of a click.
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(this) = weak.upgrade() {
                        this.ask();
                    }
                });
            }
        });
        let on = |action: fn(&Rc<Self>, i32)| {
            let weak = Rc::downgrade(self);
            move |number| {
                if let Some(this) = weak.upgrade() {
                    action(&this, number);
                }
            }
        };
        page.on_turn(on(|this, months| this.turn(months.into())));
        page.on_step(on(|this, days| this.choose(this.chosen.get().plus(days.into()))));
        page.on_pick(on(|this, index| this.choose(this.grid().first.plus(index.into()))));
        page.on_join(on(|this, line| join(this.line(line).as_ref())));
        page.on_open(on(|this, line| {
            if let Some(event) = this.line(line) {
                this.begin(Some(event));
            }
        }));
        page.on_pick_source(on(|this, index| {
            let id = usize::try_from(index)
                .ok()
                .and_then(|index| this.sources.borrow().get(index).map(|source| source.id.clone()));
            if let Some(id) = id {
                this.write(|draft| draft.event.calendar = id);
            }
        }));
        page.on_pick_alarm(on(|this, minutes| {
            this.write(|draft| draft.set_alarm(minutes.try_into().ok()));
        }));
        let weak = Rc::downgrade(self);
        page.on_pick_repeat(move |repeat| {
            if let Some(this) = weak.upgrade() {
                this.write(|draft| draft.set_repeat(read_repeat(repeat)));
            }
        });
        let weak = Rc::downgrade(self);
        page.on_set_whole(move |whole| {
            if let Some(this) = weak.upgrade() {
                this.write(|draft| draft.set_whole(whole, now()));
            }
        });
        let weak = Rc::downgrade(self);
        page.on_typed(move |text| {
            if let Some(this) = weak.upgrade() {
                let first = this.month_first();
                this.write(|draft| draft.read(&text, now(), first));
            }
        });
        let on = |action: fn(&mut Draft, &str, bool) -> bool| {
            let weak = Rc::downgrade(self);
            move |text: slint::SharedString| {
                let Some(this) = weak.upgrade() else { return false };
                let first = this.month_first();
                let mut done = false;
                this.write(|draft| done = action(draft, &text, first));
                done
            }
        };
        page.on_type_day(on(|draft, text, first| {
            phrase::day(text, now().date, first).map(|day| draft.set_day(day)).is_some()
        }));
        page.on_type_start(on(|draft, text, _| {
            phrase::time(text).map(|minute| draft.set_start(minute)).is_some()
        }));
        page.on_type_end(on(|draft, text, first| draft.type_end(text, now().date, first)));
        page.on_type_place(on(|draft, text, _| {
            draft.set_place(text);
            true
        }));
        let on = |action: fn(&Rc<Self>, Span)| {
            let weak = Rc::downgrade(self);
            move |all| {
                if let Some(this) = weak.upgrade() {
                    action(&this, if all { Span::All } else { Span::One });
                }
            }
        };
        page.on_save(on(Self::save));
        page.on_remove(on(Self::remove));
    }

    /// Calls back when an event begins in so many minutes. The answer is whether the user sees it.
    pub fn on_remind(&self, listener: impl Fn(&Event, u32) -> bool + 'static) {
        self.remind.replace(Some(Box::new(listener)));
    }

    /// Whether there has just been a reminder of the event with this title.
    pub fn has_reminded(&self, title: &str) -> bool {
        let mut told = self.told.borrow_mut();
        told.retain(|(_, at)| at.elapsed() < SAME_TIME);
        told.iter().any(|(other, _)| other == title.trim())
    }

    /// `language` is the one of the system, with its region.
    pub fn apply(
        self: &Rc<Self>,
        enabled: bool,
        reminds: bool,
        choices: &Choices,
        russian: bool,
        language: &str,
    ) {
        let before = self.choices.replace(choices.clone());
        let other_words = self.russian.replace(russian) != russian;
        self.language.replace(language.to_owned());
        let was = (self.enabled.replace(enabled), self.reminds.replace(reminds));
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().set_enabled(enabled);
        }
        if !enabled {
            self.forget();
            return;
        }
        if other_words {
            self.holidays.borrow_mut().clear();
        }
        if other_words || before.countries != choices.countries {
            self.tried.take();
        }
        let sooner = before.reminder() != choices.reminder() || before.hidden != choices.hidden;
        if before.hidden != choices.hidden {
            self.known.take();
        }
        let started = self.follow();
        if !started && (sooner || was != (enabled, reminds)) {
            self.look_ahead();
        }
        self.look();
        self.load_holidays();
        self.draw();
    }

    /// Nothing of it stays while it is off.
    fn forget(&self) {
        self.service.take();
        self.alarm.take();
        self.next.take();
        self.known.take();
        self.draft.take();
        self.lines.borrow_mut().clear();
        self.sources.borrow_mut().clear();
        self.holidays.borrow_mut().clear();
        self.tried.take();
    }

    /// The page has come to the front, or it is gone.
    pub fn set_shown(self: &Rc<Self>, shown: bool) {
        if self.shown.replace(shown) == shown {
            return;
        }
        if shown {
            // Whoever was writing goes on with it.
            if self.draft.borrow().is_none() {
                let today = now().date;
                self.chosen.set(today);
                self.month.set(today.first_of_month());
            }
            self.follow();
            self.look();
            self.load_holidays();
            self.draw();
            self.draw_draft();
        } else {
            self.known.take();
            self.lines.borrow_mut().clear();
            self.follow();
        }
    }

    /// The settings of this page are open, and they list the calendars.
    pub fn set_watched(self: &Rc<Self>, watched: bool) {
        if self.watched.replace(watched) != watched {
            self.follow();
        }
    }

    pub fn access(&self) -> Access {
        self.system.access()
    }

    /// As they were seen last.
    pub fn sources(&self) -> Vec<Source> {
        self.sources.borrow().clone()
    }

    /// The countries whose holidays could not be loaded, not even once.
    pub fn is_missing(&self, country: &str) -> bool {
        self.holidays.borrow().get(country).is_some_and(|days| days.stale && days.days.is_empty())
    }

    /// Shows the question of the system.
    pub fn ask(&self) {
        if self.access() == Access::NotAsked {
            let send = self.sender();
            self.system.ask(Box::new(move || send(News::Asked)));
        } else if !nimb_shell::open_permission(Permission::Calendars) {
            nimb_core::log_error!("cannot open the system settings");
        }
    }

    /// Opens or closes the calendars. True if they were opened now.
    fn follow(&self) -> bool {
        let needed = self.enabled.get()
            && (self.shown.get() || self.watched.get() || self.reminds.get())
            && self.access() == Access::Full;
        if !needed {
            self.service.take();
            self.alarm.take();
            self.next.take();
            return false;
        }
        if self.service.borrow().is_some() {
            return false;
        }
        let send = self.sender();
        let service = Service::start(self.system.clone(), move |answer| send(News::Answer(answer)));
        self.service.replace(report("open the calendars", service));
        self.order(Order::Sources);
        self.look_ahead();
        true
    }

    fn order(&self, order: Order) {
        if let Some(service) = &*self.service.borrow() {
            service.order(order);
        }
    }

    /// Can be called on any thread, and wakes the interface.
    fn sender(&self) -> impl Fn(News) + Send + Sync + Clone + 'static {
        let (panel, news) = (self.panel.clone(), self.news.clone());
        move |new| {
            news.lock().unwrap_or_else(PoisonError::into_inner).push(new);
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| panel.global::<Page>().invoke_outdated());
        }
    }

    /// Asks for the events that the page needs, unless they are there.
    fn look(&self) {
        let wanted = self.wanted();
        let known = self.known.borrow().as_ref().is_some_and(|known| known.days == wanted);
        if self.shown.get() && !known {
            self.show_again();
        }
    }

    fn show_again(&self) {
        let (from, to) = self.wanted().into_inner();
        self.order(Order::Show { from, to, hidden: self.choices.borrow().hidden.clone() });
    }

    /// The month and what can follow after its last day.
    fn wanted(&self) -> RangeInclusive<Date> {
        let grid = self.grid();
        grid.first..=grid.last().plus(AHEAD)
    }

    fn grid(&self) -> Grid {
        let first = self.choices.borrow().first_day.number(&self.language.borrow());
        Grid::new(self.month.get(), first)
    }

    fn month_first(&self) -> bool {
        phrase::month_comes_first(&self.language.borrow())
    }

    /// What another thread has sent.
    fn take(self: &Rc<Self>) {
        let news = std::mem::take(&mut *self.news.lock().unwrap_or_else(PoisonError::into_inner));
        if news.iter().any(|new| matches!(new, News::Loaded)) {
            self.loading.set(false);
        }
        if !self.enabled.get() {
            return;
        }
        for new in news {
            match new {
                News::Answer(answer) => self.answered(answer),
                News::Asked => {
                    self.follow();
                    self.look();
                    self.tell();
                }
                News::Ring => {
                    if !self.remind_if_due() {
                        // The clock was changed meanwhile, or the event was.
                        self.look_ahead();
                    }
                }
                News::Holidays(country, russian, loaded) => {
                    // The countries and the language may be other ones by now.
                    let chosen = self.choices.borrow().places().any(|place| place.code == country);
                    if chosen && russian == self.russian.get() {
                        self.holidays.borrow_mut().insert(country, loaded);
                    }
                }
                News::Loaded => {
                    // Whatever was chosen meanwhile.
                    self.load_holidays();
                    self.tell();
                }
            }
        }
        self.draw();
    }

    fn answered(self: &Rc<Self>, answer: Answer) {
        match answer {
            Answer::Sources(sources) => {
                if *self.sources.borrow() != sources {
                    self.sources.replace(sources);
                    self.draw_draft();
                    self.tell();
                }
            }
            Answer::Events { from, to, events } => {
                if self.shown.get() {
                    self.known.replace(Some(Known { days: from..=to, events }));
                }
            }
            Answer::Next(next) => self.arm(next),
            Answer::Done(Ok(())) => {
                self.storing.set(false);
                self.close();
                if self.shown.get() {
                    self.show_again();
                }
            }
            Answer::Done(Err(problem)) => {
                self.storing.set(false);
                self.problem.set(Some(problem));
                self.draw_draft();
            }
            Answer::Changed => {
                self.order(Order::Sources);
                if self.shown.get() {
                    self.show_again();
                }
                self.look_ahead();
            }
        }
    }

    // --- The reminder ---

    fn look_ahead(&self) {
        // Otherwise the answer would take the place of one whose time has just come.
        if self.remind_if_due() {
            return;
        }
        if !self.reminds.get() {
            self.alarm.take();
            self.next.take();
            return;
        }
        self.look_after(None);
    }

    fn look_after(&self, after: Option<Moment>) {
        let choices = self.choices.borrow();
        let (before, hidden) = (choices.reminder(), choices.hidden.clone());
        self.order(Order::Next { now: now(), before, after, hidden });
    }

    fn arm(&self, next: Option<(Moment, Vec<Event>)>) {
        self.remind_if_due();
        self.alarm.take();
        self.next.take();
        let Some((start, mut events)) = next.filter(|_| self.reminds.get()) else { return };
        events.retain(|event| !self.reminded.borrow().has(event));
        if events.is_empty() {
            // All of them have had their reminder, so it is the turn of those after them.
            self.look_after(Some(start));
            return;
        }
        let begins = start.seconds(offset);
        let ring = begins - i64::from(self.choices.borrow().reminder()) * 60;
        let at = UNIX_EPOCH + Duration::from_secs(ring.try_into().unwrap_or(0));
        self.next.replace(Some(Next { begins, start, events }));
        let send = self.sender();
        let alarm = Alarm::new(at, move || send(News::Ring));
        self.alarm.replace(report("set the alarm for the next event", alarm));
    }

    /// Reminds of the next events if their time has come, and looks for the ones after them.
    fn remind_if_due(&self) -> bool {
        let before = i64::from(self.choices.borrow().reminder());
        let seconds = seconds() + EARLY;
        let due =
            self.next.borrow().as_ref().is_some_and(|next| next.begins - before * 60 <= seconds);
        if !due {
            return false;
        }
        let Some(next) = self.next.take() else { return false };
        self.alarm.take();
        let (now, left) = next.now(seconds);
        let events = next.events;
        self.reminded.borrow_mut().add(&events, now);
        if let Some(remind) = self.remind.borrow().as_ref().filter(|_| self.reminds.get()) {
            // The computer may have slept until it was over.
            let still = events.iter().filter(|event| event.end > now || event.start >= now);
            for event in still.take(MOST_REMINDERS) {
                if remind(event, left) {
                    self.told.borrow_mut().push((event.title.trim().to_owned(), Instant::now()));
                }
            }
        }
        self.look_ahead();
        true
    }

    // --- Holidays ---

    /// Fills what is missing from the files, and asks the network for what is older than a week.
    fn load_holidays(&self) {
        let Some(folder) = self.folder.clone().filter(|_| self.shown.get() || self.watched.get())
        else {
            return;
        };
        let chosen: Vec<_> = self.choices.borrow().places().collect();
        self.holidays
            .borrow_mut()
            .retain(|code, _| chosen.iter().any(|country| country.code == *code));
        let rests = self.tried.get().is_some_and(|tried| tried.elapsed() < PAUSE);
        let wanted: Vec<&'static Country> = chosen
            .iter()
            .copied()
            .filter(|country| match self.holidays.borrow().get(country.code) {
                Some(loaded) => loaded.stale && !rests,
                None => true,
            })
            .collect();
        if wanted.is_empty() || self.loading.replace(true) {
            return;
        }
        self.tried.set(Some(Instant::now()));
        let (send, russian) = (self.sender(), self.russian.get());
        let work = move || {
            files::tidy(&folder, &chosen, russian);
            // The old ones first, because the network can take its time.
            for country in &wanted {
                if let Some(loaded) = files::stored(&folder, country, russian) {
                    send(News::Holidays(country.code, russian, loaded));
                }
            }
            for country in &wanted {
                let loaded = files::load(&folder, country, russian);
                send(News::Holidays(country.code, russian, loaded));
            }
            send(News::Loaded);
        };
        let thread = thread::Builder::new().name("holidays".to_owned()).spawn(work);
        if report("load the holidays", thread).is_none() {
            self.loading.set(false);
        }
    }

    fn holidays_of(&self, days: RangeInclusive<Date>) -> Vec<Holiday> {
        let (choices, loaded) = (self.choices.borrow(), self.holidays.borrow());
        let russian = self.russian.get();
        let countries: Vec<_> = choices
            .places()
            .filter_map(|country| Some((country.name(russian), &*loaded.get(country.code)?.days)))
            .collect();
        between(&countries, &choices.days, choices.observances, *days.start(), *days.end())
    }

    // --- What is seen ---

    fn choose(&self, day: Date) {
        self.chosen.set(day);
        self.month.set(day.first_of_month());
        self.look();
        self.draw();
    }

    fn turn(&self, months: i64) {
        let month = self.month.get().plus_months(months);
        let today = now().date;
        self.choose(if today.first_of_month() == month { today } else { month });
    }

    fn line(&self, line: i32) -> Option<Event> {
        self.lines.borrow().get(usize::try_from(line).ok()?).cloned()
    }

    fn draw(&self) {
        let Some(panel) = self.panel.upgrade().filter(|_| self.shown.get()) else { return };
        let page = panel.global::<Page>();
        let (now, chosen, grid) = (now(), self.chosen.get(), self.grid());
        let access = self.access();
        page.set_access(match access {
            Access::NotAsked => CalendarAccess::Ask,
            Access::Denied => CalendarAccess::Denied,
            Access::Full => CalendarAccess::Full,
            Access::Missing => CalendarAccess::Missing,
        });
        page.set_year(self.month.get().year());
        page.set_month(self.month.get().month().into());
        let weekdays: Vec<_> =
            (0..7).map(|day| i32::from(grid.first.plus(day).weekday())).collect();
        page.set_weekdays(ModelRc::from(&*weekdays));
        page.set_chosen_day(chosen.day().into());
        page.set_chosen_month(chosen.month().into());
        page.set_chosen_weekday(chosen.weekday().into());
        page.set_away(chosen.days() - now.date.days());

        let known = self.known.borrow();
        // Those of another month would be wrong, and the right ones come in a moment.
        let known = known.as_ref().filter(|known| known.days == self.wanted());
        page.set_ready(access != Access::Full || known.is_some());
        let events = known.map_or(&[][..], |known| &known.events);
        let holidays = self.holidays_of(self.wanted());
        let days: Vec<_> = grid
            .days()
            .map(|day| CalendarDay {
                number: day.day().into(),
                month: day.month().into(),
                inside: day.first_of_month() == self.month.get(),
                holiday: holidays.iter().any(|holiday| holiday.date == day && holiday.off),
                today: day == now.date,
                chosen: day == chosen,
                dots: count(events.iter().filter(|event| event.touches(day)).count()),
            })
            .collect();
        page.set_days(ModelRc::from(&*days));

        let mut seen = Vec::new();
        let sources = self.sources.borrow();
        let mut line = |event: &Event, day: Option<Date>| {
            let tone = sources.iter().find(|source| source.id == event.calendar);
            let id = count(seen.len());
            seen.push(event.clone());
            show_event(event, day, now, id, tone.map_or(0x8e_8e_93, |source| source.colour))
        };
        let mut today: Vec<_> =
            holidays.iter().filter(|holiday| holiday.date == chosen).map(show_holiday).collect();
        today.extend(of_day(events, chosen).into_iter().map(|event| line(event, Some(chosen))));
        let until = chosen.plus(AHEAD);
        let mut later: Vec<_> = holidays
            .iter()
            .filter(|holiday| holiday.date > chosen && holiday.date <= until)
            .map(|holiday| (holiday.date, show_holiday(holiday)))
            .collect();
        let events = after_day(events, chosen, until, MOST);
        later.extend(events.into_iter().map(|event| (event.start.date, line(event, None))));
        // Holidays were first, and the sort keeps them there within a day.
        later.sort_by_key(|(day, _)| *day);
        later.truncate(MOST);
        let later: Vec<_> = later.into_iter().map(|(_, line)| line).collect();
        page.set_lines(ModelRc::from(&*today));
        page.set_next(ModelRc::from(&*later));
        self.lines.replace(seen);
        let missing = self.choices.borrow().places().any(|country| self.is_missing(country.code));
        page.set_without_holidays(missing);
        let choices = self.choices.borrow();
        page.set_offers_holidays(choices.countries.is_empty() && choices.days.is_empty());
    }

    fn tell(&self) {
        if let Some(panel) = self.panel.upgrade() {
            tell(&panel);
        }
    }

    // --- Writing ---

    /// A new event for the chosen day, or an old one.
    fn begin(&self, event: Option<Event>) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.global::<Page>();
        page.set_text(event.as_ref().map(|event| (&event.title).into()).unwrap_or_default());
        let draft = match event {
            Some(event) => Draft::edit(event),
            None => Draft::new(self.chosen.get(), now(), self.usual_calendar()),
        };
        self.draft.replace(Some(draft));
        self.problem.take();
        self.draw_draft();
    }

    /// Where a new event goes: the choice of the user, that of the system, or any that takes it.
    fn usual_calendar(&self) -> String {
        let (sources, choices) = (self.sources.borrow(), self.choices.borrow());
        usual(&sources, &choices.usual).map(|source| source.id.clone()).unwrap_or_default()
    }

    fn write(&self, change: impl FnOnce(&mut Draft)) {
        if let Some(draft) = &mut *self.draft.borrow_mut() {
            change(draft);
        }
        self.problem.take();
        self.draw_draft();
    }

    fn close(&self) {
        self.draft.take();
        self.storing.set(false);
        self.problem.take();
        self.draw_draft();
    }

    fn draw_draft(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.global::<Page>();
        let sources = self.sources.borrow();
        let usual = usual(&sources, &self.choices.borrow().usual).map(|source| source.id.clone());
        let rows: Vec<_> = sources
            .iter()
            .map(|source| CalendarSource {
                name: (&source.name).into(),
                account: (&source.account).into(),
                tone: paint(source.colour),
                writable: source.writable,
                shown: !self.choices.borrow().hidden.contains(&source.id),
                usual: usual.as_ref() == Some(&source.id),
            })
            .collect();
        page.set_sources(ModelRc::from(&*rows));
        page.set_problem(match self.problem.get() {
            None => CalendarProblem::None,
            Some(Problem::Gone) => CalendarProblem::Gone,
            Some(Problem::ReadOnly) => CalendarProblem::ReadOnly,
            Some(Problem::Failed) => CalendarProblem::Failed,
        });
        let draft = self.draft.borrow();
        if let Some(draft) = &*draft {
            let place = sources.iter().position(|source| source.id == draft.event.calendar);
            page.set_draft(show_draft(draft, place));
        }
        page.set_writing(draft.is_some());
    }

    fn save(self: &Rc<Self>, span: Span) {
        let Some(panel) = self.panel.upgrade().filter(|_| !self.storing.get()) else { return };
        let (mut event, is_new, changed) = match &*self.draft.borrow() {
            Some(draft) => (draft.event.clone(), draft.is_new(), draft.is_changed()),
            None => return,
        };
        if !changed {
            self.close();
            return;
        }
        if event.title.is_empty() {
            event.title = panel.global::<Page>().get_no_title().into();
        }
        if is_new {
            // The new event is seen right away.
            self.chosen.set(event.start.date);
            self.month.set(event.start.date.first_of_month());
        }
        self.storing.set(true);
        self.order(Order::Save(Box::new(event), span));
    }

    fn remove(self: &Rc<Self>, span: Span) {
        let key = self.draft.borrow().as_ref().map(|draft| draft.event.key.clone());
        if let Some(key) = key.filter(|key| !key.is_empty() && !self.storing.get()) {
            self.storing.set(true);
            self.order(Order::Remove(key, span));
        }
    }
}

/// The calendar that new events go to.
pub fn usual<'a>(sources: &'a [Source], chosen: &str) -> Option<&'a Source> {
    let open = || sources.iter().filter(|source| source.writable);
    open()
        .find(|source| source.id == chosen)
        .or_else(|| open().find(|source| source.usual))
        .or_else(|| open().next())
}

fn join(event: Option<&Event>) {
    if let Some(call) = event.and_then(Event::call) {
        nimb_shell::open_link(&call.address);
    }
}

fn show_holiday(holiday: &Holiday) -> CalendarLine {
    let (last, others) = match &*holiday.places {
        [] => ("", String::new()),
        [only] => ("", (*only).to_owned()),
        [others @ .., last] => (*last, others.join(", ")),
    };
    CalendarLine {
        id: -1,
        title: (&holiday.name).into(),
        holiday: true,
        own: holiday.places.is_empty(),
        observance: !holiday.off,
        day: holiday.date.day().into(),
        month: holiday.date.month().into(),
        last_day: holiday.date.day().into(),
        last_month: holiday.date.month().into(),
        part: 1,
        parts: 1,
        place: others.into(),
        last_place: last.into(),
        ..CalendarLine::default()
    }
}

/// `day` is the one that is shown, or nothing in the list of what comes later.
fn show_event(event: &Event, day: Option<Date>, now: Moment, id: i32, tone: u32) -> CalendarLine {
    let (part, parts) = event.day_of(day.unwrap_or(event.start.date));
    let last = event.last_day();
    let whole = event.all_day || day.is_some_and(|day| event.fills(day));
    let call = event.call();
    CalendarLine {
        id,
        title: (&event.title).into(),
        tone: paint(tone),
        start: if whole { String::new() } else { clock(event.start.minute) }.into(),
        end: if whole { String::new() } else { clock(event.end.minute) }.into(),
        day: day.unwrap_or(event.start.date).day().into(),
        month: day.unwrap_or(event.start.date).month().into(),
        last_day: last.day().into(),
        last_month: last.month().into(),
        part,
        parts,
        // Many put the address of the call there, and there is a button for it.
        place: if call.is_some() { String::new() } else { first_line(&event.place) }.into(),
        call: call.as_ref().map_or("", |call| call.service).into(),
        joins: call.is_some() && event.end > now,
        repeats: event.repeat != Repeat::Never,
        ..CalendarLine::default()
    }
}

/// An address from a map has several lines.
fn first_line(place: &str) -> String {
    place.lines().next().unwrap_or_default().trim().to_owned()
}

fn show_draft(draft: &Draft, source: Option<usize>) -> CalendarDraft {
    let event = &draft.event;
    let (start, end) = draft.times();
    let last = draft.last_day();
    CalendarDraft {
        fresh: draft.is_new(),
        editable: event.editable,
        row: draft.is_row(),
        title: (&event.title).into(),
        weekday: event.start.date.weekday().into(),
        day: event.start.date.day().into(),
        month: event.start.date.month().into(),
        start: start.into(),
        end: end.into(),
        last_day: last.map_or(0, |day| day.day().into()),
        last_month: last.map_or(0, |day| day.month().into()),
        whole: event.all_day,
        source: source.map_or(-1, count),
        repeat: show_repeat(event.repeat),
        alarm: event.alarm.and_then(|minutes| minutes.try_into().ok()).unwrap_or(-1),
        place: (&event.place).into(),
        call: draft.call().map_or("", |call| call.service).into(),
    }
}

fn show_repeat(repeat: Repeat) -> CalendarRepeat {
    match repeat {
        Repeat::Never => CalendarRepeat::Never,
        Repeat::Daily => CalendarRepeat::Daily,
        Repeat::Workdays => CalendarRepeat::Workdays,
        Repeat::Weekly => CalendarRepeat::Weekly,
        Repeat::Monthly => CalendarRepeat::Monthly,
        Repeat::Yearly => CalendarRepeat::Yearly,
        Repeat::Other => CalendarRepeat::Other,
    }
}

fn read_repeat(repeat: CalendarRepeat) -> Repeat {
    match repeat {
        CalendarRepeat::Never => Repeat::Never,
        CalendarRepeat::Daily => Repeat::Daily,
        CalendarRepeat::Workdays => Repeat::Workdays,
        CalendarRepeat::Weekly => Repeat::Weekly,
        CalendarRepeat::Monthly => Repeat::Monthly,
        CalendarRepeat::Yearly => Repeat::Yearly,
        CalendarRepeat::Other => Repeat::Other,
    }
}

pub fn paint(colour: u32) -> Color {
    Color::from_argb_encoded(0xff00_0000 | colour)
}

fn count(count: usize) -> i32 {
    count.try_into().unwrap_or(i32::MAX)
}

pub fn seconds() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_secs().try_into().unwrap_or(i64::MAX)
}

pub fn now() -> Moment {
    Moment::at(seconds(), offset)
}

/// What the local clock is ahead of UTC at this second.
pub fn offset(at: i64) -> i64 {
    local_offset(at.clamp(0, u32::MAX.into()).try_into().unwrap_or(0))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_calendar::samples::{Samples, State};
    use nimb_core::calendar::ChosenCountry;
    use slint::Model;

    use super::*;
    use crate::notices::testing::TestPlatform;

    struct Stage {
        panel: Panel,
        calendar: Rc<Calendar>,
        reminded: Rc<RefCell<Vec<(String, u32)>>>,
    }

    impl Stage {
        fn new(state: State, now: Moment) -> Self {
            // Another test on this thread may have done it already.
            let _ = slint::platform::set_platform(Box::new(TestPlatform));
            let panel = Panel::new().unwrap();
            let calendar = Calendar::new(&panel, None, Arc::new(Samples::new(state, now)));
            let reminded = Rc::new(RefCell::new(Vec::new()));
            calendar.on_remind({
                let reminded = reminded.clone();
                move |event, minutes| {
                    reminded.borrow_mut().push((event.title.clone(), minutes));
                    true
                }
            });
            Self { panel, calendar, reminded }
        }

        fn apply(&self, enabled: bool, reminds: bool, choices: &Choices) {
            self.calendar.apply(enabled, reminds, choices, false, "en-GB");
        }

        fn page(&self) -> Page<'_> {
            self.panel.global()
        }

        /// There is no event loop here that would bring the answers.
        fn wait_for(&self, done: impl Fn(&Self) -> bool) {
            let start = Instant::now();
            while !done(self) {
                assert!(start.elapsed() < Duration::from_secs(10), "nothing came");
                thread::sleep(Duration::from_millis(5));
                self.page().invoke_outdated();
            }
        }

        fn is_open(&self) -> bool {
            self.calendar.service.borrow().is_some()
        }

        fn titles(&self) -> Vec<String> {
            self.page().get_lines().iter().map(|line| line.title.to_string()).collect()
        }
    }

    #[test]
    fn nothing_runs_without_a_need() {
        let stage = Stage::new(State::Full, now());
        assert!(!stage.is_open());
        stage.apply(true, false, &Choices::default());
        assert!(!stage.is_open(), "nobody looks, and nothing is reminded of");
        stage.calendar.set_shown(true);
        assert!(stage.is_open());
        stage.wait_for(|stage| stage.page().get_ready());
        stage.calendar.set_shown(false);
        assert!(!stage.is_open() && stage.calendar.known.borrow().is_none());

        stage.apply(true, true, &Choices::default());
        assert!(stage.is_open(), "the next event is needed");
        stage.wait_for(|stage| stage.calendar.next.borrow().is_some());
        stage.apply(false, true, &Choices::default());
        assert!(!stage.is_open() && stage.calendar.alarm.borrow().is_none());
        assert!(!stage.page().get_enabled());

        for state in [State::NotAsked, State::Denied] {
            let stage = Stage::new(state, now());
            stage.apply(true, true, &Choices::default());
            stage.calendar.set_shown(true);
            assert!(!stage.is_open(), "{state:?}");
            assert!(stage.page().get_ready(), "nothing more will come");
        }
    }

    /// The page asks by itself for nothing, and has everything after the button.
    #[test]
    fn only_the_button_asks() {
        let stage = Stage::new(State::NotAsked, now());
        stage.apply(true, true, &Choices::default());
        stage.calendar.set_shown(true);
        assert_eq!(stage.page().get_access(), CalendarAccess::Ask);
        assert!(stage.titles().is_empty());
        stage.calendar.ask();
        stage.wait_for(|stage| stage.titles().len() >= 3);
        assert_eq!(stage.page().get_access(), CalendarAccess::Full);
    }

    #[test]
    fn a_flight_does_not_move_a_reminder() {
        let start = Moment::new(now().date, 10 * 60);
        // Read in a place where it is five hours later than here.
        let next = Next { begins: 1_800_000_000, start, events: Vec::new() };
        assert_eq!(next.now(1_800_000_000 - 15 * 60), (start.plus(-15), 15));
        assert_eq!(next.now(1_800_000_000 - 15 * 60 + 1), (start.plus(-15), 15));
        assert_eq!(next.now(1_800_000_000 + 90), (start.plus(1), 0));
    }

    #[test]
    fn a_second_press_does_not_add_a_second_event() {
        let stage = Stage::new(State::Empty, now());
        stage.apply(true, false, &Choices::default());
        stage.calendar.set_shown(true);
        stage.wait_for(|stage| stage.page().get_ready());
        stage.page().invoke_add();
        stage.page().invoke_typed("Lunch".into());
        stage.page().invoke_save(true);
        stage.page().invoke_save(true);
        stage.wait_for(|stage| stage.titles().iter().any(|title| title == "Lunch"));
        thread::sleep(Duration::from_millis(100));
        stage.page().invoke_outdated();
        assert_eq!(stage.titles().iter().filter(|title| *title == "Lunch").count(), 1);
    }

    #[test]
    fn a_reminder_comes_once() {
        // The first event of the samples is at 10:00 of the day that they are made for, so that
        // day is moved until this is in a few minutes.
        let start = now().plus(4);
        let stage = Stage::new(State::Empty, start);
        stage.apply(true, true, &Choices { remind_before: 5, ..Choices::default() });
        let event = |title: &str, start: Moment| Event {
            key: String::new(),
            title: title.to_owned(),
            place: String::new(),
            notes: String::new(),
            address: String::new(),
            calendar: "work".to_owned(),
            start,
            end: start.plus(30),
            all_day: false,
            repeat: Repeat::Never,
            alarm: None,
            editable: true,
        };
        let add = |event| stage.calendar.order(Order::Save(Box::new(event), Span::One));
        add(event("One", start));
        add(event("Two", start));
        add(event("Later", start.plus(60)));
        stage.wait_for(|stage| stage.reminded.borrow().len() == 2);
        let reminded = stage.reminded.take();
        assert!(reminded.iter().all(|(_, left)| (3..=4).contains(left)), "{reminded:?}");
        assert!(stage.calendar.has_reminded(" One ") && !stage.calendar.has_reminded("Later"));
        // The next one has its own alarm, and nothing comes twice.
        stage.wait_for(|stage| {
            let next = stage.calendar.next.borrow();
            next.as_ref().is_some_and(|next| next.start == start.plus(60))
        });
        assert!(stage.calendar.alarm.borrow().is_some());
        // An answer that was on its way when the reminder came.
        stage.calendar.answered(Answer::Next(Some((start, vec![event("One", start)]))));
        assert!(stage.calendar.next.borrow().is_none() && stage.reminded.borrow().is_empty());
        stage.calendar.look_ahead();
        stage.wait_for(|stage| stage.calendar.next.borrow().is_some());
        assert!(stage.reminded.borrow().is_empty());

        stage.apply(true, false, &Choices::default());
        assert!(!stage.is_open() && stage.calendar.alarm.borrow().is_none());
    }

    #[test]
    fn a_late_invitation_is_reminded_of() {
        let now = now();
        let stage = Stage::new(State::Empty, now);
        stage.apply(true, true, &Choices { remind_before: 60, ..Choices::default() });
        let event = |title: &str, start: Moment| Event {
            key: title.to_owned(),
            title: title.to_owned(),
            place: String::new(),
            notes: String::new(),
            address: String::new(),
            calendar: "work".to_owned(),
            start,
            end: start.plus(30),
            all_day: false,
            repeat: Repeat::Never,
            alarm: None,
            editable: true,
        };
        let review = event("Review", now.plus(50));
        stage.calendar.answered(Answer::Next(Some((review.start, vec![review]))));
        stage.wait_for(|stage| stage.reminded.borrow().len() == 1);
        // It begins before the one that the last reminder was for.
        let invitation =
            Box::new(Event { key: String::new(), ..event("Invitation", now.plus(10)) });
        stage.calendar.order(Order::Save(invitation, Span::One));
        stage.wait_for(|stage| stage.reminded.borrow().len() == 2);
        assert_eq!(stage.reminded.borrow()[1].0, "Invitation");
    }

    #[test]
    fn a_line_becomes_an_event() {
        let stage = Stage::new(State::Empty, now());
        stage.apply(true, false, &Choices::default());
        stage.calendar.set_shown(true);
        stage.wait_for(|stage| stage.page().get_sources().row_count() == 3);
        let page = stage.page();
        page.invoke_go_today();
        page.invoke_add();
        assert!(page.get_writing() && page.get_draft().fresh);
        assert_eq!(page.get_draft().source, 0, "the usual calendar of the system");
        page.invoke_typed("Dentist tomorrow 9am".into());
        assert_eq!((&*page.get_draft().start, &*page.get_draft().end), ("09:00", "10:00"));
        assert!(page.invoke_type_end("9:30".into()) && !page.invoke_type_day("never".into()));
        page.invoke_pick_source(1);
        page.invoke_save(true);
        stage.wait_for(|stage| !stage.page().get_writing() && !stage.titles().is_empty());
        assert_eq!(stage.titles(), ["Dentist"]);
        let line = page.get_lines().row_data(0).unwrap();
        assert_eq!((&*line.start, &*line.end), ("09:00", "09:30"));
        assert_eq!(page.get_away(), 1, "the day of the new event is shown");

        // The calendar is closed and opened: a press on the line changes it, and then removes it.
        page.invoke_open(line.id);
        assert_eq!((page.get_text().as_str(), page.get_draft().source), ("Dentist", 1));
        page.invoke_typed("Surgeon".into());
        page.invoke_save(true);
        stage.wait_for(|stage| stage.titles() == ["Surgeon"]);
        let line = page.get_lines().row_data(0).unwrap();
        page.invoke_open(line.id);
        page.invoke_remove(true);
        stage.wait_for(|stage| stage.titles().is_empty() && !stage.page().get_writing());
    }

    #[test]
    fn months_and_days_are_chosen() {
        let stage = Stage::new(State::Full, now());
        let choices = Choices {
            countries: vec![ChosenCountry { code: "th".to_owned(), shown: true }],
            ..Choices::default()
        };
        stage.apply(true, false, &choices);
        stage.calendar.set_shown(true);
        stage.wait_for(|stage| stage.page().get_ready());
        let page = stage.page();
        let today = now().date;
        assert_eq!(page.get_away(), 0);
        assert_eq!(page.get_weekdays().row_data(0), Some(0), "Monday in Great Britain");
        assert!(!page.get_without_holidays(), "there is no folder for them");
        page.invoke_turn(1);
        let next = today.plus_months(1).first_of_month();
        assert_eq!(page.get_month(), i32::from(next.month()));
        assert_eq!((page.get_chosen_day(), page.get_chosen_month()), (1, next.month().into()));
        // The events of the new month have to come first.
        assert!(!page.get_ready());
        stage.wait_for(|stage| stage.page().get_ready());
        page.invoke_turn(-1);
        assert_eq!(page.get_away(), 0, "back in this month, today is chosen");
        // A day of the neighbour in the grid turns the page.
        let days = page.get_days();
        let last = days.row_count() - 1;
        page.invoke_pick(last.try_into().unwrap());
        assert_eq!(page.get_chosen_day(), days.row_data(last).unwrap().number);
        page.invoke_step(-7);
        page.invoke_go_today();
        assert_eq!(page.get_away(), 0);
        stage.wait_for(|stage| stage.page().get_ready());
        // One calendar is hidden.
        let all = stage.titles().len();
        let hidden = Choices { hidden: vec!["work".to_owned()], ..choices };
        stage.apply(true, false, &hidden);
        stage.wait_for(|stage| stage.page().get_ready());
        assert!(stage.titles().len() < all);
    }
}
