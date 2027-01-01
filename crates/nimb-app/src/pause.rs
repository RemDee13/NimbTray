//! Silence for a time: of the notifications, and of the history of the clipboard.
//!
//! The user begins a pause and it ends by itself. The quiet hours of the notifications are the same
//! silence on a schedule, so whoever has to be silent asks here about both. There is one alarm at
//! the next moment when something changes, and none when nothing will. The minutes that are left
//! are refreshed only while the menu is open.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, SystemTime},
};

use nimb_controls::alarm::Alarm;
use nimb_core::notice::Notices as Choices;
use nimb_limits::usage::local_offset;
use nimb_ui::{Panel, PauseKind, PauseState, Pauses as Page, Rest};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{
    awake::{LATE, Offset, Session, minute_of_day, parse_time},
    kept::Kept,
    modules::{report, tell},
};

/// The end of a skipped night, in seconds since 1970.
const SKIPPED: &str = "quiet-hours";
/// The clocks may be changed during the night, and then its end moves by an hour. The next one is
/// about a day away.
const SAME_NIGHT: Duration = Duration::from_secs(3 * 60 * 60);
/// No night that was skipped ends later than this.
const LONGEST_NIGHT: Duration = Duration::from_secs(25 * 60 * 60);

type Listener = Rc<dyn Fn()>;

/// Both of them, and the presses that belong to them.
pub struct Pauses {
    pub notices: Rc<Pause>,
    pub clipboard: Rc<Pause>,
}

impl Pauses {
    /// What was going on when the app ended goes on, unless its time is over by now.
    pub fn new(panel: &Panel, rest: &Rest, folder: Option<PathBuf>) -> Self {
        let this = Self {
            notices: Pause::new(panel, Some(rest), PauseKind::Notices, folder.clone()),
            clipboard: Pause::new(panel, Some(rest), PauseKind::Clipboard, folder),
        };
        let page = panel.global::<Page>();
        let now = SystemTime::now;
        let find = this.find();
        page.on_pick(move |kind, choice| {
            find(kind, &|pause| pause.run(Session::new(choice, now())));
        });
        let find = this.find();
        page.on_pick_length(move |kind, minutes| {
            find(kind, &|pause| {
                if let Some(session) = Session::lasting(minutes, now()) {
                    pause.run(session);
                }
            });
        });
        let find = this.find();
        page.on_pick_until(move |kind, text| {
            let Some(minute) = parse_time(&text) else { return false };
            find(kind, &|pause| pause.run(Session::until(minute, now(), local_offset)));
            true
        });
        let find = this.find();
        page.on_stop(move |kind| find(kind, &|pause| pause.stop()));
        let find = this.find();
        page.on_outdated(move |kind| {
            find(kind, &|pause| {
                // It rings only once, perhaps a moment too early.
                pause.alarm.take();
                pause.check();
            });
        });
        let weak = panel.as_weak();
        rest.global::<Page>().on_stop(move |kind| {
            if let Some(panel) = weak.upgrade() {
                panel.global::<Page>().invoke_stop(kind);
            }
        });
        this
    }

    fn find(&self) -> impl Fn(PauseKind, &dyn Fn(&Rc<Pause>)) + 'static {
        let (notices, clipboard) = (Rc::downgrade(&self.notices), Rc::downgrade(&self.clipboard));
        move |kind, action| {
            let pause = match kind {
                PauseKind::Notices => notices.upgrade(),
                PauseKind::Clipboard => clipboard.upgrade(),
            };
            if let Some(pause) = pause {
                action(&pause);
            }
        }
    }

    /// Somebody looks at the minutes that are left.
    pub fn set_watched(&self, watched: bool) {
        for pause in [&self.notices, &self.clipboard] {
            pause.watched.set(watched);
            pause.check();
        }
    }
}

pub struct Pause {
    kind: PauseKind,
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    kept: Kept,
    /// What the user has begun.
    session: Cell<Option<Session>>,
    /// Only the notifications have them.
    hours: Option<Hours>,
    /// Rings when something begins or ends.
    alarm: RefCell<Option<(SystemTime, Alarm)>>,
    /// What the listeners know.
    quiet: Cell<bool>,
    watched: Cell<bool>,
    refresh: Timer,
    listeners: RefCell<Vec<Listener>>,
}

