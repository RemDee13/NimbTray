#![cfg_attr(windows, windows_subsystem = "windows")]
//! NimbTray, a small panel at the top edge of the screen.

mod awake;
mod clips;
mod controller;
mod demo;
mod limits;
mod modules;
mod notes;
mod options;
mod readings;
mod settings_window;
mod shelf;
mod usage;

use std::{
    error::Error,
    fs::{self, File, TryLockError},
    path::Path,
};

use controller::Controller;
use options::Options;

fn main() -> Result<(), Box<dyn Error>> {
    let options = Options::parse(std::env::args().skip(1))?;
    // Two panels at the same edge would cover each other. The lock lasts as long as the file.
    let _lock = match &options.data_dir {
        Some(folder) if !options.allow_multiple => match lock(folder)? {
            Some(file) => Some(file),
            None => {
                eprintln!("NimbTray is already running");
                return Ok(());
            }
        },
        _ => None,
    };

    nimb_shell::install(options.backdrop)?;
    let controller = Controller::new(&options)?;
    if options.demo {
        demo::fill(controller.panel(), controller.rest());
    }
    slint::run_event_loop_until_quit()?;
    Ok(())
}

/// Returns `None` when another copy holds the lock.
fn lock(folder: &Path) -> Result<Option<File>, Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    let file = File::create(folder.join("nimbtray.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}
