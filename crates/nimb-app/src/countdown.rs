//! A countdown, a pomodoro and a stopwatch, one of them at a time.
//!
//! What runs is a moment of the wall clock and at most one alarm of the system, so nothing ticks
//! while the panel is closed. The digits are refreshed once a second only while the home page or
//! the page of the timer is in front.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, SystemTime},
};

use nimb_controls::{alarm::Alarm, sound};
use nimb_core::settings::{TimerMode as Mode, TimerSettings};
use nimb_ui::{
    Countdown as Page, CountdownMode as PageMode, CountdownPart as PagePart,
    CountdownPhase as Phase, Panel,
};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode};

use crate::{
    kept::Kept,
    modules::{report, tell},
};

const FILE: &str = "timer";
const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
/// In minutes.
const SHORTEST: u32 = 1;
const LONGEST: u32 = 3 * 60;
/// How long a finished countdown waits for somebody to see it, unless the user wants it to wait for
/// as long as that takes.
const KEPT: Duration = Duration::from_secs(10 * 60);
/// It says at what time it ended, and after a day that would be wrong.
const OLDEST: Duration = Duration::from_secs(24 * 60 * 60);
/// Its sound comes again until somebody looks, but not for ever.
const RINGS_FOR: Duration = Duration::from_secs(5 * 60);
const RINGS_EVERY: Duration = Duration::from_secs(4);
/// The alarm may ring a moment early, and it rings only once.
const EARLY: Duration = Duration::from_millis(250);
/// Shows the new second a little late instead of the old one a moment too early.
const LATE: Duration = Duration::from_millis(20);

/// What is counted down. The sessions of a pomodoro are numbered from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Timer,
    Focus(u32),
    ShortBreak(u32),
    LongBreak,
}

impl Part {
    fn minutes(self, rules: &TimerSettings) -> u32 {
        let minutes = match self {
            Self::Timer => rules.last_length,
            Self::Focus(_) => rules.focus,
            Self::ShortBreak(_) => rules.short_break,
            Self::LongBreak => rules.long_break,
        };
        minutes.clamp(SHORTEST, LONGEST)
    }

    /// A pomodoro ends with the long break after its last session.
    fn next(self, rules: &TimerSettings) -> Option<Self> {
        match self {
            Self::Focus(session) if session < rules.sessions => Some(Self::ShortBreak(session)),
            Self::Focus(_) => Some(Self::LongBreak),
            Self::ShortBreak(session) => Some(Self::Focus(session + 1)),
            Self::Timer | Self::LongBreak => None,
        }
    }