impl Pause {
    pub fn new(
        panel: &Panel,
        rest: Option<&Rest>,
        kind: PauseKind,
        folder: Option<PathBuf>,
    ) -> Rc<Self> {
        let name = match kind {
            PauseKind::Notices => "pause-notices",
            PauseKind::Clipboard => "pause-clipboard",
        };
        let this = Rc::new(Self {
            kind,
            panel: panel.as_weak(),
            rest: rest.map(ComponentHandle::as_weak).unwrap_or_default(),
            kept: Kept::new(folder.clone(), name),
            session: Cell::default(),
            hours: (kind == PauseKind::Notices).then(|| Hours::new(folder)),
            alarm: RefCell::default(),
            quiet: Cell::default(),
            watched: Cell::default(),
            refresh: Timer::default(),
            listeners: RefCell::default(),
        });
        let now = SystemTime::now();
        this.session.set(this.kept.read().and_then(|line| Session::parse(&line, now)));
        this.check();
        this
    }

    /// Tells when the silence begins or ends, for whatever reason.
    pub fn on_change(&self, listener: impl Fn() + 'static) {
        self.listeners.borrow_mut().push(Rc::new(listener));
    }

    /// Whether the user wants silence now.
    pub fn is_quiet(&self) -> bool {
        self.is_quiet_at(SystemTime::now())
    }

    fn is_quiet_at(&self, now: SystemTime) -> bool {
        self.session.get().is_some_and(|session| !session.is_over(now))
            || self.hours_end(now).is_some()
    }

    fn hours_end(&self, now: SystemTime) -> Option<SystemTime> {
        self.hours.as_ref()?.end(now, local_offset)
    }

    /// When all of it is over. Nobody knows that of a pause without an end.
    fn end(&self, now: SystemTime) -> Option<SystemTime> {
        let hours = self.hours_end(now);
        match self.session.get() {
            Some(session) => session.end.max(session.end.and(hours)),
            None => hours,
        }
    }

    /// The silence on a schedule.
    pub fn set_hours(self: &Rc<Self>, choices: &Choices) {
        if let Some(hours) = &self.hours {
            hours.apply(choices);
            self.check();
        }
    }

    pub fn run(self: &Rc<Self>, session: Session) {
        self.session.set(Some(session));
        self.check();
    }

    /// What it was about is off, so nobody would know why there is silence later.
    pub fn forget(self: &Rc<Self>) {
        if self.session.take().is_some() {
            self.check();
        }
    }

    /// Ends the pause, and the quiet hours for this time.
    pub fn stop(self: &Rc<Self>) {
        self.session.set(None);
        if let Some(hours) = &self.hours {
            hours.skip(SystemTime::now(), local_offset);
        }
        self.check();
    }

    fn check(self: &Rc<Self>) {
        self.check_at(SystemTime::now());
    }

    fn check_at(self: &Rc<Self>, now: SystemTime) {
        if self.session.get().is_some_and(|session| session.is_over(now)) {
            self.session.set(None);
        }
        if let Some(hours) = &self.hours {
            hours.clean_up(now);
        }
        self.follow_clock(now);
        self.kept.write(self.session.get().map(|session| session.written()));
        self.show(now);
        let quiet = self.is_quiet_at(now);
        if self.quiet.replace(quiet) != quiet {
            let listeners = self.listeners.borrow().clone();
            listeners.iter().for_each(|listener| listener());
        }
    }

    /// Waits for the next moment when something begins or ends.
    fn follow_clock(&self, now: SystemTime) {
        let end = self.session.get().and_then(|session| session.end);
        let hours = self.hours.as_ref().and_then(|hours| hours.next(now, local_offset));
        let next = end.into_iter().chain(hours).min();
        if next == self.alarm.borrow().as_ref().map(|(at, _)| *at) {
            return;
        }
        let alarm = next.map(|at| {
            let (panel, kind) = (self.panel.clone(), self.kind);
            let alarm = Alarm::new(at, move || {
                // Fails only when the event loop has ended.
                let _ = panel.upgrade_in_event_loop(move |panel| {
                    panel.global::<Page>().invoke_outdated(kind);
                });
            });
            report("wait for the end of a pause", alarm).map(|alarm| (at, alarm))
        });
        let failed = matches!(alarm, Some(None));
        self.alarm.replace(alarm.flatten());
        // Nobody would end it.
        if failed && end.is_some() {
            self.session.set(None);
        }
    }

