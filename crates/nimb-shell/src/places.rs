//! The folders of the user, and whether the system lets this program look into them.

use std::path::{Path, PathBuf};

use nimb_core::search::files::Place;

/// Whether the system asks the user about some folders, see [`is_guarded`].
pub const GUARDS_FOLDERS: bool = cfg!(target_os = "macos");

/// `None` if this user has no such folder.
pub fn path_of(place: &Place) -> Option<PathBuf> {
    match place {
        Place::Folder(path) => Some(path.clone()),
        ready => known(ready).filter(|path| path.is_absolute()),
    }
}

#[cfg(target_os = "macos")]
fn known(place: &Place) -> Option<PathBuf> {
    let name = match place {
        Place::Desktop => "Desktop",
        Place::Documents => "Documents",
        Place::Downloads => "Downloads",
        Place::Pictures => "Pictures",
        Place::Videos => "Movies",
        Place::Folder(_) => return None,
    };
    // The names on the disk are the same in every language.
    Some(std::env::home_dir()?.join(name))
}

/// The names on the disk are in the language that the user had at the first login, and a file
/// tells them.
#[cfg(not(any(target_os = "macos", windows)))]
fn known(place: &Place) -> Option<PathBuf> {
    let (key, name) = match place {
        Place::Desktop => ("XDG_DESKTOP_DIR", "Desktop"),
        Place::Documents => ("XDG_DOCUMENTS_DIR", "Documents"),
        Place::Downloads => ("XDG_DOWNLOAD_DIR", "Downloads"),
        Place::Pictures => ("XDG_PICTURES_DIR", "Pictures"),
        Place::Videos => ("XDG_VIDEOS_DIR", "Videos"),
        Place::Folder(_) => return None,
    };
    let home = std::env::home_dir()?;
    let settings = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let settings = settings.filter(|path| path.is_absolute());
    let settings = settings.unwrap_or_else(|| home.join(".config"));
    let text = std::fs::read_to_string(settings.join("user-dirs.dirs")).unwrap_or_default();
    let own = crate::desktop_entry::user_folder(&text, key, &home);
    Some(own.unwrap_or_else(|| home.join(name))).filter(|path| *path != home)
}

/// The user can have moved them to another disk or into a cloud.
#[cfg(windows)]
fn known(place: &Place) -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures,
            FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
        },
    };

    let id = match place {
        Place::Desktop => &FOLDERID_Desktop,
        Place::Documents => &FOLDERID_Documents,
        Place::Downloads => &FOLDERID_Downloads,
        Place::Pictures => &FOLDERID_Pictures,
        Place::Videos => &FOLDERID_Videos,
        Place::Folder(_) => return None,
    };
    // SAFETY: the identifier is a constant, and the current user is meant.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: the system has written a text with an end.
    let text = unsafe { path.to_string() };
    // SAFETY: the text belongs to this function, and nobody uses it after this.
    unsafe { CoTaskMemFree(Some(path.as_ptr().cast())) };
    text.ok().map(PathBuf::from)
}

/// Whether the system asks the user before this program can look into the folder for the first
/// time.
pub fn is_guarded(path: &Path) -> bool {
    if !GUARDS_FOLDERS {
        return false;
    }
    let own = |home: PathBuf| {
        let guarded = ["Desktop", "Documents", "Downloads", "Library"];
        guarded.iter().any(|name| path.starts_with(home.join(name)))
    };
    path.starts_with("/Volumes") || std::env::home_dir().is_some_and(own)
}

/// Whether the user lets this program see the whole disk. The system asks nothing because of this
/// question. Always true where there is no such permission.
pub fn sees_whole_disk() -> bool {
    if GUARDS_FOLDERS {
        // The list of the permissions itself. It is opened and not read.
        let list = "Library/Application Support/com.apple.TCC/TCC.db";
        std::env::home_dir().is_some_and(|home| std::fs::File::open(home.join(list)).is_ok())
    } else {
        true
    }
}

/// The name of a folder as the user sees it, in their own language.
pub fn folder_name(path: &Path) -> String {
    #[cfg(target_os = "macos")]
    if let Some(name) = crate::imp::bundle_name(path) {
        return name;
    }
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_of_the_user_have_their_paths() {
        for ready in Place::READY {
            let path = path_of(&ready);
            assert!(path.is_none_or(|path| path.is_absolute()), "{ready:?}");
        }
        let own = Path::new("/somewhere/else");
        assert_eq!(path_of(&Place::Folder(own.into())).as_deref(), Some(own));
        assert_eq!(folder_name(own), "else");
        assert!(!is_guarded(own));
        let desktop = path_of(&Place::Desktop).map(|path| is_guarded(&path.join("deep")));
        assert!(desktop.is_none_or(|guarded| guarded == cfg!(target_os = "macos")));
    }
}
