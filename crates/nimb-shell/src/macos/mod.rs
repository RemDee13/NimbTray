mod administrator;
mod apps;
mod ax;
mod backdrop;
mod banner;
mod bar;
mod bubbles;
mod chooser;
mod document;
mod drag;
mod drops;
mod eject;
mod emoji;
mod event_loop;
mod focus;
mod follow;
mod hotkey;
mod keys;
mod messages;
mod picture;
mod presence;
mod presenting;
mod quit;
mod reading;
mod screen;
mod shield;
mod spaces;
mod surroundings;
mod system_keys;
mod tap;
mod tiling;
mod touch;
mod tune;
mod typing;
mod video;
mod view;
mod window;

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    ptr::NonNull,
};

use block2::RcBlock;
use nimb_core::layout::{Cutout, Display, Rect};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDidChangeScreenParametersNotification, NSApplicationWillTerminateNotification,
    NSEvent, NSPasteboard, NSPasteboardNameDrag, NSWorkspace,
};
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID};
use objc2_foundation::{
    NSArray, NSFileManager, NSLocale, NSNotification, NSNotificationCenter, NSNotificationName,
    NSString, NSURL,
};
use slint::PlatformError;

use crate::{Backdrop, BackdropKind, DragItem, Event, Permission, SoundSettings};

pub use administrator::run_as_administrator;
pub use apps::{
    AppWatch, FOLLOWS_APPS, FrontWatch, ask_to_quit, bring_forward, bundle_id, front_app,
    front_process, input_filters, open_among, processes_with_windows, programs, running_programs,
};
pub use banner::{
    FADES_WINDOWS, QuietWatch, SEES_FULL_SCREEN, is_covered, is_quiet, is_unseen, play_sound,
    prepare_banner, set_above_panels, set_drops, set_in_front, set_opacity, set_over_full_screen,
    watch_quiet,
};
pub use bar::{BarItem, HOLDS_READINGS, pointer_in_bar};
pub use chooser::{
    CHOOSES_FILES, choose_file, choose_folder, choose_pictures, choose_program, save_file,
};
pub use document::{Document, SHOWS_DOCUMENTS};
pub use eject::{EJECTS, eject};
pub use emoji::{DRAWS_EMOJI, EmojiFont};
pub use focus::{FocusWatch, SEES_FOCUS, focus_is_on};
pub use follow::{
    FOLLOWS_POINTER, PointerWatch, aim, monitors, once_there, pin, pointer_monitor, unpin,
};
pub use hotkey::{HAS_SHORTCUTS, HotKey, KEEPS_KEYS, KeyRecorder};
pub use keys::{LevelKeys, keys_allowed, request_keys};
pub use messages::{CATCHES_MESSAGES, MessageWatch, mend_messages};
pub use picture::{READS_PICTURES, animate, cover, file_icon, thumbnail};
pub use presence::{display_off, is_hot, step_back, untouched, watch_dark};
pub use presenting::{InputWatch, Overlay, SEES_INPUT, front_monitor, screen_with, set_above_all};
pub use reading::{READS_TEXT, prepare_text, read_languages, read_text};
pub use screen::{main_screen, place_on, pointer};
pub use shield::{SHIELDS, Shield, set_above_shield};
pub use surroundings::{log_surroundings, system_version};
pub use system_keys::{LOCKS, lock_screen, open_system_keys, press_system_keys, system_keys};
pub use tiling::{FrontWindow, MOVES_WINDOWS, has_strip, tiling_screens};
pub use touch::{FEELS_FINGERS, FingerWatch};
pub use tune::{play_tune, tunes};
pub use typing::{TYPES, holds_keys, press_keys, type_text};
pub use video::{PLAYS_VIDEOS, Player, video_frame};

/// Height of the window buttons, which sit on top of the content.
pub const TITLE_BAR: f64 = 28.0;

/// Keys can be taken from the system.
pub const TAKES_KEYS: bool = true;

/// Presses outside the panels are visible without the keyboard.
pub const SEES_PRESSES: bool = true;

thread_local! {
    static FORCED_BACKDROP: Cell<Option<BackdropKind>> = const { Cell::new(None) };
}

/// Makes Slint use the window host in this module. Call once, on the main thread.
///
/// `backdrop` overrides the detected kind, to try the fallbacks on a newer system.
pub fn install(backdrop: Option<BackdropKind>) -> Result<(), PlatformError> {
    let mtm = MainThreadMarker::new()
        .ok_or_else(|| PlatformError::from("the interface must start on the main thread"))?;
    FORCED_BACKDROP.set(backdrop);
    // Accessory: no Dock icon and no menu bar of its own.
    NSApplication::sharedApplication(mtm)
        .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    slint::platform::set_platform(Box::new(event_loop::MacPlatform))
        .map_err(|error| PlatformError::from(error.to_string()))
}

