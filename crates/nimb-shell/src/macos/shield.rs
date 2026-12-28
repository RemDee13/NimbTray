//! Takes everything that is pressed and covers the displays with black.

use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_void},
    ptr::NonNull,
    rc::Rc,
    time::Duration,
};

use nimb_core::cleaning::{Downs, Press};
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationPresentationOptions,
    NSBackingStoreType, NSColor, NSCursor, NSEvent, NSRunningApplication, NSScreen, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CFRetained, CFType};
use objc2_core_graphics::{
    CGAssociateMouseAndMouseCursorPosition, CGColor, CGEvent, CGEventField, CGEventSource,
    CGEventSourceStateID, CGEventType, CGShieldingWindowLevel,
};
use objc2_quartz_core::{CALayer, CATransaction};

use super::{
    banner::{is_unseen, set_over_full_screen},
    keys::{MEDIA_KEYS, PRESSED, SYSTEM_DEFINED},
    tap::{Tap, one},
    window,
};

pub const SHIELDS: bool = true;

/// What fingers and hands do: the pointer and its buttons, keys, the wheel, tablets, and every
/// gesture on the trackpad. The rest is of no concern, such as messages between applications.
const TAKEN: [std::ops::RangeInclusive<u32>; 6] =
    [1..=7, 10..=12, 14..=14, 18..=20, 22..=27, 29..=34];

const SPACE: u32 = 49;
const CAPS_LOCK: u32 = 57;
/// As many key codes as there are.
const KEYS: u16 = 128;
/// Buttons and media keys have numbers of their own behind those of the keys.
const BUTTONS: u32 = 1 << 8;
const MEDIA: u32 = 1 << 16;
/// `NX_SUBTYPE_AUX_MOUSE_BUTTONS`
const MOUSE_BUTTONS: i16 = 7;
/// Comes with Caps Lock.
const LOCK_KEY: i16 = 211;

type OnPress = Box<dyn Fn(Press)>;

/// In front of everything else, also of the menu bar and of an application in full screen.
pub(super) fn level() -> isize {
    CGShieldingWindowLevel() as isize
}

/// Lets a window appear in front of the shield.
pub fn set_above_shield(window: &slint::Window) {
    set_over_full_screen(window, true);
    if let Some(host) = window::find(window) {
        host.set_above_shield();
    }
}

struct Cover {
    window: Retained<NSWindow>,
    black: Retained<CALayer>,
}

pub struct Shield {
    tap: Tap,
    downs: Rc<RefCell<Downs>>,
    covers: RefCell<Vec<Cover>>,
    black: Cell<f64>,
    /// Gets the focus back, unless it was here already.
    front: Option<Retained<NSRunningApplication>>,
    layout: Option<CFRetained<CFType>>,
    caps_lock: Option<bool>,
    mtm: MainThreadMarker,
}

impl Shield {
    pub fn new(on_press: OnPress) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let state = CGEventSourceStateID::CombinedSessionState;
        let before = (0..KEYS).filter(|key| CGEventSource::key_state(state, *key));
        let buttons = (0..3).filter(|button| NSEvent::pressedMouseButtons() >> button & 1 == 1);
        let before = before.map(u32::from).chain(buttons.map(|button| BUTTONS + button));
        let downs = Rc::new(RefCell::new(Downs::new(before.collect())));
        let kinds = TAKEN.into_iter().flatten().fold(0, |all, kind| all | one(kind));
        let tap = Tap::new(kinds, false, {
            let downs = downs.clone();
            move |kind, event| {
                let (press, taken) = read(kind, event, &mut downs.borrow_mut());
                if let Some(press) = press {
                    on_press(press);
                }
                taken
            }
        })?;
        let ourselves = NSRunningApplication::currentApplication();
        let front = NSWorkspace::sharedWorkspace().frontmostApplication();
        let shield = Self {
            tap,
            downs,
            covers: RefCell::default(),
            black: Cell::new(0.0),
            front: front.filter(|front| *front != ourselves),
            layout: layout(),
            caps_lock: caps_lock(None),
            mtm,
        };
        shield.cover_displays();
        shield.take_front();
        Some(shield)
    }

    /// Only the application in front may hide the pointer and keep the system from switching to
    /// another one with a gesture. A field for a password hides its keys from the tap, and so it
    /// has to lose them.
    fn take_front(&self) {
        let app = NSApplication::sharedApplication(self.mtm);
        app.setPresentationOptions(
            NSApplicationPresentationOptions::AutoHideDock
                | NSApplicationPresentationOptions::DisableProcessSwitching,
        );
        #[allow(
            deprecated,
            reason = "the replacement may be refused for apps without a Dock icon"
        )]
        app.activateIgnoringOtherApps(true);
        NSCursor::hide();
        // Fails only without a display.
        let _ = CGAssociateMouseAndMouseCursorPosition(false);
    }

    fn give_front_back(&self) {
        let _ = CGAssociateMouseAndMouseCursorPosition(true);
        NSCursor::unhide();
        let app = NSApplication::sharedApplication(self.mtm);
        app.setPresentationOptions(NSApplicationPresentationOptions::Default);
        // Somebody else may have come to the front, such as the screen that asks for a password.
        if app.isActive()
            && let Some(front) = &self.front
        {
            app.yieldActivationToApplication(front);
            front.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }

    pub fn darken(&self, black: f64, takes: Duration) {
        self.black.set(black);
        CATransaction::begin();
        CATransaction::setAnimationDuration(takes.as_secs_f64());
        for cover in &*self.covers.borrow() {
            cover.black.setOpacity(black as f32);
        }
        CATransaction::commit();
    }

    pub fn cover_displays(&self) {
        let covers = NSScreen::screens(self.mtm);
        let covers = covers.iter().map(|screen| Cover::new(self.mtm, &screen, self.black.get()));
        let before = self.covers.replace(covers.collect());
        before.iter().for_each(Cover::remove);
    }

    pub fn is_touched(&self) -> bool {
        self.downs.borrow().is_touched()
    }

    pub fn holds(&self) -> bool {
        if !self.tap.works() {
            // The system switches it off for a moment now and then.
            self.tap.listen(true);
        }
        self.tap.works() && !is_unseen()
    }
}

