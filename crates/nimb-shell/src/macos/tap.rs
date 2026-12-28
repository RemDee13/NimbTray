//! Sees events of the system before the applications do.

use std::{cell::Cell, ffi::c_void, ptr::NonNull};

use objc2_core_foundation::{
    CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, kCFRunLoopCommonModes,
};
use objc2_core_graphics::{
    CGEvent, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy,
    CGEventType,
};

use super::keys::keys_allowed;

/// Returns true to keep the event from everybody else.
type Action = Box<dyn Fn(CGEventType, &CGEvent) -> bool>;

struct Handler {
    on_event: Action,
    tap: Cell<Option<NonNull<CFMachPort>>>,
}

/// The bit of one type of events.
pub(super) const fn one(kind: u32) -> u64 {
    1 << kind
}

/// Works while it lives.
pub(super) struct Tap {
    tap: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    /// Belongs to the tap until it is invalidated.
    handler: NonNull<Handler>,
}

impl Tap {
    /// `kinds` has a bit for every type of events, see [`one`]. `None` without the permission. Call
    /// it on the main thread, where `on_event` runs as well. With `listen` its answer has no
    /// effect, and the system does not wait for it.
    pub(super) fn new(
        kinds: u64,
        listen: bool,
        on_event: impl Fn(CGEventType, &CGEvent) -> bool + 'static,
    ) -> Option<Self> {
        // Without this check the system would ask the user at once.
        if !keys_allowed() {
            return None;
        }
        let main = CFRunLoop::main()?;
        let handler = Handler { on_event: Box::new(on_event), tap: Cell::new(None) };
        let handler = NonNull::from(Box::leak(Box::new(handler)));
        let options =
            if listen { CGEventTapOptions::ListenOnly } else { CGEventTapOptions::Default };
        // SAFETY: `arrived` has the signature of a tap, and the handler lives until the tap is
        // invalidated.
        let tap = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::HeadInsertEventTap,
                options,
                kinds,
                Some(arrived),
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

    /// The system ends it when the user takes the permission away, and giving it back is not
    /// enough then.
    pub(super) fn works(&self) -> bool {
        CGEvent::tap_is_enabled(&self.tap) && keys_allowed()
    }

    /// While it does not listen, the system does not wake the app for these events.
    pub(super) fn listen(&self, on: bool) {
        CGEvent::tap_enable(&self.tap, on);
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.listen(false);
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

/// Returns the event for the system, or nothing if it was taken.
unsafe extern "C-unwind" fn arrived(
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
    let taken = (handler.on_event)(kind, unsafe { event.as_ref() });
    if taken { std::ptr::null_mut() } else { event.as_ptr() }
}
