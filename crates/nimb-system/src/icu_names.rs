//! ICU, the library that every Windows since version 1903 has, every macOS, and nearly every Linux
//! desktop. Here it tells the names of languages.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    mem::transmute,
    sync::OnceLock,
};

/// Above zero it is an error, and nothing is done by a call that gets one.
pub type Status = c_int;

/// How to find a function of the library.
#[cfg(windows)]
pub fn symbols() -> Option<impl Fn(&CStr) -> Option<*const c_void>> {
    use windows::{
        Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        },
        core::{PCSTR, w},
    };

    // SAFETY: only the folder of the system is searched, so no other file with this name is taken.
    let library =
        unsafe { LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()?;
    Some(move |name: &CStr| {
        // SAFETY: the library is loaded, and the name ends with a zero byte.
        let found = unsafe { GetProcAddress(library, PCSTR(name.as_ptr().cast())) };
        found.map(|function| function as *const c_void)
    })
}

#[cfg(target_os = "macos")]
pub fn symbols() -> Option<impl Fn(&CStr) -> Option<*const c_void>> {
    const PATH: &CStr = c"/usr/lib/libicucore.A.dylib";
    // SAFETY: loads a library of the system by its absolute path.
    let library = unsafe { libc::dlopen(PATH.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    (!library.is_null()).then_some(move |name: &CStr| {
        // SAFETY: the library is loaded, and the name ends with a zero byte.
        let found = unsafe { libc::dlsym(library, name.as_ptr()) };
        (!found.is_null()).then_some(found.cast_const())
    })
}

/// Every version has a file and functions of its own, and a system can have several. A desktop has
/// one for its own programs.
#[cfg(target_os = "linux")]
pub fn symbols() -> Option<impl Fn(&CStr) -> Option<*const c_void>> {
    /// Far enough in both directions: there is a new one twice a year.
    const VERSIONS: std::ops::Range<u32> = 50..120;

    let open = |version: u32| {
        let name = CString::new(format!("libicuuc.so.{version}")).ok()?;
        // SAFETY: loads a library by its name from the folders of the system.
        let library = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        (!library.is_null()).then_some((version, library))
    };
    let (version, library) = VERSIONS.rev().find_map(open)?;
    Some(move |name: &CStr| {
        let name = CString::new(format!("{}_{version}", name.to_str().ok()?)).ok()?;
        // SAFETY: the library is loaded, and the name ends with a zero byte.
        let found = unsafe { libc::dlsym(library, name.as_ptr()) };
        (!found.is_null()).then_some(found.cast_const())
    })
}

type Named = unsafe extern "C" fn(*const c_char, *const c_char, *mut u16, i32, *mut Status) -> i32;

/// The name of a language such as "pt-BR", in the language `shown_in`.
pub fn language_name(language: &str, shown_in: &str) -> Option<String> {
    static NAMED: OnceLock<Option<Named>> = OnceLock::new();
    let load = || {
        let found = symbols()?(c"uloc_getDisplayName")?;
        // SAFETY: this is the signature of uloc.h, which ICU keeps stable. The library is never
        // unloaded.
        Some(unsafe { transmute::<*const c_void, Named>(found) })
    };
    let named = (*NAMED.get_or_init(load))?;
    // The library divides the parts of a name in its own way.
    let of = |name: &str| CString::new(name.replace('-', "_")).ok();
    let (language, shown_in) = (of(language)?, of(shown_in)?);
    let (mut buffer, mut status) = ([0; 128], 0);
    // SAFETY: both names end with a zero byte, and the length is that of the buffer.
    let length = unsafe {
        let room = buffer.len() as i32;
        named(language.as_ptr(), shown_in.as_ptr(), buffer.as_mut_ptr(), room, &mut status)
    };
    let found = buffer.get(..usize::try_from(length).ok()?).filter(|_| status <= 0)?;
    let name = String::from_utf16(found).ok()?;
    // One that it does not know comes back as it is.
    (!name.is_empty() && name.as_bytes() != language.as_bytes()).then_some(name)
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn languages_have_names() {
        let of = |language, shown_in| language_name(language, shown_in);
        // A Linux without it shows the names in English.
        if cfg!(target_os = "linux") && symbols().is_none() {
            return;
        }
        assert_eq!(of("pt-BR", "ru").as_deref(), Some("португальский (Бразилия)"));
        assert_eq!(of("th", "en").as_deref(), Some("Thai"));
        assert!(of("zh-Hans", "de").unwrap().contains("Chinesisch"));
        assert_eq!(of("qqq", "en"), None);
    }
}
