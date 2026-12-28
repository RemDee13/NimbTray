//! The keys that do something from every application.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use nimb_core::{
    settings::{KeyAction, Settings},
    shortcut::Shortcut,
};
use nimb_shell::HotKey;

use crate::controller::{Controller, later};

struct Registered {
    action: KeyAction,
    keys: Shortcut,
    /// `None` means that another application has the keys.
    held: Option<HotKey>,
}

#[derive(Default)]
pub struct HotKeys {
    registered: RefCell<Vec<Registered>>,
    paused: Cell<bool>,
}

impl HotKeys {
    pub fn apply(&self, controller: &Rc<Controller>, settings: &Settings) {
        if self.paused.get() {
            return;
        }
        let wanted = |action| {
            let runs = match action {
                KeyAction::Wheel => settings.modules.wheel,
                KeyAction::ScreenText => settings.modules.screen_text && nimb_shell::READS_TEXT,
                KeyAction::Cleaning => nimb_shell::SHIELDS,
                _ => true,
            };
            settings.keys(action).filter(|_| runs)
        };
        let mut registered = self.registered.borrow_mut();
        // The old ones go first, because one may want the keys that another had. Keys that another
        // application had can be free by now, so they are tried again.
        registered.retain(|now| now.held.is_some() && wanted(now.action) == Some(now.keys));
        for action in KeyAction::ALL {
            let Some(keys) = wanted(action) else { continue };
            if registered.iter().any(|now| now.action == action) {
                continue;
            }
            let weak = Rc::downgrade(controller);
            let held = HotKey::new(&keys, move || {
                later(&weak, move |controller| controller.act(action));
            });
            registered.push(Registered { action, keys, held });
        }
    }

    /// While new keys are chosen, the old ones have to arrive in the window that asks.
    pub fn pause(&self) {
        self.paused.set(true);
        self.registered.take();
    }

    /// Call [`Self::apply`] after it.
    pub fn resume(&self) {
        self.paused.set(false);
    }

    /// Another application has the keys.
    pub fn is_taken(&self, action: KeyAction) -> bool {
        self.registered.borrow().iter().any(|now| now.action == action && now.held.is_none())
    }
}
