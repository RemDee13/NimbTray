//! Keys that work in every application, and the way to choose them.

use std::{cell::RefCell, ffi::c_void, ptr, ptr::NonNull, rc::Rc};

use block2::RcBlock;
use nimb_core::shortcut::{Key, Shortcut};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};

use crate::Recorded;

/// Four letters, as the old interfaces of the system name things.
const fn code(name: [u8; 4]) -> u32 {
    u32::from_be_bytes(name)
}

const KEYBOARD: u32 = code(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;
const DIRECT_OBJECT: u32 = code(*b"----");
const HOT_KEY_ID: u32 = code(*b"hkid");
const OURS: u32 = code(*b"Nimb");

/// Nobody else hears about the keys, and nobody else can take them any more.
const EXCLUSIVE: u32 = 1;
const COMMAND: u32 = 0x0100;
const SHIFT: u32 = 0x0200;
const OPTION: u32 = 0x0800;
const CONTROL: u32 = 0x1000;

pub const HAS_SHORTCUTS: bool = true;
/// Whether an application can have its keys alone.
pub const KEEPS_KEYS: bool = true;

const ESCAPE: u16 = 53;
const BACKSPACE: u16 = 51;

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

type Handler = unsafe extern "C-unwind" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

// Six functions do not justify another crate. The declarations match `CarbonEvents.h`. AppKit has
// loaded the framework anyway.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C-unwind" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: usize,
        types: *const EventType,
        data: *mut c_void,
        installed: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: HotKeyId,
        target: *mut c_void,
        options: u32,
        registered: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
    fn GetEventParameter(
        event: *mut c_void,
        name: u32,
        wanted: u32,
        found: *mut u32,
        size: usize,
        written: *mut usize,
        data: *mut c_void,
    ) -> i32;
}

type Action = Rc<dyn Fn()>;

thread_local! {
    /// The number of each registered key and what it does.
    static ACTIONS: RefCell<Vec<(u32, Action)>> = const { RefCell::new(Vec::new()) };
    static INSTALLED: RefCell<bool> = const { RefCell::new(false) };
}

pub struct HotKey {
    key: NonNull<c_void>,
    id: u32,
}

impl HotKey {
    /// `None` when another application has these keys `alone`. Without that wish the system gives
    /// the same keys to everybody who asks, and all of them hear about a press.
    pub fn new(shortcut: &Shortcut, alone: bool, action: Rc<dyn Fn()>) -> Option<Self> {
        if !install() {
            return None;
        }
        let modifiers = [
            (shortcut.command, COMMAND),
            (shortcut.shift, SHIFT),
            (shortcut.option, OPTION),
            (shortcut.control, CONTROL),
        ];
        let modifiers = modifiers.iter().filter(|(held, _)| *held).map(|(_, bit)| bit).sum();
        let id = ACTIONS.with_borrow(|known| known.iter().map(|(id, _)| id + 1).max().unwrap_or(1));
        let mut key = ptr::null_mut();
        // SAFETY: the target is the one of this application, and the result is written to a
        // local variable.
        let status = unsafe {
            RegisterEventHotKey(
                shortcut.key.mac.into(),
                modifiers,
                HotKeyId { signature: OURS, id },
                GetApplicationEventTarget(),
                if alone { EXCLUSIVE } else { 0 },
                &raw mut key,
            )
        };
        let key = NonNull::new(key).filter(|_| status == 0)?;
        ACTIONS.with_borrow_mut(|known| known.push((id, action)));
        Some(Self { key, id })
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        // SAFETY: it was registered in `new` and is removed once.
        unsafe { UnregisterEventHotKey(self.key.as_ptr()) };
        ACTIONS.with_borrow_mut(|known| known.retain(|(id, _)| *id != self.id));
    }
}

/// One handler for all keys. It stays for as long as the application runs.
fn install() -> bool {
    INSTALLED.with_borrow_mut(|installed| {
        if !*installed {
            let kind = EventType { class: KEYBOARD, kind: HOT_KEY_PRESSED };
            // SAFETY: the handler has the documented signature and needs no data. The list has
            // one entry and is copied.
            let status = unsafe {
                InstallEventHandler(
                    GetApplicationEventTarget(),
                    pressed,
                    1,
                    &raw const kind,
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            };
            *installed = status == 0;
        }
        *installed
    })
}

/// Runs on the main thread, where the keys were registered.
unsafe extern "C-unwind" fn pressed(
    _next: *mut c_void,
    event: *mut c_void,
    _data: *mut c_void,
) -> i32 {
    let mut key = HotKeyId::default();
    // SAFETY: the system passes a valid event, and the result has the documented type and size.
    let status = unsafe {
        GetEventParameter(
            event,
            DIRECT_OBJECT,
            HOT_KEY_ID,
            ptr::null_mut(),
            size_of::<HotKeyId>(),
            ptr::null_mut(),
            (&raw mut key).cast(),
        )
    };
    // Cloned first, because the action may register other keys.
    let action = ACTIONS.with_borrow(|known| {
        let ours = |(id, _): &&(u32, Action)| *id == key.id && key.signature == OURS;
        known.iter().find(ours).map(|(_, action)| action.clone())
    });
    if let Some(action) = action.filter(|_| status == 0) {
        action();
    }
    0
}

/// Gets every key of our own windows while it lives.
pub struct KeyRecorder(Option<Retained<AnyObject>>);

impl KeyRecorder {
    pub fn new(on_key: impl Fn(Recorded) + 'static) -> Self {
        let block = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit passes an event that is valid during this call.
            if let Some(recorded) = read(unsafe { event.as_ref() }) {
                on_key(recorded);
            }
            // Nobody else gets the key.
            ptr::null_mut()
        });
        // SAFETY: the block returns no event, which is allowed.
        Self(unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)
        })
    }
}

impl Drop for KeyRecorder {
    fn drop(&mut self) {
        if let Some(monitor) = self.0.take() {
            // SAFETY: this object came from the call above and is removed once.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }
}

fn read(event: &NSEvent) -> Option<Recorded> {
    let (code, flags) = (event.keyCode(), event.modifierFlags());
    let held = |flag| flags.contains(flag);
    let (control, option) =
        (held(NSEventModifierFlags::Control), held(NSEventModifierFlags::Option));
    let (shift, command) = (held(NSEventModifierFlags::Shift), held(NSEventModifierFlags::Command));
    if !(control || option || shift || command) {
        match code {
            ESCAPE => return Some(Recorded::Cancelled),
            BACKSPACE => return Some(Recorded::Cleared),
            _ => {}
        }
    }
    let key = Key::from_mac(code)?;
    let shortcut = Shortcut { control, option, shift, command, key };
    shortcut.is_safe().then_some(Recorded::Keys(shortcut))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_the_system_are_numbers() {
        assert_eq!(KEYBOARD, 0x6B65_7962);
        assert_eq!(DIRECT_OBJECT, 0x2D2D_2D2D);
    }
}
