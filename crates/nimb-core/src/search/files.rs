//! Which files can be found, and which ones never are.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where the search looks for files. A folder of the system has another path on every computer.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Videos,
    Folder(PathBuf),
}

impl Place {
    pub const READY: [Self; 5] =
        [Self::Desktop, Self::Documents, Self::Downloads, Self::Pictures, Self::Videos];

    /// More would only make the list in the settings endless.
    pub const MOST: usize = 30;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Kind {
    Other = 0,
    Folder = 1,
    Picture = 2,
    Video = 3,
    /// It has text inside.
    Document = 4,
}

impl Kind {
    pub fn from_number(number: u8) -> Self {
        match number {
            1 => Self::Folder,
            2 => Self::Picture,
            3 => Self::Video,
            4 => Self::Document,
            _ => Self::Other,
        }
    }

    /// By the end of the name, because opening every file would take hours.
    pub fn of_file(name: &str) -> Self {
        let Some((_, end)) = name.rsplit_once('.') else { return Self::Other };
        let end = end.to_lowercase();
        let has = |list: &[&str]| list.contains(&end.as_str());
        if has(PICTURES) {
            Self::Picture
        } else if has(VIDEOS) {
            Self::Video
        } else if has(DOCUMENTS) {
            Self::Document
        } else {
            Self::Other
        }
    }
}

const PICTURES: &[&str] = &[
    "jpg", "jpeg", "png", "heic", "heif", "webp", "avif", "gif", "tif", "tiff", "bmp", "psd",
    "dng", "cr2", "cr3", "nef", "arw", "orf", "raf", "rw2", "jp2", "ico", "svg",
];
const VIDEOS: &[&str] = &[
    "mp4", "mov", "m4v", "ts", "mts", "m2ts", "3gp", "avi", "mkv", "webm", "wmv", "flv", "mpg",
    "mpeg",
];
const DOCUMENTS: &[&str] = &[
    "txt", "md", "pdf", "doc", "docx", "rtf", "odt", "pages", "html", "htm", "csv", "tsv", "xls",
    "xlsx", "ods", "numbers", "ppt", "pptx", "odp", "key", "json", "xml", "yaml", "yml", "toml",
    "log", "tex", "epub",
];

/// A folder that looks like one file. Nobody wants to find what is inside of it, and some of them
/// belong to other programs.
const BUNDLES: &[&str] = &[
    "app",
    "appex",
    "bundle",
    "framework",
    "kext",
    "plugin",
    "prefpane",
    "qlgenerator",
    "saver",
    "photoslibrary",
    "photolibrary",
    "aplibrary",
    "musiclibrary",
    "tvlibrary",
    "imovielibrary",
    "fcpbundle",
    "logicx",
    "band",
    "sparsebundle",
    "backupbundle",
    "xcodeproj",
    "xcworkspace",
    "xcarchive",
    "playground",
    "scptd",
    "rtfd",
    "pages",
    "numbers",
    "key",
    "pkg",
    "mpkg",
    "dsym",
    "lproj",
    "workflow",
    "download",
    "bzvol",
    "utm",
    "pvm",
    "vmwarevm",
];

pub fn is_bundle(name: &str) -> bool {
    let end = name.rsplit_once('.').filter(|(start, _)| !start.is_empty());
    end.is_some_and(|(_, end)| BUNDLES.contains(&end.to_lowercase().as_str()))
}

/// Folders full of files that programs have made for themselves.
const MACHINE_MADE: &[&str] = &[
    "node_modules",
    "bower_components",
    "__pycache__",
    "site-packages",
    "deriveddata",
    "venv",
    "appdata",
    "intermediates",
];

/// Whether the search goes into a folder with this name.
pub fn goes_into(name: &str) -> bool {
    let small = name.to_lowercase();
    !is_hidden(name)
        && !is_bundle(name)
        && !MACHINE_MADE.contains(&small.as_str())
        && !SECRET_FOLDERS.contains(&small.as_str())
}

/// The system does not show it either.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
        // Files of Office while a document is open, and an icon of a folder.
        || name.starts_with("~$")
        || name == "Icon\r"
        || name.eq_ignore_ascii_case("desktop.ini")
        || name.eq_ignore_ascii_case("thumbs.db")
}