impl Drop for Shield {
    fn drop(&mut self) {
        self.covers.take().iter().for_each(Cover::remove);
        if let Some(before) = self.caps_lock
            && caps_lock(None) != Some(before)
        {
            caps_lock(Some(before));
        }
        if let Some(before) = &self.layout
            && layout().as_ref() != Some(before)
        {
            // SAFETY: this is an input source that the system has given, and the main thread.
            unsafe { TISSelectInputSource(before) };
        }
        self.give_front_back();
    }
}

impl Cover {
    fn new(mtm: MainThreadMarker, screen: &NSScreen, black: f64) -> Self {
        let frame = screen.frame();
        // SAFETY: this is the designated initializer of NSWindow.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the window is owned by `Retained`, so closing must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setLevel(level());
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        // One colour, so there is no picture as large as the display in the memory.
        let layer = CALayer::new();
        layer.setBackgroundColor(Some(&CGColor::new_generic_gray(0.0, 1.0)));
        layer.setOpacity(black as f32);
        if let Some(view) = window.contentView() {
            view.setWantsLayer(true);
            layer.setFrame(view.bounds());
            if let Some(parent) = view.layer() {
                parent.addSublayer(&layer);
            }
        }
        window.orderFrontRegardless();
        Self { window, black: layer }
    }

    fn remove(&self) {
        self.window.orderOut(None);
        self.window.close();
    }
}

/// What it means, and whether to keep it from everybody else.
fn read(kind: CGEventType, event: &CGEvent, downs: &mut Downs) -> (Option<Press>, bool) {
    let number = |field| CGEvent::integer_value_field(Some(event), field) as u32;
    let button = || BUTTONS + number(CGEventField::MouseEventButtonNumber);
    match kind {
        CGEventType::KeyDown => {
            let key = number(CGEventField::KeyboardEventKeycode);
            let press = if key == SPACE { Press::Space } else { Press::Other };
            (downs.press(key, press), true)
        }
        CGEventType::KeyUp => (None, downs.release(number(CGEventField::KeyboardEventKeycode))),
        // Comes once for the press and once for the release.
        CGEventType::FlagsChanged => match number(CGEventField::KeyboardEventKeycode) {
            CAPS_LOCK => (Some(Press::Other), true),
            key if downs.is_down(key) => (None, downs.release(key)),
            key => (downs.press(key, Press::Other), true),
        },
        CGEventType::LeftMouseDown | CGEventType::RightMouseDown | CGEventType::OtherMouseDown => {
            (downs.press(button(), Press::Other), true)
        }
        CGEventType::LeftMouseUp | CGEventType::RightMouseUp | CGEventType::OtherMouseUp => {
            (None, downs.release(button()))
        }
        _ if kind.0 == SYSTEM_DEFINED => read_system(event, downs),
        // The system tells that it has switched the tap off, see `Shield::holds`.
        CGEventType::TapDisabledByUserInput => (None, false),
        // The pointer moves, or fingers wipe. Nobody has pressed anything.
        _ => (None, true),
    }
}

fn read_system(event: &CGEvent, downs: &mut Downs) -> (Option<Press>, bool) {
    let Some(event) = NSEvent::eventWithCGEvent(event) else { return (None, false) };
    match event.subtype().0 {
        MEDIA_KEYS => {
            let data = event.data1();
            let key = MEDIA + (data >> 16 & 0xFFFF) as u32;
            if data >> 8 & 0xFF == PRESSED {
                (downs.press(key, Press::Other), true)
            } else {
                (None, downs.release(key))
            }
        }
        MOUSE_BUTTONS | LOCK_KEY => (None, true),
        // The power button, and what the system tells everybody.
        _ => (None, false),
    }
}

