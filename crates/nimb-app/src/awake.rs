//! Keeps the computer awake for a chosen time.
//!
//! While it is off, nothing is held and nothing runs. While it is on, there is one request to the
//! system, one alarm at the end and the battery events. The time left is refreshed only while the
//! panel is open.

use std::{
    cell::{Cell, RefCell},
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

use crate::modules::report;

const MINUTE: Duration = Duration::from_secs(60);
/// The times on the home page, in minutes. The one after them has no end.
const MINUTES: [u32; 3] = [30, 60, 120];
/// The last choice, an end that the user moves.
const CHOSEN: i32 = 4;
/// Until somebody turns it off.
const ENDLESS: i32 = 3;
/// A chosen end lies within a day, so its time of day is enough to name it.
const LONGEST: u32 = 24 * 60;
const SHORTEST: u32 = 5;
const SMALL_STEP: i32 = 5;
/// The alarm may ring a moment early, and it rings only once.
const EARLY: Duration = Duration::from_secs(1);
/// Shows the new minute a little late instead of the old one a moment too early.
const LATE: Duration = Duration::from_millis(50);

/// Told whether it is on.
type Listener = Box<dyn Fn(bool)>;

pub struct Awake {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    choices: Cell<Choices>,
    running: RefCell<Option<Running>>,
    /// The battery level that stopped it, or 0.
    low: Cell<u32>,
    open: Cell<bool>,
    refresh: Timer,
    listener: RefCell<Option<Listener>>,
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
    pub fn new(panel: &Panel, rest: &Rest) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            rest: rest.as_weak(),
            choices: Cell::default(),
            running: RefCell::default(),
            low: Cell::new(0),
            open: Cell::new(false),
            refresh: Timer::default(),
            listener: RefCell::default(),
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

    /// Starts an hour, as on the home page.
    pub fn one_more_hour(self: &Rc<Self>) {
        self.run(Session::new(1, SystemTime::now()));
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, choices: &Choices) {
        let Some(panel) = self.panel.upgrade() else { return };
        let enabled = enabled && nimb_controls::awake::support().is_available();
        let page = panel.global::<Page>();
        page.set_enabled(enabled);
        page.set_lid(enabled && has_battery());
        let changed = self.choices.replace(*choices) != *choices;
        let session = self.running.borrow().as_ref().map(|running| running.session);
        match session {
            Some(session) if enabled && changed => self.run(session),
            Some(_) if !enabled => self.stop(),
            _ => {}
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
        self.listener.replace(Some(Box::new(listener)));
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
        if let Some(rest) = self.rest.upgrade() {
            rest.set_awake(session.is_some());
        }
        if let Some(listener) = &*self.listener.borrow() {
            listener(session.is_some());
        }
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_choice(session.map_or(-1, |session| session.choice));
            page.set_left(session.and_then(|session| session.minutes_left(now)).unwrap_or(-1));
            let until = session.filter(|session| session.choice == CHOSEN);
            let until = until.and_then(|session| session.time_of_day(local_offset));
            page.set_until(until.unwrap_or_default().into());
            page.set_low(self.low.get().try_into().unwrap_or(i32::MAX));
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
    /// A moment of the wall clock, because the computer can sleep in between.
    end: Option<SystemTime>,
}

impl Session {
    fn new(choice: i32, now: SystemTime) -> Self {
        let minutes = usize::try_from(choice).ok().and_then(|index| MINUTES.get(index));
        Self { choice, end: minutes.map(|minutes| now + *minutes * MINUTE) }
    }

    /// Begins with the first full or half hour after the running end, or after an hour.
    fn chosen(running: Option<SystemTime>, now: SystemTime, offset: Offset) -> Self {
        let end = running.unwrap_or(now + 60 * MINUTE);
        Self { choice: CHOSEN, end: Some(end) }.with_time(30, now, offset)
    }

    /// Moves the time left to the next multiple of `step` minutes, back if it is negative.
    fn with_length(self, step: i32, now: SystemTime) -> Self {
        self.moved(step, |step| {
            let length = next_multiple(self.minutes_left(now)?.into(), step);
            let length = u32::try_from(length).ok().filter(|length| *length >= SHORTEST)?;
            (length <= LONGEST).then(|| now + length * MINUTE)
        })
    }

    /// Moves the time of day at the end in the same way.
    fn with_time(self, step: i32, now: SystemTime, offset: Offset) -> Self {
        self.moved(step, |step| {
            let (minute, zone) = local_minute(self.end?, offset);
            let seconds = next_multiple(minute, step) * 60 - zone;
            let end = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds.try_into().ok()?);
            let left = end.duration_since(now).ok()?;
            (left >= MINUTE && left <= LONGEST * MINUTE).then_some(end)
        })
    }

    /// Where a large step would go too far, a small one may still fit.
    fn moved(self, step: i32, end: impl Fn(i64) -> Option<SystemTime>) -> Self {
        let small = step.signum() * SMALL_STEP;
        Self { end: end(step.into()).or_else(|| end(small.into())).or(self.end), ..self }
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
    fn it_tells_about_its_own_end_and_not_about_a_stop_by_hand() {
        if !nimb_controls::awake::support().is_available() {
            return;
        }
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let (panel, rest) = (Panel::new().unwrap(), Rest::new().unwrap());
        let awake = Awake::new(&panel, &rest);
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
        awake.run(Session { choice: 1, end: Some(SystemTime::now()) });
        awake.check();
        awake.check();
        assert_eq!((told.get(), rest.get_awake()), (1, false));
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
