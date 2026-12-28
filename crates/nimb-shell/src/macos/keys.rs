//! Takes over the keys for the volume and the brightness, so the system does not show its own
//! display for them.

use std::cell::Cell;

use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::CGEvent;

use super::tap::{Tap, one};
use crate::{KeyPress, LevelKey};

/// `NX_SYSDEFINED`: media keys, and a few rare events of the system.
pub(super) const SYSTEM_DEFINED: u32 = 14;
/// `NX_SUBTYPE_AUX_CONTROL_BUTTONS`
pub(super) const MEDIA_KEYS: i16 = 8;
pub(super) const PRESSED: isize = 0x0A;

// SAFETY: the declarations match `AXUIElement.h`. Both functions may be called at any time.
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    safe fn AXIsProcessTrusted() -> u8;
    safe fn AXIsProcessTrustedWithOptions(options: &CFDictionary<CFString, CFBoolean>) -> u8;
}

/// Whether the system lets NimbTray take keys. Asks nobody.
///
/// `CGPreflightPostEventAccess` would keep its first answer until the program ends. A tap may
/// rely on the same answer, so nothing here asks it.
pub fn keys_allowed() -> bool {
    AXIsProcessTrusted() != 0
}

/// Puts NimbTray on the list in the system settings, and lets the system explain it.
pub fn request_keys() {
    // SAFETY: the constant is set by the system before any code runs.
    let prompt = unsafe { kAXTrustedCheckOptionPrompt };
    AXIsProcessTrustedWithOptions(&CFDictionary::from_slices(&[prompt], &[CFBoolean::new(true)]));
}

pub struct LevelKeys(Tap);

impl LevelKeys {
    /// `None` without the permission. Call it on the main thread, where `on_press` runs as well.
    pub fn new(on_press: Box<dyn Fn(KeyPress) -> bool>) -> Option<Self> {
        // The key that was taken last. Its release belongs to us as well.
        let last = Cell::new(None);
        let tap = Tap::new(one(SYSTEM_DEFINED), false, move |kind, event| {
            match (kind.0 == SYSTEM_DEFINED).then(|| read(event)).flatten() {
                Some((press, true)) => {
                    let taken = on_press(press);
                    last.set(taken.then_some(press.key));
                    taken
                }
                Some((press, false)) => {
                    let taken = last.get() == Some(press.key);
                    if taken {
                        last.set(None);
                    }
                    taken
                }
                None => false,
            }
        })?;
        Some(Self(tap))
    }

    pub fn works(&self) -> bool {
        self.0.works()
    }
}

/// The key, and whether it goes down.
fn read(event: &CGEvent) -> Option<(KeyPress, bool)> {
    let event = NSEvent::eventWithCGEvent(event)?;
    if event.subtype().0 != MEDIA_KEYS {
        return None;
    }
    let flags = event.modifierFlags();
    let fine = flags.contains(NSEventModifierFlags::Option | NSEventModifierFlags::Shift);
    // Alone, this key opens the settings of the sound or of the display.
    if flags.contains(NSEventModifierFlags::Option) && !fine {
        return None;
    }
    let (key, down) = parse(event.data1())?;
    Some((KeyPress { key, fine }, down))
}

/// The upper half is the key, the byte after it says whether it goes down.
fn parse(data: isize) -> Option<(LevelKey, bool)> {
    let key = match (data >> 16) & 0xFFFF {
        0 => LevelKey::VolumeUp,
        1 => LevelKey::VolumeDown,
        2 => LevelKey::BrightnessUp,
        3 => LevelKey::BrightnessDown,
        7 => LevelKey::Mute,
        _ => return None,
    };
    Some((key, (data >> 8) & 0xFF == PRESSED))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_keys_are_read() {
        assert_eq!(parse(0x0000_0A00), Some((LevelKey::VolumeUp, true)));
        assert_eq!(parse(0x0001_0A01), Some((LevelKey::VolumeDown, true)), "held down");
        assert_eq!(parse(0x0007_0B00), Some((LevelKey::Mute, false)));
        assert_eq!(parse(0x0003_0A00), Some((LevelKey::BrightnessDown, true)));
        assert_eq!(parse(0x0010_0A00), None, "play is not ours");
    }
}
