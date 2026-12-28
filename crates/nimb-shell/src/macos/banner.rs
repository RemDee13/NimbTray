//! What a notification needs from the system: a sound, and the knowledge when to be quiet.

use std::{cell::Cell, ptr::NonNull};

use block2::RcBlock;
use objc2::{
    MainThreadMarker,
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSApplication, NSApplicationDidChangeScreenParametersNotification,
    NSApplicationPresentationOptions, NSScreen, NSWindowCollectionBehavior, NSWorkspace,
    NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceDidActivateApplicationNotification,
    NSWorkspaceScreensDidWakeNotification,
};
use objc2_core_foundation::CFURL;
use objc2_core_graphics::{CGDisplayIsAsleep, CGDisplayIsInMirrorSet, CGMainDisplayID};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNotificationName};

use super::{screen::has_desktop, window};
use crate::Drops;

/// The system plays it at the volume of its own alerts, in a process of its own.
const SOUND: &str = "/System/Library/Sounds/Glass.aiff";
/// In front while the screen is locked.
const LOCK_SCREEN: &str = "com.apple.loginwindow";

/// The whole window can fade, glass included.
pub const FADES_WINDOWS: bool = true;

// Two functions do not justify another crate.
#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioServicesCreateSystemSoundID(file: &CFURL, sound: *mut u32) -> i32;
    fn AudioServicesPlayAlertSound(sound: u32);
}

pub fn play_sound() {
    thread_local! {
        static LOADED: Cell<Option<u32>> = const { Cell::new(None) };
    }
    let load = || {
        let file = CFURL::from_file_path(SOUND)?;
        let mut sound = 0;
        // SAFETY: the file is a valid URL, and the result is written to a local variable.
        let status = unsafe { AudioServicesCreateSystemSoundID(&file, &raw mut sound) };
        (status == 0).then_some(sound)
    };
    let sound = LOADED.get().or_else(load);
    LOADED.set(sound);
    if let Some(sound) = sound {
        // SAFETY: the sound was created above and is never released.
        unsafe { AudioServicesPlayAlertSound(sound) };
    }
}

/// Lets a window appear over applications in full screen as well.
pub fn prepare_banner(window: &slint::Window) {
    set_over_full_screen(window, true);
}

/// Whether a window appears over applications in full screen as well. The system does the rest.
pub fn set_over_full_screen(window: &slint::Window, over: bool) {
    if let Some(host) = window::find(window) {
        host.set_behavior(NSWindowCollectionBehavior::FullScreenAuxiliary, over);
        // Without it the system shows a window of all desktops there as well.
        host.set_behavior(NSWindowCollectionBehavior::FullScreenNone, !over);
    }
}

/// Behind the island and the panel, so that a banner can come out from behind them, or in front.
pub fn set_in_front(window: &slint::Window, front: bool) {
    if let Some(host) = window::find(window) {
        host.set_in_front(front);
    }
}

/// Keeps an ordinary window in front of the panels, for as long as it needs to be seen with them.
pub fn set_above_panels(window: &slint::Window, above: bool) {
    if let Some(host) = window::find(window) {
        host.set_above_panels(above);
    }
}

pub fn set_drops(window: &slint::Window, drops: Option<Drops>) {
    if let Some(host) = window::find(window) {
        host.set_drops(drops);
    }
}

pub fn set_opacity(window: &slint::Window, opacity: f64) {
    if let Some(host) = window::find(window) {
        host.set_opacity(opacity);
    }
}

pub(super) fn presentation() -> NSApplicationPresentationOptions {
    MainThreadMarker::new().map_or(NSApplicationPresentationOptions::empty(), |mtm| {
        NSApplication::sharedApplication(mtm).currentSystemPresentationOptions()
    })
}

/// Whether [`is_covered`] ever says yes.
pub const SEES_FULL_SCREEN: bool = true;

/// Whether an application takes the whole display without the full screen of the system, as games
/// do. Otherwise the system hides our windows by itself, see [`set_over_full_screen`].
pub fn is_covered(_window: &slint::Window) -> bool {
    let options = presentation();
    options.contains(NSApplicationPresentationOptions::HideMenuBar)
        && !options.contains(NSApplicationPresentationOptions::FullScreen)
}

/// Whether a banner would disturb, or nobody could see it: the display is mirrored, asleep or
/// locked, or an application is in full screen, if that counts. None of this needs a permission. A
/// Focus and a shared screen are not visible without one.
pub fn is_quiet(full_screen: bool) -> bool {
    let whole = NSApplicationPresentationOptions::FullScreen
        | NSApplicationPresentationOptions::HideMenuBar;
    (full_screen && (presentation().intersects(whole) || !shows_desktop()))
        || CGDisplayIsInMirrorSet(CGMainDisplayID())
        || is_unseen()
}

/// In full screen the system tells only the application itself, but the desktop is away.
fn shows_desktop() -> bool {
    let screen = MainThreadMarker::new().and_then(|mtm| NSScreen::screens(mtm).firstObject());
    screen.is_none_or(|screen| has_desktop(&screen))
}

/// Whether nobody can see the menu bar: the display is asleep or locked.
pub fn is_unseen() -> bool {
    CGDisplayIsAsleep(CGMainDisplayID())
        || NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|app| app.bundleIdentifier())
            .is_some_and(|id| id.to_string() == LOCK_SCREEN)
}

type Observer = Retained<ProtocolObject<dyn NSObjectProtocol>>;

/// Watches while it lives.
pub struct QuietWatch(Vec<(Retained<NSNotificationCenter>, Observer)>);

/// Calls back when this happens to the whole session of the user.
pub(super) fn observe_workspace(
    name: &'static NSNotificationName,
    callback: impl Fn() + 'static,
) -> QuietWatch {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| callback());
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: AppKit posts it on the main thread, where the callback was made.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
    };
    QuietWatch(vec![(center, observer)])
}

/// Calls back whenever [`is_quiet`] or [`is_covered`] may have changed. Events only, nothing is
/// asked regularly.
pub fn watch_quiet(callback: impl Fn() + 'static) -> QuietWatch {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| callback());
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the constants are set by AppKit before any code runs.
    let events = unsafe {
        [
            (workspace.clone(), NSWorkspaceActiveSpaceDidChangeNotification),
            (workspace.clone(), NSWorkspaceDidActivateApplicationNotification),
            (workspace, NSWorkspaceScreensDidWakeNotification),
            (
                NSNotificationCenter::defaultCenter(),
                NSApplicationDidChangeScreenParametersNotification,
            ),
        ]
    };
    let observe = |(center, name): (Retained<NSNotificationCenter>, _)| {
        // SAFETY: AppKit posts these on the main thread, where the callback was made.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        (center, observer)
    };
    QuietWatch(events.into_iter().map(observe).collect())
}

impl Drop for QuietWatch {
    fn drop(&mut self) {
        for (center, observer) in &self.0 {
            // SAFETY: the observer comes from the same center and is removed once.
            unsafe { center.removeObserver((**observer).as_ref()) };
        }
    }
}