    fn written(self) -> String {
        match self {
            Self::Timer => "timer".to_owned(),
            Self::Focus(session) => format!("focus-{session}"),
            Self::ShortBreak(session) => format!("break-{session}"),
            Self::LongBreak => "long-break".to_owned(),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let session = |text: &str| text.parse().ok().filter(|session| *session > 0);
        match text {
            "timer" => Some(Self::Timer),
            "long-break" => Some(Self::LongBreak),
            _ => match text.split_once('-')? {
                ("focus", number) => session(number).map(Self::Focus),
                ("break", number) => session(number).map(Self::ShortBreak),
                _ => None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    /// Until a moment of the wall clock, because the computer can sleep in between.
    Running {
        end: SystemTime,
        part: Part,
    },
    Paused {
        left: Duration,
        part: Part,
    },
    /// Its time was up at `end`, and nobody has seen it yet. It came at `at`, which is later if the
    /// computer slept.
    Finished {
        part: Part,
        end: SystemTime,
        at: SystemTime,
    },
    /// The stopwatch, as if it had never been stopped.
    Counting {
        since: SystemTime,
    },
    Stopped {
        passed: Duration,
    },
}

impl State {
    fn started(part: Part, rules: &TimerSettings, now: SystemTime) -> Self {
        Self::Running { end: now + part.minutes(rules) * MINUTE, part }
    }

    /// Everything is set for this part, and the user starts it.
    fn ready(part: Part, rules: &TimerSettings) -> Self {
        Self::Paused { left: part.minutes(rules) * MINUTE, part }
    }

    fn first(rules: &TimerSettings, now: SystemTime) -> Self {
        match rules.mode {
            Mode::Timer => Self::started(Part::Timer, rules, now),
            Mode::Pomodoro => Self::started(Part::Focus(1), rules, now),
            Mode::Stopwatch => Self::Counting { since: now },
        }
    }

    /// Pauses or goes on, if there is something to pause.
    fn toggled(self, now: SystemTime) -> Option<Self> {
        match self {
            Self::Running { part, .. } => Some(Self::Paused { left: self.time(now), part }),
            Self::Paused { left, part } => Some(Self::Running { end: now + left, part }),
            Self::Counting { .. } => Some(Self::Stopped { passed: self.time(now) }),
            Self::Stopped { passed } => {
                Some(Self::Counting { since: now.checked_sub(passed).unwrap_or(now) })
            }
            Self::Idle | Self::Finished { .. } => None,
        }
    }

    fn with_minute(self, now: SystemTime) -> Self {
        let longest = LONGEST * MINUTE;
        match self {
            Self::Running { end, part } => {
                Self::Running { end: (end + MINUTE).min(now + longest), part }
            }
            Self::Paused { left, part } => {
                Self::Paused { left: (left + MINUTE).min(longest), part }
            }
            other => other,
        }
    }

    fn seen(self) -> Self {
        if matches!(self, Self::Finished { .. }) { Self::Idle } else { self }
    }

    /// What has become of it by itself.
    ///
    /// Everything after an end is counted from now, because the computer may have slept long past
    /// it, and nobody works or rests during that time.
    fn after(self, rules: &TimerSettings, now: SystemTime) -> Self {
        match self {
            Self::Running { end, part } if end <= now + EARLY => match part.next(rules) {
                Some(next) if rules.goes_on => Self::started(next, rules, now),
                Some(next) => Self::ready(next, rules),
                // The alarm may have come a moment early.
                None => Self::Finished { part, end: end.min(now), at: now },
            },
            Self::Finished { at, .. } if !rules.holds && at + KEPT <= now + EARLY => Self::Idle,
            other => other,
        }
    }

    /// One line for the next start, with moments in milliseconds since 1970. The last number is the
    /// longest time that the part had left. Nothing if nothing runs.
    fn written(self, whole: Duration) -> Option<String> {
        let since = |at: SystemTime| {
            at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis()
        };
        let whole = whole.as_millis();
        match self {
            Self::Running { end, part } => {
                Some(format!("running {} {} {whole}", part.written(), since(end)))
            }
            Self::Paused { left, part } => {
                Some(format!("paused {} {} {whole}", part.written(), left.as_millis()))
            }
            Self::Counting { since: start } => Some(format!("counting {}", since(start))),
            Self::Stopped { passed } => Some(format!("stopped {}", passed.as_millis())),
            Self::Finished { part, end, .. } => {
                Some(format!("finished {} {}", part.written(), since(end)))
            }
            Self::Idle => None,
        }
    }

    /// What was written, and the longest time that its part had left. Nothing if it makes no sense
    /// or if it was over so long ago that nobody waits for it.
    fn parse(line: &str, rules: &TimerSettings, now: SystemTime) -> Option<(Self, Duration)> {
        let longest = LONGEST * MINUTE;
        let time = |text: &str| Some(Duration::from_millis(text.parse().ok()?));
        let moment = |text: &str| SystemTime::UNIX_EPOCH.checked_add(time(text)?);
        // It still waits for somebody, but it does not ring any more.
        let waits = |part: Part, end: SystemTime| {
            let fits =
                rules.holds && part.next(rules).is_none() && end <= now && now < end + OLDEST;
            fits.then_some((Self::Finished { part, end, at: end }, Duration::ZERO))
        };
        let words: Vec<_> = line.split_whitespace().collect();
        let (state, whole) = match words[..] {
            ["running", part, end, whole] => {
                let (part, end) = (Part::parse(part)?, moment(end)?);
                if end + KEPT <= now {
                    return waits(part, end);
                }
                let fits = end <= now + longest + SECOND;
                (Self::Running { end: fits.then_some(end)?, part }, time(whole)?)
            }
            ["finished", part, end] => waits(Part::parse(part)?, moment(end)?)?,
            ["paused", part, left, whole] => {
                let left = time(left)?;
                (Self::Paused { left, part: Part::parse(part)? }, time(whole)?)
            }
            ["counting", start] => {
                let since = moment(start).filter(|since| *since <= now)?;
                (Self::Counting { since }, Duration::ZERO)
            }
            ["stopped", passed] => (Self::Stopped { passed: time(passed)? }, Duration::ZERO),
            _ => return None,
        };
        let fits =
            whole <= longest && !matches!(state, Self::Paused { left, .. } if left > longest);
        fits.then_some((state, whole))
    }

    /// When it becomes something else by itself.
    fn next_change(self, rules: &TimerSettings) -> Option<SystemTime> {
        match self {
            Self::Running { end, .. } => Some(end),
            Self::Finished { at, .. } if !rules.holds => Some(at + KEPT),
            _ => None,
        }
    }

    fn rings_again(self, now: SystemTime) -> bool {
        matches!(self, Self::Finished { at, .. } if now + RINGS_EVERY < at + RINGS_FOR)
    }

    /// The time left, or what has passed on the stopwatch.
    fn time(self, now: SystemTime) -> Duration {
        match self {
            Self::Running { end, .. } => end.duration_since(now).unwrap_or_default(),
            Self::Paused { left, .. } => left,
            Self::Counting { since } => now.duration_since(since).unwrap_or_default(),
            Self::Stopped { passed } => passed,
            Self::Idle | Self::Finished { .. } => Duration::ZERO,
        }
    }

    /// A countdown is rounded up, so it starts with the whole time, and 0 is its end.
    pub fn seconds(self, now: SystemTime) -> i32 {
        let time = self.time(now);
        let up = matches!(self, Self::Running { .. } | Self::Paused { .. });
        let part = up && time.subsec_nanos() > 0;
        i32::try_from(time.as_secs()).unwrap_or(i32::MAX - 1) + i32::from(part)
    }

    /// Until the number of seconds is another one.
    pub fn next_second(self, now: SystemTime) -> Option<Duration> {
        let part = Duration::from_nanos(self.time(now).subsec_nanos().into());
        match self {
            Self::Running { .. } if !part.is_zero() => Some(part),
            Self::Running { .. } | Self::Counting { .. } => Some(SECOND - part),
            _ => None,
        }
    }
}

type Listener<T> = Rc<dyn Fn(T)>;

pub struct Countdown {
    panel: slint::Weak<Panel>,
    state: Cell<State>,
    kept: Kept,
    /// The first look at the settings is over, and with it the search for something unfinished.
    started: Cell<bool>,
    /// What the settings say, and with changes on the page that were not used yet.
    stored: Cell<TimerSettings>,
    choices: Cell<TimerSettings>,
    /// Rings when the state changes by itself.
    alarm: RefCell<Option<Alarm>>,
    /// The longest time that the current part had left, to show how much of it is over.
    whole: Cell<Duration>,
    /// A page that shows it is in front.
    shown: Cell<bool>,
    /// The menu under the icon is open. Whoever looks there may want something else, so a finished
    /// countdown has not been seen.
    watched: Cell<bool>,
    refresh: Timer,
    ringing: Timer,
    /// Nobody can stop it now, so it rings later.
    held: Cell<bool>,
    missed: Cell<bool>,
    changed: RefCell<Vec<Listener<State>>>,
    ended: RefCell<Option<Listener<Part>>>,
    /// Rings in the place of the system. False if the system has to do it.
    bell: RefCell<Option<Box<dyn Fn() -> bool>>>,
}

impl Countdown {
    pub fn new(panel: &Panel, folder: Option<PathBuf>) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            state: Cell::default(),
            kept: Kept::new(folder, FILE),
            started: Cell::new(false),
            stored: Cell::default(),
            choices: Cell::default(),
            alarm: RefCell::default(),
            whole: Cell::default(),
            shown: Cell::new(false),
            watched: Cell::new(false),
            refresh: Timer::default(),
            ringing: Timer::default(),
            held: Cell::new(false),
            missed: Cell::new(false),
            changed: RefCell::default(),
            ended: RefCell::default(),
            bell: RefCell::default(),
        });
        let page = panel.global::<Page>();
        page.set_longest(LONGEST.try_into().unwrap_or(i32::MAX));
        let on = |action: fn(&Rc<Self>)| {
            let weak = Rc::downgrade(&this);
            move || {
                if let Some(this) = weak.upgrade() {
                    action(&this);
                }
            }
        };
        page.on_toggle(on(Self::toggle));
        page.on_stop(on(Self::stop));
        page.on_add_minute(on(|this| this.set(this.state().with_minute(SystemTime::now()))));
        page.on_outdated(on(Self::check));
        let weak = Rc::downgrade(&this);
        page.on_pick_length(move |minutes| {
            let minutes = minutes.try_into().unwrap_or(SHORTEST).clamp(SHORTEST, LONGEST);
            if let Some(this) = weak.upgrade() {
                this.choose(|choices| match choices.mode {
                    Mode::Pomodoro => choices.focus = minutes,
                    Mode::Timer | Mode::Stopwatch => choices.last_length = minutes,
                });
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_start(move |minutes| {
            if let (Some(this), Ok(minutes)) = (weak.upgrade(), minutes.try_into()) {
                this.start(minutes);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_pick_mode(move |mode| {
            if let Some(this) = weak.upgrade() {
                this.choose(|choices| {
                    choices.mode = match mode {
                        PageMode::Timer => Mode::Timer,
                        PageMode::Pomodoro => Mode::Pomodoro,
                        PageMode::Stopwatch => Mode::Stopwatch,
                    };
                });
            }
        });
        // Unlike a length, these are settings, so they are kept right away.
        let on = |change: fn(&mut TimerSettings, u32)| {
            let weak = Rc::downgrade(&this);
            move |number: i32| {
                if let (Some(this), Ok(number)) = (weak.upgrade(), number.try_into()) {
                    this.choose(|choices| change(choices, number));
                    this.remember();
                }
            }
        };
        page.on_pick_short_break(on(|choices, minutes| choices.short_break = minutes));
        page.on_pick_long_break(on(|choices, minutes| choices.long_break = minutes));
        page.on_pick_sessions(on(|choices, sessions| choices.sessions = sessions));
        let weak = Rc::downgrade(&this);
        page.on_set_sound(move |sound| {
            if let Some(this) = weak.upgrade() {
                this.choose(|choices| choices.sound = sound);
                this.remember();
            }
        });
        this
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, stored: &TimerSettings) {
        let Some(panel) = self.panel.upgrade() else { return };
        panel.global::<Page>().set_enabled(enabled);
        let before = self.stored.replace(*stored);
        self.choices.set(merged(before, *stored, self.choices.get()));
        if !self.started.replace(true) {
            self.go_on(enabled);
        } else if before.holds != stored.holds {
            // Another choice counts also for the one that waits now.
            self.follow_clock(self.state());
        }
        if !enabled {
            self.stop();
        }
        self.show();
    }

    /// Goes on with what was running when the app ended. An end that has just passed comes now, and
    /// one that nobody had seen comes back without its sound.
    fn go_on(self: &Rc<Self>, enabled: bool) {
        let Some(line) = self.kept.read() else { return };
        match State::parse(&line, &self.choices(), SystemTime::now()) {
            Some((state, whole)) => {
                self.set(state);
                self.whole.set(self.whole.get().max(whole));
                self.keep();
                if let State::Finished { part, .. } = state
                    && enabled
                {
                    self.tell_end(part);
                }
            }
            None => self.kept.write(None),
        }
    }

    fn keep(&self) {
        // One that does not wait for anybody has no reason to come back either.
        let waits = self.choices().holds || !matches!(self.state(), State::Finished { .. });
        self.kept.write(self.state().written(self.whole.get()).filter(|_| waits));
    }

    fn tell_end(&self, part: Part) {
        let ended = self.ended.borrow().clone();
        if let Some(ended) = ended {
            ended(part);
        }
    }

    /// Waits for the next change by itself. False if it has one and cannot wait for it.
    fn follow_clock(&self, state: State) -> bool {
        let next = state.next_change(&self.choices());
        let alarm = next.and_then(|at| report("set an alarm", Alarm::new(at, self.outdated())));
        let waits = alarm.is_some() == next.is_some();
        self.alarm.replace(alarm);
        waits
    }

    /// A page that shows it has come to the front, or is gone and a finished countdown was seen.
    pub fn set_shown(self: &Rc<Self>, shown: bool) {
        if shown {
            self.ringing.stop();
        }
        let gone = self.shown.replace(shown) && !shown;
        if gone {
            self.set(self.state().seen());
        }
        self.check();
        if gone {
            self.remember_lengths();
        }
    }

    /// A length is kept when somebody has finished choosing, not at every step on the way.
    fn remember_lengths(&self) {
        if self.choices.get() != self.stored.get() {
            self.remember();
        }
    }

    /// Keeps the seconds going in the menu under the icon.
    pub fn set_watched(self: &Rc<Self>, watched: bool) {
        if self.watched.replace(watched) != watched {
            self.check();
            if !watched {
                self.remember_lengths();
            }
        }
    }

    /// Somebody looks at it, so it need not ring any more.
    pub fn hush(&self) {
        self.ringing.stop();
    }

    pub fn state(&self) -> State {
        self.state.get()
    }

    /// With the mode and the lengths that were used last.
    pub fn choices(&self) -> TimerSettings {
        self.choices.get()
    }

    /// Calls back after every change of the state, but not every second.
    pub fn on_change(&self, listener: impl Fn(State) + 'static) {
        self.changed.borrow_mut().push(Rc::new(listener));
    }

    /// The sounds of the system may be off, and then `bell` rings and returns true.
    pub fn set_bell(&self, bell: impl Fn() -> bool + 'static) {
        self.bell.replace(Some(Box::new(bell)));
    }

    /// Calls back when the time of a part is up, also when a pomodoro goes on with the next one.
    /// There is one listener.
    pub fn on_end(&self, listener: impl Fn(Part) + 'static) {
        self.ended.replace(Some(Rc::new(listener)));
    }

    /// Starts what was used last, pauses or goes on.
    pub fn toggle(self: &Rc<Self>) {
        // The end may have come a moment ago.
        self.check();
        let now = SystemTime::now();
        if let Some(state) = self.state().toggled(now) {
            self.set(state);
            return;
        }
        self.set(State::first(&self.choices(), now));
        self.remember();
    }

    /// Lets a countdown of this length run, whatever was going on.
    pub fn start(self: &Rc<Self>, minutes: u32) {
        self.choose(|choices| {
            choices.mode = Mode::Timer;
            choices.last_length = minutes.clamp(SHORTEST, LONGEST);
        });
        self.set(State::first(&self.choices(), SystemTime::now()));
        self.remember();
    }

    /// Rings again after so many minutes from now.
    pub fn again(self: &Rc<Self>, minutes: u32) {
        let end = SystemTime::now() + minutes * MINUTE;
        self.set(State::Running { end, part: Part::Timer });
    }

    /// Ends it without a sound. Also for a finished one that was seen.
    pub fn stop(self: &Rc<Self>) {
        self.set(State::Idle);
    }

    /// Asks the controller to store the choices.
    fn remember(&self) {
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().invoke_remember();
        }
    }

    fn choose(self: &Rc<Self>, change: impl FnOnce(&mut TimerSettings)) {
        let mut choices = self.choices.get();
        change(&mut choices);
        self.choices.set(choices);
        self.show();
    }

    fn check(self: &Rc<Self>) {
        self.set(self.state().after(&self.choices(), SystemTime::now()));
    }

    fn set(self: &Rc<Self>, mut state: State) {
        let before = self.state();
        if state != before {
            // Better no countdown than one that never ends.
            if !self.follow_clock(state) && matches!(state, State::Running { .. }) {
                state = State::Idle;
            }
            self.state.set(state);
            if part_of(before) != part_of(state) {
                self.whole.set(Duration::ZERO);
            }
        }
        self.show();
        if state == before {
            return;
        }
        self.keep();
        self.ringing.stop();
        let changed = self.changed.borrow().clone();
        changed.iter().for_each(|changed| changed(state));
        if let Some(part) = over(before, state) {
            self.ring();
            self.tell_end(part);
        }
    }

    /// It is silent until this ends, and then it rings if it wanted to.
    pub fn hold(self: &Rc<Self>, held: bool) {
        self.held.set(held);
        if !held && self.missed.take() {
            self.ring();
        }
    }

    /// Once if something else follows, the row is in sight or the notification does not wait for
    /// anybody either. Otherwise until somebody looks.
    fn ring(self: &Rc<Self>) {
        if self.held.get() {
            return self.missed.set(true);
        }
        let bell = || self.bell.borrow().as_ref().is_some_and(|bell| bell());
        let rang =
            self.choices().sound && (bell() || report("play a sound", sound::play()).is_some());
        let again = self.choices().holds && self.state().rings_again(SystemTime::now());
        if !rang || self.shown.get() || !again {
            return;
        }
        let weak = Rc::downgrade(self);
        self.ringing.start(TimerMode::SingleShot, RINGS_EVERY, move || {
            if let Some(this) = weak.upgrade() {
                this.ring();
            }
        });
    }

    /// Asks the interface thread to look again. Runs on any thread.
    fn outdated(&self) -> impl Fn() + Send + Sync + 'static {
        let panel = self.panel.clone();
        move || {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| {
                panel.global::<Page>().invoke_outdated();
            });
        }
    }

    fn show(self: &Rc<Self>) {
        let (state, now) = (self.state(), SystemTime::now());
        self.whole.set(self.whole.get().max(state.time(now)));
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            show_state(&page, state, &self.choices(), now);
            page.set_share(state.time(now).as_secs_f32() / self.whole.get().as_secs_f32().max(1.0));
            tell(&panel);
        }
        let in_sight = self.shown.get() || self.watched.get();
        let Some(next) = state.next_second(now).filter(|_| in_sight) else {
            self.refresh.stop();
            return;
        };
        let weak = Rc::downgrade(self);
        self.refresh.start(TimerMode::SingleShot, next + LATE, move || {
            if let Some(this) = weak.upgrade() {
                this.check();
            }
        });
    }
}

fn show_state(page: &Page, state: State, choices: &TimerSettings, now: SystemTime) {
    let number = |number: u32| number.try_into().unwrap_or(i32::MAX);
    page.set_mode(match choices.mode {
        Mode::Timer => PageMode::Timer,
        Mode::Pomodoro => PageMode::Pomodoro,
        Mode::Stopwatch => PageMode::Stopwatch,
    });
    page.set_phase(match state {
        State::Idle => Phase::Idle,
        State::Running { .. } | State::Counting { .. } => Phase::Running,
        State::Paused { .. } | State::Stopped { .. } => Phase::Paused,
        State::Finished { .. } => Phase::Finished,
    });
    if let Some(part) = part_of(state) {
        let (part, session) = match part {
            Part::Timer => (PagePart::Timer, 0),
            Part::Focus(session) => (PagePart::Focus, session),
            Part::ShortBreak(session) => (PagePart::ShortBreak, session),
            Part::LongBreak => (PagePart::LongBreak, choices.sessions),
        };
        page.set_part(part);
        page.set_session(number(session));
    }
    page.set_sessions(number(choices.sessions));
    page.set_short_break(number(choices.short_break));
    page.set_long_break(number(choices.long_break));
    page.set_sound(choices.sound);
    let quick: Vec<_> = choices.quick.minutes().map(number).collect();
    if !page.get_quick().iter().eq(quick.iter().copied()) {
        page.set_quick(ModelRc::from(&*quick));
        let names: Vec<_> = quick.iter().map(|minutes| slint::format!("{minutes}")).collect();
        page.set_quick_names(ModelRc::from(&*names));
    }
    page.set_seconds(state.seconds(now));
    page.set_length(number(match choices.mode {
        Mode::Pomodoro => Part::Focus(1).minutes(choices),
        Mode::Timer | Mode::Stopwatch => Part::Timer.minutes(choices),
    }));
}

fn part_of(state: State) -> Option<Part> {
    match state {
        State::Running { part, .. } | State::Paused { part, .. } => Some(part),
        _ => None,
    }
}

/// The part whose time was up between two states.
fn over(before: State, after: State) -> Option<Part> {
    match (before, after) {
        (State::Running { part, .. }, State::Finished { .. }) => Some(part),
        (
            State::Running { part, .. },
            State::Running { part: next, .. } | State::Paused { part: next, .. },
        ) if part != next => Some(part),
        _ => None,
    }
}

/// Another change of the settings must not undo what was chosen on the page and not used yet.
fn merged(before: TimerSettings, stored: TimerSettings, page: TimerSettings) -> TimerSettings {
    TimerSettings {
        mode: if before.mode == stored.mode { page.mode } else { stored.mode },
        last_length: if before.last_length == stored.last_length {
            page.last_length
        } else {
            stored.last_length
        },
        focus: if before.focus == stored.focus { page.focus } else { stored.focus },
        ..stored
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_core::settings::Quick;

    use super::*;

    const RULES: TimerSettings = TimerSettings {
        sound: true,
        mode: Mode::Timer,
        last_length: 1,
        focus: 25,
        short_break: 5,
        long_break: 15,
        sessions: 3,
        goes_on: true,
        quick: Quick::NONE,
        holds: true,
        on_island: true,
    };

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    fn later(milliseconds: u64) -> SystemTime {
        now() + Duration::from_millis(milliseconds)
    }

    fn timer(minutes: u32) -> State {
        State::Running { end: now() + minutes * MINUTE, part: Part::Timer }
    }

    fn paused(left: Duration) -> State {
        State::Paused { left, part: Part::Timer }
    }

    fn finished(at: SystemTime) -> State {
        State::Finished { part: Part::Timer, end: at, at }
    }

    #[test]
    fn every_mode_starts_in_its_way() {
        let first = |mode| State::first(&TimerSettings { mode, ..RULES }, now());
        assert_eq!(first(Mode::Timer), timer(1));
        let focus = State::Running { end: now() + 25 * MINUTE, part: Part::Focus(1) };
        assert_eq!(first(Mode::Pomodoro), focus);
        assert_eq!(first(Mode::Stopwatch), State::Counting { since: now() });
        // A strange number in the settings file is brought into range.
        let strange = TimerSettings { last_length: 0, ..RULES };
        assert_eq!(State::first(&strange, now()), timer(1));
    }

    #[test]
    fn a_pause_takes_nothing_away() {
        let stopped = timer(25).toggled(later(60_400)).unwrap();
        assert_eq!(stopped, paused(24 * MINUTE - Duration::from_millis(400)));
        let again = State::Running { end: later(3_600_000) + 24 * MINUTE, part: Part::Timer };
        assert_eq!(stopped.toggled(later(3_600_400)), Some(again));
        for nothing in [State::Idle, finished(now())] {
            assert_eq!(nothing.toggled(now()), None);
        }
        // The stopwatch goes on with what it had.
        let stopped = State::Counting { since: now() }.toggled(later(2_500)).unwrap();
        assert_eq!(stopped, State::Stopped { passed: Duration::from_millis(2_500) });
        assert_eq!(stopped.toggled(later(9_500)), Some(State::Counting { since: later(7_000) }));
    }

    #[test]
    fn it_goes_on_after_a_restart() {
        let again = |state: State, whole: Duration, now: SystemTime| {
            State::parse(&state.written(whole)?, &RULES, now)
        };
        let whole = 25 * MINUTE;
        let parts = [Part::Timer, Part::Focus(2), Part::ShortBreak(12), Part::LongBreak];
        for part in parts {
            for state in [
                State::Running { end: later(90_500), part },
                State::Paused { left: Duration::from_millis(61_250), part },
            ] {
                assert_eq!(again(state, whole, later(1_000)), Some((state, whole)));
            }
        }
        let watch = [
            State::Counting { since: now() },
            State::Stopped { passed: Duration::from_millis(9_876_543) },
        ];
        for state in watch {
            let days = later(3 * 24 * 3_600_000);
            assert_eq!(again(state, Duration::ZERO, days), Some((state, Duration::ZERO)));
        }
        // It ended while the app was not running.
        assert_eq!(again(timer(1), MINUTE, later(120_000)), Some((timer(1), MINUTE)), "just now");
        assert_eq!(State::Idle.written(whole), None);
        // The clock was set back, or somebody has edited the file.
        assert_eq!(again(timer(180), 180 * MINUTE, now() - MINUTE), None);
        assert_eq!(again(State::Counting { since: now() }, Duration::ZERO, now() - MINUTE), None);
        let strange = [
            "",
            "running",
            "running timer x 0",
            "running tea 1800000060000 0",
            "stopped -1",
            "paused focus-0 1000 1000",
            "paused timer 99999999999 0",
            "paused timer 1000 99999999999",
            "running timer 18446744073709551615 0",
            "counting 1 2",
            "finished",
            "finished timer",
            "finished tea 1799999000000",
            "finished timer 1800000060000",
        ];
        for line in strange {
            assert_eq!(State::parse(line, &RULES, now()), None, "{line:?}");
        }
    }

    #[test]
    fn one_that_nobody_has_seen_comes_back() {
        let hour = 3_600_000;
        let parse = |line: &str, rules: &TimerSettings, now: SystemTime| {
            State::parse(line, rules, now).map(|(state, _)| state)
        };
        let waits = State::Finished { part: Part::Timer, end: later(60_000), at: later(60_000) };
        // It came after a sleep, and says when its time was up.
        let seen = State::Finished { part: Part::Timer, end: later(60_000), at: later(hour) };
        let line = seen.written(Duration::ZERO).unwrap();
        assert_eq!(parse(&line, &RULES, later(2 * hour)), Some(waits));
        assert!(!waits.rings_again(later(2 * hour)), "once was enough");
        // And the same if the app was not there at the end.
        let line = timer(1).written(MINUTE).unwrap();
        assert_eq!(parse(&line, &RULES, later(2 * hour)), Some(waits));
        assert_eq!(parse(&line, &RULES, later(60_000) + OLDEST), None, "that was yesterday");
        let leaves = TimerSettings { holds: false, ..RULES };
        assert_eq!(parse(&line, &leaves, later(60_000) + KEPT), None, "nobody waits any more");
        // A part of a pomodoro that is long over says nothing about the present.
        let focus = State::Running { end: later(60_000), part: Part::Focus(1) };
        assert_eq!(parse(&focus.written(MINUTE).unwrap(), &RULES, later(2 * hour)), None);
        let rest = State::Running { end: later(60_000), part: Part::LongBreak };
        let waits =
            State::Finished { part: Part::LongBreak, end: later(60_000), at: later(60_000) };
        assert_eq!(parse(&rest.written(MINUTE).unwrap(), &RULES, later(2 * hour)), Some(waits));
    }

    #[test]
    fn a_minute_can_be_added_while_there_is_time_left() {
        assert_eq!(timer(5).with_minute(later(100)), timer(6));
        assert_eq!(paused(MINUTE).with_minute(now()), paused(2 * MINUTE));
        let same = [
            State::Idle,
            finished(now()),
            State::Counting { since: now() },
            timer(LONGEST),
            paused(LONGEST * MINUTE),
        ];
        for state in same {
            assert_eq!(state.with_minute(now()), state);
        }
    }

    #[test]
    fn it_finishes_once_and_waits_as_long_as_the_user_wants() {
        let running = timer(1);
        assert_eq!(running.next_change(&RULES), Some(later(60_000)));
        assert_eq!(running.after(&RULES, later(59_000)), running);
        // A little early is close enough, because the alarm rings only once.
        let over_now = running.after(&RULES, later(59_990));
        assert_eq!(over_now, finished(later(59_990)));
        assert_eq!(over(running, over_now), Some(Part::Timer));
        assert_eq!(over_now.after(&RULES, later(60_050)), over_now);
        // Until somebody presses it, and nothing has to ring for that.
        assert_eq!(over_now.next_change(&RULES), None);
        assert_eq!(over_now.after(&RULES, now() + 20 * 60 * MINUTE), over_now);
        // Or only for a while.
        let leaves = TimerSettings { holds: false, ..RULES };
        assert_eq!(over_now.next_change(&leaves), Some(later(659_990)));
        assert_eq!(over_now.after(&leaves, later(600_000)), over_now);
        assert_eq!(over_now.after(&leaves, later(659_990)), State::Idle);
        assert_eq!((over_now.seen(), running.seen()), (State::Idle, running));
        // A stop, a pause and one more minute are not the end.
        for other in [State::Idle, paused(MINUTE), timer(2)] {
            assert_eq!(over(running, other), None);
        }
    }

    #[test]
    fn a_pomodoro_goes_through_all_its_parts() {
        let mut state = State::first(&TimerSettings { mode: Mode::Pomodoro, ..RULES }, now());
        let (mut parts, mut minutes) = (Vec::new(), 0);
        while let State::Running { end, part } = state {
            minutes = end.duration_since(now()).unwrap().as_secs() / 60;
            let next = state.after(&RULES, end);
            assert_eq!(over(state, next), Some(part), "every part is heard");
            parts.push(part);
            state = next;
        }
        let expected = [
            Part::Focus(1),
            Part::ShortBreak(1),
            Part::Focus(2),
            Part::ShortBreak(2),
            Part::Focus(3),
            Part::LongBreak,
        ];
        assert_eq!((&parts[..], minutes), (&expected[..], 3 * 25 + 2 * 5 + 15));
        assert!(matches!(state, State::Finished { .. }));
        // With one session there is no short break. Zero in the settings file means the same.
        for sessions in [0, 1] {
            let rules = TimerSettings { sessions, ..RULES };
            assert_eq!(Part::Focus(1).next(&rules), Some(Part::LongBreak));
        }
    }

    #[test]
    fn the_next_part_can_wait_for_the_user() {
        let rules = TimerSettings { goes_on: false, ..RULES };
        let focus = State::Running { end: now(), part: Part::Focus(1) };
        let ready = focus.after(&rules, now());
        assert_eq!(ready, State::Paused { left: 5 * MINUTE, part: Part::ShortBreak(1) });
        assert_eq!(over(focus, ready), Some(Part::Focus(1)), "the end is heard");
        let rest = State::Running { end: later(60_000) + 5 * MINUTE, part: Part::ShortBreak(1) };
        assert_eq!(ready.toggled(later(60_000)), Some(rest));
        // A pause in the middle of a part is not its end, and the last part ends as always.
        assert_eq!(over(focus, State::Paused { left: MINUTE, part: Part::Focus(1) }), None);
        let last = State::Running { end: now(), part: Part::LongBreak };
        let end = State::Finished { part: Part::LongBreak, end: now(), at: now() };
        assert_eq!(last.after(&rules, now()), end);
    }

    #[test]
    fn it_waits_to_be_seen_even_if_the_computer_slept_past_the_end() {
        let morning = now() + 9 * 60 * MINUTE;
        let finished = timer(1).after(&RULES, morning);
        let ended = State::Finished { part: Part::Timer, end: later(60_000), at: morning };
        assert_eq!(finished, ended, "it rings now and says when it ended");
        assert!(finished.rings_again(morning));
        assert_eq!(finished.after(&RULES, morning + 5 * MINUTE), finished);
        // A pomodoro goes on with the next part, which begins now.
        let focus = State::Running { end: now(), part: Part::Focus(1) };
        let rest = State::Running { end: morning + 5 * MINUTE, part: Part::ShortBreak(1) };
        assert_eq!(focus.after(&RULES, morning), rest);
        // What stands still or has no end does not change by itself.
        for state in [paused(MINUTE), State::Counting { since: now() }] {
            assert_eq!((state.after(&RULES, morning), state.next_change(&RULES)), (state, None));
        }
    }

    #[test]
    fn a_countdown_is_rounded_up_and_the_stopwatch_down() {
        let left = |milliseconds| timer(1).seconds(later(milliseconds));
        assert_eq!((left(0), left(1), left(999), left(1000)), (60, 60, 60, 59));
        assert_eq!((left(59_001), left(60_000), left(70_000)), (1, 0, 0));
        assert_eq!(paused(Duration::from_millis(59_001)).seconds(now()), 60);
        assert_eq!(State::Idle.seconds(now()), 0);
        let watch = State::Counting { since: now() };
        let passed = |milliseconds| watch.seconds(later(milliseconds));
        assert_eq!((passed(0), passed(999), passed(1000), passed(61_500)), (0, 0, 1, 61));
        // The user has set the clock back.
        assert_eq!(watch.seconds(now() - MINUTE), 0);
    }

    #[test]
    fn the_digits_are_refreshed_when_they_change() {
        let (state, watch) = (timer(1), State::Counting { since: now() });
        let (mut time, mut watched) = (later(300), later(300));
        for second in 0..60 {
            time += state.next_second(time).unwrap();
            assert_eq!(state.seconds(time), 59 - second);
            watched += watch.next_second(watched).unwrap();
            assert_eq!(watch.seconds(watched), second + 1);
        }
        assert_eq!(state.next_second(later(300)), Some(Duration::from_millis(700)));
        let still =
            [State::Idle, paused(MINUTE), finished(now()), State::Stopped { passed: MINUTE }];
        for state in still {
            assert_eq!(state.next_second(now()), None);
        }
    }

    #[test]
    fn it_rings_for_a_few_minutes_at_most() {
        let finished = finished(now());
        assert!(finished.rings_again(now()) && finished.rings_again(later(290_000)));
        assert!(!finished.rings_again(later(296_000)));
        // A new part of a pomodoro is announced once.
        assert!(!State::Idle.rings_again(now()) && !timer(1).rings_again(now()));
    }

    #[test]
    fn other_settings_do_not_undo_a_choice_on_the_page() {
        let page = TimerSettings { mode: Mode::Pomodoro, last_length: 40, focus: 50, ..RULES };
        let stored = TimerSettings { sound: false, long_break: 30, ..RULES };
        let expected = TimerSettings { sound: false, long_break: 30, ..page };
        assert_eq!(merged(RULES, stored, page), expected);
        // What was used comes back from the settings.
        assert_eq!(merged(RULES, page, page), page);
    }
}
