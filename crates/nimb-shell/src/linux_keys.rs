//! Keys that work in every application, and who tells of them.
//!
//! | Session | Who |
//! | --- | --- |
//! | X11 | the X server itself |
//! | Sway | Sway, over its own socket |
//! | KDE on Wayland | the service of KDE for shortcuts, as for the programs of KDE |
//! | GNOME 48 and newer, and others with the portal | the portal. The user confirms the keys once |
//! | all others | nobody. The user puts a command into the settings of the desktop |

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use nimb_core::shortcut::Shortcut;

use super::{linux_desk, linux_kde, linux_portal, linux_sway, linux_x11};
use crate::{KeyAnswer, Purpose};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    X11,
    Sway,
    Kde,
    Portal,
}

/// Keys that somebody waits for.
pub struct Known {
    pub number: u32,
    pub purpose: Option<Purpose>,
    pub keys: Shortcut,
    action: Rc<dyn Fn()>,
    answer: KeyAnswer,
}

thread_local! {
    static ALL: RefCell<Vec<Known>> = const { RefCell::new(Vec::new()) };
    static NUMBERS: Cell<u32> = const { Cell::new(0) };
    static ON_ANSWER: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

fn way() -> Way {
    if !linux_x11::is_on_wayland() {
        Way::X11
    } else if linux_sway::is_there() {
        Way::Sway
    } else if linux_desk::is_desktop("KDE") {
        Way::Kde
    } else {
        Way::Portal
    }
}

/// The portal is there on other desktops too, where it would ask the user for nothing.
pub fn by_portal() -> bool {
    way() == Way::Portal
}

/// The desktop tells no program about keys, so the user gives the keys to a command.
pub fn by_command() -> bool {
    by_portal() && !linux_desk::has_shortcuts()
}

/// Calls back when the desktop has answered later, see [`HotKey::answer`].
pub fn on_answer(callback: impl Fn() + 'static) {
    ON_ANSWER.set(Some(Rc::new(callback)));
}

/// Somebody has pressed the keys. On the thread of the interface.
pub fn pressed(number: u32) {
    // Cloned first, because the action may ask for other keys.
    let action = ALL.with_borrow(|all| {
        all.iter().find(|known| known.number == number).map(|known| known.action.clone())
    });
    if let Some(action) = action {
        action();
    }
}

/// The same from any thread.
pub fn tell(number: u32) {
    // Fails only when the event loop has ended.
    let _ = slint::invoke_from_event_loop(move || pressed(number));
}

/// What the desktop says about these keys.
pub fn answered(answers: &[(u32, KeyAnswer)]) {
    ALL.with_borrow_mut(|all| {
        for known in all {
            if let Some((_, answer)) = answers.iter().find(|(number, _)| *number == known.number) {
                known.answer = *answer;
            }
        }
    });
    if let Some(callback) = ON_ANSWER.with_borrow(Clone::clone) {
        callback();
    }
}

/// Everything that is waited for now.
pub fn with_all<T>(look: impl FnOnce(&[Known]) -> T) -> T {
    ALL.with_borrow(|all| look(all))
}

pub struct HotKey {
    number: u32,
    way: Way,
}

impl HotKey {
    /// `None` if another program has the keys. Without a purpose nobody has to hear of them, and
    /// where somebody has to, this answers `None` as well.
    pub fn new(keys: &Shortcut, purpose: Option<Purpose>, action: Rc<dyn Fn()>) -> Option<Self> {
        let way = way();
        if purpose.is_none() && matches!(way, Way::Kde | Way::Portal) {
            return None;
        }
        let number = NUMBERS.get().wrapping_add(1);
        NUMBERS.set(number);
        let answer = if way == Way::Portal { KeyAnswer::Waits } else { KeyAnswer::Held };
        let known = Known { number, purpose, keys: *keys, action, answer };
        ALL.with_borrow_mut(|all| all.push(known));
        // From here on it is let go with this object.
        let this = Self { number, way };
        let held = match way {
            Way::X11 => linux_x11::grab(keys, number),
            Way::Sway => linux_sway::bind(keys, number),
            Way::Kde => with_all(|all| all.last().is_some_and(linux_kde::register)),
            Way::Portal => {
                linux_portal::keys_changed();
                true
            }
        };
        held.then_some(this)
    }

    pub fn answer(&self) -> KeyAnswer {
        // Without anybody to ask it is the user who knows.
        if self.way == Way::Portal && by_command() {
            return KeyAnswer::Held;
        }
        with_all(|all| {
            let known = all.iter().find(|known| known.number == self.number);
            known.map_or(KeyAnswer::Held, |known| known.answer)
        })
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        let known = ALL.with_borrow_mut(|all| {
            let at = all.iter().position(|known| known.number == self.number)?;
            Some(all.remove(at))
        });
        let Some(known) = known else { return };
        match self.way {
            Way::X11 => linux_x11::let_go(self.number),
            Way::Sway => linux_sway::unbind(self.number),
            Way::Kde => linux_kde::unregister(&known),
            Way::Portal => linux_portal::keys_changed(),
        }
    }
}
