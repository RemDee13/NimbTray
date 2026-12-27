//! Lets the user pick a file with the window of the system.

use std::path::{Path, PathBuf};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSavePanel};
use objc2_foundation::NSString;

use super::drag::file_url;

pub const CHOOSES_FILES: bool = true;

/// Applications are files as well. Starts in `folder`. Nothing is called when the user cancels.
pub fn choose_file(folder: &Path, on_chosen: impl Fn(PathBuf) + 'static) {
    choose(folder, false, on_chosen);
}

/// A program for the command line. They live in folders that the system hides.
pub fn choose_program(on_chosen: impl Fn(PathBuf) + 'static) {
    let own = std::env::home_dir().map(|home| home.join(".local/bin"));
    let folders = own.into_iter().chain(["/opt/homebrew/bin".into(), "/usr/local/bin".into()]);
    let folder = folders.into_iter().find(|folder| folder.is_dir()).unwrap_or_else(|| "/".into());
    choose(&folder, true, on_chosen);
}

fn choose(folder: &Path, hidden: bool, on_chosen: impl Fn(PathBuf) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setShowsHiddenFiles(hidden);
    panel.setDirectoryURL(Some(&file_url(folder)));
    let block = RcBlock::new({
        let panel = panel.clone();
        move |answer: NSModalResponse| {
            let path = (answer == NSModalResponseOK).then(|| panel.URL()?.path()).flatten();
            if let Some(path) = path {
                on_chosen(path.to_string().into());
            }
        }
    });
    panel.beginWithCompletionHandler(&block);
}

/// Asks where to put a new file and suggests `name`. Nothing is called when the user cancels.
pub fn save_file(name: &str, on_chosen: impl Fn(PathBuf) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let panel = NSSavePanel::savePanel(mtm);
    panel.setCanCreateDirectories(true);
    panel.setNameFieldStringValue(&NSString::from_str(name));
    let block = RcBlock::new({
        let panel = panel.clone();
        move |answer: NSModalResponse| {
            let path = (answer == NSModalResponseOK).then(|| panel.URL()?.path()).flatten();
            if let Some(path) = path {
                on_chosen(path.to_string().into());
            }
        }
    });
    panel.beginWithCompletionHandler(&block);
}
