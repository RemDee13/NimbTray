//! Time zones from ICU, the library that every Windows since version 1903 has.
//!
//! It knows the zones by the names of the IANA database and is updated together with the system.
//! macOS has the same library, so the tests there compare what this reads with the files of the
//! database.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    mem::transmute,
    sync::OnceLock,
};

use nimb_core::world::zone::Zone;

/// The changes that are asked for, in seconds since 1970: until the year 2100. The library has no
/// end, because it knows the rules as well.
const UNTIL: i64 = 4_102_444_800;
/// Two in a year is the usual number, and a zone with twice as many for all that time is an error.
const MOST_CHANGES: usize = 4 * 130;

type Calendar = *mut c_void;
/// Above zero it is an error, and nothing is done by a call that gets one.
type Status = c_int;

type Open = unsafe extern "C" fn(*const u16, i32, *const c_char, c_int, *mut Status) -> Calendar;
type Close = unsafe extern "C" fn(Calendar);
type SetTime = unsafe extern "C" fn(Calendar, f64, *mut Status);
type Field = unsafe extern "C" fn(Calendar, c_int, *mut Status) -> i32;
type Change = unsafe extern "C" fn(Calendar, c_int, *mut f64, *mut Status) -> i8;
type Known = unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i8, *mut Status) -> i32;
type OfWindows =
    unsafe extern "C" fn(*const u16, i32, *const c_char, *mut u16, i32, *mut Status) -> i32;

const GREGORIAN: c_int = 1;
const ZONE_OFFSET: c_int = 15;
const SUMMER_OFFSET: c_int = 16;
const NEXT: c_int = 0;

struct Library {
    open: Open,
    close: Close,
    set_time: SetTime,
    field: Field,
    change: Change,
    known: Known,
    of_windows: OfWindows,
}

/// Loaded when the first zone is wanted, and never when nobody opens the page.
fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY.get_or_init(Library::load).as_ref()
}

impl Library {
    fn load() -> Option<Self> {
        let find = symbols()?;
        // SAFETY: these are the signatures of ucal.h, which ICU keeps stable. The library is
        // never unloaded, so the functions stay where they are.
        unsafe {
            Some(Self {
                open: transmute::<*const c_void, Open>(find(c"ucal_open")?),
                close: transmute::<*const c_void, Close>(find(c"ucal_close")?),
                set_time: transmute::<*const c_void, SetTime>(find(c"ucal_setMillis")?),
                field: transmute::<*const c_void, Field>(find(c"ucal_get")?),
                change: transmute::<*const c_void, Change>(find(
                    c"ucal_getTimeZoneTransitionDate",
                )?),
                known: transmute::<*const c_void, Known>(find(c"ucal_getCanonicalTimeZoneID")?),
                of_windows: transmute::<*const c_void, OfWindows>(find(
                    c"ucal_getTimeZoneIDForWindowsID",
                )?),
            })
        }
    }

    /// A calendar takes any name and shows Greenwich for one that it does not know.
    fn knows(&self, name: &[u16]) -> bool {
        let (mut buffer, mut of_system, mut status) = ([0; 128], 0, 0);
        // SAFETY: both lengths are those of the slices, and the rest are places on the stack.
        unsafe {
            let (length, room) = (name.len() as i32, buffer.len() as i32);
            let result = buffer.as_mut_ptr();
            (self.known)(name.as_ptr(), length, result, room, &mut of_system, &mut status);
        }
        status <= 0 && of_system != 0
    }
}

