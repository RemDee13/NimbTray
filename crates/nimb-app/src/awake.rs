//! Keeps the computer awake for a chosen time.
//!
//! While it is off, nothing is held and nothing runs. While it is on, there is one request to the
//! system, one alarm at the end and the battery events. The time left is refreshed only while the
//! panel is open.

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
};
use nimb_core::settings::Awake as Choices;
use nimb_limits::usage::local_offset;
use nimb_ui::{Awake as Page, Panel, Rest};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{
    kept::Kept,
    lid::{Lid, State},
    modules::{report, tell},
};

const MINUTE: Duration = Duration::from_secs(60);
/// The times on the home page, in minutes. The one after them has no end.
const MINUTES: [u32; 3] = [30, 60, 120];
/// The last choice, an end that the user moves.
const CHOSEN: i32 = 4;
/// Until somebody turns it off.
const ENDLESS: i32 = 3;
/// A chosen end lies within a day, so its time of day is enough to name it.
const LONGEST: u32 = 24 * 60;
const DAY: i64 = 24 * 60;
const SHORTEST: u32 = 5;
const SMALL_STEP: i32 = 5;
/// The alarm may ring a moment early, and it rings only once.
const EARLY: Duration = Duration::from_secs(1);
/// Shows the new minute a little late instead of the old one a moment too early.
const LATE: Duration = Duration::from_millis(50);

const FILE: &str = "keep-awake";

/// Told whether it is on.
type Listener = Rc<dyn Fn(bool)>;

pub struct Awake {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    choices: Cell<Choices>,
    kept: Kept,
    lid: Option<Rc<Lid>>,
    /// The first look at the settings is over, and with it the search for an unfinished session.
    started: Cell<bool>,
    running: RefCell<Option<Running>>,
    /// The battery level that stopped it, or 0.
    low: Cell<u32>,
    open: Cell<bool>,
    refresh: Timer,
    listeners: RefCell<Vec<Listener>>,
    on_end: RefCell<Option<EndCallback>>,
}

/// Gets the battery level that ended it, or 0 when the time was over.
type EndCallback = Box<dyn Fn(u32)>;

