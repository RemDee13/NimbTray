//! A countdown with a sound at its end.
//!
//! While it runs, it is a moment of the wall clock and one alarm of the system, so nothing ticks
//! while the panel is closed. The digits are refreshed once a second only while the home page is
//! in front.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, SystemTime},
};

use nimb_controls::{alarm::Alarm, sound};
use nimb_core::settings::TimerSettings;
use nimb_ui::{Countdown as Page, CountdownPhase as Phase, Panel};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{awake::next_multiple, modules::report};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
/// In minutes.
const SHORTEST: u32 = 1;
const LONGEST: u32 = 8 * 60;
/// How long a finished countdown waits for somebody to see it.
const KEPT: Duration = Duration::from_secs(10 * 60);
/// The alarm may ring a moment early, and it rings only once.
const EARLY: Duration = Duration::from_millis(250);
/// Shows the new second a little late instead of the old one a moment too early.
const LATE: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    /// Until a moment of the wall clock, because the computer can sleep in between.
    Running {
        end: SystemTime,
    },
    Paused {
        left: Duration,
    },
    /// It ended at this moment, and nobody has seen it yet.
    Finished {
        at: SystemTime,
    },
}

impl State {
    fn started(minutes: u32, now: SystemTime) -> Self {
        Self::Running { end: now + minutes * MINUTE }
    }

    /// Pauses or goes on, if there is something to pause.
    fn toggled(self, now: SystemTime) -> Option<Self> {
        match self {
            Self::Running { .. } => Some(Self::Paused { left: self.left(now) }),
            Self::Paused { left } => Some(Self::Running { end: now + left }),
            Self::Idle | Self::Finished { .. } => None,
        }
    }

    fn with_minute(self, now: SystemTime) -> Self {
        let longest = LONGEST * MINUTE;
        match self {
            Self::Running { end } => Self::Running { end: (end + MINUTE).min(now + longest) },
            Self::Paused { left } => Self::Paused { left: (left + MINUTE).min(longest) },
            other => other,
        }
    }

    fn seen(self) -> Self {
        if matches!(self, Self::Finished { .. }) { Self::Idle } else { self }
    }

    /// What has become of it by itself.
    fn after(self, now: SystemTime) -> Self {
        match self {
            // Counted from now, because the computer may have slept long past the end.
            Self::Running { end } if end <= now + EARLY => Self::Finished { at: now },
            Self::Finished { at } if at + KEPT <= now + EARLY => Self::Idle,
            other => other,
        }
    }

    /// When it becomes something else by itself.
    fn next_change(self) -> Option<SystemTime> {
        match self {
            Self::Running { end } => Some(end),
            Self::Finished { at } => Some(at + KEPT),
            Self::Idle | Self::Paused { .. } => None,
        }
    }

    fn left(self, now: SystemTime) -> Duration {
        match self {
            Self::Running { end } => end.duration_since(now).unwrap_or_default(),
            Self::Paused { left } => left,
            Self::Idle | Self::Finished { .. } => Duration::ZERO,
        }
    }

    /// Rounded up, so it starts with the whole time, and 0 is the end.
    pub fn seconds_left(self, now: SystemTime) -> i32 {
        let seconds = self.left(now).as_nanos().div_ceil(SECOND.as_nanos());
        seconds.try_into().unwrap_or(i32::MAX)
    }

    /// Until another number of seconds is left.
    pub fn next_second(self, now: SystemTime) -> Option<Duration> {
        let running = matches!(self, Self::Running { .. });
        let part = Duration::from_nanos(self.left(now).subsec_nanos().into());
        running.then_some(if part.is_zero() { SECOND } else { part })
    }
}

type Listener<T> = RefCell<Option<Rc<dyn Fn(T)>>>;

pub struct Countdown {
    panel: slint::Weak<Panel>,
    state: Cell<State>,
    /// Minutes that the user has set. The fixed lengths do not change them.
    length: Cell<u32>,
    choices: Cell<TimerSettings>,
    /// Rings when the state changes by itself.
    alarm: RefCell<Option<Alarm>>,
    /// The home page is in front.
    shown: Cell<bool>,
    refresh: Timer,
    changed: Listener<State>,
    ended: Listener<()>,
}

