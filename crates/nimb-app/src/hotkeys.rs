//! The keys that open the panel and the wheel from every application.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use nimb_core::{settings::Settings, shortcut::Shortcut};
use nimb_shell::HotKey;

use crate::controller::{Controller, later};

/// `None` inside means that another application has the keys.
type Registered = Option<(Shortcut, Option<HotKey>)>;

#[derive(Default)]
pub struct HotKeys {
    panel: RefCell<Registered>,
    wheel: RefCell<Registered>,
    paused: Cell<bool>,
}

impl HotKeys {
    pub fn apply(&self, controller: &Rc<Controller>, settings: &Settings) {
        if self.paused.get() {
            return;
        }
        let wheel = settings.wheel.shortcut.filter(|_| settings.modules.wheel);
        // The old ones go first, because one may want the keys that the other had.
        for (slot, wanted) in [(&self.panel, settings.shortcut), (&self.wheel, wheel)] {
            if !has(slot, wanted) {
                slot.take();
            }
        }
        fit(&self.panel, settings.shortcut, controller, Controller::toggle_by_keys);
        fit(&self.wheel, wheel, controller, |controller| {
            controller.wheel().toggle(controller, true);
        });
    }

    /// While new keys are chosen, the old ones have to arrive in the window that asks.
    pub fn pause(&self) {
        self.paused.set(true);
        self.panel.take();
        self.wheel.take();
    }

    /// Call [`Self::apply`] after it.
    pub fn resume(&self) {
        self.paused.set(false);
    }

    pub fn is_panel_taken(&self) -> bool {
        matches!(&*self.panel.borrow(), Some((_, None)))
    }

    pub fn is_wheel_taken(&self) -> bool {
        matches!(&*self.wheel.borrow(), Some((_, None)))
    }
}

/// Keys that another application had can be free by now, so they do not count.
fn has(slot: &RefCell<Registered>, wanted: Option<Shortcut>) -> bool {
    matches!(&*slot.borrow(), Some((now, Some(_))) if Some(*now) == wanted)
}

fn fit(
    slot: &RefCell<Registered>,
    wanted: Option<Shortcut>,
    controller: &Rc<Controller>,
    action: fn(&Rc<Controller>),
) {
    if has(slot, wanted) {
        return;
    }
    let weak = Rc::downgrade(controller);
    let registered = wanted.map(|shortcut| {
        let key = HotKey::new(&shortcut, move || {
            later(&weak, action);
        });
        (shortcut, key)
    });
    slot.replace(registered);
}
