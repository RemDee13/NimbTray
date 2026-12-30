//! The applications of the start menu.

use std::path::PathBuf;

use windows::{
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{
            BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
            SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
        },
    },
    core::Result,
};

use crate::Program;

/// Both kinds of applications are in this folder of the system, and it opens them by their names.
const FOLDER: &str = "shell:AppsFolder\\";

/// Every application that the user can open. Call it on a thread of its own, because it takes a
/// moment.
pub fn programs() -> Vec<Program> {
    // SAFETY: the thread leaves COM below, after its last object is gone.
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        return Vec::new();
    }
    let found = list();
    // SAFETY: belongs to the successful call above.
    unsafe { CoUninitialize() };
    found.unwrap_or_else(|error| {
        nimb_core::log_error!("cannot list the applications: {error}");
        Vec::new()
    })
}

fn list() -> Result<Vec<Program>> {
    // SAFETY: COM is ready on this thread, and the identifier is a constant of the system.
    let folder: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) }?;
    // SAFETY: as above.
    let items: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }?;
    let mut found = Vec::new();
    loop {
        let mut next = [None];
        // The end of the list is no error of its own.
        // SAFETY: the system writes at most one object into the array.
        let _ = unsafe { items.Next(&mut next, None) };
        let [Some(item)] = next else { return Ok(found) };
        if let (Ok(name), Ok(id)) =
            (name(&item, SIGDN_NORMALDISPLAY), name(&item, SIGDN_PARENTRELATIVEPARSING))
        {
            found.push(Program { path: PathBuf::from(format!("{FOLDER}{id}")), name });
        }
    }
}

fn name(item: &IShellItem, kind: SIGDN) -> Result<String> {
    // SAFETY: the text ends with a zero, is copied at once and then given back to the system.
    unsafe {
        let text = item.GetDisplayName(kind)?;
        let copy = text.to_string();
        CoTaskMemFree(Some(text.as_ptr().cast()));
        Ok(copy?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_applications_have_names_and_places() {
        let programs = programs();
        let whole = |program: &Program| {
            !program.name.is_empty() && program.path.to_string_lossy().starts_with(FOLDER)
        };
        assert!(programs.iter().all(whole), "{programs:?}");
    }
}
