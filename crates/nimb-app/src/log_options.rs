//! The log on the page "About" of the settings.

use std::{rc::Rc, time::Duration};

use nimb_core::{log, settings::Settings as Stored};
use nimb_ui::{LogOptions, Settings};
use slint::{ComponentHandle, Timer, Weak};

use crate::{choices::edit, controller::Controller, modules::report};

/// How long the button says that it has worked.
const COPIED: Duration = Duration::from_secs(2);

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<LogOptions>();
    let weak = Rc::downgrade(controller);
    let change = |field: fn(&mut Stored) -> &mut bool| {
        let (weak, window) = (weak.clone(), window.as_weak());
        move |on| {
            edit(&weak, |settings| *field(settings) = on);
            refresh(&window);
        }
    };
    page.on_set_on(change(|settings| &mut settings.log.on));
    page.on_set_events(change(|settings| &mut settings.log.events));
    let shown = window.as_weak();
    page.on_look(move || refresh(&shown));
    page.on_copy({
        let window = window.as_weak();
        move || {
            let Some(controller) = weak.upgrade() else { return };
            if controller.modules().clips.copy_text(&log::latest()) {
                show_copied(&window, true);
                let window = window.clone();
                Timer::single_shot(COPIED, move || show_copied(&window, false));
            }
        }
    });
    page.on_reveal(|| {
        if !log::file().is_some_and(|file| nimb_shell::show_file(&file)) {
            nimb_core::log_error!("cannot show the log");
        }
    });
    show_state(window);
    let window = window.as_weak();
    page.on_clear(move || {
        report("clear the log", log::clear());
        refresh(&window);
    });
}

pub fn show(window: &Settings, settings: &Stored) {
    let page = window.global::<LogOptions>();
    page.set_on(settings.log.on);
    page.set_events(settings.log.events);
}

/// Reads the whole log, so only when the page comes to the front or something was done there.
fn show_state(window: &Settings) {
    let page = window.global::<LogOptions>();
    let errors = log::errors_today();
    page.set_errors(errors.count.try_into().unwrap_or(i32::MAX));
    page.set_last(errors.last.into());
    page.set_filled(errors.is_there);
}

fn refresh(window: &Weak<Settings>) {
    if let Some(window) = window.upgrade() {
        show_state(&window);
    }
}

fn show_copied(window: &Weak<Settings>, copied: bool) {
    if let Some(window) = window.upgrade() {
        window.global::<LogOptions>().set_copied(copied);
    }
}
