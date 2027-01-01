//! Keeps the computer awake for a chosen time, or for as long as there is a reason.
//!
//! While it is off, nothing is held and nothing runs. While it is on, there is one request to the
//! system, one alarm at the end and the battery events. The time left is refreshed only while the
//! panel is open. The reasons come from others as events: the AI tools, the displays and the
//! applications.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, SystemTime},
};

use nimb_controls::{
    alarm::Alarm,
    awake::{KeepAwake, Scope},
    battery::{self, PowerMonitor, PowerSource, Status},
    display,
};
use nimb_core::settings::Awake as Choices;
use nimb_limits::usage::local_offset;
use nimb_shell::AppWatch;
use nimb_ui::{Awake as Page, AwakeReason, Panel, Rest};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{
    kept::Kept,
    lid::{Lid, State},
    modules::{report, tell},
};

pub const MINUTE: Duration = Duration::from_secs(60);
/// The times on the home page, in minutes. The one after them has no end.
const MINUTES: [u32; 3] = [30, 60, 120];
/// The last choice, an end that the user moves.
const CHOSEN: i32 = 4;
/// Until somebody turns it off.
pub const ENDLESS: i32 = 3;
/// A chosen end lies within a day, so its time of day is enough to name it.
const LONGEST: u32 = 24 * 60;
const DAY: i64 = 24 * 60;
const SHORTEST: u32 = 5;
const SMALL_STEP: i32 = 5;
/// The alarm may ring a moment early, and it rings only once.
pub const EARLY: Duration = Duration::from_secs(1);
/// Shows the new minute a little late instead of the old one a moment too early.
pub const LATE: Duration = Duration::from_millis(50);
/// One question to an AI tool often follows another, and the computer should not doze in between.
const AFTER_WORK: Duration = Duration::from_secs(60);
/// Longer than the helper of the version before holds on without it.
const CLEAN_UP_AFTER: Duration = Duration::from_secs(40);

const FILE: &str = "keep-awake";

/// Told whether it is on.
type Listener = Rc<dyn Fn(bool)>;

pub struct Awake {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    choices: RefCell<Choices>,
    kept: Kept,
    lid: Option<Rc<Lid>>,
    /// The first look at the settings is over, and with it the search for an unfinished session.
    started: Cell<bool>,
    /// What the user has started, with the alarm at its end.
    session: Cell<Option<Session>>,
    alarm: RefCell<Option<Alarm>>,
    /// What keeps it awake by itself now, and what of it the user has turned off.
    reasons: RefCell<Reasons>,
    refused: RefCell<Reasons>,
    /// An AI tool works, or did a moment ago.
    working: Cell<bool>,
    after_work: Timer,
    apps: RefCell<Option<AppWatch>>,
    /// Dropping it lets the computer sleep again.
    hold: RefCell<Option<KeepAwake>>,
    power: RefCell<Option<PowerMonitor>>,
    /// The battery level that pauses it, or 0. What was started goes on when there is power again.
    low: Cell<u32>,
    measure: Cell<Measure>,
    open: Cell<bool>,
    refresh: Timer,
    listeners: RefCell<Vec<Listener>>,
    on_end: RefCell<Option<EndCallback>>,
}

/// Gets the battery level that paused it, or 0 when the time was over.
type EndCallback = Box<dyn Fn(u32)>;

/// Gives the level back if the battery is below it, otherwise 0.
type Measure = fn(u32) -> u32;

/// What keeps the computer awake without a press.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Reasons {
    ai: bool,
    display: bool,
    /// The chosen applications that are open.
    apps: Vec<String>,
}

impl Reasons {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn without(&self, refused: &Self) -> Self {
        let apps = self.apps.iter().filter(|app| !refused.apps.contains(app));
        Self {
            ai: self.ai && !refused.ai,
            display: self.display && !refused.display,
            apps: apps.cloned().collect(),
        }
    }

    /// Forgets what is over, so it counts again when it comes back.
    fn keep(&mut self, now: &Self) {
        self.ai &= now.ai;
        self.display &= now.display;
        self.apps.retain(|app| now.apps.contains(app));
    }

    fn add(&mut self, more: Self) {
        self.ai |= more.ai;
        self.display |= more.display;
        self.apps.extend(more.apps);
    }
}

