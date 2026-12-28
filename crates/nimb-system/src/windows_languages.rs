//! The language of a text, as Windows guesses it.
//!
//! The library is loaded for the first text, because hardly anybody needs it.

use std::{
    ffi::c_void,
    mem::{size_of, transmute},
    ptr::{null, null_mut},
    slice,
    sync::OnceLock,
};

use windows::{
    Win32::{
        Globalization::{
            ELS_GUID_LANGUAGE_DETECTION, MAPPING_ENUM_OPTIONS, MAPPING_OPTIONS,
            MAPPING_PROPERTY_BAG, MAPPING_SERVICE_INFO,
        },
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{HRESULT, PCSTR, PCWSTR, s, w},
};

type GetServices = unsafe extern "system" fn(
    *const MAPPING_ENUM_OPTIONS,
    *mut *mut MAPPING_SERVICE_INFO,
    *mut u32,
) -> HRESULT;
type Recognize = unsafe extern "system" fn(
    *const MAPPING_SERVICE_INFO,
    PCWSTR,
    u32,
    u32,
    *const MAPPING_OPTIONS,
    *mut MAPPING_PROPERTY_BAG,
) -> HRESULT;
type FreeBag = unsafe extern "system" fn(*const MAPPING_PROPERTY_BAG) -> HRESULT;
type FreeServices = unsafe extern "system" fn(*const MAPPING_SERVICE_INFO) -> HRESULT;

struct Library {
    services: GetServices,
    recognize: Recognize,
    free_bag: FreeBag,
    free_services: FreeServices,
}

fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    let load = || {
        // SAFETY: only the folder of the system is searched, and the library is never unloaded.
        let module =
            unsafe { LoadLibraryExW(w!("elscore.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) };
        let module = module.ok()?;
        // SAFETY: the module is loaded, and the name ends with a zero byte.
        let find = |name: PCSTR| unsafe { GetProcAddress(module, name) };
        type Found = unsafe extern "system" fn() -> isize;
        // SAFETY: these are the signatures of elscore.h.
        unsafe {
            Some(Library {
                services: transmute::<Found, GetServices>(find(s!("MappingGetServices"))?),
                recognize: transmute::<Found, Recognize>(find(s!("MappingRecognizeText"))?),
                free_bag: transmute::<Found, FreeBag>(find(s!("MappingFreePropertyBag"))?),
                free_services: transmute::<Found, FreeServices>(find(s!("MappingFreeServices"))?),
            })
        }
    };
    LIBRARY.get_or_init(load).as_ref()
}

/// The languages that a text can be in, such as "pt", the most likely one first. Empty if the
/// system does not know.
pub fn languages_of(text: &str) -> Vec<String> {
    let text: Vec<u16> = text.encode_utf16().collect();
    let Ok(length) = u32::try_from(text.len()) else { return Vec::new() };
    let Some(library) = library().filter(|_| length > 0) else { return Vec::new() };
    let mut guid = ELS_GUID_LANGUAGE_DETECTION;
    let options = MAPPING_ENUM_OPTIONS {
        Size: size_of::<MAPPING_ENUM_OPTIONS>(),
        pGuid: &mut guid,
        ..MAPPING_ENUM_OPTIONS::default()
    };
    let (mut services, mut count) = (null_mut(), 0);
    // SAFETY: the options live longer than the call, and both results point to live variables.
    let found = unsafe { (library.services)(&options, &mut services, &mut count) };
    if found.is_err() || services.is_null() || count == 0 {
        return Vec::new();
    }
    let mut bag = MAPPING_PROPERTY_BAG {
        Size: size_of::<MAPPING_PROPERTY_BAG>(),
        ..MAPPING_PROPERTY_BAG::default()
    };
    // SAFETY: there is at least one service, and the length is that of the text.
    let done = unsafe {
        let text = PCWSTR(text.as_ptr());
        (library.recognize)(services, text, length, 0, null(), &mut bag)
    };
    let mut languages = Vec::new();
    if done.is_ok() {
        if bag.dwRangesCount > 0 && !bag.prgResultRanges.is_null() {
            // SAFETY: the system has just filled in the first range, and says how long it is.
            let names = unsafe {
                let range = &*bag.prgResultRanges;
                units(range.pData, range.dwDataSize)
            };
            // Each name ends with a zero, and one more is after the last one.
            let names = names.split(|unit| *unit == 0).take_while(|name| !name.is_empty());
            languages.extend(names.map(String::from_utf16_lossy));
        }
        // SAFETY: the system has filled the bag, and nothing points into it any more.
        let _ = unsafe { (library.free_bag)(&bag) };
    }
    // SAFETY: the list came from the system, and is not used after this.
    let _ = unsafe { (library.free_services)(services) };
    languages
}

/// # Safety
///
/// Unless it is null, `data` has to point to so many bytes, which stay as they are.
unsafe fn units<'a>(data: *const c_void, bytes: u32) -> &'a [u16] {
    if data.is_null() {
        return &[];
    }
    // SAFETY: the caller promises it.
    unsafe { slice::from_raw_parts(data.cast(), bytes as usize / size_of::<u16>()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_has_its_language() {
        for (text, language) in [
            ("The weather is very nice today, let us go for a walk.", "en"),
            ("Сегодня очень хорошая погода, пойдём гулять.", "ru"),
            ("Das Wetter ist heute sehr schön, lass uns spazieren gehen.", "de"),
        ] {
            let found = languages_of(text);
            assert_eq!(found.first().map(String::as_str), Some(language), "{found:?}");
        }
        assert!(languages_of("").is_empty());
    }
}
