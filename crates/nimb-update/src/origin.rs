//! How this copy of NimbTray was installed, which decides who replaces it.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Our own disk image, installer, archive or AppImage. NimbTray replaces this application or
    /// program itself.
    Own(PathBuf),
    Homebrew,
    Npm,
    /// Everything else. Only the release page helps, because we do not touch what may belong to
    /// somebody else.
    Unknown,
}

impl Origin {
    /// `image` is the AppImage that this program runs from. Every other package for Linux belongs to
    /// a package manager.
    #[cfg(target_os = "linux")]
    pub fn find(image: Option<&Path>) -> Self {
        let ours = image.filter(|image| is_ours_to_change(image));
        ours.map_or(Self::Unknown, |image| Self::Own(image.to_owned()))
    }

    /// `installed` is the folder that our installer for Windows has written down.
    #[cfg(target_os = "macos")]
    pub fn find(_installed: Option<&Path>) -> Self {
        let program = std::env::current_exe().and_then(std::fs::canonicalize);
        let is_cask = ["/opt/homebrew", "/usr/local"]
            .iter()
            .any(|place| Path::new(place).join("Caskroom/nimbtray").is_dir());
        program.map_or(Self::Unknown, |program| Self::of(&program, is_cask, is_ours_to_change))
    }

    /// `installed` is the folder that our installer has written down.
    #[cfg(windows)]
    pub fn find(installed: Option<&Path>) -> Self {
        let real = |path: &Path| std::fs::canonicalize(path).ok();
        let Ok(program) = std::env::current_exe() else { return Self::Unknown };
        // A package manager may have put a link there. The real path has a form that other programs
        // do not understand, so it only answers the questions.
        let Some(there) = real(&program) else { return Self::Unknown };
        let folder = there.parent();
        let is_ours = installed.and_then(real).as_deref() == folder
            || folder.is_some_and(|folder| TEXTS.iter().all(|text| folder.join(text).is_file()));
        // Started from inside the archive, and gone soon.
        let is_passing = real(&std::env::temp_dir()).is_some_and(|temp| there.starts_with(temp));
        match Self::of_program(&there, is_ours && !is_passing, is_ours_to_change) {
            Self::Own(_) => Self::Own(program),
            other => other,
        }
    }

    /// The command that updates NimbTray in a terminal.
    pub fn command(&self) -> Option<&'static str> {
        match self {
            Self::Homebrew => Some("brew upgrade nimbtray"),
            Self::Npm => Some("npm install --global nimbtray@latest"),
            Self::Own(_) | Self::Unknown => None,
        }
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn of(program: &Path, is_cask: bool, may_change: impl Fn(&Path) -> bool) -> Self {
        if is_in(program, "node_modules") {
            return Self::Npm;
        }
        let Some(app) = application(program) else { return Self::Unknown };
        if is_cask {
            Self::Homebrew
        } else if may_change(app) {
            Self::Own(app.to_owned())
        } else {
            Self::Unknown
        }
    }

    /// On Windows, where the program is a single file.
    #[cfg(any(windows, test))]
    fn of_program(program: &Path, is_ours: bool, may_change: impl Fn(&Path) -> bool) -> Self {
        if is_in(program, "node_modules") {
            Self::Npm
        } else if is_ours
            && !MANAGERS.iter().any(|name| is_in(program, name))
            && may_change(program)
        {
            Self::Own(program.to_owned())
        } else {
            Self::Unknown
        }
    }
}

/// What the archive for Windows holds beside the program. A build from the sources has neither.
#[cfg(windows)]
const TEXTS: [&str; 2] = ["LICENSE.txt", "THIRD-PARTY.md"];
/// The folders of package managers that unpack our archive and replace it themselves.
#[cfg(any(windows, test))]
const MANAGERS: [&str; 4] = ["scoop", "chocolatey", "WinGet", "WindowsApps"];

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn is_in(program: &Path, folder: &str) -> bool {
    program.components().any(|part| part.as_os_str().eq_ignore_ascii_case(folder))
}

/// The folder `NimbTray.app` around the program, under any name that the user gave it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn application(program: &Path) -> Option<&Path> {
    let app = program.parent()?.parent()?.parent()?;
    let is_bundle = app.extension().is_some_and(|extension| extension == "app")
        && program.parent()?.ends_with("Contents/MacOS");
    is_bundle.then_some(app)
}