impl Awake {
    /// Without a folder for the lid a closed one lets the computer sleep.
    pub fn new(
        panel: &Panel,
        rest: &Rest,
        folder: Option<PathBuf>,
        lid: Option<PathBuf>,
    ) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            rest: rest.as_weak(),
            choices: RefCell::default(),
            lid: Lid::new(panel, lid, folder.as_deref()),
            kept: Kept::new(folder, FILE),
            started: Cell::new(false),
            session: Cell::new(None),
            alarm: RefCell::default(),
            reasons: RefCell::default(),
            refused: RefCell::default(),
            working: Cell::new(false),
            after_work: Timer::default(),
            apps: RefCell::default(),
            hold: RefCell::default(),
            power: RefCell::default(),
            low: Cell::new(0),
            measure: Cell::new(low_level),
            open: Cell::new(false),
            refresh: Timer::default(),
            listeners: RefCell::default(),
            on_end: RefCell::default(),
        });
        let page = panel.global::<Page>();
        let weak = Rc::downgrade(&this);
        page.on_start(move || {
            if let Some(this) = weak.upgrade() {
                this.start();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_pick(move |choice| {
            if let Some(this) = weak.upgrade() {
                let now = SystemTime::now();
                this.run(if choice == CHOSEN {
                    let running = this.session.get().and_then(|session| session.end);
                    Session::chosen(running, now, local_offset)
                } else {
                    Session::new(choice, now)
                });
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_pick_length(move |minutes| {
            if let Some(this) = weak.upgrade()
                && let Some(session) = Session::lasting(minutes, SystemTime::now())
            {
                this.run(session);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_pick_until(move |text| {
            let (Some(this), Some(minute)) = (weak.upgrade(), parse_time(&text)) else {
                return false;
            };
            this.run(Session::until(minute, SystemTime::now(), local_offset));
            true
        });
        let weak = Rc::downgrade(&this);
        page.on_change_length(move |step| {
            if let Some(this) = weak.upgrade() {
                this.move_end(|session, now| session.with_length(step, now));
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_change_end(move |step| {
            if let Some(this) = weak.upgrade() {
                this.move_end(|session, now| session.with_time(step, now, local_offset));
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_stop(move || {
            if let Some(this) = weak.upgrade() {
                this.stop();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_outdated(move || {
            if let Some(this) = weak.upgrade() {
                this.check();
            }
        });
        this
    }

    /// Calls back when it ends by itself, not when the user stops it. Nobody has to know when only
    /// a reason is over.
    pub fn on_end(&self, callback: impl Fn(u32) + 'static) {
        self.on_end.replace(Some(Box::new(callback)));
    }

    /// Starts an hour, as on the home page. By now it may be on again, and longer.
    pub fn one_more_hour(self: &Rc<Self>) {
        if self.is_on() || !self.is_available() {
            return;
        }
        self.run(Session::new(1, SystemTime::now()));
    }

    pub fn apply(self: &Rc<Self>, choices: &Choices) {
        let Some(panel) = self.panel.upgrade() else { return };
        panel.global::<Page>().set_enabled(nimb_controls::awake::support().is_available());
        tell(&panel);
        let changed = self.choices.replace(choices.clone()) != *choices;
        self.follow_apps();
        if changed {
            self.look();
            if self.hold.borrow().is_some() {
                self.fit(true);
            }
            // Another battery level can pause it or let it go on.
            self.check();
        }
        if !self.started.replace(true) {
            self.go_on();
            // Not at once. After an update the reason to stay awake may still have to come back, and
            // until then the helper of the version before keeps the computer awake.
            let weak = Rc::downgrade(self);
            Timer::single_shot(CLEAN_UP_AFTER, move || {
                if let Some(this) = weak.upgrade()
                    && let Some(lid) = &this.lid
                {
                    lid.clean_up();
                }
            });
        }
    }

    /// Goes on with the session that was running when the app ended.
    fn go_on(self: &Rc<Self>) {
        let Some(line) = self.kept.read() else { return };
        let Some(session) = Session::parse(&line, SystemTime::now()) else {
            return self.kept.write(None);
        };
        self.run(session);
        // Nobody is left to believe that the computer stays awake.
        if self.low.get() > 0
            && let Some(callback) = &*self.on_end.borrow()
        {
            callback(self.low.get());
        }
    }

    pub fn set_open(self: &Rc<Self>, open: bool) {
        self.open.set(open);
        self.check();
    }

    /// Whether an AI tool works on a question. It counts for a minute longer.
    pub fn set_working(self: &Rc<Self>, working: bool) {
        self.after_work.stop();
        if working {
            self.working.set(true);
            return self.look();
        }
        let weak = Rc::downgrade(self);
        self.after_work.start(TimerMode::SingleShot, AFTER_WORK, move || {
            if let Some(this) = weak.upgrade() {
                this.working.set(false);
                this.look();
            }
        });
    }

    /// Listens to the applications only while one of them matters.
    fn follow_apps(self: &Rc<Self>) {
        let wanted = nimb_shell::FOLLOWS_APPS && !self.choices.borrow().with_apps.is_empty();
        if wanted == self.apps.borrow().is_some() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.apps.replace(wanted.then(|| {
            AppWatch::new(move || {
                let weak = weak.clone();
                // Later, because the list of the system may still be the one from before.
                Timer::single_shot(LATE, move || {
                    if let Some(this) = weak.upgrade() {
                        this.look();
                    }
                });
            })
        }));
    }

    /// Looks at the reasons again. Call it whenever one of them may have come or gone.
    pub fn look(self: &Rc<Self>) {
        let now = {
            let choices = self.choices.borrow();
            Reasons {
                ai: choices.while_ai_works && self.working.get(),
                display: choices.with_second_display && display::has_second(),
                apps: nimb_shell::open_among(&choices.with_apps),
            }
        };
        self.refused.borrow_mut().keep(&now);
        let now = now.without(&self.refused.borrow());
        if self.reasons.replace(now.clone()) != now {
            self.check();
        }
    }

    /// Starts a session.
    fn run(self: &Rc<Self>, session: Session) {
        self.low.set(self.measure.get()(self.choices.borrow().stop_below));
        let alarm = session.end.map(|end| Alarm::new(end, self.outdated())).transpose();
        let alarm = report("keep the computer awake", alarm);
        let starts = alarm.is_some();
        self.session.set(starts.then_some(session));
        self.alarm.replace(alarm.flatten().filter(|_| starts));
        self.fit(true);
        self.show();
    }

    /// Moves the end of the running session. Everything but the alarm goes on.
    fn move_end(self: &Rc<Self>, change: impl FnOnce(Session, SystemTime) -> Session) {
        if let Some(session) = self.session.get() {
            let session = change(session, SystemTime::now());
            let alarm = session.end.map(|end| Alarm::new(end, self.outdated())).transpose();
            // Without a new alarm the old end stays.
            if let Some(alarm) = report("move the end", alarm) {
                self.session.set(Some(session));
                self.alarm.replace(alarm);
            }
        }
        self.show();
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

    pub fn is_available(&self) -> bool {
        self.panel.upgrade().is_some_and(|panel| panel.global::<Page>().get_enabled())
    }

    pub fn is_on(&self) -> bool {
        self.hold.borrow().is_some()
    }

    /// Also while it waits for power.
    pub fn is_wanted(&self) -> bool {
        self.is_on() || self.low.get() > 0
    }

    /// Nobody can use the permission to stay awake with the lid closed yet.
    pub fn is_lid_blocked(&self) -> bool {
        self.lid.as_ref().is_some_and(|lid| lid.state() == State::Refused)
    }

    /// When the user wants it to end, if that is known.
    pub fn end(&self) -> Option<SystemTime> {
        self.session.get().and_then(|session| session.end)
    }

    /// Takes back the permission to stay awake with the lid closed.
    pub fn forget_lid(&self) {
        if let Some(lid) = &self.lid {
            lid.forget();
        }
    }

    /// Whether this computer can stay awake with the lid closed.
    pub fn has_lid(&self) -> bool {
        self.lid.is_some()
    }

    /// Goes on without this object, until the new version has taken over. Otherwise a computer that
    /// nobody has touched for a while could fall asleep in between.
    #[cfg(windows)]
    pub fn hold_on(&self) -> Option<KeepAwake> {
        let display_off = self.choices.borrow().display_off;
        let scope = if display_off { Scope::System } else { Scope::Display };
        let hold = self.is_on().then(|| KeepAwake::new(scope))?;
        report("keep the computer awake during the update", hold)
    }

    /// The user ends the app, so the computer may sleep now. The session stays for the next start.
    pub fn let_sleep(&self) {
        if let Some(lid) = &self.lid {
            lid.set(false);
        }
    }

    /// The system ends the app.
    pub fn leave(&self) {
        if let Some(lid) = &self.lid {
            lid.leave();
        }
    }

    /// For as long as the user has chosen in the settings.
    pub fn start(self: &Rc<Self>) {
        let minutes = self.choices.borrow().turn_on_for;
        self.run(Session::usual(minutes, SystemTime::now()));
    }

    pub fn toggle(self: &Rc<Self>) {
        if self.is_wanted() {
            self.stop();
        } else {
            self.start();
        }
    }

    /// Tells whether it is on now and whenever something about it changes.
    pub fn on_change(&self, listener: impl Fn(bool) + 'static) {
        listener(self.is_on());
        self.listeners.borrow_mut().push(Rc::new(listener));
    }

    /// Off is off, also while there is a reason. A reason counts again when it has ended and come
    /// back.
    fn stop(self: &Rc<Self>) {
        self.session.set(None);
        self.alarm.take();
        self.refused.borrow_mut().add(self.reasons.take());
        self.low.set(0);
        self.fit(false);
        self.show();
    }

    /// Stops when the time is over, pauses while the battery is low, and starts when there is a
    /// reason.
    fn check(self: &Rc<Self>) {
        let was_on = self.is_on();
        let over = self.session.get().is_some_and(|session| session.is_over(SystemTime::now()));
        if over {
            self.session.set(None);
            self.alarm.take();
        }
        let wanted = self.session.get().is_some() || !self.reasons.borrow().is_empty();
        let stop_below = self.choices.borrow().stop_below;
        self.low.set(if wanted { self.measure.get()(stop_below) } else { 0 });
        self.fit(false);
        self.show();
        let ended = was_on && !self.is_on() && (over || self.low.get() > 0);
        if ended && let Some(callback) = &*self.on_end.borrow() {
            callback(self.low.get());
        }
    }

    /// Holds the computer awake or lets it go, whichever is right now. `again` replaces what holds
    /// it, because the rules have changed.
    fn fit(self: &Rc<Self>, again: bool) {
        let wanted = self.session.get().is_some() || !self.reasons.borrow().is_empty();
        let (display_off, stop_below) = {
            let choices = self.choices.borrow();
            (choices.display_off, choices.stop_below)
        };
        if !wanted || self.low.get() > 0 {
            self.hold.take();
        } else if again || !self.is_on() {
            let scope = if display_off { Scope::System } else { Scope::Display };
            // The old request ends after the new one began, so there is no gap between them.
            let hold = report("keep the computer awake", KeepAwake::new(scope));
            self.hold.replace(hold);
        }
        if !self.is_wanted() {
            self.session.set(None);
            self.alarm.take();
        }
        // Also while the battery is too low, because it may be charged soon.
        let watch = wanted && stop_below > 0;
        if watch != self.power.borrow().is_some() {
            let outdated = self.outdated();
            let power = watch.then(|| PowerMonitor::new(move |_| outdated()));
            self.power.replace(power.and_then(|power| report("follow the battery", power)));
        }
    }

    fn show(self: &Rc<Self>) {
        let now = SystemTime::now();
        let (session, on) = (self.session.get(), self.is_on());
        self.kept.write(session.map(|session| session.written()));
        // The page shows what is on. While it waits for power, that is nothing.
        let session = session.filter(|_| on);
        let (lid_closed, on_island) = {
            let choices = self.choices.borrow();
            (choices.lid_closed, choices.on_island)
        };
        if let Some(rest) = self.rest.upgrade() {
            rest.set_awake(on && on_island);
        }
        let wanted = on && lid_closed;
        let lid_sleeps = match &self.lid {
            Some(lid) => {
                lid.set(wanted);
                !wanted || lid.state() == State::Refused
            }
            // On Linux every lid is known, so this computer has none.
            None => !cfg!(target_os = "linux") && has_battery(),
        };
        let listeners = self.listeners.borrow().clone();
        listeners.iter().for_each(|listener| listener(on));
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_choice(session.map_or(-1, |session| session.choice));
            page.set_left(session.and_then(|session| session.minutes_left(now)).unwrap_or(-1));
            page.set_length(session.map_or(0, |session| session.length));
            let until = session.and_then(|session| session.time_of_day(local_offset));
            page.set_until(until.unwrap_or_default().into());
            page.set_low(self.low.get().try_into().unwrap_or(i32::MAX));
            page.set_lid(on && lid_sleeps);
            page.set_lid_blocked(self.is_lid_blocked());
            let reasons = if on { self.reasons.borrow().clone() } else { Reasons::default() };
            let app = reasons.apps.first();
            page.set_app(app.map(|app| app_name(app)).unwrap_or_default().into());
            page.set_reason(match app {
                _ if reasons.ai => AwakeReason::Ai,
                _ if reasons.display => AwakeReason::Display,
                Some(_) => AwakeReason::App,
                None => AwakeReason::Nothing,
            });
            tell(&panel);
        }
        let next = session.and_then(|session| session.next_minute(now));
        let Some(next) = next.filter(|_| self.open.get()) else {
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

/// One that is gone by now has only its identifier.
pub fn app_name(id: &str) -> String {
    nimb_shell::app_name(id).unwrap_or_else(|| id.to_owned())
}

/// A time that the user has chosen: to stay awake, or for a pause.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Session {
    /// Place among the choices on the home page.
    pub choice: i32,
    /// The whole time in minutes, or 0 without an end.
    pub length: i32,
    /// A moment of the wall clock, because the computer can sleep in between.
    pub end: Option<SystemTime>,
}

impl Session {
    pub fn new(choice: i32, now: SystemTime) -> Self {
        let minutes = usize::try_from(choice).ok().and_then(|index| MINUTES.get(index));
        Self { choice, length: 0, end: minutes.map(|minutes| now + *minutes * MINUTE) }
            .measured(now)
    }

    /// As chosen in the settings. A length from the home page looks as if it was chosen there.
    fn usual(minutes: u32, now: SystemTime) -> Self {
        let place = MINUTES.iter().position(|known| *known == minutes);
        let ready =
            place.and_then(|index| index.try_into().ok()).map(|index| Self::new(index, now));
        ready
            .or_else(|| Self::lasting(minutes.try_into().ok()?, now))
            .unwrap_or_else(|| Self::new(ENDLESS, now))
    }

    /// The choice, the length and the end in seconds since 1970, or 0 without an end.
    pub fn written(&self) -> String {
        let since = |end: SystemTime| end.duration_since(SystemTime::UNIX_EPOCH).ok();
        let end = self.end.and_then(since).unwrap_or_default().as_secs();
        format!("{} {} {end}", self.choice, self.length)
    }

    /// Nothing if it is over by now, or if the file makes no sense.
    pub fn parse(text: &str, now: SystemTime) -> Option<Self> {
        let mut parts = text.split_whitespace();
        let choice = parts.next()?.parse().ok()?;
        let length = parts.next()?.parse().ok()?;
        let end: u64 = parts.next()?.parse().ok()?;
        if choice == ENDLESS {
            return (end == 0).then(|| Self::new(ENDLESS, now));
        }
        let end = SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(end))?;
        let left = end.duration_since(now).ok()?;
        let fits = (0..=CHOSEN).contains(&choice)
            && (0..=LONGEST as i32).contains(&length)
            && left > EARLY
            // The clocks may be set back by an hour in between.
            && left <= (LONGEST + 60) * MINUTE;
        fits.then_some(Self { choice, length, end: Some(end) })
    }

    /// For so many minutes, at most a day.
    pub fn lasting(minutes: i32, now: SystemTime) -> Option<Self> {
        let length = u32::try_from(minutes).ok().filter(|length| (1..=LONGEST).contains(length))?;
        Some(Self { choice: CHOSEN, length: minutes, end: Some(now + length * MINUTE) })
    }

    /// Until the clock on the wall shows this minute of the day the next time.
    pub fn until(minute: i64, now: SystemTime, offset: Offset) -> Self {
        let (today, zone) = local_minute(now, offset);
        // The current minute has already begun, so its next beginning is tomorrow.
        let ahead = (minute - today - 1).rem_euclid(DAY) + 1;
        let moment = |zone: i64| {
            let seconds = u64::try_from((today + ahead) * 60 - zone).unwrap_or_default();
            SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
        };
        // The clock may be changed before that.
        let zone = local_minute(moment(zone), offset).1;
        Self { choice: CHOSEN, length: 0, end: Some(moment(zone)) }.measured(now)
    }

    fn measured(self, now: SystemTime) -> Self {
        Self { length: self.minutes_left(now).unwrap_or(0), ..self }
    }

    /// Begins with the first full or half hour after the running end, or after an hour.
    fn chosen(running: Option<SystemTime>, now: SystemTime, offset: Offset) -> Self {
        let end = running.unwrap_or(now + 60 * MINUTE);
        Self { choice: CHOSEN, length: 0, end: Some(end) }.with_time(30, now, offset)
    }

    /// Moves the time left to the next multiple of `step` minutes, back if it is negative.
    fn with_length(self, step: i32, now: SystemTime) -> Self {
        self.moved(step, now, |step| {
            let length = next_multiple(self.minutes_left(now)?.into(), step);
            let length = u32::try_from(length).ok().filter(|length| *length >= SHORTEST)?;
            (length <= LONGEST).then(|| now + length * MINUTE)
        })
    }

    /// Moves the time of day at the end in the same way.
    fn with_time(self, step: i32, now: SystemTime, offset: Offset) -> Self {
        self.moved(step, now, |step| {
            let (minute, zone) = local_minute(self.end?, offset);
            let seconds = next_multiple(minute, step) * 60 - zone;
            let end = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds.try_into().ok()?);
            let left = end.duration_since(now).ok()?;
            (left >= MINUTE && left <= LONGEST * MINUTE).then_some(end)
        })
    }

    /// Where a large step would go too far, a small one may still fit.
    fn moved(self, step: i32, now: SystemTime, end: impl Fn(i64) -> Option<SystemTime>) -> Self {
        let small = step.signum() * SMALL_STEP;
        let end = end(step.into()).or_else(|| end(small.into()));
        end.map_or(self, |end| Self { end: Some(end), ..self }.measured(now))
    }

    pub fn time_of_day(&self, offset: Offset) -> Option<String> {
        Some(time_of_day(self.end?, offset))
    }

    pub fn is_over(&self, now: SystemTime) -> bool {
        self.end.is_some_and(|end| end <= now + EARLY)
    }

    /// Rounded up, because "0 min" would look like the end.
    pub fn minutes_left(&self, now: SystemTime) -> Option<i32> {
        let left = self.end?.duration_since(now).unwrap_or_default();
        i32::try_from(left.as_nanos().div_ceil(MINUTE.as_nanos())).ok()
    }

    /// Until another number of minutes is left.
    pub fn next_minute(&self, now: SystemTime) -> Option<Duration> {
        let left = self.end?.duration_since(now).ok()?;
        let part = left.as_nanos() % MINUTE.as_nanos();
        Some(if part == 0 { MINUTE } else { Duration::from_nanos(part as u64) })
    }
}

/// The minute of the day in "18:30", "18.30" or "1830". The hour alone is not enough, because the
/// user may still be typing.
pub fn parse_time(text: &str) -> Option<i64> {
    let text = text.trim();
    if !text.is_ascii() {
        return None;
    }
    let (hours, minutes) = match text.split_once([':', '.', ',', ' ', '-']) {
        Some(parts) => parts,
        None if text.len() == 4 => text.split_at(2),
        None => return None,
    };
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if hours.len() > 2 || minutes.len() != 2 || !digits(hours) || !digits(minutes) {
        return None;
    }
    let (hours, minutes): (i64, i64) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Seconds between a moment and what the clock on the wall shows then.
pub type Offset = fn(u32) -> i64;

pub fn time_of_day(at: SystemTime, offset: Offset) -> String {
    let minute = minute_of_day(at, offset);
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

pub fn minute_of_day(at: SystemTime, offset: Offset) -> i64 {
    local_minute(at, offset).0.rem_euclid(24 * 60)
}

/// Minutes since 1970 on the clock on the wall, and the offset they contain.
fn local_minute(at: SystemTime, offset: Offset) -> (i64, i64) {
    let seconds = at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    let zone = offset(seconds.try_into().unwrap_or(u32::MAX));
    ((seconds as i64 + zone).div_euclid(60), zone)
}

/// The closest multiple of `step` above the number, or below it if `step` is negative.
pub fn next_multiple(number: i64, step: i64) -> i64 {
    let size = step.abs().max(1);
    if step > 0 {
        (number.div_euclid(size) + 1) * size
    } else {
        (number - 1).div_euclid(size) * size
    }
}

/// The lowest allowed level if the battery is below it now, otherwise 0.
fn low_level(stop_below: u32) -> u32 {
    let low = battery::status().is_ok_and(|status| is_low(&status, stop_below));
    if low { stop_below } else { 0 }
}

/// A battery that is charging is never too low. Compares the percentage that the user sees.
fn is_low(status: &Status, stop_below: u32) -> bool {
    let charge = status.battery.and_then(|battery| battery.charge);
    status.source == PowerSource::Battery
        && charge.is_some_and(|charge| ((charge * 100.0).round() as u32) < stop_below)
}

pub fn has_battery() -> bool {
    battery::status().is_ok_and(|status| status.battery.is_some())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_controls::battery::{Battery, ChargeState};
    use slint::{
        PlatformError,
        platform::{
            Platform, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };

    use super::*;

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    #[test]
    fn a_session_goes_on_after_a_restart() {
        let later = |session: Session, minutes: u32| {
            Session::parse(&session.written(), now() + minutes * MINUTE)
        };
        let endless = Session::new(ENDLESS, now());
        assert_eq!(later(endless, 60 * 24 * 30), Some(endless), "nobody has turned it off");
        let hour = Session::new(1, now());
        assert_eq!(later(hour, 59), Some(hour), "the end stays where it was");
        assert_eq!(later(hour, 60), None, "it was over in the meantime");
        let own = Session::lasting(95, now()).unwrap();
        assert_eq!(later(own, 10), Some(own));
        // The clock was set back by days.
        assert_eq!(Session::parse(&own.written(), now() - 3 * 24 * 60 * MINUTE), None);
        for text in ["", "3", "3 0", "3 0 5", "1 60 0", "x 0 0", "9 60 1800000060", "1 60 -5"] {
            assert_eq!(Session::parse(text, now()), None, "{text:?}");
        }
    }

    #[test]
    fn every_choice_ends_at_its_moment() {
        let ends = [0, 1, 2, 3].map(|choice| Session::new(choice, now()).end);
        let after = |minutes: u32| Some(now() + minutes * MINUTE);
        assert_eq!(ends, [after(30), after(60), after(120), None]);
    }

    /// Half an hour off the full hours, like India.
    fn zone(_: u32) -> i64 {
        5 * 3600 + 1800
    }

    #[test]
    fn a_chosen_end_moves_between_round_times() {
        // 13:30 on the wall.
        let start = now();
        assert_eq!(local_minute(start, zone).0 % (24 * 60), 13 * 60 + 30);
        let time = |session: Session| session.time_of_day(zone).unwrap();
        // Ten past, so that the first end is more than an hour away.
        let now = start + 10 * MINUTE + Duration::from_secs(20);
        let session = Session::chosen(None, now, zone);
        assert_eq!((time(session), session.minutes_left(now)), ("15:00".into(), Some(80)));
        assert_eq!(time(Session::chosen(Some(now + 180 * MINUTE), now, zone)), "17:00");
        assert_eq!(time(session.with_time(5, now, zone)), "15:05");
        assert_eq!(time(session.with_time(-5, now, zone)), "14:55");
        assert_eq!(time(session.with_time(30, now, zone)), "15:30");
        // The other number follows.
        let longer = session.with_length(5, now);
        assert_eq!((time(longer), longer.minutes_left(now)), ("15:05".into(), Some(85)));
        assert_eq!(session.with_length(-30, now).minutes_left(now), Some(60));
        // A length is exact, so its end is between two round times.
        let exact = session.with_length(30, now);
        assert_eq!((time(exact), exact.minutes_left(now)), ("15:10".into(), Some(90)));
        assert_eq!(time(exact.with_time(-5, now, zone)), "15:05");
    }

    #[test]
    fn a_chosen_end_stays_within_a_day() {
        let mut session = Session::chosen(None, now(), zone);
        for _ in 0..100 {
            session = session.with_length(-30, now());
        }
        assert_eq!(session.minutes_left(now()), Some(5));
        assert_eq!(session.with_time(-30, now(), zone), session, "never in the past");
        let soon = session.with_length(30, now()).with_time(5, now(), zone);
        assert_eq!(soon.with_time(-30, now(), zone).minutes_left(now()), Some(30));
        assert_eq!(session.with_length(5, now()).with_time(-30, now(), zone), session);
        for _ in 0..100 {
            session = session.with_length(30, now());
        }
        assert_eq!(session.minutes_left(now()), Some(24 * 60));
        assert_eq!(session.with_time(5, now(), zone), session);
        // Past midnight there is no day in the text, only the time.
        assert_eq!(session.with_time(-30, now(), zone).time_of_day(zone).unwrap(), "13:00");
        let endless = Session::new(3, now());
        assert_eq!((endless.with_length(5, now()), endless.time_of_day(zone)), (endless, None));
    }

    #[test]
    fn a_length_of_ones_own_is_at_most_a_day() {
        let session = Session::lasting(95, now()).unwrap();
        assert_eq!((session.choice, session.length), (CHOSEN, 95));
        assert_eq!(session.minutes_left(now()), Some(95));
        assert_eq!(Session::lasting(24 * 60, now()).unwrap().length, 24 * 60);
        assert!([0, -5, 24 * 60 + 1].iter().all(|m| Session::lasting(*m, now()).is_none()));
        assert_eq!(Session::new(ENDLESS, now()).length, 0);
        assert_eq!(session.with_length(5, now()).length, 100);
    }

    #[test]
    fn the_usual_length_is_the_chosen_one() {
        let usual = |minutes| Session::usual(minutes, now());
        assert_eq!(usual(0), Session::new(ENDLESS, now()));
        assert_eq!(usual(60), Session::new(1, now()));
        assert_eq!(Some(usual(45)), Session::lasting(45, now()));
        assert_eq!(usual(LONGEST + 1), Session::new(ENDLESS, now()), "no such length");
    }

    #[test]
    fn a_refused_reason_counts_again_after_its_end() {
        let app = |name: &str| Reasons { apps: vec![name.into()], ..Reasons::default() };
        let mut refused = Reasons { ai: true, ..app("a") };
        let both = Reasons { ai: true, display: true, apps: vec!["a".into(), "b".into()] };
        assert_eq!(both.without(&refused), Reasons { display: true, ..app("b") });
        refused.keep(&app("a"));
        assert_eq!(refused, app("a"), "the work has ended");
        assert_eq!(both.without(&refused), Reasons { ai: true, display: true, ..app("b") });
        refused.add(Reasons { display: true, ..app("b") });
        assert!(Reasons { ai: false, ..both }.without(&refused).is_empty());
    }

    #[test]
    fn a_time_of_day_is_the_next_one() {
        // 13:30 on the wall, and 20 seconds.
        let now = now() + Duration::from_secs(20);
        let until = |text: &str| {
            let session = Session::until(parse_time(text).unwrap(), now, zone);
            (session.time_of_day(zone).unwrap(), session.length)
        };
        assert_eq!(until("18:30"), ("18:30".into(), 300));
        assert_eq!(until("13:31"), ("13:31".into(), 1));
        assert_eq!(until("13:30"), ("13:30".into(), 24 * 60), "tomorrow");
        assert_eq!(until("0:05"), ("00:05".into(), 10 * 60 + 35));
        // One hour less from three in the morning on.
        fn summer(at: u32) -> i64 {
            zone(at) - if at > 1_800_000_000 + 13 * 3600 + 1800 { 3600 } else { 0 }
        }
        let session = Session::until(8 * 60, now, summer);
        assert_eq!(session.time_of_day(summer).unwrap(), "08:00");
        assert_eq!(session.length, 19 * 60 + 30);
    }

    #[test]
    fn a_time_can_be_written_in_several_ways() {
        for text in ["18:30", "18.30", "1830", " 18 30 ", "18,30", "18-30"] {
            assert_eq!(parse_time(text), Some(18 * 60 + 30), "{text}");
        }
        assert_eq!(parse_time("7:05"), Some(7 * 60 + 5));
        for wrong in [
            "",
            "1",
            "18",
            "18:",
            "18:3",
            "183",
            "24:00",
            "12:60",
            "ab:cd",
            "18:300",
            "+1:30",
            "١٨:٣٠",
        ] {
            assert_eq!(parse_time(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_time_left_is_rounded_up() {
        let session = Session::new(1, now());
        let left = |passed| session.minutes_left(now() + Duration::from_secs(passed));
        assert_eq!((left(0), left(1), left(60)), (Some(60), Some(60), Some(59)));
        assert_eq!((left(3541), left(3599), left(3600)), (Some(1), Some(1), Some(0)));
        assert_eq!(Session::new(3, now()).minutes_left(now()), None);
    }

    #[test]
    fn the_number_is_refreshed_when_it_changes() {
        let session = Session::new(0, now());
        let mut time = now();
        for minutes in (0..30).rev() {
            time += session.next_minute(time).unwrap();
            assert_eq!(session.minutes_left(time), Some(minutes));
        }
        let halfway = now() + Duration::from_secs(90);
        assert_eq!(session.next_minute(halfway), Some(Duration::from_secs(30)));
        assert_eq!(Session::new(3, now()).next_minute(now()), None);
    }

    #[test]
    fn it_is_over_even_if_the_computer_slept_past_the_end() {
        let session = Session::new(0, now());
        assert!(!session.is_over(now() + 29 * MINUTE));
        assert!(session.is_over(now() + 30 * MINUTE));
        assert!(session.is_over(now() + 9 * 60 * MINUTE));
        assert_eq!(session.next_minute(now() + 9 * 60 * MINUTE), None);
        // A little early is close enough, because the alarm rings only once.
        assert!(session.is_over(now() + 30 * MINUTE - Duration::from_millis(5)));
        assert!(!Session::new(3, now()).is_over(now() + 9 * 60 * MINUTE));
    }

    struct TestPlatform;

    impl Platform for TestPlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }

    #[test]
    fn it_ends_only_by_hand_or_by_itself() {
        if !nimb_controls::awake::support().is_available() {
            return;
        }
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let (panel, rest) = (Panel::new().unwrap(), Rest::new().unwrap());
        let awake = Awake::new(&panel, &rest, None, None);
        let told = Rc::new(Cell::new(0));
        awake.on_end({
            let told = told.clone();
            move |low| {
                assert_eq!(low, 0, "the time was over");
                told.set(told.get() + 1);
            }
        });
        awake.apply(&Choices { stop_below: 0, ..Choices::default() });
        awake.one_more_hour();
        awake.check();
        assert!(rest.get_awake());
        awake.stop();
        assert_eq!(told.get(), 0);
        awake.run(Session { choice: 1, length: 60, end: Some(SystemTime::now()) });
        awake.check();
        awake.check();
        assert_eq!((told.get(), rest.get_awake()), (1, false));

        // An AI tool works, and only somebody who wants it gets it.
        awake.set_working(true);
        assert!(!awake.is_on());
        let page = panel.global::<Page>();
        let willing = Choices { stop_below: 0, while_ai_works: true, ..Choices::default() };
        awake.apply(&willing);
        assert!(awake.is_on() && rest.get_awake());
        assert_eq!((page.get_reason(), page.get_choice()), (AwakeReason::Ai, -1));
        awake.toggle();
        awake.look();
        assert!(!awake.is_on(), "off is off");
        awake.working.set(false);
        awake.look();
        awake.set_working(true);
        assert!(awake.is_on(), "this is another question");
        awake.start();
        awake.working.set(false);
        awake.look();
        assert!(awake.is_on(), "the user has turned it on as well");
        awake.stop();
        awake.apply(&Choices { on_island: false, ..willing });
        awake.start();
        assert!(awake.is_on() && !rest.get_awake(), "without the sign");
        awake.stop();
        assert_eq!(told.get(), 1, "nobody has to know about the end of a reason");
        drop(awake);

        // The app ends and starts again.
        let folder = std::env::temp_dir().join(format!("nimb-awake-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let choices = Choices { stop_below: 0, ..Choices::default() };
        let start = || {
            rest.set_awake(false);
            let awake = Awake::new(&panel, &rest, Some(folder.clone()), None);
            awake.apply(&choices);
            awake
        };
        let awake = start();
        assert!(!awake.is_on(), "nothing was on before");
        awake.toggle();
        drop(awake);
        let awake = start();
        assert!(awake.is_on() && rest.get_awake(), "nobody has turned it off");
        awake.one_more_hour();
        let written = |awake: &Awake| awake.session.get().map(|session| session.written());
        let hour = written(&awake);
        drop(awake);
        let awake = start();
        assert!(hour.is_some() && written(&awake) == hour, "with the same end");
        awake.toggle();
        drop(awake);
        let awake = start();
        assert!(!awake.is_on() && !folder.join(FILE).exists(), "it was turned off");
        drop(awake);

        // The battery runs low: a pause, also over a restart, until there is power.
        let (low, fine): (Measure, Measure) = (|_| 20, |_| 0);
        let paused = Rc::new(Cell::new(0));
        let start = |measure| {
            let awake = Awake::new(&panel, &rest, Some(folder.clone()), None);
            awake.measure.set(measure);
            let paused = paused.clone();
            awake.on_end(move |low| paused.set(paused.get() + low));
            awake.apply(&Choices::default());
            awake
        };
        let state = |awake: &Awake| (awake.is_on(), awake.is_wanted(), rest.get_awake());
        let awake = start(fine);
        awake.one_more_hour();
        let hour = written(&awake);
        awake.measure.set(low);
        awake.check();
        awake.check();
        assert_eq!((state(&awake), paused.get()), ((false, true, false), 20), "told once");
        assert_eq!((page.get_low(), page.get_choice(), page.get_left()), (20, -1, -1));
        assert!(awake.power.borrow().is_some(), "it waits for power");
        drop(awake);
        let awake = start(low);
        assert_eq!((state(&awake), paused.get()), ((false, true, false), 40));
        awake.measure.set(fine);
        awake.check();
        assert_eq!((state(&awake), page.get_low()), ((true, true, true), 0), "there is power");
        assert!(hour.is_some() && written(&awake) == hour, "with the same end");

        awake.measure.set(low);
        awake.check();
        awake.toggle();
        awake.measure.set(fine);
        awake.check();
        assert_eq!(state(&awake), (false, false, false), "off is off, also in a pause");
        assert!(!folder.join(FILE).exists());

        // What is started meanwhile waits too, and its time can be over before there is power.
        awake.measure.set(low);
        awake.start();
        assert_eq!(state(&awake), (false, true, false));
        awake.run(Session { choice: 1, length: 60, end: Some(SystemTime::now()) });
        paused.set(0);
        awake.check();
        assert_eq!((state(&awake), page.get_low()), ((false, false, false), 0));
        assert_eq!(paused.get(), 0, "it was off already");
        drop(awake);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_low_battery_stops_it_only_without_mains() {
        let status = |source, charge| Status {
            source,
            battery: Some(Battery { charge, state: ChargeState::Paused, time_remaining: None }),
        };
        let on_battery = |charge| status(PowerSource::Battery, Some(charge));
        assert!(!is_low(&on_battery(0.2), 20), "exactly at the level is not below it");
        assert!(is_low(&on_battery(0.19), 20));
        assert!(!is_low(&on_battery(0.01), 0), "0 means never");
        assert!(!is_low(&status(PowerSource::Mains, Some(0.05)), 20));
        assert!(!is_low(&status(PowerSource::Battery, None), 20));
        assert!(!is_low(&Status { source: PowerSource::Mains, battery: None }, 20));
    }
}
