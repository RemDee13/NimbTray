//! The cards with AI plan limits.
//!
//! Services are asked while the panel is open. A closed panel has no timer. It asks only after an AI
//! tool has finished some work, and only for the alert about a limit.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use nimb_clipboard::{Board, Content, paste};
use nimb_core::{bar::Plan, settings::Limits as Choices};
use nimb_limits::{
    Ask, Forecast, Limits as Reader, Options, Problem, Reading, Service, Source, Status, Window,
};
use nimb_ui::{
    LimitWindow, Limits as Page, LimitsLine, LimitsProblem, Panel, ServiceBrief, ServiceCard,
    ServiceKind,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode};

use crate::modules::{report, tell};

/// A program of up to 200 MB is not started more often than this while the panel is closed.
pub const AFTER_WORK: Duration = Duration::from_secs(15 * 60);
/// The pointer often crosses the top edge by accident, and that must not start any program.
const FIRST_LOOK: Duration = Duration::from_millis(500);
/// Ages and times are shown in minutes.
const REFRESH: Duration = Duration::from_secs(30);
/// The home page has no room for the age of a reading, so older ones are left out there.
const BRIEF_FOR: Duration = Duration::from_secs(60 * 60);
const COPIED_FOR: Duration = Duration::from_millis(1200);

pub struct Limits {
    panel: slint::Weak<Panel>,
    board: Board,
    reader: RefCell<Option<Reader>>,
    open: Cell<bool>,
    /// The percentage of a limit from which on it runs out, for the row in the menu and for the
    /// notification.
    almost_used: Cell<u32>,
    refresh: Timer,
    copied: Timer,
}

