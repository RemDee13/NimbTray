//! Looks for new versions of NimbTray and installs one when the user wants it.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::SystemTime,
};

use nimb_clipboard::{Board, Content, paste};
use nimb_core::settings::Updates as Choices;
use nimb_ui::{Panel, UpdateState, Updates as Page};
use nimb_update::{Origin, Prepared, Problem, Release, Updates as Updater};
use slint::ComponentHandle;

use crate::modules::report;

/// What a thread brings back.
enum Outcome {
    Checked(Result<Option<Release>, Problem>),
    Prepared(Result<Prepared, Problem>),
}

pub struct Updates {
    panel: slint::Weak<Panel>,
    board: Board,
    /// Missing without a folder and with sample data.
    updater: Option<Arc<Updater>>,
    origin: Origin,
    choices: Cell<Choices>,
    state: Cell<UpdateState>,
    release: RefCell<Option<Release>>,
    /// Checked, unpacked and ready to take the place of this version.
    prepared: RefCell<Option<Prepared>>,
    /// The user has pressed the button, so nothing has to be waited for.
    wanted: Cell<bool>,
    /// This version ends for the new one, and not because the user quits.
    handing_over: Cell<bool>,
    outcome: Arc<Mutex<Option<Outcome>>>,
}

impl Updates {
    pub fn new(panel: &Panel, folder: Option<PathBuf>, board: Board) -> Self {
        let updater = folder.map(|folder| Arc::new(Updater::new(folder)));
        let release = updater.as_ref().and_then(|updater| updater.known());
        Self {
            panel: panel.as_weak(),
            board,
            origin: Origin::find(placed().as_deref()),
            // Nobody asks the network before the user's choice is known.
            choices: Cell::new(Choices { check: false, install: false }),
            state: Cell::new(state_of(release.as_ref(), UpdateState::Idle)),
            release: RefCell::new(release),
            prepared: RefCell::default(),
            wanted: Cell::new(false),
            handing_over: Cell::new(false),
            outcome: Arc::default(),
            updater,
        }
    }