/// Not on the disk image itself, not in the hidden copy that macOS makes of a download, and not
/// in a folder of another user or of the administrator.
#[cfg(unix)]
fn is_ours_to_change(app: &Path) -> bool {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};

    let may_write = |path: &Path| {
        let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return false };
        // SAFETY: `path` ends with a zero and lives longer than the call.
        unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
    };
    may_write(app) && app.parent().is_some_and(may_write)
}

/// Not in a folder that only an administrator may change. It opens the program and its folder with
/// the rights that an update needs, and changes nothing.
#[cfg(windows)]
fn is_ours_to_change(program: &Path) -> bool {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};

    const DELETE: u32 = 0x1_0000;
    const FILE_ADD_FILE: u32 = 2;
    const FILE_ADD_SUBDIRECTORY: u32 = 4;
    /// Without it only files can be opened, and no folders.
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let may = |path: &Path, rights| {
        let mut options = OpenOptions::new();
        let result =
            options.access_mode(rights).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path);
        // Windows looks at the rights first. An antivirus program that holds the file lets go soon.
        result.map_or_else(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION), |_| true)
    };
    may(program, DELETE)
        && program.parent().is_some_and(|folder| may(folder, FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_application_is_replaced() {
        let of = |program: &str, is_cask, may_change| {
            Origin::of(Path::new(program), is_cask, |_| may_change)
        };
        let installed = "/Applications/NimbTray.app/Contents/MacOS/nimbtray";
        let own = Origin::Own("/Applications/NimbTray.app".into());
        assert_eq!(of(installed, false, true), own);
        assert_eq!(of(installed, false, false), Origin::Unknown, "read only");
        assert_eq!(of(installed, true, true), Origin::Homebrew);
        let npm = "/opt/homebrew/lib/node_modules/nimbtray-darwin-arm64/NimbTray.app/Contents/MacOS/nimbtray";
        assert_eq!(of(npm, false, true), Origin::Npm);
        assert_eq!(of(npm, true, true), Origin::Npm);
        for built in ["/src/target/release/nimbtray", "/nimbtray", "/a.app/nimbtray"] {
            assert_eq!(of(built, false, true), Origin::Unknown, "{built}");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn an_appimage_is_replaced_where_the_user_may_write() {
        let file = std::env::current_exe().ok();
        let own = Origin::find(file.as_deref());
        assert_eq!(Some(own), file.map(Origin::Own));
        assert_eq!(Origin::find(None), Origin::Unknown, "a package or a build from the sources");
        assert_eq!(Origin::find(Some(Path::new("/proc/version"))), Origin::Unknown, "read only");
    }

    #[test]
    fn on_windows_only_our_installer_and_archive_are_replaced() {
        let of = |program: &str, is_ours, may_change| {
            Origin::of_program(Path::new(program), is_ours, |_| may_change)
        };
        let installed = "/Users/Анна/AppData/Local/Programs/NimbTray/NimbTray.exe";
        assert_eq!(of(installed, true, true), Origin::Own(installed.into()));
        assert_eq!(of(installed, true, false), Origin::Unknown, "only an administrator may");
        assert_eq!(of(installed, false, true), Origin::Unknown, "a build from the sources");
        // npm puts both texts beside the program as well.
        let npm = "/Users/anna/AppData/Roaming/npm/node_modules/nimbtray/node_modules/@remdee1396/nimbtray-win32-x64/NimbTray.exe";
        for (is_ours, may_change) in [(true, true), (true, false), (false, true)] {
            assert_eq!(of(npm, is_ours, may_change), Origin::Npm);
        }
        for managed in [
            "/Users/anna/scoop/apps/nimbtray/0.5.0/NimbTray.exe",
            "/ProgramData/Chocolatey/lib/nimbtray/tools/NimbTray.exe",
            "/Users/anna/AppData/Local/Microsoft/WinGet/Packages/nimbtray/NimbTray.exe",
        ] {
            assert_eq!(of(managed, true, true), Origin::Unknown, "{managed}");
        }
    }
}
