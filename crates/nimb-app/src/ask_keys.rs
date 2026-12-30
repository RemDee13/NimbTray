//! Asks for the permission to take the keys for the volume and the brightness and to show the
//! notifications of other applications: at the start, and once more when the user sees two
//! displays for one level. Notices the answer by itself.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::files;
use nimb_shell::Permission;
use slint::{Timer, TimerMode};

use crate::{
    modules::report,
    notices::{Button, Notice, Notices, Source},
};

/// Exists once the user has answered.
const FILE: &str = "keys-asked";
/// The island comes first, or the level that it shows. The question comes after it.
const PAUSE: Duration = Duration::from_secs(2);
/// The system does not tell when the user has given the permission.
const LOOK: Duration = Duration::from_secs(1);
/// Enough to find the switch in the system settings and to type a password.
const LOOKS: u32 = 180;

pub struct AskKeys {
    folder: Option<PathBuf>,
    notices: RefCell<Weak<Notices>>,
    allowed: RefCell<Option<Box<dyn Fn()>>>,
    /// It is also for reading notifications, and the question has to say so.
    reads: Cell<bool>,
    /// Once more is enough for as long as the program runs.
    reminded: Cell<bool>,
    pause: Timer,
    looks: Cell<u32>,
    look: Timer,
}

impl AskKeys {
    pub fn new(folder: Option<PathBuf>) -> Rc<Self> {
        Rc::new(Self {
            folder,
            notices: RefCell::default(),
            allowed: RefCell::default(),
            reads: Cell::default(),
            reminded: Cell::default(),
            pause: Timer::default(),
            looks: Cell::default(),
            look: Timer::default(),
        })
    }

    pub fn connect(&self, notices: &Rc<Notices>) {
        self.notices.replace(Rc::downgrade(notices));
    }

    /// Calls back when the user has given the permission after `allow`.
    pub fn on_allowed(&self, listener: impl Fn() + 'static) {
        self.allowed.replace(Some(Box::new(listener)));
    }

    pub fn set_reads(&self, reads: bool) {
        self.reads.set(reads);
    }

    /// The system shows a level as well, so the question makes sense by itself.
    pub fn remind(self: &Rc<Self>) {
        if !self.reminded.replace(true) {
            self.ask();
        }
    }

    pub fn ask(self: &Rc<Self>) {
        if self.folder.as_deref().is_some_and(answered) {
            return;
        }
        let weak = Rc::downgrade(self);
        self.pause.start(TimerMode::SingleShot, PAUSE, move || {
            if let Some(this) = weak.upgrade()
                && let Some(notices) = this.notices.borrow().upgrade()
            {
                notices.show(this.question());
            }
        });
    }

    /// The keys are ours, or nobody wants them any more. Something else may still wait for the
    /// permission, so looking for the answer goes on until its own end.
    pub fn withdraw(&self) {
        self.pause.stop();
        if let Some(notices) = self.notices.borrow().upgrade() {
            notices.withdraw(Source::Keys);
        }
    }

    /// One press is enough: the system asks if it has not done so yet, which also puts the
    /// application on its list, and then the right page opens.
    pub fn allow(self: &Rc<Self>) {
        self.look_for_answer(nimb_shell::keys_allowed);
        // Later, because the window is still handling the press.
        Timer::single_shot(Duration::ZERO, || {
            nimb_shell::request_keys();
            if !nimb_shell::keys_allowed() && !nimb_shell::open_permission(Permission::Keys) {
                nimb_core::log_error!("cannot open the system settings");
            }
        });
    }

    fn look_for_answer(self: &Rc<Self>, is_allowed: fn() -> bool) {
        self.looks.set(0);
        let weak = Rc::downgrade(self);
        self.look.start(TimerMode::Repeated, LOOK, move || {
            let Some(this) = weak.upgrade() else { return };
            this.looks.set(this.looks.get() + 1);
            let allowed = is_allowed();
            if allowed || this.looks.get() >= LOOKS {
                this.look.stop();
            }
            if allowed && let Some(listener) = &*this.allowed.borrow() {
                listener();
            }
        });
    }

    fn question(self: &Rc<Self>) -> Notice {
        let answer = |action: fn(&Rc<Self>)| {
            let weak = Rc::downgrade(self);
            Rc::new(move || {
                if let Some(this) = weak.upgrade() {
                    this.remember();
                    action(&this);
                }
            })
        };
        let allow = answer(Self::allow);
        Notice {
            action: Some(allow.clone()),
            dismissed: Some(answer(|_| {})),
            buttons: vec![Button { label: String::new(), minutes: 0, run: allow }],
            share: self.reads.get().then_some(1.0),
            ..Notice::new(Source::Keys)
        }
    }

    fn remember(&self) {
        if let Some(folder) = &self.folder {
            report("remember the answer", files::write_atomic(&folder.join(FILE), b""));
        }
    }
}

fn answered(folder: &Path) -> bool {
    folder.join(FILE).exists()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::notices::testing::wait;

    #[test]
    fn an_answer_is_remembered() {
        let folder = std::env::temp_dir().join(format!("nimb-ask-keys-{}", std::process::id()));
        files::create_private_dir(&folder).unwrap();
        // Leaving by itself is no answer, so the next start asks again.
        let question = AskKeys::new(Some(folder.clone())).question();
        assert!(!answered(&folder));
        drop(question);
        let ask = AskKeys::new(Some(folder.clone()));
        ask.question().dismissed.unwrap()();
        assert!(answered(&folder));
        std::fs::remove_dir_all(folder).unwrap();
    }

    thread_local! {
        static ALLOWED: Cell<bool> = const { Cell::new(false) };
    }

    #[test]
    fn the_permission_is_noticed_without_a_restart() {
        let told = Rc::new(Cell::new(0));
        let ask = AskKeys::new(None);
        ask.on_allowed({
            let told = told.clone();
            move || told.set(told.get() + 1)
        });
        ask.look_for_answer(|| ALLOWED.get());
        wait(5000);
        assert!(ask.look.running() && told.get() == 0);
        ALLOWED.set(true);
        wait(1100);
        assert_eq!(told.get(), 1);
        assert!(!ask.look.running());

        // Nobody has answered.
        ALLOWED.set(false);
        ask.look_for_answer(|| ALLOWED.get());
        wait(200_000);
        assert!(!ask.look.running(), "it does not look for ever");
        assert_eq!(told.get(), 1);
    }
}