impl Countdown {
    pub fn new(panel: &Panel) -> Rc<Self> {
        let choices = TimerSettings::default();
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            state: Cell::default(),
            length: Cell::new(choices.last_length),
            choices: Cell::new(choices),
            alarm: RefCell::default(),
            shown: Cell::new(false),
            refresh: Timer::default(),
            changed: RefCell::default(),
            ended: RefCell::default(),
        });
        let page = panel.global::<Page>();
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
        let on = |action: fn(&Rc<Self>, i32)| {
            let weak = Rc::downgrade(&this);
            move |number| {
                if let Some(this) = weak.upgrade() {
                    action(&this, number);
                }
            }
        };
        page.on_start(on(|this, minutes| this.start(minutes.try_into().unwrap_or(SHORTEST))));
        page.on_change_length(on(|this, step| {
            this.length.set(with_step(this.length.get(), step));
            this.show();
        }));
        this
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, choices: &TimerSettings) {
        let Some(panel) = self.panel.upgrade() else { return };
        panel.global::<Page>().set_enabled(enabled);
        // Another change of the settings must not undo steps that were not started yet.
        if self.choices.replace(*choices).last_length != choices.last_length {
            self.length.set(choices.last_length.clamp(SHORTEST, LONGEST));
        }
        if !enabled {
            self.stop();
        }
        self.show();
    }

    /// The home page has come to the front, or it is gone and a finished countdown was seen.
    pub fn set_shown(self: &Rc<Self>, shown: bool) {
        if self.shown.replace(shown) && !shown {
            self.set(self.state().seen());
        }
        self.check();
    }

    pub fn state(&self) -> State {
        self.state.get()
    }

    /// Calls back after every change of the state, but not every second. There is one listener.
    pub fn on_change(&self, listener: impl Fn(State) + 'static) {
        self.changed.replace(Some(Rc::new(listener)));
    }

    /// Calls back when the time is up. There is one listener.
    #[allow(dead_code, reason = "for the notification")]
    pub fn on_end(&self, listener: impl Fn(()) + 'static) {
        self.ended.replace(Some(Rc::new(listener)));
    }

    /// Starts with the user's own length, pauses or goes on.
    pub fn toggle(self: &Rc<Self>) {
        // The end may have come a moment ago.
        self.check();
        if let Some(state) = self.state().toggled(SystemTime::now()) {
            self.set(state);
            return;
        }
        let minutes = self.length.get();
        self.start(minutes);
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().invoke_remember(minutes.try_into().unwrap_or(i32::MAX));
        }
    }

    /// Ends it without a sound. Also for a finished one that was seen.
    pub fn stop(self: &Rc<Self>) {
        self.set(State::Idle);
    }

    fn start(self: &Rc<Self>, minutes: u32) {
        self.set(State::started(minutes.clamp(SHORTEST, LONGEST), SystemTime::now()));
    }

    fn check(self: &Rc<Self>) {
        self.set(self.state().after(SystemTime::now()));
    }

    fn set(self: &Rc<Self>, mut state: State) {
        let before = self.state();
        if state != before {
            let alarm = state.next_change().map(|at| Alarm::new(at, self.outdated()));
            let alarm = alarm.and_then(|alarm| report("set an alarm", alarm));
            // Better no countdown than one that never ends.
            if alarm.is_none() && matches!(state, State::Running { .. }) {
                state = State::Idle;
            }
            self.alarm.replace(alarm);
            self.state.set(state);
        }
        self.show();
        if state == before {
            return;
        }
        let changed = self.changed.borrow().clone();
        if let Some(changed) = changed {
            changed(state);
        }
        if matches!(state, State::Finished { .. }) {
            if self.choices.get().sound {
                report("play a sound", sound::play());
            }
            let ended = self.ended.borrow().clone();
            if let Some(ended) = ended {
                ended(());
            }
        }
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
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_phase(match state {
                State::Idle => Phase::Idle,
                State::Running { .. } => Phase::Running,
                State::Paused { .. } => Phase::Paused,
                State::Finished { .. } => Phase::Finished,
            });
            page.set_left(state.seconds_left(now));
            page.set_length(self.length.get().try_into().unwrap_or(i32::MAX));
        }
        let Some(next) = state.next_second(now).filter(|_| self.shown.get()) else {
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

/// The next multiple of `step` minutes, or the one before if it is negative.
fn with_step(minutes: u32, step: i32) -> u32 {
    let next = next_multiple(minutes.into(), step.into());
    let next = next.clamp(SHORTEST.into(), LONGEST.into());
    next.try_into().unwrap_or(minutes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    fn later(milliseconds: u64) -> SystemTime {
        now() + Duration::from_millis(milliseconds)
    }

    #[test]
    fn a_pause_takes_nothing_away() {
        let running = State::started(25, now());
        assert_eq!(running, State::Running { end: now() + 25 * MINUTE });
        let paused = running.toggled(later(60_400)).unwrap();
        assert_eq!(paused, State::Paused { left: 24 * MINUTE - Duration::from_millis(400) });
        let again = paused.toggled(later(3_600_400));
        assert_eq!(again, Some(State::Running { end: later(3_600_000) + 24 * MINUTE }));
        for nothing in [State::Idle, State::Finished { at: now() }] {
            assert_eq!(nothing.toggled(now()), None);
        }
    }

    #[test]
    fn a_minute_can_be_added_while_there_is_time_left() {
        let running = State::started(5, now());
        assert_eq!(running.with_minute(later(100)), State::started(6, now()));
        let paused = State::Paused { left: MINUTE };
        assert_eq!(paused.with_minute(now()), State::Paused { left: 2 * MINUTE });
        assert_eq!(State::Idle.with_minute(now()), State::Idle);
        let finished = State::Finished { at: now() };
        assert_eq!(finished.with_minute(now()), finished);
        let longest = State::started(LONGEST, now());
        assert_eq!(longest.with_minute(now()), longest);
        let longest = State::Paused { left: LONGEST * MINUTE };
        assert_eq!(longest.with_minute(now()), longest);
    }

    #[test]
    fn it_finishes_once_and_is_forgotten_after_a_while() {
        let running = State::started(1, now());
        assert_eq!(running.next_change(), Some(later(60_000)));
        assert_eq!(running.after(later(59_000)), running);
        // A little early is close enough, because the alarm rings only once.
        let finished = running.after(later(59_990));
        assert_eq!(finished, State::Finished { at: later(59_990) });
        assert_eq!(finished.after(later(60_050)), finished);
        assert_eq!(finished.next_change(), Some(later(659_990)));
        assert_eq!(finished.after(later(600_000)), finished);
        assert_eq!(finished.after(later(659_990)), State::Idle);
        assert_eq!((finished.seen(), running.seen()), (State::Idle, running));
    }

    #[test]
    fn it_waits_to_be_seen_even_if_the_computer_slept_past_the_end() {
        let morning = now() + 9 * 60 * MINUTE;
        let finished = State::started(1, now()).after(morning);
        assert_eq!(finished, State::Finished { at: morning });
        assert_eq!(finished.after(morning + 5 * MINUTE), finished);
        // A pause does not end by itself.
        let paused = State::Paused { left: MINUTE };
        assert_eq!((paused.after(morning), paused.next_change()), (paused, None));
    }

    #[test]
    fn the_seconds_are_rounded_up() {
        let state = State::started(1, now());
        let left = |milliseconds| state.seconds_left(later(milliseconds));
        assert_eq!((left(0), left(1), left(999), left(1000)), (60, 60, 60, 59));
        assert_eq!((left(59_001), left(60_000), left(70_000)), (1, 0, 0));
        let paused = State::Paused { left: Duration::from_millis(59_001) };
        assert_eq!((paused.seconds_left(now()), State::Idle.seconds_left(now())), (60, 0));
    }

    #[test]
    fn the_digits_are_refreshed_when_they_change() {
        let state = State::started(1, now());
        let mut time = later(300);
        for seconds in (0..60).rev() {
            time += state.next_second(time).unwrap();
            assert_eq!(state.seconds_left(time), seconds);
        }
        assert_eq!(state.next_second(later(300)), Some(Duration::from_millis(700)));
        for still in [State::Idle, State::Paused { left: MINUTE }, State::Finished { at: now() }] {
            assert_eq!(still.next_second(now()), None);
        }
    }

    #[test]
    fn a_length_moves_in_steps_and_stays_in_range() {
        assert_eq!((with_step(25, 1), with_step(25, -1)), (26, 24));
        assert_eq!((with_step(26, 5), with_step(26, -5)), (30, 25));
        assert_eq!((with_step(1, -1), with_step(3, -5)), (1, 1));
        assert_eq!((with_step(LONGEST, 1), with_step(478, 5)), (LONGEST, LONGEST));
    }
}
