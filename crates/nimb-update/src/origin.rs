//! How this copy of NimbTray was installed, which decides who replaces it.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Our own disk image. NimbTray replaces this application itself.
    Own(PathBuf),
    Homebrew,
    Npm,
    /// Everything else. Only the release page helps, because we do not touch what may belong to
    /// somebody else.
    Unknown,
}

impl Origin {
    pub fn find() -> Self {
        let program = std::env::current_exe().and_then(std::fs::canonicalize);
        let is_cask = ["/opt/homebrew", "/usr/local"]
            .iter()
            .any(|place| Path::new(place).join("Caskroom/nimbtray").is_dir());
        program.map_or(Self::Unknown, |program| Self::of(&program, is_cask, is_ours_to_change))
    }

    /// The command that updates NimbTray in a terminal.
    pub fn command(&self) -> Option<&'static str> {
        match self {
            Self::Homebrew => Some("brew upgrade nimbtray"),
            Self::Npm => Some("npm install --global nimbtray@latest"),
            Self::Own(_) | Self::Unknown => None,
        }
    }

    fn of(program: &Path, is_cask: bool, may_change: impl Fn(&Path) -> bool) -> Self {
        if program.components().any(|part| part.as_os_str() == "node_modules") {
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
}

/// The folder `NimbTray.app` around the program, under any name that the user gave it.
fn application(program: &Path) -> Option<&Path> {
    let app = program.parent()?.parent()?.parent()?;
    let is_bundle = app.extension().is_some_and(|extension| extension == "app")
        && program.parent()?.ends_with("Contents/MacOS");
    is_bundle.then_some(app)
}

/// Not on the disk image itself, not in the hidden copy that macOS makes of a download, and not
/// in a folder of another user.
#[cfg(target_os = "macos")]
fn is_ours_to_change(app: &Path) -> bool {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};

    let may_write = |path: &Path| {
        let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return false };
        // SAFETY: `path` ends with a zero and lives longer than the call.
        unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
    };
    may_write(app) && app.parent().is_some_and(may_write)
}

/// Nobody has tried it on another system yet, see docs/updates.md.
#[cfg(not(target_os = "macos"))]
fn is_ours_to_change(_app: &Path) -> bool {
    false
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
}