    /// What goes on, as if all of it was one pause.
    fn whole(&self, now: SystemTime) -> Session {
        let session = self.session.get();
        Session {
            choice: session.map_or(-1, |session| session.choice),
            length: session.map_or(0, |session| session.length),
            end: self.end(now),
        }
    }

    fn state(&self, now: SystemTime) -> PauseState {
        let (on, whole) = (self.session.get().is_some(), self.whole(now));
        PauseState {
            on,
            scheduled: !on && whole.end.is_some(),
            choice: whole.choice,
            length: whole.length,
            left: whole.minutes_left(now).unwrap_or(-1),
            until: whole.time_of_day(local_offset).unwrap_or_default().into(),
        }
    }

    fn show(self: &Rc<Self>, now: SystemTime) {
        let state = self.state(now);
        let put = |page: &Page| match self.kind {
            PauseKind::Notices => page.set_notices(state.clone()),
            PauseKind::Clipboard => page.set_clipboard(state.clone()),
        };
        if let Some(rest) = self.rest.upgrade() {
            put(&rest.global());
        }
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            let before = match self.kind {
                PauseKind::Notices => page.get_notices(),
                PauseKind::Clipboard => page.get_clipboard(),
            };
            if before != state {
                put(&page);
                tell(&panel);
            }
        }
        let next = self.whole(now).next_minute(now).filter(|_| self.watched.get());
        let Some(next) = next else { return self.refresh.stop() };
        let weak = Rc::downgrade(self);
        self.refresh.start(TimerMode::SingleShot, next + LATE, move || {
            if let Some(this) = weak.upgrade() {
                this.check();
            }
        });
    }
}

/// The quiet hours, and the night that the user has skipped.
struct Hours {
    /// Not known before the settings are read.
    rules: RefCell<Option<Choices>>,
    /// The end of that night.
    skipped: Cell<Option<SystemTime>>,
    kept: Kept,
}

impl Hours {
    fn new(folder: Option<PathBuf>) -> Self {
        let kept = Kept::new(folder, SKIPPED);
        let seconds = kept.read().and_then(|line| line.parse().ok()).map(Duration::from_secs);
        let end = seconds.and_then(|seconds| SystemTime::UNIX_EPOCH.checked_add(seconds));
        let fits = |end: &SystemTime| *end < SystemTime::now() + LONGEST_NIGHT;
        Self { rules: RefCell::default(), skipped: Cell::new(end.filter(fits)), kept }
    }

    fn apply(&self, choices: &Choices) {
        let hours = |choices: &Choices| (choices.quiet_hours, choices.quiet_from, choices.quiet_to);
        let before = self.rules.replace(Some(choices.clone()));
        // Whoever sets other times means them, tonight as well.
        if before.is_some_and(|before| hours(&before) != hours(choices)) {
            self.skipped.set(None);
        }
    }

    /// When the hours that run now are over.
    fn end(&self, now: SystemTime, offset: Offset) -> Option<SystemTime> {
        let skipped = |end: &SystemTime| {
            self.skipped.get().is_some_and(|skipped| *end < skipped + SAME_NIGHT)
        };
        self.scheduled_end(now, offset).filter(|end| !skipped(end))
    }

    fn scheduled_end(&self, now: SystemTime, offset: Offset) -> Option<SystemTime> {
        let left = self.rules.borrow().as_ref()?.quiet_for(minute(now, offset)?)?;
        Some(full_minutes_later(now, left))
    }

    /// When they begin or end the next time.
    fn next(&self, now: SystemTime, offset: Offset) -> Option<SystemTime> {
        let left = self.rules.borrow().as_ref()?.quiet_changes_in(minute(now, offset)?)?;
        Some(full_minutes_later(now, left))
    }

