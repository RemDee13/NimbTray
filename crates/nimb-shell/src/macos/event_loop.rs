//! Runs Slint on the AppKit event loop without any periodic wakeup.
//!
//! Slint work happens just before the run loop goes to sleep. One run loop timer is set to
//! the next moment Slint needs, and a display link runs only while something moves.

use std::{
    cell::Cell,
    ffi::c_void,
    ptr::{self, NonNull},
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};

use block2::RcBlock;
use dispatch2::{
    _dispatch_source_type_signal, DispatchObject, DispatchQueue, DispatchRetained, DispatchSource,
};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSApplicationDidFinishLaunchingNotification, NSEvent, NSEventModifierFlags,
    NSEventType, NSPasteboard, NSPasteboardTypeString,
};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopActivity, CFRunLoopObserver,
    CFRunLoopTimer, kCFRunLoopCommonModes,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint, NSString};
use slint::{
    EventLoopError, PlatformError,
    platform::{Clipboard, EventLoopProxy, Platform, WindowAdapter},
};

use super::{
    quit::Delegate,
    surroundings,
    window::{self, PanelWindow},
};

/// Far enough away to mean "never".
const IDLE_SECONDS: f64 = 1.0e9;

pub(super) struct MacPlatform;

impl Platform for MacPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| PlatformError::from("windows must be created on the main thread"))?;
        Ok(PanelWindow::new(mtm))
    }

    fn run_event_loop(&self) -> Result<(), PlatformError> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| PlatformError::from("the event loop must run on the main thread"))?;
        let run_loop =
            CFRunLoop::main().ok_or_else(|| PlatformError::from("there is no main run loop"))?;
        let timer = wake_timer()?;
        let observer = sleep_observer(&timer)?;
        // SAFETY: the constant is set by the system before any code runs.
        let modes = unsafe { kCFRunLoopCommonModes };
        run_loop.add_timer(Some(&timer), modes);
        let start = RcBlock::new({
            let (run_loop, observer) = (run_loop.clone(), observer.clone());
            move |_: NonNull<NSNotification>| {
                // SAFETY: the constant is set by the system before any code runs.
                run_loop.add_observer(Some(&observer), unsafe { kCFRunLoopCommonModes });
            }
        });
        // Windows appear only after this notification. A window that is on screen earlier makes
        // AppKit activate the application, and that would take focus from the user.
        // SAFETY: AppKit posts this notification on the main thread, where the block was made.
        let token = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSApplicationDidFinishLaunchingNotification),
                None,
                None,
                &start,
            )
        };
        let signals = SIGNALS.map(end_by_signal);
        let _delegate = Delegate::set(mtm);
        NSApplication::sharedApplication(mtm).run();
        signals.iter().for_each(|source| source.cancel());
        // SAFETY: the token comes from the same notification center.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(token.as_ref()) };
        observer.invalidate();
        timer.invalidate();
        Ok(())
    }

    /// Used by text fields. Slint calls it on the main thread, as pasteboards require.
    fn set_clipboard_text(&self, text: &str, clipboard: Clipboard) {
        if clipboard == Clipboard::DefaultClipboard {
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            // SAFETY: the constant is set by AppKit before any code runs.
            board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
        }
    }

    fn clipboard_text(&self, clipboard: Clipboard) -> Option<String> {
        if clipboard != Clipboard::DefaultClipboard {
            return None;
        }
        // SAFETY: the constant is set by AppKit before any code runs.
        let text =
            NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString })?;
        Some(text.to_string())
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(MainQueue))
    }
}

/// From `kill`, from a terminal, and from one that closes.
const SIGNALS: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