    /// `changed` is called whenever a thread has a result, and has to call [`Self::follow`].
    pub fn connect(&self, changed: impl Fn() + 'static) {
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().on_finished(changed);
        }
    }

    /// This version has shown that it runs, so nothing of the one before it is needed any more.
    #[cfg(not(target_os = "macos"))]
    pub fn settle(&self) {
        #[cfg(windows)]
        report(
            "correct the list of installed programs",
            nimb_shell::correct_installed_version(env!("CARGO_PKG_VERSION")),
        );
        let (Origin::Own(program), Some(updater)) = (&self.origin, self.updater.clone()) else {
            return;
        };
        let program = program.clone();
        // The old version may still be there for a moment.
        let work = move || updater.remove_leftovers(&program);
        report("remove the old version", thread::Builder::new().spawn(work));
    }

    pub fn apply(&self, choices: Choices) {
        let before = self.choices.replace(choices);
        // It may have been switched on after the new version was found. Other settings are no
        // reason to try again what has just failed.
        if choices.install && !before.install {
            self.prepare_by_itself();
        }
    }

    /// The panel opens, or another hour has passed.
    pub fn look(&self) {
        let is_due = |updater: &Arc<Updater>| updater.is_due(SystemTime::now());
        if self.choices.get().check && self.updater.as_ref().is_some_and(is_due) {
            self.check();
        }
    }

    pub fn check(&self) {
        let Some(updater) = self.updater.clone().filter(|_| !self.is_busy()) else { return };
        self.state.set(UpdateState::Checking);
        self.start(move || Outcome::Checked(updater.check(SystemTime::now())));
    }

    /// The user wants the new version now.
    pub fn install(&self) {
        self.wanted.set(true);
        self.prepare();
    }

    pub fn check_and_install(&self) {
        self.wanted.set(true);
        self.check();
    }

    fn prepare_by_itself(&self) {
        let is_wanted = |release: &Release| {
            self.wanted.get() || (self.choices.get().install && !release.failed_before)
        };
        if self.release.borrow().as_ref().is_some_and(is_wanted) {
            self.prepare();
        }
    }

    fn prepare(&self) {
        let (Origin::Own(app), Some(release), Some(updater)) =
            (&self.origin, self.release.borrow().clone(), self.updater.clone())
        else {
            return;
        };
        if self.is_busy() || self.prepared.borrow().is_some() {
            return;
        }
        self.state.set(UpdateState::Installing);
        let app = app.clone();
        self.start(move || Outcome::Prepared(updater.prepare(&release, &app)));
    }

    fn is_busy(&self) -> bool {
        matches!(self.state.get(), UpdateState::Checking | UpdateState::Installing)
    }

    fn start(&self, work: impl FnOnce() -> Outcome + Send + 'static) {
        let (outcome, panel) = (self.outcome.clone(), self.panel.clone());
        let started = thread::Builder::new().name("nimb-update".into()).spawn(move || {
            let result = work();
            *outcome.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| panel.global::<Page>().invoke_finished());
        });
        if let Err(error) = started {
            nimb_core::log_error!("cannot start the update: {error}");
            self.state.set(UpdateState::NotInstalled);
        }
    }

    /// Takes over what a thread has found.
    pub fn follow(&self) {
        let outcome = self.outcome.lock().unwrap_or_else(PoisonError::into_inner).take();
        match outcome {
            Some(Outcome::Checked(Ok(release))) => {
                if release.is_none() {
                    // The wish does not count for a version of another day.
                    self.wanted.set(false);
                }
                // What waits for a quiet moment can be older than what is out now.
                let waits_for = self.prepared.borrow().as_ref().map(Prepared::version);
                if waits_for.is_some() && waits_for != release.as_ref().map(|new| new.version) {
                    self.prepared.take();
                }
                self.state.set(state_of(release.as_ref(), UpdateState::Newest));
                self.release.replace(release);
                self.prepare_by_itself();
            }
            Some(Outcome::Prepared(Ok(prepared))) => {
                self.prepared.replace(Some(prepared));
                // It may have to wait, and then a press is still possible.
                self.state.set(UpdateState::Available);
            }
            Some(Outcome::Checked(Err(problem)) | Outcome::Prepared(Err(problem))) => {
                self.wanted.set(false);
                self.state.set(match problem {
                    // What was found before can still be installed.
                    Problem::NoAnswer if self.has_news() => UpdateState::Available,
                    Problem::NoAnswer => UpdateState::NoAnswer,
                    Problem::NotVerified => UpdateState::NotVerified,
                    Problem::NotInstalled => UpdateState::NotInstalled,
                    Problem::Blocked => UpdateState::Blocked,
                });
            }
            None => {}
        }
    }

    /// Whether the new version takes over now, and then the event loop has to end. Without a press
    /// it waits until it disturbs nobody.
    pub fn hand_over(&self, disturbs: bool) -> bool {
        // By itself only as long as the user wants that.
        let may = self.wanted.get() || (self.choices.get().install && !disturbs);
        let ready = self.is_prepared() && may;
        self.handing_over.set(ready);
        ready
    }

    pub fn is_prepared(&self) -> bool {
        self.prepared.borrow().is_some()
    }

    /// The version to install after the event loop has ended.
    pub fn take(&self) -> Option<Prepared> {
        self.prepared.take().filter(|_| self.handing_over.get())
    }

    /// Whether a press installs the new version, instead of showing how to get it.
    pub fn is_replaceable(&self) -> bool {
        matches!(self.origin, Origin::Own(_))
    }

    pub fn copy_command(&self) {
        if let Some(command) = self.origin.command() {
            report("copy the command", paste::put(&self.board, &Content::text(command)));
        }
    }

    pub fn has_news(&self) -> bool {
        self.release.borrow().is_some()
    }

    /// The new one, or empty.
    pub fn version(&self) -> slint::SharedString {
        self.release.borrow().as_ref().map(|r| r.version.to_string()).unwrap_or_default().into()
    }

    pub fn show(&self, page: &Page<'_>) {
        let choices = self.choices.get();
        page.set_enabled(choices.check);
        page.set_automatic(choices.install);
        page.set_replaceable(self.is_replaceable());
        page.set_command(self.origin.command().unwrap_or_default().into());
        page.set_state(self.state.get());
        page.set_version(self.version());
    }
}

/// What tells that NimbTray may replace itself: the folder of the installer, or the AppImage.
fn placed() -> Option<PathBuf> {
    nimb_shell::installed_in().or_else(nimb_system::own::image)
}

fn state_of(release: Option<&Release>, without: UpdateState) -> UpdateState {
    match release {
        Some(release) if release.blocked => UpdateState::Blocked,
        Some(release) if release.failed_before => UpdateState::NotInstalled,
        Some(_) => UpdateState::Available,
        None => without,
    }
}