/// Runs `create` so that its window is an ordinary one: titled, closable and able to take
/// focus. It opens in the middle of the screen with content of the given size.
pub fn create_standard_window<T>(
    size: (f64, f64),
    create: impl FnOnce() -> Result<T, PlatformError>,
) -> Result<T, PlatformError> {
    window::with_kind(window::Kind::Standard { size }, create)
}

/// Runs `create` for a window that never gets the keyboard. Panels do not take it here anyway.
pub fn create_quiet_window<T>(
    create: impl FnOnce() -> Result<T, PlatformError>,
) -> Result<T, PlatformError> {
    create()
}

/// First choice of the user, such as `ru-RU`.
pub fn preferred_language() -> Option<String> {
    NSLocale::preferredLanguages().firstObject().map(|language| language.to_string())
}

/// The display where [`place`] puts the window.
pub fn target_display(window: &slint::Window) -> Option<Display> {
    let screen = match window::find(window) {
        Some(host) => host.target(),
        None => follow::target(MainThreadMarker::new()?, None),
    }?;
    let (frame, visible) = (screen.frame(), screen.visibleFrame());
    let camera = screen.safeAreaInsets().top;
    let menu_bar = frame.origin.y + frame.size.height - (visible.origin.y + visible.size.height);
    let cutout = (camera > 0.0).then(|| {
        let left = screen.auxiliaryTopLeftArea();
        let right = screen.auxiliaryTopRightArea();
        Cutout { width: right.origin.x - (left.origin.x + left.size.width), height: camera }
    });
    Some(Display {
        width: frame.size.width,
        height: frame.size.height,
        cutout,
        top_inset: menu_bar.max(camera),
    })
}

pub fn place(window: &slint::Window, rect: Rect) {
    if let Some(host) = window::find(window) {
        host.place(rect);
    }
}

pub fn on_event(window: &slint::Window, callback: impl Fn(Event) + 'static) {
    if let Some(host) = window::find(window) {
        host.on_event(callback);
    }
}

/// Directs the keyboard to this window without activating the application, so the user's own
/// application stays in front.
pub fn take_keyboard(window: &slint::Window) {
    if let Some(host) = window::find(window) {
        host.take_keyboard();
    }
}

/// Brings an open window back to the front. False if it is not there.
pub fn come_back(window: &slint::Window) -> bool {
    window::find(window).is_some_and(|host| host.come_back())
}

/// A press on this window gives it the keyboard, although it is a panel.
pub fn take_keys_on_press(window: &slint::Window) {
    if let Some(host) = window::find(window) {
        host.take_keys_on_press();
    }
}

/// A press on this window leaves the keyboard where it is. All panels are like that here.
pub fn keep_inactive(_window: &slint::Window) {}

/// Gives the keyboard back to the application in front. The window stays where it is.
pub fn return_keyboard(window: &slint::Window) {
    if let Some(host) = window::find(window) {
        host.return_keyboard();
    }
}

/// Reports presses outside the panels as [`Event::PressedOutside`]. Presses only, and only
/// while it is on, so moving the pointer costs nothing. The system asks for no permission.
pub fn watch_presses(window: &slint::Window, watch: bool) {
    if let Some(host) = window::find(window) {
        host.watch_presses(watch);
    }
}

pub fn accept_drags(window: &slint::Window, accept: bool) {
    if let Some(host) = window::find(window) {
        host.accept_drags(accept);
    }
}

/// Lets the user drag `item` out of the window. Call it while the pointer is pressed and moving.
pub const DRAGS_OUT: bool = true;

pub fn start_drag(window: &slint::Window, item: &DragItem) {
    if let Some(host) = window::find(window) {
        host.start_drag(item);
    }
}

/// Tells a window at once that the pointer is over it. Call it after the window has moved.
pub fn feel_pointer(window: &slint::Window) {
    if let Some(host) = window::find(window) {
        host.feel_pointer();
    }
}

pub fn pointer_inside(window: &slint::Window) -> bool {
    window::find(window).is_some_and(|host| host.pointer_inside())
}

/// The name of an application as the user knows it. Safe to call on any thread.
pub fn app_name(id: &str) -> Option<String> {
    let url = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
    Some(display_name(&*url.path()?))
}

/// Where an application is installed.
pub fn app_path(id: &str) -> Option<PathBuf> {
    let url = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
    Some(url.path()?.to_string().into())
}

/// The name of the application in this folder. Safe to call on any thread.
pub fn bundle_name(app: &Path) -> Option<String> {
    Some(display_name(&NSString::from_str(app.to_str()?)))
}

fn display_name(path: &NSString) -> String {
    let name = NSFileManager::defaultManager().displayNameAtPath(path).to_string();
    name.strip_suffix(".app").unwrap_or(&name).to_owned()
}