/// How to find a function of the library.
#[cfg(windows)]
fn symbols() -> Option<impl Fn(&CStr) -> Option<*const c_void>> {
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
fn symbols() -> Option<impl Fn(&CStr) -> Option<*const c_void>> {
    const PATH: &CStr = c"/usr/lib/libicucore.A.dylib";
    // SAFETY: loads a library of the system by its absolute path.
    let library = unsafe { libc::dlopen(PATH.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    (!library.is_null()).then_some(move |name: &CStr| {
        // SAFETY: the library is loaded, and the name ends with a zero byte.
        let found = unsafe { libc::dlsym(library, name.as_ptr()) };
        (!found.is_null()).then_some(found.cast_const())
    })
}

/// A calendar of the library, closed at the end.
struct Clock {
    library: &'static Library,
    calendar: Calendar,
}

impl Clock {
    fn open(library: &'static Library, name: &[u16]) -> Option<Self> {
        let mut status = 0;
        // SAFETY: the length is that of the slice, and the language ends with a zero byte.
        let calendar = unsafe {
            let length = name.len() as i32;
            (library.open)(name.as_ptr(), length, c"en".as_ptr(), GREGORIAN, &mut status)
        };
        // Not `then_some`, which would make a clock to close even without a calendar.
        let clock = (!calendar.is_null()).then(|| Self { library, calendar });
        clock.filter(|_| status <= 0)
    }

    /// Goes to a moment and says how many seconds east of Greenwich the clock is then.
    fn go(&self, at: i64) -> Option<i32> {
        let mut status = 0;
        // SAFETY: the calendar is open.
        let offset = unsafe {
            (self.library.set_time)(self.calendar, at as f64 * 1_000.0, &mut status);
            let field =
                |field, status: &mut Status| (self.library.field)(self.calendar, field, status);
            field(ZONE_OFFSET, &mut status).checked_add(field(SUMMER_OFFSET, &mut status))?
        };
        (status <= 0).then_some(offset / 1_000)
    }

    /// The next change after the moment that the clock is at.
    fn next(&self) -> Option<i64> {
        let (mut at, mut status) = (0.0, 0);
        // SAFETY: the calendar is open, and both places are on the stack.
        let found = unsafe { (self.library.change)(self.calendar, NEXT, &mut at, &mut status) };
        (status <= 0 && found != 0).then_some((at / 1_000.0) as i64)
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        // SAFETY: the calendar is open, and nothing uses it after this.
        unsafe { (self.library.close)(self.calendar) }
    }
}

/// A zone such as "Europe/Lisbon", with its changes from 1970 to 2100.
pub fn read(name: &str) -> Option<Zone> {
    let library = library()?;
    let name: Vec<u16> = name.encode_utf16().collect();
    if !library.knows(&name) {
        return None;
    }
    let clock = Clock::open(library, &name)?;
    let first = clock.go(0)?;
    let mut changes = Vec::new();
    while let Some(at) = clock.next().filter(|at| *at < UNTIL) {
        if changes.len() == MOST_CHANGES {
            return None;
        }
        changes.push((at, clock.go(at)?));
    }
    Zone::from_changes(first, changes)
}

/// The name in the database for one of Windows, such as "SE Asia Standard Time". One name of
/// Windows stands for many places, and the country picks the one that its people know.
pub fn of_windows(name: &[u16], country: &CStr) -> Option<String> {
    let library = library()?;
    let (mut buffer, mut status) = ([0; 128], 0);
    // SAFETY: both lengths are those of the slices, and the country ends with a zero byte.
    let length = unsafe {
        let (length, room) = (name.len() as i32, buffer.len() as i32);
        let result = buffer.as_mut_ptr();
        (library.of_windows)(name.as_ptr(), length, country.as_ptr(), result, room, &mut status)
    };
    let found = buffer.get(..usize::try_from(length).ok()?).filter(|_| status <= 0)?;
    String::from_utf16(found).ok().filter(|name| !name.is_empty())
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

/// A user can keep the clock of Windows from going forward in summer. While it differs from the
/// clocks of the place, it belongs to a zone without a city. `west` is in minutes.
pub fn without_summer(name: String, offset: i32, west: i32) -> String {
    match offset == -west * 60 || west % 60 != 0 {
        true => name,
        false => format!("Etc/GMT{:+}", west / 60),
    }
}

#[cfg(all(test, target_os = "macos"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{collections::BTreeSet, fs, time::Instant};

    use nimb_core::world::places::{Places, before};

    use super::*;

    type WindowsName = unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut Status) -> i32;

    const DAY: i64 = 24 * 60 * 60;

    fn zones() -> BTreeSet<&'static str> {
        let places = Places::get();
        let points = places.cities.iter().map(|city| city.point).chain(places.others.clone());
        points.map(|point| point.zone).collect()
    }

    fn with_older<T>(name: &str, read: impl Fn(&str) -> Option<T>) -> Option<T> {
        std::iter::once(name).chain(before(name)).find_map(read)
    }

    fn of_files(name: &str) -> Option<Zone> {
        let bytes = fs::read(format!("/usr/share/zoneinfo/{name}")).ok()?;
        Zone::read(&bytes)
    }

    /// The database and the library may be of different years, so a few zones may differ. What
    /// this looks for are mistakes in how the library is asked, and those are in every zone.
    #[test]
    fn the_library_says_the_same_as_the_files() {
        let start = Instant::now();
        let read: Vec<_> = zones().into_iter().map(|name| (name, with_older(name, read))).collect();
        println!("{} zones in {:?}", read.len(), start.elapsed());
        assert!(read.len() > 300);
        let mut differ = Vec::new();
        for (name, zone) in &read {
            let zone = zone.as_ref().unwrap_or_else(|| panic!("{name} is not known"));
            let file = with_older(name, of_files).unwrap();
            // All years every eleventh day, and six of them by hours, for the hour of a change.
            let days = (0..UNTIL).step_by(11 * DAY as usize);
            let hours = (1_704_067_200..1_893_456_000).step_by(7 * 3_600);
            let mut moments = days.chain(hours);
            if let Some(at) = moments.find(|at| zone.offset(*at) != file.offset(*at)) {
                differ.push(format!("{name} {at}: {} {}", zone.offset(at), file.offset(at)));
            }
        }
        println!("{differ:#?}");
        assert!(differ.len() <= 3, "{differ:#?}");
    }

    #[test]
    fn changes_are_known_to_the_second() {
        for (name, at, before, after) in [
            // 29 March 2026, 01:00 in Greenwich.
            ("Europe/Lisbon", 1_774_746_000, 0, 3_600),
            // 8 March 2026, 07:00 in Greenwich.
            ("America/New_York", 1_772_953_200, -18_000, -14_400),
            // 4 April 2026, 14:00 in Greenwich.
            ("Pacific/Chatham", 1_775_311_200, 49_500, 45_900),
        ] {
            let zone = read(name).unwrap();
            assert_eq!((zone.offset(at - 1), zone.offset(at)), (before, after), "{name}");
        }
        assert_eq!(read("Asia/Kathmandu").unwrap().offset(20_000 * DAY), 20_700);
        assert_eq!(read("Etc/GMT+5").unwrap().offset(20_000 * DAY), -18_000);
    }

    #[test]
    fn unknown_names_are_refused() {
        for name in ["", "Nowhere", "Europe/Atlantis", "GMT+3", "SE Asia Standard Time"] {
            assert_eq!(read(name), None, "{name}");
        }
        assert_eq!(of_windows(&[], c"TH"), None);
        assert_eq!(of_windows(&utf16("Asia/Bangkok"), c"TH"), None);
    }

    #[test]
    fn languages_have_names() {
        let of = |language, shown_in| language_name(language, shown_in);
        assert_eq!(of("pt-BR", "ru").as_deref(), Some("португальский (Бразилия)"));
        assert_eq!(of("th", "en").as_deref(), Some("Thai"));
        assert!(of("zh-Hans", "de").unwrap().contains("Chinesisch"));
        assert_eq!(of("qqq", "en"), None);
    }

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn the_country_picks_the_city() {
        for (windows, country, name) in [
            ("SE Asia Standard Time", c"TH", "Asia/Bangkok"),
            ("SE Asia Standard Time", c"VN", "Asia/Saigon"),
            ("W. Europe Standard Time", c"IT", "Europe/Rome"),
            ("W. Europe Standard Time", c"", "Europe/Berlin"),
            // A traveller has the clock of one country and the settings of another.
            ("Tokyo Standard Time", c"PT", "Asia/Tokyo"),
            ("Russian Standard Time", c"RU", "Europe/Moscow"),
        ] {
            assert_eq!(of_windows(&utf16(windows), country).as_deref(), Some(name), "{windows}");
        }
    }

    #[test]
    fn a_clock_without_summer_time_is_right_as_well() {
        let clock = |offset, west| without_summer("Europe/Berlin".to_owned(), offset, west);
        assert_eq!(clock(3_600, -60), "Europe/Berlin", "in winter");
        assert_eq!(clock(7_200, -60), "Etc/GMT-1");
        for (offset, west) in [(-14_400, 300), (3_600, 0), (7_200, -60)] {
            let zone = read(&clock(offset, west)).unwrap();
            assert_eq!(zone.offset(20_000 * DAY), -west * 60, "{west}");
        }
    }

    /// Whatever Windows calls the zone of a city, the page finds a city with the same time.
    #[test]
    fn every_zone_of_windows_leads_to_a_city() {
        let name_of = symbols().unwrap()(c"ucal_getWindowsTimeZoneID").unwrap();
        // SAFETY: the signature is that of ucal.h.
        let name_of = unsafe { transmute::<*const c_void, WindowsName>(name_of) };
        let (places, mut met) = (Places::get(), BTreeSet::new());
        let pairs: BTreeSet<_> = places
            .cities
            .iter()
            .map(|city| (city.zone(), places.countries[city.country].code))
            .collect();
        for (zone, country) in pairs {
            let (mut buffer, mut status) = ([0; 128], 0);
            let zone = utf16(zone);
            // SAFETY: both lengths are those of the slices.
            let length = unsafe {
                let (length, room) = (zone.len() as i32, buffer.len() as i32);
                name_of(zone.as_ptr(), length, buffer.as_mut_ptr(), room, &mut status)
            };
            // A few places at the end of the world have no name in Windows.
            if status > 0 || length == 0 {
                continue;
            }
            let windows = &buffer[..length as usize];
            let country = CString::new(country).unwrap();
            let name = of_windows(windows, &country).unwrap();
            assert!(read(&name).is_some(), "{name}");
            assert!(places.of_zone(&name).is_some(), "{name} has no city");
            met.insert(String::from_utf16(windows).unwrap());
        }
        println!("{} names of Windows", met.len());
        assert!(met.len() > 100, "{met:?}");
    }
}
