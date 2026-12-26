//! Takes over the keys for the volume and the brightness, so the system does not show its own
//! display for them.

use std::{cell::Cell, ffi::c_void, ptr::NonNull};

use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, CFString,
    kCFRunLoopCommonModes,
};
use objc2_core_graphics::{
    CGEvent, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy,
    CGEventType,
};

use crate::{KeyPress, LevelKey};

/// `NX_SYSDEFINED`: media keys, and a few rare events of the system.
const SYSTEM_DEFINED: u32 = 14;
/// `NX_SUBTYPE_AUX_CONTROL_BUTTONS`
const MEDIA_KEYS: i16 = 8;
const PRESSED: isize = 0x0A;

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

struct Handler {
    on_press: Box<dyn Fn(KeyPress) -> bool>,
    /// The key that was taken last. Its release belongs to us as well.
    taken: Cell<Option<LevelKey>>,
    tap: Cell<Option<NonNull<CFMachPort>>>,
}

pub struct LevelKeys {
    tap: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    /// Belongs to the tap until it is invalidated.
    handler: NonNull<Handler>,
}

impl LevelKeys {
    /// `None` without the permission. Call it on the main thread, where `on_press` runs as well.
    pub fn new(on_press: Box<dyn Fn(KeyPress) -> bool>) -> Option<Self> {
        // Without this check the system would ask the user at once.
        if !keys_allowed() {
            return None;
        }
        let main = CFRunLoop::main()?;
        let handler = Handler { on_press, taken: Cell::new(None), tap: Cell::new(None) };
        let handler = NonNull::from(Box::leak(Box::new(handler)));
        // SAFETY: `pressed` has the signature of a tap, and the handler lives until the tap is
        // invalidated.
        let tap = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::Default,
                1 << SYSTEM_DEFINED,
                Some(pressed),
                handler.as_ptr().cast(),
            )
        };
        let source =
            tap.as_ref().and_then(|tap| CFMachPort::new_run_loop_source(None, Some(tap), 0));
        let (Some(tap), Some(source)) = (tap, source) else {
            // SAFETY: it came from `Box::leak` above, and nothing calls the handler.
            drop(unsafe { Box::from_raw(handler.as_ptr()) });
            return None;
        };
        // SAFETY: the handler was made above, and only this thread uses it.
        unsafe { handler.as_ref() }.tap.set(Some(CFRetained::as_ptr(&tap)));
        // SAFETY: the constant is set by the system before any code runs.
        main.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        Some(Self { tap, source, handler })
    }
}

impl Drop for LevelKeys {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.tap, false);
        if let Some(main) = CFRunLoop::main() {
            // SAFETY: the constant is set by the system before any code runs.
            main.remove_source(Some(&self.source), unsafe { kCFRunLoopCommonModes });
        }
        self.tap.invalidate();
        // SAFETY: it came from `Box::leak`. The tap is invalid, and its calls came on this
        // thread, so none of them is running.
        drop(unsafe { Box::from_raw(self.handler.as_ptr()) });
    }
}

/// Returns the event for the system, or nothing if the key was taken.
unsafe extern "C-unwind" fn pressed(
    _proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    handler: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: this is the handler of the tap, which lives longer than its calls.
    let handler = unsafe { &*handler.cast::<Handler>() };
    if kind == CGEventType::TapDisabledByTimeout {
        if let Some(tap) = handler.tap.get() {
            // SAFETY: the owner of the handler keeps the tap as well.
            CGEvent::tap_enable(unsafe { tap.as_ref() }, true);
        }
        return event.as_ptr();
    }
    // SAFETY: the system passes a valid event.
    let known = (kind.0 == SYSTEM_DEFINED).then(|| read(unsafe { event.as_ref() })).flatten();
    let taken = match known {
        Some((press, true)) => {
            let taken = (handler.on_press)(press);
            handler.taken.set(taken.then_some(press.key));
            taken
        }
        Some((press, false)) => {
            let taken = handler.taken.get() == Some(press.key);
            if taken {
                handler.taken.set(None);
            }
            taken
        }
        None => false,
    };
    if taken { std::ptr::null_mut() } else { event.as_ptr() }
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
