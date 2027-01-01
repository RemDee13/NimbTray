//! Whether another display is connected.

use nimb_core::support::Support;

use crate::Result;

/// Whoever shows windows tells when a display comes or goes.
pub fn support() -> Support {
    if cfg!(any(target_os = "linux", target_os = "macos")) {
        Support::Full
    } else {
        Support::Unavailable("Following displays is not implemented for this system yet".into())
    }
}

/// Whether [`turn_off`] works here.
pub fn can_turn_off() -> bool {
    cfg!(target_os = "macos")
}

/// All displays go dark, and the computer works on. A key or the pointer brings them back.
#[cfg(target_os = "macos")]
pub fn turn_off() -> Result<()> {
    use std::process::{Command, Stdio};

    // The way that the system itself offers, without any permission.
    let mut command = Command::new("/usr/bin/pmset");
    command.arg("displaysleepnow").stdin(Stdio::null()).stdout(Stdio::null());
    if command.status().is_ok_and(|status| status.success()) {
        Ok(())
    } else {
        Err(crate::Error::unavailable("the system has refused to turn the display off"))
    }
}

#[cfg(not(target_os = "macos"))]
pub fn turn_off() -> Result<()> {
    Err(crate::Error::unavailable("Turning the display off is not implemented for this system yet"))
}

/// Another display than the one that belongs to the computer. A laptop with a closed lid has only
/// that one, and a computer without a display of its own needs two.
#[cfg(target_os = "macos")]
pub fn has_second() -> bool {
    use objc2_core_graphics::{CGDisplayIsBuiltin, CGError, CGGetOnlineDisplayList};

    const MOST: usize = 16;
    let (mut displays, mut count) = ([0_u32; MOST], 0_u32);
    // SAFETY: the list has room for as many displays as the call may write.
    let status =
        unsafe { CGGetOnlineDisplayList(MOST as u32, displays.as_mut_ptr(), &raw mut count) };
    if status != CGError::Success {
        return false;
    }
    let connected = &displays[..(count as usize).min(MOST)];
    let own = connected.iter().filter(|display| CGDisplayIsBuiltin(**display)).count();
    let laptop = crate::battery::status().is_ok_and(|status| status.battery.is_some());
    is_second(connected.len(), own, laptop)
}

#[cfg(target_os = "linux")]
pub fn has_second() -> bool {
    let (connected, own) = connectors(std::path::Path::new("/sys/class/drm"));
    let laptop = crate::battery::status().is_ok_and(|status| status.battery.is_some());
    is_second(connected, own, laptop)
}

/// How many displays are connected, and how many of them are built in. The kernel has a folder for
/// each place where one can be, such as `card1-eDP-1`.
#[cfg(any(target_os = "linux", test))]
fn connectors(folder: &std::path::Path) -> (usize, usize) {
    let Ok(places) = std::fs::read_dir(folder) else { return (0, 0) };
    let connected = places.flatten().filter(|place| {
        let status = std::fs::read_to_string(place.path().join("status"));
        status.is_ok_and(|status| status.trim() == "connected")
    });
    let names = connected.map(|place| place.file_name().to_string_lossy().into_owned());
    names.fold((0, 0), |(all, own), name| {
        let kind = name.split_once('-').map_or("", |(_, kind)| kind);
        let is_own = ["eDP", "LVDS", "DSI"].iter().any(|own| kind.starts_with(own));
        (all + 1, own + usize::from(is_own))
    })
}

#[cfg(windows)]
pub fn has_second() -> bool {
    false
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn is_second(connected: usize, own: usize, laptop: bool) -> bool {
    connected > own && (connected > 1 || laptop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_names_the_places_for_displays() {
        let name = format!("nimbtray-displays-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        for (place, status) in [
            ("card1-eDP-1", "connected"),
            ("card1-HDMI-A-1", "connected"),
            ("card1-DP-1", "disconnected"),
            ("card1-Writeback-1", "unknown"),
        ] {
            std::fs::create_dir_all(folder.join(place)).unwrap();
            std::fs::write(folder.join(place).join("status"), format!("{status}\n")).unwrap();
        }
        // The graphics card itself.
        std::fs::create_dir_all(folder.join("card1")).unwrap();
        assert_eq!(connectors(&folder), (2, 1));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(connectors(&folder), (0, 0));
    }

    #[test]
    fn a_display_of_its_own_is_not_a_second_one() {
        for (connected, own, laptop, second) in [
            (1, 1, true, false),
            (2, 1, true, true),
            // The lid is closed.
            (1, 0, true, true),
            (1, 0, false, false),
            (2, 0, false, true),
            (0, 0, true, false),
        ] {
            assert_eq!(is_second(connected, own, laptop), second, "{connected} {own} {laptop}");
        }
    }
}