    /// Ends the ones that run now. The next ones come as usual.
    fn skip(&self, now: SystemTime, offset: Offset) {
        if let Some(end) = self.end(now, offset) {
            self.skipped.set(Some(end));
        }
    }

    /// Forgets the skipped night when it is over.
    fn clean_up(&self, now: SystemTime) {
        self.skipped.set(self.skipped.get().filter(|end| now < *end + SAME_NIGHT));
        let since = |end: SystemTime| end.duration_since(SystemTime::UNIX_EPOCH).ok();
        let seconds = self.skipped.get().and_then(since);
        self.kept.write(seconds.map(|seconds| seconds.as_secs().to_string()));
    }
}

fn minute(now: SystemTime, offset: Offset) -> Option<u16> {
    minute_of_day(now, offset).try_into().ok()
}

/// The clock on the wall changes then for the last time, however far the present minute is.
fn full_minutes_later(now: SystemTime, minutes: u16) -> SystemTime {
    let seconds = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs((seconds / 60 + u64::from(minutes)) * 60)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;

    use nimb_core::notice::Clock;

    use super::*;
    use crate::{awake::MINUTE, notices::testing::TestPlatform};

    const UTC: Offset = |_| 0;
    const DAY: u64 = 24 * 60;

    /// A minute of a day long ago.
    fn at(minute: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs((1000 * DAY + minute) * 60)
    }

    fn clock(minute: u16) -> Clock {
        Clock::new(minute % Clock::DAY).unwrap()
    }

    fn night(from: u16, to: u16) -> Choices {
        Choices {
            quiet_hours: true,
            quiet_from: clock(from * 60),
            quiet_to: clock(to * 60),
            ..Choices::default()
        }
    }

    fn panel() -> Panel {
        // Another test on this thread may have done it already.
        let _ = slint::platform::set_platform(Box::new(TestPlatform));
        Panel::new().unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("nimbtray-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_quiet_hours_end_with_the_minute_and_not_later() {
        let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        // 18:48:41 with one minute left is 18:49:00.
        assert_eq!(full_minutes_later(at(67_721), 1), at(67_740));
        assert_eq!(full_minutes_later(at(67_680), 1), at(67_740));
        assert_eq!(full_minutes_later(at(67_721), 540), at(67_680 + 540 * 60));
    }

    #[test]
    fn only_one_night_is_skipped() {
        let hours = Hours::new(None);
        assert_eq!(hours.next(at(0), UTC), None, "the settings are not known yet");
        hours.apply(&night(23, 8));
        let (evening, midnight, morning) = (at(22 * 60), at(DAY), at(DAY + 8 * 60));
        assert_eq!(hours.end(evening, UTC), None);
        assert_eq!(hours.next(evening, UTC), Some(at(23 * 60)));
        hours.skip(evening, UTC);
        assert_eq!(hours.end(midnight, UTC), Some(morning), "they have not begun before");
        assert_eq!(hours.next(midnight, UTC), Some(morning));

        hours.skip(midnight, UTC);
        for minute in [DAY, DAY + 1, DAY + 8 * 60 - 1] {
            hours.clean_up(at(minute));
            assert_eq!(hours.end(at(minute), UTC), None);
        }
        let next = at(2 * DAY);
        assert_eq!(hours.end(next, UTC), Some(at(2 * DAY + 8 * 60)), "the next night is quiet");
        hours.clean_up(next);
        assert_eq!(hours.skipped.get(), None);
    }

    #[test]
    fn other_times_count_at_once() {
        let hours = Hours::new(None);
        hours.apply(&night(23, 8));
        hours.skip(at(0), UTC);
        hours.apply(&Choices { sound: false, ..night(23, 8) });
        assert_eq!(hours.end(at(0), UTC), None, "that has nothing to do with the night");
        hours.apply(&night(23, 9));
        assert_eq!(hours.end(at(0), UTC), Some(at(9 * 60)));
        hours.apply(&Choices::default());
        assert_eq!((hours.end(at(0), UTC), hours.next(at(0), UTC)), (None, None));
    }

    #[test]
    fn a_pause_ends_by_itself_and_tells_once() {
        let panel = panel();
        let pause = Pause::new(&panel, None, PauseKind::Notices, None);
        let told = Rc::new(Cell::new(0));
        let count = told.clone();
        pause.on_change(move || count.set(count.get() + 1));
        assert!(!pause.is_quiet());
        let now = SystemTime::now();
        pause.run(Session::new(0, now));
        assert!(pause.is_quiet());
        let state = panel.global::<Page>().get_notices();
        assert!(state.on && !state.scheduled && !state.until.is_empty());
        assert_eq!((state.choice, state.left, state.length), (0, 30, 30));
        // Another length is the same silence.
        pause.run(Session::lasting(45, now).unwrap());
        assert_eq!(told.get(), 1);
        pause.check_at(now + 44 * MINUTE);
        assert_eq!(panel.global::<Page>().get_notices().left, 1);
        pause.check_at(now + 45 * MINUTE);
        assert!(!pause.is_quiet());
        assert_eq!(told.get(), 2);
        assert_eq!(panel.global::<Page>().get_notices().choice, -1);
        assert!(pause.alarm.borrow().is_none(), "nothing waits any more");
        assert!(!pause.refresh.running());
    }

    #[test]
    fn the_later_end_counts_and_one_press_ends_both() {
        let panel = panel();
        let pause = Pause::new(&panel, None, PauseKind::Notices, None);
        let now = SystemTime::now();
        // Hours that began a while ago and go on for much longer than half an hour.
        let minute = u16::try_from(minute_of_day(now, local_offset)).unwrap();
        let hours = Choices {
            quiet_hours: true,
            quiet_from: clock(minute + 1440 - 60),
            quiet_to: clock(minute + 300),
            ..Choices::default()
        };
        pause.set_hours(&hours);
        let state = panel.global::<Page>().get_notices();
        assert!(state.scheduled && !state.on && pause.is_quiet());
        let until = state.until;
        pause.run(Session::new(0, now));
        let state = panel.global::<Page>().get_notices();
        assert!(state.on && !state.scheduled);
        assert_eq!(state.until, until, "it is not over in half an hour");
        pause.run(Session::new(crate::awake::ENDLESS, now));
        let state = panel.global::<Page>().get_notices();
        assert_eq!((state.left, state.until.as_str()), (-1, ""));
        pause.stop();
        assert!(!pause.is_quiet());
        assert_eq!(
            panel.global::<Page>().get_notices(),
            PauseState { choice: -1, left: -1, ..PauseState::default() }
        );
    }

    #[test]
    fn it_goes_on_after_a_restart() {
        let (panel, folder) = (panel(), folder("pause"));
        let start = |kind| Pause::new(&panel, None, kind, Some(folder.clone()));
        let pause = start(PauseKind::Clipboard);
        pause.run(Session::new(1, SystemTime::now()));
        drop(pause);
        assert!(!start(PauseKind::Notices).is_quiet(), "the other one is not meant");
        let pause = start(PauseKind::Clipboard);
        assert!(pause.is_quiet());
        pause.stop();
        drop(pause);
        assert!(!start(PauseKind::Clipboard).is_quiet());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0, "nothing is left behind");

        // Its time is over by now.
        let long_ago = Session::new(0, SystemTime::now() - 31 * MINUTE).written();
        fs::write(folder.join("pause-clipboard"), long_ago).unwrap();
        assert!(!start(PauseKind::Clipboard).is_quiet());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);

        // And the same for the night that was skipped.
        let pause = start(PauseKind::Notices);
        let minute = u16::try_from(minute_of_day(SystemTime::now(), local_offset)).unwrap();
        let hours = Choices {
            quiet_hours: true,
            quiet_from: clock(minute + 1440 - 60),
            quiet_to: clock(minute + 300),
            ..Choices::default()
        };
        pause.set_hours(&hours);
        assert!(pause.is_quiet());
        pause.stop();
        drop(pause);
        let pause = start(PauseKind::Notices);
        pause.set_hours(&hours);
        assert!(!pause.is_quiet());
        fs::remove_dir_all(folder).unwrap();
    }
}
