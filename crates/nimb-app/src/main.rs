#![cfg_attr(windows, windows_subsystem = "windows")]
//! NimbTray, a small panel at the top edge of the screen.

mod alerts;
mod ask_keys;
mod awake;
mod bar;
mod bar_menu;
mod bar_options;
mod calculator;
mod calculator_options;
mod calendar;
mod calendar_options;
mod choices;
mod cleaning;
mod clips;
mod colours;
mod computer_options;
mod controller;
mod countdown;
mod demo;
mod describing;
mod disks;
mod emoji_tab;
mod focus;
mod gallery;
mod guard;
mod hotkeys;
mod island;
mod kept;
mod languages;
mod layout_options;
mod layouts;
mod lid;
mod limits;
mod load;
mod log_options;
mod looking;
mod message_options;
mod messages;
mod mixer;
mod modules;
mod news;
mod notes;
mod notices;
mod options;
mod pause;
mod picker;
mod picker_options;
mod pictures;
mod presenting;
mod presenting_options;
mod program_options;
mod quick;
mod quick_options;
mod reading;
mod readings;
mod recent;
mod search;
mod search_options;
mod settings_window;
mod shelf;
mod sign_options;
mod signs;
mod speed;
mod sticker_tab;
mod switches;
mod translation_options;
mod tray;
mod typing;
mod updates;
mod usage;
mod web_tab;
mod wheel;
mod wheel_options;
mod work_options;
mod world;
mod world_options;

use std::{
    error::Error,
    ffi::OsString,
    fs::{File, TryLockError},
    path::Path,
};

use controller::Controller;
use nimb_core::{files, log, log_error, settings::Settings};
use nimb_update::handover;
use options::Options;

fn main() -> Result<(), Box<dyn Error>> {
    // The version before this one asks for it, so the answer keeps its form in every version.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("NimbTray {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let arguments = || std::env::args().skip(1);
    let done = lid::helper(arguments())
        .or_else(|| hotkeys::helper(arguments()))
        .or_else(|| reading::helper(arguments()))
        .or_else(|| load::helper(arguments()))
        .or_else(|| looking::helper(arguments()))
        .or_else(|| nimb_translate::helper(arguments()))
        .or_else(|| nimb_describe::helper(arguments()));
    if let Some(done) = done {
        return if done { Ok(()) } else { Err("it did not work".into()) };
    }
    #[cfg(target_os = "linux")]
    nimb_system::own::begin();
    let options = Options::parse(std::env::args().skip(1))?;
    for folder in options.data_dir.iter().chain(&options.content_dir) {
        modules::report("protect the data folder", files::ensure_private_dir(folder));
    }
    if let Some(folder) = options.data_dir.as_deref().filter(|_| options.after_update) {
        modules::report("answer the old version", handover::begin(folder));
    }
    // Two panels at the same edge would cover each other. The lock lasts as long as the file.
    let lock = match &options.data_dir {
        Some(folder) if !options.allow_multiple => match lock(folder)? {
            Some(file) => Some(file),
            None => {
                log_error!("NimbTray is already running");
                return Ok(());
            }
        },
        _ => None,
    };

    if let Some(folder) = &options.content_dir {
        begin_log(folder, options.data_dir.as_deref());
    }
    run(&options, lock).inspect_err(|error| {
        log_error!("cannot go on: {error}");
        log::end("an error");
    })
}

fn run(options: &Options, lock: Option<File>) -> Result<(), Box<dyn Error>> {
    nimb_shell::install(options.backdrop)?;
    let controller = Controller::new(options)?;
    if options.demo {
        demo::fill(controller.panel(), controller.rest(), &controller.settings());
    }
    slint::run_event_loop_until_quit()?;
    controller.save();

    if let Some(update) = controller.updates().take() {
        log::end("a new version takes over");
        controller.hide();
        #[cfg(windows)]
        let _awake = controller.hold_on();
        // The new version needs the lock, and nothing of this one may still be at work.
        drop(controller);
        drop(lock);
        let arguments = std::env::args_os().skip(1);
        // Otherwise a version that has just come back would try the same again.
        let arguments = arguments
            .filter(|argument| argument != handover::ARGUMENT && argument != options::UPDATE);
        update.install(&arguments.collect::<Vec<OsString>>());
    } else {
        controller.let_sleep();
        log::end("quit");
    }
    Ok(())
}

fn begin_log(folder: &Path, settings: Option<&Path>) {
    let choices = settings.map(Settings::log_choices).unwrap_or_default();
    let (version, system) = (env!("CARGO_PKG_VERSION"), nimb_shell::system_version());
    let about = format!("NimbTray {version}, {system}, {}", std::env::consts::ARCH);
    modules::report("open the log", log::open(folder, calendar::offset, choices, &about));
    nimb_shell::log_surroundings();
}

/// Returns `None` when another copy holds the lock.
fn lock(folder: &Path) -> Result<Option<File>, Box<dyn Error>> {
    let file = files::ensure_private_file(&folder.join("nimbtray.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}
