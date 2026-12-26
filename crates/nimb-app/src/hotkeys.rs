//! The keys that open the panel and the wheel from every application.

use std::{cell::RefCell, rc::Rc};

use nimb_core::{settings::Settings, shortcut::Shortcut};
use nimb_shell::HotKey;

use crate::controller::{Controller, later};

/// `None` inside means that another application has the keys.
type Registered = Option<(Shortcut, Option<HotKey>)>;

#[derive(Default)]
pub struct HotKeys {
    panel: RefCell<Registered>,
    wheel: RefCell<Registered>,
}

impl HotKeys {
    pub fn apply(&self, controller: &Rc<Controller>, settings: &Settings) {
        fit(&self.panel, settings.shortcut, controller, Controller::toggle_by_keys);
        let wheel = settings.wheel.shortcut.filter(|_| settings.modules.wheel);
        fit(&self.wheel, wheel, controller, |controller| {
            controller.wheel().toggle(controller, true);
        });
    }

    /// While new keys are chosen, the old ones have to arrive in the window that asks.
    pub fn pause(&self) {
        self.panel.take();
        self.wheel.take();
    }

    pub fn is_panel_taken(&self) -> bool {
        matches!(&*self.panel.borrow(), Some((_, None)))
    }

    pub fn is_wheel_taken(&self) -> bool {
        matches!(&*self.wheel.borrow(), Some((_, None)))
    }
}

fn fit(
    slot: &RefCell<Registered>,
    wanted: Option<Shortcut>,
    controller: &Rc<Controller>,
    action: fn(&Rc<Controller>),
) {
    // Keys that another application had can be free by now.
    let same = matches!(&*slot.borrow(), Some((now, Some(_))) if Some(*now) == wanted);
    if same {
        return;
    }
    // The old ones go first, because both can be the same keys.
    slot.take();
    let weak = Rc::downgrade(controller);
    let registered = wanted.map(|shortcut| {
        let key = HotKey::new(&shortcut, move || {
            later(&weak, action);
        });
        (shortcut, key)
    });
    slot.replace(registered);
}