impl Limits {
    pub fn new(panel: &Panel, board: Board) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            board,
            reader: RefCell::default(),
            open: Cell::new(false),
            almost_used: Cell::new(100),
            refresh: Timer::default(),
            copied: Timer::default(),
        });
        let page = panel.global::<Page>();
        let weak = Rc::downgrade(&this);
        page.on_refresh(move || {
            if let Some(this) = weak.upgrade()
                && let Some(reader) = &*this.reader.borrow()
            {
                reader.ask(Ask::Now);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_copy_command(move |index| {
            if let Some(this) = weak.upgrade() {
                this.copy_command(index);
            }
        });
        this
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, choices: &Choices) {
        let Some(panel) = self.panel.upgrade() else { return };
        let options = enabled.then(|| options(choices));
        let changed = self.reader.borrow().as_ref().map(Reader::options) != options.as_ref();
        if changed {
            // Dropping the old reader stops the program that it is waiting for.
            self.reader.take();
            self.reader.replace(options.map(|options| start(&panel, options)));
        }
        if let Some(reader) = &*self.reader.borrow() {
            // Apart from the options, because a new reader would have to ask everything again.
            reader.set_fresh_for(Duration::from_secs(u64::from(choices.refresh.max(1)) * 60));
        }
        let almost_used = 100 - choices.warn_below.min(100);
        self.almost_used.set(almost_used);
        let page = panel.global::<Page>();
        page.set_almost_used(almost_used as f32 / 100.0);
        page.set_enabled(enabled);
        if changed {
            self.show();
            self.follow();
        }
    }

    pub fn set_open(self: &Rc<Self>, open: bool) {
        if self.open.replace(open) == open {
            return;
        }
        if open {
            self.show();
        }
        self.follow();
    }

    /// Keeps the numbers fresh while somebody can see them.
    fn follow(self: &Rc<Self>) {
        if !self.open.get() || self.reader.borrow().is_none() {
            self.refresh.stop();
            return;
        }
        let weak = Rc::downgrade(self);
        self.refresh.start(TimerMode::SingleShot, FIRST_LOOK, move || {
            let Some(this) = weak.upgrade() else { return };
            this.look();
            let weak = weak.clone();
            this.refresh.start(TimerMode::Repeated, REFRESH, move || {
                if let Some(this) = weak.upgrade() {
                    this.look();
                }
            });
        });
    }

    /// The programs start here, and only for services whose last answer is old.
    pub fn look(&self) {
        self.show();
        if let Some(reader) = &*self.reader.borrow() {
            reader.ask(Ask::WhenOld);
        }
    }

    pub fn almost_used(&self) -> f64 {
        self.almost_used.get().into()
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// An AI tool has done something, so its numbers are different now.
    pub fn ask_after_work(&self, services: &[Service]) {
        let now = SystemTime::now();
        let old = |status: &Status| {
            let read_at = status.reading.as_ref().map(|reading| reading.read_at);
            let age = read_at.and_then(|read_at| now.duration_since(read_at).ok());
            services.contains(&status.service) && age.is_none_or(|age| age >= AFTER_WORK)
        };
        let old: Vec<_> = self
            .statuses()
            .iter()
            .filter(|status| old(status))
            .map(|status| status.service)
            .collect();
        if let Some(reader) = &*self.reader.borrow() {
            reader.ask_for(&old);
        }
    }

    pub fn statuses(&self) -> Vec<Status> {
        self.reader.borrow().as_ref().map(Reader::statuses).unwrap_or_default()
    }

    fn show(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        show(&panel, &self.statuses());
    }

    fn copy_command(&self, index: i32) {
        let command = self.reader.borrow().as_ref().and_then(|reader| {
            let statuses = reader.statuses();
            sign_in_command(statuses.get(usize::try_from(index).ok()?)?)
        });
        let Some(command) = command else { return };
        if report("copy the command", paste::put(&self.board, &Content::text(command))).is_none() {
            return;
        }
        let Some(panel) = self.panel.upgrade() else { return };
        panel.global::<Page>().set_copied(index);
        tell(&panel);
        let weak = self.panel.clone();
        self.copied.start(TimerMode::SingleShot, COPIED_FOR, move || {
            if let Some(panel) = weak.upgrade() {
                panel.global::<Page>().set_copied(-1);
                tell(&panel);
            }
        });
    }
}

fn start(panel: &Panel, options: Options) -> Reader {
    let panel = panel.as_weak();
    let latest = Arc::new(Mutex::new(Vec::new()));
    Reader::new(options, move |statuses| {
        *latest.lock().unwrap_or_else(PoisonError::into_inner) = statuses;
        let latest = latest.clone();
        // Fails only when the event loop has ended.
        let _ = panel.upgrade_in_event_loop(move |panel| {
            show(&panel, &latest.lock().unwrap_or_else(PoisonError::into_inner));
        });
    })
}

pub fn service(plan: Plan) -> Service {
    match plan {
        Plan::Claude => Service::Claude,
        Plan::ChatGpt => Service::ChatGpt,
        Plan::Gemini => Service::Gemini,
    }
}

/// The services that the user wants to see.
pub fn services(choices: &Choices) -> Vec<Service> {
    let wanted = |service: &Service| match service {
        Service::Claude => choices.claude,
        Service::ChatGpt => choices.chatgpt,
        Service::Gemini => choices.gemini,
    };
    Service::ALL.into_iter().filter(wanted).collect()
}

fn options(choices: &Choices) -> Options {
    let path = |text: &str| Some(PathBuf::from(text.trim())).filter(|path| path != Path::new(""));
    Options {
        services: services(choices),
        claude: path(&choices.claude_program),
        codex: path(&choices.codex_program),
        antigravity: path(&choices.antigravity_program),
    }
}

/// The text for a terminal. The user runs it, because a sign-in is never our business.
fn sign_in_command(status: &Status) -> Option<String> {
    let Some(Problem::SignedOut { program }) = &status.problem else { return None };
    let program = program.to_str()?;
    let plain = |c: char| c.is_alphanumeric() || "/._-:\\".contains(c);
    let program = match program {
        _ if program.chars().all(plain) => program.to_owned(),
        // One terminal takes a program in quotes for a text, and this works in both.
        _ if cfg!(windows) => format!("cmd /c \"{program}\""),
        _ => format!("'{}'", program.replace('\'', r"'\''")),
    };
    Some(match status.service {
        Service::Claude => format!("{program} auth login"),
        Service::ChatGpt => format!("{program} login"),
        Service::Gemini => program,
    })
}

fn show(panel: &Panel, statuses: &[Status]) {
    let now = SystemTime::now();
    let cards: Vec<_> = statuses.iter().map(|status| card(status, now)).collect();
    let briefs: Vec<_> = statuses.iter().filter_map(|status| brief(status, now)).collect();
    let page = panel.global::<Page>();
    page.set_cards(ModelRc::from(&*cards));
    page.set_briefs(ModelRc::from(&*briefs));
    page.invoke_updated();
    tell(panel);
}

/// The row in the menu under the icon. `percent` writes a used share as the user wants to see it.
///
/// A limit that runs out stands alone. A service with a problem is named only when there is nothing
/// to tell about the others, because somebody who never signs in to it would see nothing else.
pub fn line(
    cards: &[ServiceCard],
    briefs: &[ServiceBrief],
    almost_used: f32,
    percent: impl Fn(f32) -> SharedString,
) -> LimitsLine {
    let text = |brief: &ServiceBrief| format!("{} {}", name(brief.kind), percent(brief.used));
    let empty = LimitsLine { reset: -1, ..LimitsLine::default() };
    let urgent = briefs.iter().filter(|brief| brief.used >= almost_used);
    if let Some(brief) = urgent.max_by(|a, b| a.used.total_cmp(&b.used)) {
        let card = cards.iter().find(|card| card.kind == brief.kind);
        let windows = card.into_iter().flat_map(|card| card.windows.iter());
        let tightest = windows.filter(|window| window.current);
        let tightest = tightest.max_by(|a, b| a.used.total_cmp(&b.used));
        let reset = tightest.map_or(-1, |window| window.reset);
        return LimitsLine { text: text(brief).into(), urgent: true, reset, ..empty };
    }
    if !briefs.is_empty() {
        let text = briefs.iter().map(text).collect::<Vec<_>>().join(", ");
        return LimitsLine { text: text.into(), ..empty };
    }
    let reads = |card: &ServiceCard| card.busy && card.problem == LimitsProblem::None;
    // What the user can change comes first.
    let problem = [
        LimitsProblem::SignedOut,
        LimitsProblem::TooOld,
        LimitsProblem::Failed,
        LimitsProblem::NotInstalled,
    ]
    .into_iter()
    .find_map(|problem| cards.iter().position(|card| card.problem == problem));
    match problem.filter(|_| !cards.iter().any(reads)) {
        Some(index) => LimitsLine {
            problem: cards[index].problem,
            kind: cards[index].kind,
            card: index.try_into().unwrap_or_default(),
            ..empty
        },
        // An old answer without a problem is being replaced right now.
        None => LimitsLine { busy: !cards.is_empty(), ..empty },
    }
}

fn name(kind: ServiceKind) -> &'static str {
    match kind {
        ServiceKind::Claude => "Claude",
        ServiceKind::ChatGpt => "ChatGPT",
        ServiceKind::Gemini => "Gemini",
    }
}

fn card(status: &Status, now: SystemTime) -> ServiceCard {
    let mut card = ServiceCard {
        kind: kind(status.service),
        age: -1,
        // Nobody has asked yet, and that happens right after the panel opens.
        busy: status.busy || (status.reading.is_none() && status.problem.is_none()),
        problem: match &status.problem {
            None => LimitsProblem::None,
            Some(Problem::NotInstalled) => LimitsProblem::NotInstalled,
            Some(Problem::SignedOut { .. }) => LimitsProblem::SignedOut,
            Some(Problem::TooOld { .. }) => LimitsProblem::TooOld,
            Some(Problem::Failed(_)) => LimitsProblem::Failed,
        },
        ..ServiceCard::default()
    };
    if let Some(reading) = &status.reading {
        let saved = reading.source == Source::SavedFile;
        // A saved file can be days old, and then a limit that is over would only take up space.
        let windows: Vec<_> = reading
            .windows
            .iter()
            .map(|window| row(window, reading.read_at, now))
            .filter(|row| row.current || !saved)
            .collect();
        if windows.is_empty() {
            return card;
        }
        card.windows = ModelRc::from(&*windows);
        card.plan = reading.plan.as_deref().unwrap_or_default().into();
        card.age = minutes(now.duration_since(reading.read_at).unwrap_or_default());
    }
    card
}

pub fn row(window: &Window, read_at: SystemTime, now: SystemTime) -> LimitWindow {
    let pace = window.pace(now);
    LimitWindow {
        scope: window.scope.as_deref().unwrap_or_default().into(),
        length: window.length.map_or(0, minutes),
        used: (window.used_percent / 100.0) as f32,
        current: window.is_current(read_at, now),
        // Rounded up, because "in 0 min" would look like a mistake.
        reset: window
            .resets_at
            .and_then(|resets_at| resets_at.duration_since(now).ok())
            .map_or(-1, |left| minutes(left + Duration::from_secs(59))),
        even: pace.map_or(-1.0, |pace| (pace.even_percent / 100.0) as f32),
        runs_out: match pace.map(|pace| pace.forecast) {
            Some(Forecast::RunsOutIn(left)) => minutes(left + Duration::from_secs(59)),
            _ => -1,
        },
    }
}

/// A reading that can stand without its age.
pub fn recent(status: &Status, now: SystemTime) -> Option<&Reading> {
    let recent = |read_at| now.duration_since(read_at).map_or(true, |age| age < BRIEF_FOR);
    status.reading.as_ref().filter(|reading| recent(reading.read_at))
}

/// The limit that will stop the user first is the one with the least left.
pub fn tightest(reading: &Reading, now: SystemTime) -> Option<&Window> {
    let current = reading.windows.iter().filter(|window| window.is_current(reading.read_at, now));
    current.max_by(|a, b| a.used_percent.total_cmp(&b.used_percent))
}

pub fn brief(status: &Status, now: SystemTime) -> Option<ServiceBrief> {
    let tightest = tightest(recent(status, now)?, now)?;
    let runs_out = |pace: nimb_limits::Pace| pace.forecast != Forecast::LastsUntilReset;
    Some(ServiceBrief {
        kind: kind(status.service),
        used: (tightest.used_percent / 100.0) as f32,
        warning: tightest.used_percent >= 99.5 || tightest.pace(now).is_some_and(runs_out),
    })
}

pub fn kind(service: Service) -> ServiceKind {
    match service {
        Service::Claude => ServiceKind::Claude,
        Service::ChatGpt => ServiceKind::ChatGpt,
        Service::Gemini => ServiceKind::Gemini,
    }
}

fn minutes(time: Duration) -> i32 {
    (time.as_secs() / 60).try_into().unwrap_or(i32::MAX)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 500_000 * HOUR
    }

    fn window(used_percent: f64, length: u32, left: u32) -> Window {
        Window {
            length: Some(length * HOUR),
            resets_at: Some(now() + left * HOUR),
            ..Window::new(used_percent)
        }
    }

    fn status(windows: Vec<Window>, problem: Option<Problem>) -> Status {
        let read_at = now() - Duration::from_secs(200);
        let reading = Reading { plan: None, windows, read_at, source: Source::Tool };
        Status { service: Service::ChatGpt, reading: Some(reading), problem, busy: false }
    }

    #[test]
    fn a_card_describes_every_window() {
        let card = card(&status(vec![window(80.0, 10, 5), window(18.0, 168, 100)], None), now());
        assert_eq!((card.age, card.busy, card.windows.row_count()), (3, false, 2));
        let row = card.windows.row_data(0).unwrap();
        assert_eq!((row.length, row.reset, row.runs_out), (600, 300, 75));
        assert!((row.even - 0.5).abs() < 0.001 && (row.used - 0.8).abs() < 0.001);
        assert_eq!(card.windows.row_data(1).unwrap().runs_out, -1);
    }

    #[test]
    fn a_saved_file_shows_only_what_still_counts() {
        let old = |hours: u32| {
            let mut status = status(Vec::new(), Some(Problem::NotInstalled));
            let windows =
                [5, 168].map(|length| Window { length: Some(length * HOUR), ..Window::new(10.0) });
            let read_at = now() - hours * HOUR;
            let source = Source::SavedFile;
            status.reading = Some(Reading { plan: None, windows: windows.into(), read_at, source });
            card(&status, now())
        };
        assert_eq!(old(4).windows.row_count(), 2);
        assert_eq!((old(19).windows.row_count(), old(19).age), (1, 19 * 60));
        assert_eq!((old(200).windows.row_count(), old(200).age), (0, -1));
    }

    #[test]
    fn the_brief_takes_the_tightest_limit_that_still_counts() {
        let mut over = window(99.0, 10, 5);
        over.resets_at = Some(now() - HOUR);
        let brief =
            brief(&status(vec![window(10.0, 5, 2), over, window(45.0, 168, 20)], None), now());
        let brief = brief.unwrap();
        assert!((brief.used - 0.45).abs() < 0.001 && !brief.warning);
    }

    #[test]
    fn the_row_names_what_runs_out_or_everything() {
        let percent = |used: f32| slint::format!("{}%", ((1.0 - used) * 100.0).round());
        let brief = |kind, used| ServiceBrief { kind, used, warning: false };
        let line =
            |cards: &[ServiceCard], briefs: &[ServiceBrief]| line(cards, briefs, 0.9, percent);
        let window = |used, reset| LimitWindow { used, reset, current: true, ..Default::default() };
        let old = LimitWindow { used: 1.0, reset: 5, current: false, ..Default::default() };
        let card = |kind, problem| ServiceCard { kind, problem, ..ServiceCard::default() };
        let full = ServiceCard {
            windows: ModelRc::from([window(0.3, 10), window(0.92, 40), old]),
            ..card(ServiceKind::Claude, LimitsProblem::None)
        };
        let (claude, gpt) = (brief(ServiceKind::Claude, 0.38), brief(ServiceKind::ChatGpt, 0.12));
        let calm = line(&[], &[claude.clone(), gpt.clone()]);
        assert_eq!((calm.text.as_str(), calm.urgent), ("Claude 62%, ChatGPT 88%", false));
        let tight = line(&[full], &[brief(ServiceKind::Claude, 0.92), gpt.clone()]);
        assert_eq!((tight.text.as_str(), tight.urgent, tight.reset), ("Claude 8%", true, 40));

        let missing = card(ServiceKind::Claude, LimitsProblem::NotInstalled);
        let out = card(ServiceKind::ChatGpt, LimitsProblem::SignedOut);
        let known = line(&[missing.clone(), out.clone()], &[brief(ServiceKind::Gemini, 0.5)]);
        assert_eq!((known.text.as_str(), known.problem), ("Gemini 50%", LimitsProblem::None));
        let wrong = line(&[missing.clone(), out.clone()], &[]);
        assert_eq!((wrong.problem, wrong.card), (LimitsProblem::SignedOut, 1));
        let reading = ServiceCard { busy: true, ..card(ServiceKind::Gemini, LimitsProblem::None) };
        assert!(line(&[missing, out, reading], &[]).busy, "the answer may still come");
        assert!(!line(&[], &[]).busy, "every service is off");
    }

    #[test]
    fn an_old_reading_is_not_shown_without_its_age() {
        let status = status(vec![window(45.0, 168, 20)], None);
        assert!(brief(&status, now() + 50 * HOUR / 60).is_some());
        assert_eq!(brief(&status, now() + HOUR), None);
    }

    #[test]
    fn a_service_that_was_never_asked_looks_busy() {
        let fresh = Status { service: Service::Gemini, reading: None, problem: None, busy: false };
        assert!(card(&fresh, now()).busy);
        assert_eq!(brief(&fresh, now()), None);
    }

    #[test]
    fn commands_are_safe_to_paste() {
        let command = |service, program: &str| {
            let problem = Some(Problem::SignedOut { program: program.into() });
            sign_in_command(&Status { service, reading: None, problem, busy: false }).unwrap()
        };
        assert_eq!(
            command(Service::ChatGpt, "/opt/homebrew/bin/codex"),
            "/opt/homebrew/bin/codex login"
        );
        assert_eq!(command(Service::Gemini, "/a/agy"), "/a/agy");
        #[cfg(unix)]
        assert_eq!(
            command(Service::Claude, "/My Apps/it's; rm/claude"),
            r"'/My Apps/it'\''s; rm/claude' auth login"
        );
        #[cfg(windows)]
        {
            let own = r"C:\Users\Иван\claude.exe";
            assert_eq!(command(Service::Gemini, own), own);
            assert_eq!(
                command(Service::Claude, r"C:\My Apps\claude.exe"),
                r#"cmd /c "C:\My Apps\claude.exe" auth login"#
            );
        }
        assert_eq!(sign_in_command(&status(Vec::new(), None)), None);
    }

    #[test]
    fn empty_paths_mean_the_usual_places() {
        let choices = Choices {
            gemini: false,
            codex_program: "  ".into(),
            claude_program: " /bin/claude\n".into(),
            ..Choices::default()
        };
        let options = options(&choices);
        assert_eq!(options.services, [Service::Claude, Service::ChatGpt]);
        assert_eq!((options.codex, options.claude), (None, Some("/bin/claude".into())));
    }
}
