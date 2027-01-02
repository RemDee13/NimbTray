//! The signed list of a release, `update.toml`.

use std::collections::BTreeMap;

use nimb_core::version::Version;
use serde::Deserialize;

/// The format that this version understands.
const FORMAT: u32 = 1;

/// The name of the package for this build, or `None` if we make none for this system.
pub(crate) const PACKAGE: Option<&str> = if cfg!(all(target_os = "macos", target_arch = "aarch64"))
{
    Some("macos-apple-silicon")
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some("macos-intel")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("windows-x64")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("linux-x64")
} else {
    None
};

/// How the name of a package ends. An AppImage is the program itself, without an archive.
const ENDINGS: [&str; 2] = [".zip", ".AppImage"];

/// A version that can be installed here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// This version has already been tried here and did not start.
    pub failed_before: bool,
    /// And the reason was that Windows did not let it run.
    pub blocked: bool,
    /// Missing when only the release page can help.
    pub(crate) package: Option<Package>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Package {
    pub file: String,
    pub size: u64,
    /// The oldest system that can run it. On Linux it is the version of the C library.
    system: String,
    pub signature: String,
}

#[derive(Deserialize)]
struct List {
    format: u32,
    /// Has this place in every format.
    version: String,
    #[serde(default)]
    packages: BTreeMap<String, toml::Value>,
}

/// Returns `None` when the release has nothing for this system. The signature of `text` must have
/// been checked.
pub(crate) fn read(text: &str, name: Option<&str>, system: Option<Vec<u32>>) -> Option<Release> {
    let mut list: List = toml::from_str(text)
        .map_err(|error| nimb_core::log_error!("the list of the release cannot be read: {error}"))
        .ok()?;
    // Exactly as we write it, because the address of the package is made from it.
    let version =
        Version::parse(&list.version).filter(|version| version.to_string() == list.version)?;
    let only_page = Release { version, failed_before: false, blocked: false, package: None };
    let Some(name) = name.filter(|_| list.format == FORMAT) else { return Some(only_page) };
    let package: Package = list.packages.remove(name)?.try_into().ok()?;
    let needed = numbers(&package.system)?;
    if system.is_some_and(|system| system < needed) {
        return None;
    }
    let package = Some(package).filter(|package| is_plain(&package.file));
    Some(Release { package, ..only_page })
}

impl Package {
    /// Its name without the ending, which is also that of the folder in an archive.
    pub fn name(&self) -> &str {
        ENDINGS.iter().find_map(|ending| self.file.strip_suffix(ending)).unwrap_or(&self.file)
    }
}

/// The name of a package and nothing that leads to another folder.
fn is_plain(file: &str) -> bool {
    let known = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte);
    ENDINGS.iter().any(|ending| file.ends_with(ending))
        && !file.starts_with(['.', '-'])
        && file.bytes().all(known)
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.trim().split('.').map(|number| number.parse().ok()).collect()
}

/// The version of the system, where it is known.
pub(crate) fn system() -> Option<Vec<u32>> {
    #[cfg(target_os = "macos")]
    {
        let mut text = [0_u8; 32];
        let mut length = text.len();
        // SAFETY: the name ends with a zero, `text` has room for `length` bytes, and nothing is
        // changed in the system.
        let failed = unsafe {
            libc::sysctlbyname(
                c"kern.osproductversion".as_ptr(),
                text.as_mut_ptr().cast(),
                &raw mut length,
                std::ptr::null_mut(),
                0,
            )
        };
        let text = text.get(..length).filter(|_| failed == 0)?;
        numbers(std::str::from_utf8(text).ok()?.trim_end_matches('\0'))
    }
    #[cfg(target_os = "linux")]
    {
        // SAFETY: the function takes nothing and returns a text that ends with a zero and stays.
        let text = unsafe { std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()) };
        numbers(text.to_str().ok()?)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const TEXT: &str = r#"
        format = 1
        version = "0.1.1"
        later = "unknown fields are skipped"
        [packages.mac]
        file = "NimbTray-0.1.1-mac.zip"
        size = 9
        system = "14.0"
        signature = "s"
        [packages.broken]
        file = 1
    "#;

    fn on(name: Option<&str>, system: &str) -> Option<Release> {
        read(TEXT, name, numbers(system))
    }

    #[test]
    fn everybody_finds_only_their_own_package() {
        let release = on(Some("mac"), "14.0").unwrap();
        assert_eq!(release.version, Version(0, 1, 1));
        assert_eq!(release.package.unwrap().file, "NimbTray-0.1.1-mac.zip");
        assert!(on(Some("mac"), "27.2.1").is_some());
        assert_eq!(on(Some("mac"), "13.9.9"), None, "the system is too old");
        assert!(read(TEXT, Some("mac"), None).is_some(), "the system is unknown");
        assert_eq!(on(Some("windows"), "10"), None, "not in this release");
        assert_eq!(on(Some("broken"), "10"), None);
        assert_eq!(on(None, "1").unwrap().package, None, "only the page");
    }

    #[test]
    fn a_later_format_leads_to_the_release_page() {
        let release = read("format = 2\nversion = \"3.0.0\"\npackages = {}", Some("mac"), None);
        let release = release.unwrap();
        assert_eq!((release.version, release.package), (Version(3, 0, 0), None));
    }

    #[test]
    fn nothing_leads_out_of_our_releases() {
        for wrong in
            ["../a.zip", "a/b.zip", "a\\b.zip", ".zip", "-o.zip", "a.dmg", "a b.zip", "ä.zip"]
        {
            assert!(!is_plain(wrong), "{wrong}");
        }
        for wrong in ["../a.AppImage", ".AppImage", "a.appimage", "a.AppImage.sh"] {
            assert!(!is_plain(wrong), "{wrong}");
        }
        assert!(is_plain("NimbTray-0.6.0-linux-x64.AppImage"));
        let text = TEXT.replace("NimbTray-0.1.1-mac", "x/../../y");
        assert_eq!(read(&text, Some("mac"), None).unwrap().package, None);
        for wrong in ["0.1.1-rc.1", " 0.1.1", "0.1", "0.01.1", "../../x"] {
            let text = TEXT.replace("\"0.1.1\"", &format!("{wrong:?}"));
            assert_eq!(read(&text, Some("mac"), None), None, "{wrong}");
        }
        assert_eq!(read("not a list", Some("mac"), None), None);
    }

    #[test]
    #[cfg(not(windows))]
    fn the_system_names_its_version() {
        let oldest = if cfg!(target_os = "macos") { vec![14, 0] } else { vec![2, 17] };
        assert!(system().unwrap() >= oldest);
    }
}
