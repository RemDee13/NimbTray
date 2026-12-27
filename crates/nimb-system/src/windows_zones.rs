//! The time zones of Windows, through its library ICU.

use std::{ffi::CString, path::PathBuf, time::SystemTime};

use nimb_core::{support::Support, world::zone::Zone};
use windows::Win32::{
    Globalization::GetUserDefaultGeoName,
    System::{
        SystemInformation::GetSystemDirectoryW,
        Time::{DYNAMIC_TIME_ZONE_INFORMATION, GetDynamicTimeZoneInformation},
    },
};

use crate::icu;

/// Only looks for the file, because this is asked at every start and the library takes memory.
pub fn support() -> Support {
    let mut folder = [0; 260];
    // SAFETY: the length is that of the slice.
    let length = unsafe { GetSystemDirectoryW(Some(&mut folder)) } as usize;
    let folder = String::from_utf16_lossy(folder.get(..length).unwrap_or_default());
    match !folder.is_empty() && PathBuf::from(folder).join("icu.dll").is_file() {
        true => Support::Full,
        false => Support::Unavailable("this Windows has no library with time zones".to_owned()),
    }
}

/// A zone such as "Europe/Lisbon".
pub fn read(name: &str) -> Option<Zone> {
    icu::read(name)
}

/// The name of the zone that the computer is in.
pub fn local() -> Option<String> {
    let mut clock = DYNAMIC_TIME_ZONE_INFORMATION::default();
    let mut country = [0; 16];
    // SAFETY: both only write into the place that they get.
    unsafe {
        GetDynamicTimeZoneInformation(&mut clock);
        GetUserDefaultGeoName(&mut country);
    }
    let name = icu::of_windows(before_zero(&clock.TimeZoneKeyName), &letters(&country))?;
    if clock.DynamicDaylightTimeDisabled {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
        let there = read(&name)?.offset(now.try_into().ok()?);
        return Some(icu::without_summer(name, there, clock.Bias));
    }
    Some(name)
}

fn before_zero(text: &[u16]) -> &[u16] {
    text.split(|letter| *letter == 0).next().unwrap_or_default()
}

/// A country is two letters or a number, so nothing is lost here.
fn letters(text: &[u16]) -> CString {
    let letters = before_zero(text).iter().filter_map(|letter| u8::try_from(*letter).ok());
    CString::new(letters.collect::<Vec<_>>()).unwrap_or_default()
}
