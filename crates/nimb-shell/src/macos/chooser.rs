//! Lets the user pick a file with the window of the system.

use std::path::{Path, PathBuf};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSModalResponse, NSModalResponseOK, NSOpenPanel,
    NSRunningApplication, NSSavePanel, NSStatusWindowLevel, NSWorkspace,
};
use objc2_foundation::NSString;

use super::drag::file_url;

pub const CHOOSES_FILES: bool = true;

/// Applications are files as well. Starts in `folder`. Nothing is called when the user cancels.
pub fn choose_file(folder: &Path, on_chosen: impl Fn(PathBuf) + 'static) {
    choose(folder, false, true, on_chosen);
}

pub fn choose_folder(folder: &Path, on_chosen: impl Fn(PathBuf) + 'static) {
    choose(folder, false, false, on_chosen);
}

/// A program for the command line. They live in folders that the system hides.
pub fn choose_program(on_chosen: impl Fn(PathBuf) + 'static) {
    let own = std::env::home_dir().map(|home| home.join(".local/bin"));
    let folders = own.into_iter().chain(["/opt/homebrew/bin".into(), "/usr/local/bin".into()]);
    let folder = folders.into_iter().find(|folder| folder.is_dir()).unwrap_or_else(|| "/".into());
    choose(&folder, true, true, on_chosen);
}

fn choose(folder: &Path, hidden: bool, files: bool, on_chosen: impl Fn(PathBuf) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(files);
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

/// Pictures and folders with pictures, for a window that floats over the application in front.
/// `on_done` gets nothing when the user cancels. The application in front comes back there.
pub fn choose_pictures(folder: &Path, on_done: impl Fn(Vec<PathBuf>) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let before = NSWorkspace::sharedWorkspace().frontmostApplication();
    let before = before.filter(|before| **before != *NSRunningApplication::currentApplication());
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(true);
    panel.setDirectoryURL(Some(&file_url(folder)));
    panel.setLevel(NSStatusWindowLevel + 2);
    let block = RcBlock::new({
        let panel = panel.clone();
        move |answer: NSModalResponse| {
            let chosen =
                if answer == NSModalResponseOK { panel.URLs().to_vec() } else { Vec::new() };
            let app = NSApplication::sharedApplication(mtm);
            // The user may have moved on to another application already.
            if let Some(before) = before.as_ref().filter(|_| app.isActive()) {
                app.yieldActivationToApplication(before);
                before.activateWithOptions(NSApplicationActivationOptions::empty());
            }
            let paths = chosen.iter().filter_map(|url| Some(url.path()?.to_string().into()));
            on_done(paths.collect());
        }
    });
    // Without this the keys would go to the application in front.
    #[allow(deprecated, reason = "the replacement may be refused for apps without a Dock icon")]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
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
