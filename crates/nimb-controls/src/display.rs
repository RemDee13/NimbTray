//! Whether another display is connected.

use nimb_core::support::Support;

use crate::Result;

/// Only macOS tells when a display comes or goes, see the module for windows.
pub fn support() -> Support {
    if cfg!(target_os = "macos") {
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

#[cfg(not(target_os = "macos"))]
pub fn has_second() -> bool {
    false
}

#[cfg(any(target_os = "macos", test))]
fn is_second(connected: usize, own: usize, laptop: bool) -> bool {
    connected > own && (connected > 1 || laptop)
}

#[cfg(test)]
mod tests {
    use super::*;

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