/// Dropping it lets the computer sleep again.
struct Running {
    session: Session,
    _guard: KeepAwake,
    alarm: Option<Alarm>,
    _power: Option<PowerMonitor>,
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
            choices: Cell::default(),
            lid: Lid::new(panel, lid, folder.as_deref()),
            kept: Kept::new(folder, FILE),
            started: Cell::new(false),
            running: RefCell::default(),
            low: Cell::new(0),
            open: Cell::new(false),
            refresh: Timer::default(),
            listeners: RefCell::default(),
            on_end: RefCell::default(),
        });
        let page = panel.global::<Page>();
        let weak = Rc::downgrade(&this);
        page.on_pick(move |choice| {
            if let Some(this) = weak.upgrade() {
                let now = SystemTime::now();
                this.run(if choice == CHOSEN {
                    let running = this.running.borrow().as_ref().and_then(|now| now.session.end);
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

    /// Calls back when it ends by itself, not when the user stops it.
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

    pub fn apply(self: &Rc<Self>, enabled: bool, choices: &Choices) {
        let Some(panel) = self.panel.upgrade() else { return };
        let enabled = enabled && nimb_controls::awake::support().is_available();
        let page = panel.global::<Page>();
        page.set_enabled(enabled);
        tell(&panel);
        let changed = self.choices.replace(*choices) != *choices;
        let session = self.running.borrow().as_ref().map(|running| running.session);
        match session {
            Some(session) if enabled && changed => self.run(session),
            Some(_) if !enabled => self.stop(),
            _ => {}
        }
        if !self.started.replace(true) {
            self.go_on(enabled);
            if let Some(lid) = &self.lid {
                lid.clean_up();
            }
        }
    }

    /// Goes on with the session that was running when the app ended.
    fn go_on(self: &Rc<Self>, enabled: bool) {
        let Some(line) = self.kept.read() else { return };
        let session = Session::parse(&line, SystemTime::now()).filter(|_| enabled);
        let Some(session) = session else {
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

    /// Starts a session, or goes on with one under other rules.
    fn run(self: &Rc<Self>, session: Session) {
        let choices = self.choices.get();
        self.low.set(low_level(choices.stop_below));
        let started = || {
            let outdated = self.outdated();
            let scope = if choices.display_off { Scope::System } else { Scope::Display };
            let guard = KeepAwake::new(scope)?;
            let alarm = session.end.map(|end| Alarm::new(end, self.outdated())).transpose()?;
            let watch = choices.stop_below > 0;
            let power = watch.then(|| PowerMonitor::new(move |_| outdated())).transpose()?;
            nimb_controls::Result::Ok(Running { session, _guard: guard, alarm, _power: power })
        };
        // The old request ends after the new one began, so there is no gap between them.
        let running = if self.low.get() > 0 { None } else { Some(started()) };
        self.running
            .replace(running.and_then(|running| report("keep the computer awake", running)));
        self.show();
    }

    /// Moves the end of the running session. Everything but the alarm goes on.
    fn move_end(self: &Rc<Self>, change: impl FnOnce(Session, SystemTime) -> Session) {
        if let Some(running) = self.running.borrow_mut().as_mut() {
            let session = change(running.session, SystemTime::now());
            let alarm = session.end.map(|end| Alarm::new(end, self.outdated())).transpose();
            // Without a new alarm the old end stays.
            if let Some(alarm) = report("move the end", alarm) {
                running.session = session;
                running.alarm = alarm;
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
        self.running.borrow().is_some()
    }

    /// Nobody can use the permission to stay awake with the lid closed yet.
    pub fn is_lid_blocked(&self) -> bool {
        self.lid.as_ref().is_some_and(|lid| lid.state() == State::Refused)
    }

    /// Whether this computer can stay awake with the lid closed.
    pub fn has_lid(&self) -> bool {
        self.lid.is_some()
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

    /// Without an end, or off again.
    pub fn toggle(self: &Rc<Self>) {
        if self.is_on() {
            self.stop();
        } else {
            self.run(Session::new(ENDLESS, SystemTime::now()));
        }
    }

    /// Tells whether it is on now and whenever something about it changes.
    pub fn on_change(&self, listener: impl Fn(bool) + 'static) {
        listener(self.is_on());
        self.listeners.borrow_mut().push(Rc::new(listener));
    }

    fn stop(self: &Rc<Self>) {
        self.running.take();
        self.low.set(0);
        self.show();
    }

    /// Stops when the time is over or the battery is low.
    fn check(self: &Rc<Self>) {
        let session = self.running.borrow().as_ref().map(|running| running.session);
        // A stop by the battery stays visible until the battery is fine again.
        if session.is_some() || self.low.get() > 0 {
            self.low.set(low_level(self.choices.get().stop_below));
        }
        let over = session.is_some_and(|session| session.is_over(SystemTime::now()));
        let ended = (over || self.low.get() > 0) && self.running.take().is_some();
        self.show();
        if ended && let Some(callback) = &*self.on_end.borrow() {
            callback(self.low.get());
        }
    }

    fn show(self: &Rc<Self>) {
        let now = SystemTime::now();
        let session = self.running.borrow().as_ref().map(|running| running.session);
        self.kept.write(session.map(|session| session.written()));
        if let Some(rest) = self.rest.upgrade() {
            rest.set_awake(session.is_some());
        }
        let wanted = session.is_some() && self.choices.get().lid_closed;
        let lid_sleeps = match &self.lid {
            Some(lid) => {
                lid.set(wanted);
                !wanted || lid.state() == State::Refused
            }
            None => has_battery(),
        };
        let listeners = self.listeners.borrow().clone();
        listeners.iter().for_each(|listener| listener(session.is_some()));
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_choice(session.map_or(-1, |session| session.choice));
            page.set_left(session.and_then(|session| session.minutes_left(now)).unwrap_or(-1));
            page.set_length(session.map_or(0, |session| session.length));
            let until = session.and_then(|session| session.time_of_day(local_offset));
            page.set_until(until.unwrap_or_default().into());
            page.set_low(self.low.get().try_into().unwrap_or(i32::MAX));
            page.set_lid(session.is_some() && lid_sleeps);
            page.set_lid_blocked(self.is_lid_blocked());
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

#[derive(Debug, Clone, Copy, PartialEq)]
struct Session {
    /// Place among the choices on the home page.
    choice: i32,
    /// The whole time in minutes, or 0 without an end.
    length: i32,
    /// A moment of the wall clock, because the computer can sleep in between.
    end: Option<SystemTime>,
}

impl Session {
    fn new(choice: i32, now: SystemTime) -> Self {
        let minutes = usize::try_from(choice).ok().and_then(|index| MINUTES.get(index));
        Self { choice, length: 0, end: minutes.map(|minutes| now + *minutes * MINUTE) }
            .measured(now)
    }

    /// The choice, the length and the end in seconds since 1970, or 0 without an end.
    fn written(&self) -> String {
        let since = |end: SystemTime| end.duration_since(SystemTime::UNIX_EPOCH).ok();
        let end = self.end.and_then(since).unwrap_or_default().as_secs();
        format!("{} {} {end}", self.choice, self.length)
    }

    /// Nothing if it is over by now, or if the file makes no sense.
    fn parse(text: &str, now: SystemTime) -> Option<Self> {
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
    fn lasting(minutes: i32, now: SystemTime) -> Option<Self> {
        let length = u32::try_from(minutes).ok().filter(|length| (1..=LONGEST).contains(length))?;
        Some(Self { choice: CHOSEN, length: minutes, end: Some(now + length * MINUTE) })
    }

    /// Until the clock on the wall shows this minute of the day the next time.
    fn until(minute: i64, now: SystemTime, offset: Offset) -> Self {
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

    fn time_of_day(&self, offset: Offset) -> Option<String> {
        Some(time_of_day(self.end?, offset))
    }

    fn is_over(&self, now: SystemTime) -> bool {
        self.end.is_some_and(|end| end <= now + EARLY)
    }

    /// Rounded up, because "0 min" would look like the end.
    fn minutes_left(&self, now: SystemTime) -> Option<i32> {
        let left = self.end?.duration_since(now).unwrap_or_default();
        i32::try_from(left.as_nanos().div_ceil(MINUTE.as_nanos())).ok()
    }

    /// Until another number of minutes is left.
    fn next_minute(&self, now: SystemTime) -> Option<Duration> {
        let left = self.end?.duration_since(now).ok()?;
        let part = left.as_nanos() % MINUTE.as_nanos();
        Some(if part == 0 { MINUTE } else { Duration::from_nanos(part as u64) })
    }
}

/// The minute of the day in "18:30", "18.30" or "1830". The hour alone is not enough, because the
/// user may still be typing.
fn parse_time(text: &str) -> Option<i64> {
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
type Offset = fn(u32) -> i64;

fn time_of_day(at: SystemTime, offset: Offset) -> String {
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
        awake.apply(true, &Choices { stop_below: 0, ..Choices::default() });
        awake.one_more_hour();
        awake.check();
        assert!(rest.get_awake());
        awake.stop();
        assert_eq!(told.get(), 0);
        awake.run(Session { choice: 1, length: 60, end: Some(SystemTime::now()) });
        awake.check();
        awake.check();
        assert_eq!((told.get(), rest.get_awake()), (1, false));
        drop(awake);

        // The app ends and starts again.
        let folder = std::env::temp_dir().join(format!("nimb-awake-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let choices = Choices { stop_below: 0, ..Choices::default() };
        let start = |enabled: bool| {
            rest.set_awake(false);
            let awake = Awake::new(&panel, &rest, Some(folder.clone()), None);
            awake.apply(enabled, &choices);
            awake
        };
        let awake = start(true);
        assert!(!awake.is_on(), "nothing was on before");
        awake.toggle();
        drop(awake);
        let awake = start(true);
        assert!(awake.is_on() && rest.get_awake(), "nobody has turned it off");
        awake.one_more_hour();
        let written = |awake: &Awake| {
            awake.running.borrow().as_ref().map(|running| running.session.written())
        };
        let hour = written(&awake);
        drop(awake);
        let awake = start(true);
        assert!(hour.is_some() && written(&awake) == hour, "with the same end");
        awake.toggle();
        drop(awake);
        let awake = start(true);
        assert!(!awake.is_on(), "it was turned off");
        awake.toggle();
        drop(awake);
        // Somebody who switches the function off does not want it back later.
        drop(start(false));
        assert!(!start(true).is_on() && !folder.join(FILE).exists());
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
