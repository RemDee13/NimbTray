//! Tells when a Focus mode of the system goes on or off.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use nimb_core::notice::{Notices as Choices, Size};
use nimb_shell::FocusWatch;
use nimb_ui::{Live, Panel};
use slint::ComponentHandle;

use crate::notices::{Notice, Notices, Source};

#[derive(Default)]
pub struct Focus {
    notices: RefCell<Weak<Notices>>,
    watch: RefCell<Option<FocusWatch>>,
    wanted: Cell<bool>,
    seconds: Cell<u32>,
    /// Not known before the first answer, and that is no news.
    on: Cell<Option<bool>>,
}

impl Focus {
    pub fn connect(self: &Rc<Self>, panel: &Panel, notices: &Rc<Notices>) {
        self.notices.replace(Rc::downgrade(notices));
        let weak = Rc::downgrade(self);
        panel.global::<Live>().on_focus_changed(move |on| {
            if let Some(this) = weak.upgrade() {
                this.changed(on);
            }
        });
    }

    pub fn apply(&self, panel: &Panel, choices: &Choices) {
        self.seconds.set(choices.focus_stay);
        self.wanted.set(choices.focus && choices.size != Size::Off);
        if !self.wanted.get() {
            self.watch.take();
            self.on.take();
        }
        self.follow(panel);
    }

    /// Call it again when the permission may have been given.
    pub fn follow(&self, panel: &Panel) {
        if self.wanted.get() && self.watch.borrow().is_none() {
            let panel = panel.as_weak();
            let watch = FocusWatch::new(move |on| {
                // Fails only when the event loop has ended.
                let _ = panel.upgrade_in_event_loop(move |panel| {
                    panel.global::<Live>().invoke_focus_changed(on);
                });
            });
            self.watch.replace(watch);
        }
    }

    fn changed(&self, on: bool) {
        // The last answer of a watch that has just ended may still come.
        if self.watch.borrow().is_none() || self.on.replace(Some(on)).is_none_or(|was| was == on) {
            return;
        }
        if let Some(notices) = self.notices.borrow().upgrade() {
            notices.show(Notice {
                share: Some(on.into()),
                stay: Some(self.seconds.get()),
                ..Notice::new(Source::Focus)
            });
        }
    }
}