// SAFETY: the declarations match `TextInputSources.h`. Call them on the main thread.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C-unwind" {
    fn TISCopyCurrentKeyboardInputSource() -> Option<NonNull<CFType>>;
    fn TISSelectInputSource(source: &CFType) -> i32;
}

/// The keyboard layout. One key can change it, and nobody could see that.
fn layout() -> Option<CFRetained<CFType>> {
    // SAFETY: the shield is on the main thread, and the result belongs to the caller.
    unsafe { TISCopyCurrentKeyboardInputSource().map(|source| CFRetained::from_raw(source)) }
}

type IoObject = libc::mach_port_t;

// SAFETY: the declarations match `IOKitLib.h` and `hidsystem/IOHIDLib.h`.
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: IoObject, matching: *mut c_void) -> IoObject;
    fn IOServiceOpen(
        service: IoObject,
        task: libc::mach_port_t,
        kind: u32,
        connection: *mut IoObject,
    ) -> libc::kern_return_t;
    fn IOServiceClose(connection: IoObject) -> libc::kern_return_t;
    fn IOObjectRelease(object: IoObject) -> libc::kern_return_t;
    fn IOHIDGetModifierLockState(
        connection: IoObject,
        key: i32,
        on: *mut bool,
    ) -> libc::kern_return_t;
    fn IOHIDSetModifierLockState(connection: IoObject, key: i32, on: bool) -> libc::kern_return_t;
    static mach_task_self_: libc::mach_port_t;
}

/// Whether Caps Lock is on, after changing that if `wanted` says so. The keyboard switches it by
/// itself, whoever gets the key.
fn caps_lock(wanted: Option<bool>) -> Option<bool> {
    const SYSTEM: &CStr = c"IOHIDSystem";
    const PARAMETERS: u32 = 1;
    const LOCK: i32 = 1;
    // SAFETY: the name is a C string, every object is released once, and the results are written
    // to local variables. The matching service takes over the dictionary.
    unsafe {
        let service = IOServiceGetMatchingService(0, IOServiceMatching(SYSTEM.as_ptr()));
        if service == 0 {
            return None;
        }
        let mut connection = 0;
        let opened = IOServiceOpen(service, mach_task_self_, PARAMETERS, &raw mut connection);
        IOObjectRelease(service);
        if opened != 0 {
            return None;
        }
        if let Some(wanted) = wanted {
            IOHIDSetModifierLockState(connection, LOCK, wanted);
        }
        let mut on = false;
        let read = IOHIDGetModifierLockState(connection, LOCK, &raw mut on);
        IOServiceClose(connection);
        (read == 0).then_some(on)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use objc2_core_graphics::CGMouseButton;
    use objc2_foundation::NSPoint;

    use super::*;

    fn key(code: u16, down: bool) -> CFRetained<CGEvent> {
        CGEvent::new_keyboard_event(None, code, down).unwrap()
    }

    #[test]
    fn keys_and_buttons_are_taken_from_press_to_release() {
        let mut downs = Downs::new(vec![0]);
        let mut read = |kind, event: &CGEvent| read(kind, event, &mut downs);
        let (down, up) = (CGEventType::KeyDown, CGEventType::KeyUp);
        assert_eq!(read(down, &key(49, true)), (Some(Press::Space), true));
        assert_eq!(read(down, &key(49, true)), (Some(Press::Held), true));
        assert_eq!(read(up, &key(49, false)), (None, true));
        assert_eq!(read(down, &key(0, true)), (None, true), "it was down before");
        assert_eq!(read(up, &key(0, false)), (None, false), "the program waits for it");

        let (down, up) = (CGEventType::LeftMouseDown, CGEventType::LeftMouseUp);
        let mouse = |kind| {
            CGEvent::new_mouse_event(None, kind, NSPoint::ZERO, CGMouseButton::Left).unwrap()
        };
        assert_eq!(read(down, &mouse(down)), (Some(Press::Other), true));
        assert_eq!(read(up, &mouse(up)), (None, true));
        assert_eq!(read(up, &mouse(up)), (None, false), "the click that has started it");
        let moved = CGEventType::MouseMoved;
        assert_eq!(read(moved, &mouse(moved)), (None, true), "wiping is no press");
    }

    #[test]
    fn a_modifier_wakes_once() {
        let mut downs = Downs::default();
        let mut read = |code| read(CGEventType::FlagsChanged, &key(code, true), &mut downs);
        assert_eq!(read(56), (Some(Press::Other), true), "Shift goes down");
        assert_eq!(read(56), (None, true), "and up");
        assert_eq!(read(57), (Some(Press::Other), true));
        assert_eq!(read(57), (Some(Press::Other), true), "Caps Lock tells only presses");
    }

    #[test]
    fn the_state_of_the_keyboard_can_be_read() {
        assert!(caps_lock(None).is_some());
    }
}