const SECRET_FOLDERS: &[&str] = &["1password", "bitwarden", "keepass", "keepassxc", "keychains"];
const SECRET_ENDS: &[&str] = &[
    "pem",
    "key",
    "p12",
    "pfx",
    "p8",
    "ppk",
    "kdb",
    "kdbx",
    "keychain",
    "keychain-db",
    "jks",
    "keystore",
    "gpg",
    "pgp",
    "agilekeychain",
    "opvault",
    "1pux",
    "ovpn",
    "mobileprovision",
    "asc",
];
const SECRET_NAMES: &[&str] = &[
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "credentials",
    "authorized_keys",
    "known_hosts",
];

/// Passwords and keys. They are never found, wherever they are, and nobody can change that.
/// `is_folder` matters for a presentation, which has the same ending as a key and is a folder.
pub fn is_secret(name: &str, is_folder: bool) -> bool {
    let small = name.to_lowercase();
    if SECRET_NAMES.contains(&small.as_str()) || small == ".env" || small.starts_with(".env.") {
        return true;
    }
    if is_folder && SECRET_FOLDERS.contains(&small.as_str()) {
        return true;
    }
    let end = small.rsplit_once('.').map(|(_, end)| end);
    end.is_some_and(|end| {
        SECRET_ENDS.contains(&end) && !(is_folder && end == "key") || end == "env"
    })
}

/// The same for a whole path that something else has found.
pub fn is_shown(path: &Path) -> bool {
    let mut names = path.iter().map(|name| name.to_string_lossy()).peekable();
    while let Some(name) = names.next() {
        let is_last = names.peek().is_none();
        let fine = if is_last {
            !is_hidden(&name) && !is_secret(&name, path.is_dir())
        } else {
            goes_into(&name)
        };
        if !fine {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_the_name_says_what_it_is() {
        for (name, kind) in [
            ("Отпуск.JPG", Kind::Picture),
            ("clip.final.mov", Kind::Video),
            ("Договор аренды.docx", Kind::Document),
            ("archive.zip", Kind::Other),
            ("Makefile", Kind::Other),
        ] {
            assert_eq!(Kind::of_file(name), kind, "{name}");
            assert_eq!(Kind::from_number(kind as u8), kind);
        }
    }

    #[test]
    fn passwords_and_keys_are_never_found() {
        for name in [
            "id_rsa",
            "ID_ED25519",
            "server.pem",
            "backup.kdbx",
            ".env",
            ".env.production",
            "prod.env",
            "login.keychain-db",
            "signing.key",
        ] {
            assert!(is_secret(name, false), "{name}");
        }
        assert!(is_secret("Bitwarden", true));
        assert!(!is_secret("Bitwarden", false), "a note about it");
        assert!(!is_secret("Talk.key", true), "a presentation is a folder");
        for name in ["keys.txt", "environment.md", "Договор.pdf", "key"] {
            assert!(!is_secret(name, false), "{name}");
        }
    }

    #[test]
    fn some_folders_stay_closed() {
        for name in ["Photos Library.photoslibrary", "Safari.app", ".git", "node_modules", ".ssh"] {
            assert!(!goes_into(name), "{name}");
        }
        for name in ["Документы", "photos", "App Store pictures", ".."] {
            assert_eq!(goes_into(name), name != "..", "{name}");
        }
        assert!(!is_bundle(".app"));
    }

    #[test]
    fn a_path_is_as_good_as_all_its_parts() {
        assert!(is_shown(Path::new("Users/ann/Documents/letter.txt")));
        assert!(!is_shown(Path::new("Users/ann/.ssh/config")));
        assert!(!is_shown(Path::new("Users/ann/code/node_modules/left-pad/readme.md")));
        assert!(!is_shown(Path::new("Users/ann/Documents/server.pem")));
        assert!(!is_shown(Path::new("Users/ann/Documents/~$letter.docx")));
    }
}
