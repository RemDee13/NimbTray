//! The settings window. It exists only while it is open.

use std::rc::Rc;

use nimb_core::settings::Settings as Stored;
use nimb_shell::{AtLogin, Event};
use nimb_ui::{Options, Pauses, Settings};
use slint::{CloseRequestResponse, ComponentHandle, PlatformError};

use crate::{
    bar_options, calculator_options, calendar_options,
    choices::{self, edit},
    cleaning, computer_options,
    controller::Controller,
    layout_options, log_options, mixer,
    modules::{report, show_lacks},
    picker_options, presenting_options, program_options, quick_options, search_options,
    sign_options, translation_options, tray, work_options, world_options,
};

/// The width is that of settings.slint.
const WIDTH: f64 = 760.0;
/// The upper one shows every page of the list. Below it, the list scrolls.
const HEIGHTS: (f64, f64) = (560.0, 920.0);
/// Left for the dock or the taskbar, and for some air.
const AROUND: f64 = 120.0;
const DONATE: &str = "https://buymeacoffee.com/remdee13";

pub fn create(controller: &Rc<Controller>) -> Result<Settings, PlatformError> {
    let height = controller.display().map_or(HEIGHTS.0, |display| {
        (display.height - display.top_inset - AROUND).clamp(HEIGHTS.0, HEIGHTS.1)
    });
    let window = nimb_shell::create_standard_window((WIDTH, height), Settings::new)?;
    window.set_tall(height as f32);
    window.set_title_bar(nimb_shell::TITLE_BAR as f32);
    choices::connect(controller, &window);
    choices::connect_panel(controller, &window);
    bar_options::connect(controller, &window);
    picker_options::connect(controller, &window);
    search_options::connect(controller, &window);
    translation_options::connect(controller, &window);
    sign_options::connect(controller, &window);
    controller.signs().tidy(&controller.settings().wheel);
    work_options::connect(controller, &window);
    world_options::connect(controller, &window);
    calculator_options::connect(controller, &window);
    computer_options::connect(controller, &window);
    mixer::connect_options(controller, &window);
    quick_options::connect(controller, &window);
    program_options::connect(controller, &window);
    calendar_options::connect(controller, &window);
    log_options::connect(controller, &window);
    layout_options::connect(controller, &window);
    cleaning::connect(controller, &window);
    presenting_options::connect(controller, &window.global());
    window.global::<Pauses>().on_stop({
        let panel = controller.panel().as_weak();
        move |kind| {
            if let Some(panel) = panel.upgrade() {
                panel.global::<Pauses>().invoke_stop(kind);
            }
        }
    });

    let options = window.global::<Options>();
    nimb_ui::connect_search(&options);
    options.set_version(env!("CARGO_PKG_VERSION").into());
    options.on_quit(|| {
        // Fails only when no event loop is running, and then there is nothing to stop.
        let _ = slint::quit_event_loop();
    });
    options.on_donate(|| {
        nimb_shell::open_link(DONATE);
    });
    options.set_login_available(nimb_shell::can_start_at_login());
    options.on_set_login({
        let window = window.as_weak();
        move |on| {
            report("start with the system", nimb_shell::start_at_login(on));
            if let Some(window) = window.upgrade() {
                show_login(&window);
            }
        }
    });
    options.on_allow_login(nimb_shell::open_login_items);
    let weak = Rc::downgrade(controller);
    options.set_tray_available(tray::is_available());
    options.on_set_tray({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.tray = on)
    });
    options.on_clear_history({
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.clear_history();
            }
        }
    });
    // The user comes back from the system settings, and the answer may have changed.
    nimb_shell::on_event(window.window(), {
        let (window, weak) = (window.as_weak(), weak.clone());
        move |event| {
            if event == Event::Keyboard(true)
                && let Some(window) = window.upgrade()
            {
                show_access(&window);
                if let Some(controller) = weak.upgrade() {
                    controller.follow_keys();
                    controller.modules().mix.ask_again();
                }
            }
        }
    });
    let shown = window.as_weak();
    window.window().on_close_requested(move || {
        if let Some(window) = shown.upgrade() {
            window.invoke_finish_typing();
            // At once, because the window is dropped before the event loop would do it.
            nimb_ui::settle(window.window());
        }
        if let Some(controller) = weak.upgrade() {
            controller.forget_settings_window();
        }
        CloseRequestResponse::HideWindow
    });
    Ok(window)
}

pub fn show_access(window: &Settings) {
    choices::show_access(window);
    layout_options::show_access(window);
    show_login(window);
}

fn show_login(window: &Settings) {
    let options = window.global::<Options>();
    if options.get_login_available() {
        let login = nimb_shell::at_login();
        options.set_login(login == AtLogin::On);
        options.set_login_blocked(login == AtLogin::Blocked);
    }
}

/// What changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &Settings) {
    choices::show_state(controller, window);
    let (from, to) = (controller.panel().global::<Pauses>(), window.global::<Pauses>());
    to.set_notices(from.get_notices());
    to.set_clipboard(from.get_clipboard());
    picker_options::show_state(controller, window);
    search_options::show_state(controller, window);
    translation_options::show_languages(controller, window);
    work_options::show_state(controller, window);
    calculator_options::show_state(controller, window);
    computer_options::show_state(controller, window);
    mixer::show_options_state(controller, window);
    program_options::show_state(window);
    calendar_options::show_state(controller, window);
}

/// Shows the current choices.
pub fn show(controller: &Controller, window: &Settings, settings: &Stored) {
    controller.paint(&window.global());
    show_lacks(&window.global());
    show_login(window);
    choices::show(controller, window, settings);
    choices::show_panel(window, settings);
    choices::show_displays(window, settings, &controller.monitors());
    bar_options::show(window, settings);
    picker_options::show(window, settings);
    search_options::show(window, settings);
    translation_options::show(controller, window, settings);
    work_options::show(window, settings);
    world_options::show(controller, window, settings);
    calculator_options::show(window, settings);
    computer_options::show(window, settings);
    mixer::show_options(window, &settings.mixer);
    quick_options::show(window, settings, controller.signs());
    program_options::show(window, settings);
    calendar_options::show(window, settings);
    log_options::show(window, settings);
    layout_options::show(controller, window, settings);
    cleaning::show(window, settings);
    presenting_options::show(controller, &window.global(), &settings.presenting);
}
