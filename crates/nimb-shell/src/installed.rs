//! What our installer for Windows has written into the list of installed programs. An update from
//! inside the program runs no installer, so the version there has to be corrected.

#[cfg(windows)]
pub use imp::{correct_installed_version, installed_in};

/// The folder that the installer has written down.
#[cfg(not(windows))]
pub fn installed_in() -> Option<std::path::PathBuf> {
    None
}

#[cfg(windows)]
mod imp {
    use std::{
        env, fs, io,
        path::{Path, PathBuf},
    };

    use windows::{
        Win32::{
            Foundation::ERROR_SUCCESS,
            System::Registry::{
                HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
            },
        },
        core::{PCWSTR, w},
    };

    /// The installer builds it from its `AppId`, see `packaging/windows/nimbtray.iss`.
    pub(super) const ENTRY: PCWSTR = w!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{F6EFE258-3B12-4E30-AF13-D189EC30CA89}_is1"
    );
    const FOLDER: PCWSTR = w!("InstallLocation");
    const VERSION: PCWSTR = w!("DisplayVersion");
    /// Longer than any path of a program.
    const LONGEST: usize = 1024;

    /// The folder that the installer has written down.
    pub fn installed_in() -> Option<PathBuf> {
        read(FOLDER).filter(|folder| !folder.is_empty()).map(PathBuf::from)
    }

    /// Writes the version of this program into its entry, if the entry is about this program and
    /// names another one.
    pub fn correct_installed_version(version: &str) -> io::Result<()> {
        let real = |path: &Path| fs::canonicalize(path).ok();
        let here = env::current_exe().ok().and_then(|program| real(program.parent()?));
        let is_this = here.is_some() && installed_in().and_then(|folder| real(&folder)) == here;
        if !is_this || read(VERSION).as_deref() == Some(version) {
            return Ok(());
        }
        let text: Vec<u16> = version.encode_utf16().chain([0]).collect();
        let size = u32::try_from(size_of_val(text.as_slice())).map_err(io::Error::other)?;
        // SAFETY: the names are constant, and the pointer and the size belong to `text`, which
        // outlives the call.
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                ENTRY,
                VERSION,
                REG_SZ.0,
                Some(text.as_ptr().cast()),
                size,
            )
        };
        result.ok().map_err(io::Error::other)
    }

    fn read(name: PCWSTR) -> Option<String> {
        let mut text = vec![0_u16; LONGEST];
        let mut size = u32::try_from(size_of_val(text.as_slice())).ok()?;
        // SAFETY: the names are constant, `size` is the length of the buffer in bytes, and the
        // system writes no more than that.
        let result = unsafe {
            let buffer = Some(text.as_mut_ptr().cast());
            RegGetValueW(
                HKEY_CURRENT_USER,
                ENTRY,
                name,
                RRF_RT_REG_SZ,
                None,
                buffer,
                Some(&mut size),
            )
        };
        if result != ERROR_SUCCESS {
            return None;
        }
        // The size counts the final zero as well.
        text.truncate(size as usize / 2);
        let end = text.iter().position(|unit| *unit == 0).unwrap_or(text.len());
        String::from_utf16(text.get(..end)?).ok()
    }
}

#[cfg(all(test, windows))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_belongs_to_our_installer() {
        let script = include_str!("../../../packaging/windows/nimbtray.iss");
        // SAFETY: a constant text with a final zero.
        let entry = unsafe { imp::ENTRY.to_string() }.unwrap();
        let id = entry.rsplit('\\').next().unwrap().strip_suffix("_is1").unwrap();
        // In the script the first brace is doubled.
        assert!(script.contains(&format!("AppId={{{id}")), "{id}");
    }

    #[test]
    fn a_program_from_elsewhere_changes_nothing() {
        correct_installed_version("9.9.9").unwrap();
    }
}
