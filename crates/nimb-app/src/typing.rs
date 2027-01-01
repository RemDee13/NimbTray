//! Puts something into the application in front, as if the user had typed or pasted it.

use std::{
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use nimb_clipboard::{Content, paste};
use nimb_core::shortcut::Shortcut;
use slint::Timer;

use crate::{controller::Controller, modules::report};

/// The system gives the keyboard back to the application in front by then.
pub const KEYBOARD_DELAY: Duration = Duration::from_millis(60);
/// So often it is asked whether the keys of a shortcut are still held, for two seconds at most.
const HOLDS: u32 = 33;
/// An answer that comes faster is not one of the user.
const QUICK: Duration = Duration::from_millis(700);
/// The window with the question is gone by then, and the other one has the keyboard again.
const ANSWERED: Duration = Duration::from_millis(400);

pub enum Typed {
    Keys(Shortcut),
    Text(String),
    /// Goes over the clipboard, because there is no other way.
    Content(Content),
    /// What is on the clipboard already.
    Paste,
}

/// Waits until the keyboard is back in the application in front and no key is held.
pub fn soon(controller: &Weak<Controller>, typed: Typed) {
    after(controller.clone(), HOLDS, typed);
}

fn after(weak: Weak<Controller>, times: u32, typed: Typed) {
    Timer::single_shot(KEYBOARD_DELAY, move || {
        if times > 0 && nimb_shell::holds_keys() {
            return after(weak, times - 1, typed);
        }
        if let Some(controller) = weak.upgrade() {
            now(&controller, typed);
        }
    });
}

/// The same at once.
pub fn now(controller: &Rc<Controller>, typed: Typed) {
    // A sample must not write into what the user is doing.
    if controller.shows_samples() {
        println!("a sample presses no keys");
    } else if !nimb_shell::types() {
        keep(controller, typed);
    } else if nimb_shell::has_to_ask_keys() {
        ask(controller, typed);
    } else if !send(controller, typed) {
        // It needs the permission, and this is the moment when the user knows why.
        controller.allow_keys();
    }
}

/// Only some desktops of Linux want to be asked, and most of them show the question only once.
fn ask(controller: &Rc<Controller>, typed: Typed) {
    let (weak, since) = (Rc::downgrade(controller), Instant::now());
    nimb_shell::ask_keys(move |agreed| {
        let Some(controller) = weak.upgrade() else { return };
        controller.keys_allowed();
        if !agreed {
            return keep(&controller, typed);
        }
        let wait = if since.elapsed() > QUICK { ANSWERED } else { Duration::ZERO };
        Timer::single_shot(wait, move || {
            if let Some(controller) = weak.upgrade() {
                send(&controller, typed);
            }
        });
    });
}

fn send(controller: &Rc<Controller>, typed: Typed) -> bool {
    match typed {
        Typed::Keys(keys) => nimb_shell::press_keys(&keys),
        Typed::Paste => nimb_shell::press_paste(),
        Typed::Text(text) if nimb_shell::writes_text() => nimb_shell::type_text(&text),
        Typed::Text(text) => controller.picker().lend(&Content::text(text)),
        Typed::Content(content) => controller.picker().lend(&content),
    }
}

/// Nobody may press keys here, so the user pastes it.
fn keep(controller: &Rc<Controller>, typed: Typed) {
    let content = match typed {
        Typed::Text(text) => Content::text(text),
        Typed::Content(content) => content,
        Typed::Keys(_) | Typed::Paste => return,
    };
    // Lent, so that a sticker goes as a picture, and never given back.
    report("copy a text", paste::lend(controller.picker().board(), &content).map(drop));
}