/// Opens a file or a folder with its default application.
pub fn open_file(path: &Path) -> bool {
    NSWorkspace::sharedWorkspace().openURL(&drag::file_url(path))
}

/// The application that opens this file, as a folder.
pub fn app_for(path: &Path) -> Option<PathBuf> {
    let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&drag::file_url(path))?;
    app.to_file_path()
}

/// Moves a file or a folder to the trash, from where the user can bring it back.
pub fn throw_away(path: &Path) -> bool {
    let files = NSFileManager::defaultManager();
    files.trashItemAtURL_resultingItemURL_error(&drag::file_url(path), None).is_ok()
}

/// Whether the main button of the mouse is down, and a number that changes with every drag between
/// applications.
pub fn press_state() -> (bool, isize) {
    // SAFETY: the constant is set by the system before any code runs.
    let name = unsafe { NSPasteboardNameDrag };
    let drags = NSPasteboard::pasteboardWithName(name).changeCount();
    (NSEvent::pressedMouseButtons() & 1 == 1, drags)
}

/// Whether the user holds the Escape key, in whatever application.
pub fn escape_pressed() -> bool {
    const ESCAPE: u16 = 53;
    CGEventSource::key_state(CGEventSourceStateID::CombinedSessionState, ESCAPE)
}

/// Shows it in its folder, selected.
pub fn show_file(path: &Path) -> bool {
    let urls = NSArray::from_retained_slice(&[drag::file_url(path)]);
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&urls);
    true
}

/// Shows the page of System Settings where the user can allow this.
pub fn open_permission(permission: Permission) -> bool {
    let page = match permission {
        Permission::Clipboard => "Privacy_Pasteboard",
        Permission::Keys => "Privacy_Accessibility",
        Permission::Calendars => "Privacy_Calendars",
        Permission::SystemSound => "Privacy_AudioCapture",
        Permission::Folders => "Privacy_FilesAndFolders",
        Permission::WholeDisk => "Privacy_AllFiles",
    };
    open_address(&format!(
        "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?{page}"
    ))
}

pub fn open_sound_settings(page: SoundSettings) -> bool {
    let part = match page {
        SoundSettings::Microphone => "input",
        SoundSettings::Programs => "output",
    };
    open_address(&format!("x-apple.systempreferences:com.apple.Sound-Settings.extension?{part}"))
}

/// Takes every kind of address, so it must not get one from outside.
pub fn open_address(address: &str) -> bool {
    NSURL::URLWithString(&NSString::from_str(address))
        .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
}

pub fn backdrop_kind() -> BackdropKind {
    if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency() {
        return BackdropKind::None;
    }
    FORCED_BACKDROP.get().unwrap_or_else(backdrop::detect)
}

pub fn set_backdrop(window: &slint::Window, backdrop: Option<Backdrop>) {
    if let Some(host) = window::find(window) {
        host.set_backdrop(backdrop);
    }
}

/// Draws the interface of a window so many times as large from now on. The window keeps its place
/// and size until [`place`] is called.
pub fn set_zoom(window: &slint::Window, zoom: f64) {
    if let Some(host) = window::find(window) {
        host.set_zoom(zoom);
    }
}

pub const FOLLOWS_APPEARANCE: bool = true;

/// Whether the system is dark now. A change comes as [`Event::Appearance`] to every window without
/// an appearance of its own.
pub fn is_dark(_window: &slint::Window) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    // SAFETY: both constants are set by AppKit before any code runs.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[light, dark]);
    let now = NSApplication::sharedApplication(mtm).effectiveAppearance();
    now.bestMatchFromAppearancesWithNames(&names).is_some_and(|name| &*name == dark)
}

pub fn set_bubbles(window: &slint::Window, count: usize, dark: bool) {
    if let Some(host) = window::find(window) {
        host.set_bubbles(count, dark);
    }
}

pub fn move_bubble(window: &slint::Window, index: usize, rect: Rect, radius: f64) {
    if let Some(host) = window::find(window) {
        host.move_bubble(index, rect, radius);
    }
}

pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Calls back when displays are added, removed, moved or rescaled.
pub fn on_display_change(callback: impl Fn() + 'static) {
    // SAFETY: the constant is set by AppKit before any code runs.
    observe(unsafe { NSApplicationDidChangeScreenParametersNotification }, callback);
}

/// Calls back when the system ends the application, for example because the user logs out. The
/// event loop does not return then, and nothing is dropped.
pub fn on_terminate(callback: impl Fn() + 'static) {
    // SAFETY: the constant is set by AppKit before any code runs.
    observe(unsafe { NSApplicationWillTerminateNotification }, callback);
}

fn observe(name: &NSNotificationName, callback: impl Fn() + 'static) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| callback());
    // SAFETY: AppKit posts its notifications on the main thread, where the callback was made.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            None,
            &block,
        )
    };
    // The observer is needed for as long as the application runs.
    std::mem::forget(observer);
}
