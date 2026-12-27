//! Keeps the computer awake with the lid closed for as long as "Keep awake" is on.
//!
//! The first time the system may refuse. Then its own question for the password of an
//! administrator appears once, and after that everything goes without one.

use std::{
    cell::{Cell, RefCell},
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    thread,
};

use nimb_controls::lid::{self, Hold};
use nimb_core::files;
use nimb_ui::{Awake as Page, Panel};
use slint::ComponentHandle;

use crate::modules::report;

/// The first argument of the process that asks for the permission. Its words follow.
const ASK: &str = "--allow-lid";
/// And of the one that asks for taking it back. Whether the computer is held awake follows, and
/// then the words.
const FORGET: &str = "--forget-lid";
const FILE: &str = "lid-asked";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    /// The answer comes in a moment.
    Starting,
    Held,
    /// The computer sleeps with the lid closed, although nobody wants that.
    Refused,
}

pub struct Lid {
    panel: slint::Weak<Panel>,
    /// The setting belongs to the whole computer, so all copies of the app share this folder.
    folder: PathBuf,
    /// Exists once the user has been asked. After that only a press asks again.
    asked: Option<PathBuf>,
    state: Cell<State>,
    hold: RefCell<Option<Hold>>,
    /// Counts what was started, so that a late answer is not taken for a new one.
    started: Cell<i32>,
    asking: Cell<bool>,
}

impl Lid {
    /// `None` if there is no lid, or nothing can be done about it here.
    pub fn new(panel: &Panel, folder: Option<PathBuf>, own: Option<&Path>) -> Option<Rc<Self>> {
        let folder = folder.filter(|_| lid::is_portable())?;
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            folder,
            asked: own.map(|folder| folder.join(FILE)),
            state: Cell::default(),
            hold: RefCell::default(),
            started: Cell::default(),
            asking: Cell::default(),
        });
        let page = panel.global::<Page>();
        let weak = Rc::downgrade(&this);
        page.on_lid_told(move |start, held| {
            if let Some(this) = weak.upgrade() {
                this.told(start, held);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_lid_answered(move |allowed| {
            if let Some(this) = weak.upgrade() {
                this.answered(allowed);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_allow_lid(move || {
            if let Some(this) = weak.upgrade() {
                this.ask();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_lid_forgotten(move |forgotten| {
            if let Some(this) = weak.upgrade() {
                this.forgotten(forgotten);
            }
        });
        Some(this)
    }

    pub fn state(&self) -> State {
        self.state.get()
    }

    /// Call it whenever something has changed. It does nothing if everything is as it should be.
    pub fn set(&self, on: bool) {
        match (on, self.state.get()) {
            (true, State::Off) => self.start(),
            (false, State::Starting | State::Held | State::Refused) => {
                self.state.set(State::Off);
                if let Some(hold) = self.hold.take() {
                    hold.end();
                }
            }
            _ => {}
        }
    }

    /// The system ends the app.
    pub fn leave(&self) {
        self.state.set(State::Off);
        if let Some(hold) = self.hold.take() {
            hold.leave();
        }
    }

    /// Takes back what an earlier run has left behind, because nobody was there to do it.
    pub fn clean_up(&self) {
        if self.state.get() == State::Off && lid::is_left_over(&self.folder) {
            self.start();
            self.set(false);
        }
    }

    fn start(&self) {
        self.started.set(self.started.get().wrapping_add(1));
        let (panel, start) = (self.panel.clone(), self.started.get());
        let told = move |held| {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(move |panel| {
                panel.global::<Page>().invoke_lid_told(start, held);
            });
        };
        let hold = std::env::current_exe().and_then(|app| Hold::new(&app, &self.folder, told));
        let hold = report("keep the computer awake with the lid closed", hold);
        self.state.set(if hold.is_some() { State::Starting } else { State::Refused });
        self.hold.replace(hold);
    }

    fn told(&self, start: i32, held: bool) {
        if start != self.started.get() || self.state.get() != State::Starting {
            return;
        }
        if held {
            self.state.set(State::Held);
        } else {
            self.state.set(State::Refused);
            self.hold.take();
            if self.asked.as_ref().is_some_and(|file| !file.exists()) {
                self.ask();
            }
        }
        self.changed();
    }

    /// Shows the question of the system.
    fn ask(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        if self.asking.replace(true) {
            return;
        }
        let words = panel.global::<Page>().get_lid_question();
        let panel = self.panel.clone();
        let asked = ask(&[ASK, &words], move |allowed| {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(move |panel| {
                panel.global::<Page>().invoke_lid_answered(allowed);
            });
        });
        if report("ask for the permission", asked).is_none() {
            self.asking.set(false);
        }
    }

    /// Takes the permission back, which needs the question of the system as well.
    pub fn forget(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        if self.asking.replace(true) {
            return;
        }
        let words = panel.global::<Page>().get_lid_farewell();
        let held = if self.hold.borrow().is_some() { "1" } else { "0" };
        let panel = self.panel.clone();
        let asked = ask(&[FORGET, held, &words], move |forgotten| {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(move |panel| {
                panel.global::<Page>().invoke_lid_forgotten(forgotten);
            });
        });
        if report("take the permission back", asked).is_none() {
            self.asking.set(false);
        }
    }

    fn forgotten(&self, forgotten: bool) {
        self.asking.set(false);
        if forgotten && matches!(self.state.get(), State::Starting | State::Held) {
            // From now on a closed lid counts, and the page has to say so.
            self.state.set(State::Refused);
            if let Some(hold) = self.hold.take() {
                hold.end();
            }
        }
        self.changed();
    }

    fn answered(&self, allowed: bool) {
        self.asking.set(false);
        if let Some(file) = &self.asked {
            report("remember that the user was asked", files::ensure_private_file(file));
        }
        if allowed && self.state.get() == State::Refused {
            self.start();
        }
        self.changed();
    }

    /// Lets the page show the new state.
    fn changed(&self) {
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().invoke_outdated();
        }
    }
}

/// The question waits for the user, so it has a process of its own.
fn ask(arguments: &[&str], told: impl FnOnce(bool) + Send + 'static) -> io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    let wait = move || told(child.wait().is_ok_and(|status| status.success()));
    thread::Builder::new().name("lid".into()).stack_size(64 * 1024).spawn(wait)?;
    Ok(())
}

/// The other processes of this program. Returns `None` if this one is the app.
pub fn helper(mut arguments: impl Iterator<Item = String>) -> Option<bool> {
    let (first, second) = (arguments.next()?, arguments.next());
    match first.as_str() {
        lid::ARGUMENT => {
            let kept = lid::keep(Path::new(&second?));
            Some(report("keep the computer awake with the lid closed", kept).is_some())
        }
        ASK => Some(nimb_shell::run_as_administrator(&lid::permission_script(), &second?)),
        FORGET => {
            let script = lid::removal_script(second? == "1");
            Some(nimb_shell::run_as_administrator(&script, &arguments.next()?))
        }
        _ => None,
    }
}
