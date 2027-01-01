//! Pictures of the island on the displays where it is not, see [`nimb_core::panel::Places`]. They
//! show the same values and change only with them. When the pointer comes to one, the island itself
//! takes its place, so nothing has to follow the pointer.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use nimb_shell::Event;
use nimb_ui::{Island, Limits, Pauses, Rest, SlotKind};
use slint::{ComponentHandle, PlatformError};

use crate::{
    controller::{Controller, later},
    modules::report,
};

pub struct Picture {
    pub rest: Rest,
    display: RefCell<String>,
}

impl Picture {
    fn new(controller: &Weak<Controller>, display: &str) -> Result<Rc<Self>, PlatformError> {
        let rest = nimb_shell::create_quiet_window(Rest::new)?;
        let this = Rc::new(Self { rest, display: RefCell::new(display.to_owned()) });
        let weak = Rc::downgrade(&this);
        this.rest.on_pressed({
            let (weak, controller) = (weak.clone(), controller.clone());
            move |on: SlotKind| {
                let Some(display) = weak.upgrade().map(|this| this.display()) else { return };
                later(&controller, move |controller| controller.press_picture(&display, on));
            }
        });
        this.rest.on_room_changed({
            let controller = controller.clone();
            move || later(&controller, Controller::draw_pictures)
        });
        nimb_shell::on_event(this.rest.window(), {
            let (weak, controller) = (weak.clone(), controller.clone());
            move |event| {
                if let Event::Seen(seen) = event
                    && let Some(this) = weak.upgrade()
                {
                    this.rest.global::<Island>().set_seen(seen);
                    later(&controller, Controller::see_island);
                }
                if let Event::Hover(true) | Event::DragOver(true) = event
                    && let Some(display) = weak.upgrade().map(|this| this.display())
                {
                    // Later, because this window is about to leave from under the pointer.
                    later(&controller, move |controller| controller.enter(&display));
                }
            }
        });
        this.rest.show()?;
        // A window has its place on a display only once it is there.
        let controller = controller.clone();
        nimb_shell::once_there(&this.rest, move |rest| {
            if let Some(this) = weak.upgrade() {
                nimb_shell::pin(rest.window(), &this.display());
                nimb_shell::keep_inactive(rest.window());
                later(&controller, Controller::draw_pictures);
            }
        });
        Ok(this)
    }

    pub fn display(&self) -> String {
        self.display.borrow().clone()
    }

    fn go_to(&self, display: &str) {
        self.display.replace(display.to_owned());
        nimb_shell::pin(self.rest.window(), display);
    }

    /// Everything that the island shows while nobody is near it.
    pub fn copy(&self, from: &Rest) {
        let to = &self.rest;
        to.set_awake(from.get_awake());
        to.set_microphone_off(from.get_microphone_off());
        to.set_relieving(from.get_relieving());
        to.set_presenting(from.get_presenting());
        to.global::<Limits>().set_gauge(from.global::<Limits>().get_gauge());
        to.global::<Pauses>().set_notices(from.global::<Pauses>().get_notices());
        to.global::<Pauses>().set_clipboard(from.global::<Pauses>().get_clipboard());
        let (from, to) = (from.global::<Island>(), to.global::<Island>());
        to.set_signs(from.get_signs());
        to.set_left(from.get_left());
        to.set_right(from.get_right());
        to.set_artwork(from.get_artwork());
        to.set_playing(from.get_playing());
        to.set_sender(from.get_sender());
        to.set_level(from.get_level());
        to.set_volume(from.get_volume());
        to.set_brightness(from.get_brightness());
    }
}

#[derive(Default)]
pub struct Pictures {
    all: RefCell<Vec<Rc<Picture>>>,
    /// Several values often change at the same moment.
    waiting: Cell<bool>,
}

impl Pictures {
    pub fn all(&self) -> Vec<Rc<Picture>> {
        self.all.borrow().clone()
    }

    pub fn are_seen(&self) -> bool {
        self.all.borrow().iter().any(|picture| picture.rest.global::<Island>().get_seen())
    }

    /// One for each of these displays. A picture that is not needed on its display any more goes
    /// to another one, so nothing flickers when the island and a picture change places.
    pub fn keep(&self, controller: &Weak<Controller>, displays: &[String]) {
        let mut all = self.all.borrow_mut();
        let (mut stay, mut free): (Vec<_>, Vec<_>) =
            all.drain(..).partition(|picture| displays.contains(&picture.display()));
        for display in displays {
            if stay.iter().any(|picture| picture.display() == *display) {
                continue;
            }
            let picture = match free.pop() {
                Some(picture) => {
                    picture.go_to(display);
                    Some(picture)
                }
                None => report("show the island on a display", Picture::new(controller, display)),
            };
            stay.extend(picture);
        }
        for picture in free {
            nimb_shell::unpin(picture.rest.window());
            // Hiding a window that is already hidden is harmless.
            let _ = picture.rest.hide();
        }
        *all = stay;
    }

    /// Calls `copy` once for all changes of this moment.
    pub fn changed(&self, controller: &Weak<Controller>, copy: fn(&Rc<Controller>)) {
        if self.all.borrow().is_empty() || self.waiting.replace(true) {
            return;
        }
        later(controller, move |controller| {
            controller.pictures().waiting.set(false);
            copy(controller);
        });
    }
}