/// The application then ends as with the session of the user, because what it has changed in the
/// system has to go back.
fn end_by_signal(signal: libc::c_int) -> DispatchRetained<DispatchSource> {
    /// Whoever asks a second time does not want to wait.
    extern "C" fn asked(signal: libc::c_int) {
        static ASKED: AtomicBool = AtomicBool::new(false);
        if ASKED.swap(true, Ordering::Relaxed) {
            // SAFETY: this function is allowed while a signal is handled.
            unsafe { libc::_exit(128 + signal) }
        }
    }
    let handler: extern "C" fn(libc::c_int) = asked;
    // SAFETY: the function only does what is allowed while a signal is handled. Other programs
    // that we start do not inherit it.
    unsafe { libc::signal(signal, handler as libc::sighandler_t) };
    let kind = (&raw const _dispatch_source_type_signal).cast_mut();
    // SAFETY: the handle of this kind is the number of a signal, and it has no mask.
    let source =
        unsafe { DispatchSource::new(kind, signal as usize, 0, Some(DispatchQueue::main())) };
    let end = RcBlock::new(|| {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).terminate(None);
        }
    });
    // SAFETY: the source copies the block, which runs on the main thread.
    unsafe { source.set_event_handler_with_block(RcBlock::as_ptr(&end)) };
    source.activate();
    source
}

struct MainQueue;

impl EventLoopProxy for MainQueue {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        DispatchQueue::main().exec_async(stop_application);
        Ok(())
    }

    fn invoke_from_event_loop(
        &self,
        event: Box<dyn FnOnce() + Send>,
    ) -> Result<(), EventLoopError> {
        DispatchQueue::main().exec_async(event);
        Ok(())
    }
}

fn stop_application() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    app.stop(None);
    // `stop` takes effect only after the next event, so send an empty one.
    let event: Option<Retained<NSEvent>> = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    );
    if let Some(event) = event {
        app.postEvent_atStart(&event, true);
    }
}

/// Its only job is to wake the run loop. The observer then does the work.
fn wake_timer() -> Result<CFRetained<CFRunLoopTimer>, PlatformError> {
    unsafe extern "C-unwind" fn wake(_: *mut CFRunLoopTimer, _: *mut c_void) {}
    // SAFETY: the callback uses no context, so a null context is valid.
    unsafe {
        CFRunLoopTimer::new(
            None,
            CFAbsoluteTimeGetCurrent() + IDLE_SECONDS,
            IDLE_SECONDS,
            0,
            0,
            Some(wake),
            ptr::null_mut(),
        )
    }
    .ok_or_else(|| PlatformError::from("cannot create a run loop timer"))
}

fn sleep_observer(
    timer: &CFRetained<CFRunLoopTimer>,
) -> Result<CFRetained<CFRunLoopObserver>, PlatformError> {
    thread_local! {
        static TIMER: Cell<Option<CFRetained<CFRunLoopTimer>>> = const { Cell::new(None) };
    }
    unsafe extern "C-unwind" fn around_sleep(
        _: *mut CFRunLoopObserver,
        activity: CFRunLoopActivity,
        _: *mut c_void,
    ) {
        if activity == CFRunLoopActivity::AfterWaiting {
            return surroundings::wakes();
        }
        // Taking the timer also stops a nested run loop from entering Slint twice.
        if let Some(timer) = TIMER.take() {
            work(&timer);
            TIMER.set(Some(timer));
        }
        surroundings::sleeps();
    }
    TIMER.set(Some(timer.clone()));
    // SAFETY: the callback uses no context, so a null context is valid.
    unsafe {
        CFRunLoopObserver::new(
            None,
            CFRunLoopActivity::BeforeWaiting.0 | CFRunLoopActivity::AfterWaiting.0,
            true,
            0,
            Some(around_sleep),
            ptr::null_mut(),
        )
    }
    .ok_or_else(|| PlatformError::from("cannot create a run loop observer"))
}

fn work(timer: &CFRunLoopTimer) {
    slint::platform::update_timers_and_animations();
    window::render_all();
    let delay = slint::platform::duration_until_next_timer_update()
        .map_or(IDLE_SECONDS, |delay| delay.as_secs_f64());
    timer.set_next_fire_date(CFAbsoluteTimeGetCurrent() + delay);
}
