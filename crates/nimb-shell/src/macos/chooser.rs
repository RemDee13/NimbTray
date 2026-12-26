//! Lets the user pick a file with the window of the system.

use std::path::{Path, PathBuf};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel};

use super::drag::file_url;

pub const CHOOSES_FILES: bool = true;

/// Applications are files as well. Starts in `folder`. Nothing is called when the user cancels.
pub fn choose_file(folder: &Path, on_chosen: impl Fn(PathBuf) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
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
