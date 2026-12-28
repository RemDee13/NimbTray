//! Places that do not depend on the island.

use nimb_core::layout::Rect;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplicationPresentationOptions, NSEvent, NSScreen};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect};
use objc2_core_graphics::{
    CGDisplayBounds, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo,
    CGWindowListOption, kCGDesktopIconWindowLevel, kCGWindowBounds, kCGWindowLayer,
};
use objc2_foundation::{NSPoint, NSUserDefaults, ns_string};

use super::{banner::presentation, follow::display_number, window};
use crate::Screen;

/// The bar is at least so high on every display.
const BAR: f64 = 22.0;

impl Screen {
    pub(super) fn of(screen: &NSScreen) -> Self {
        let (frame, visible) = (screen.frame(), screen.visibleFrame());
        let top = frame.origin.y + frame.size.height;
        Self {
            width: frame.size.width,
            height: frame.size.height,
            top_inset: top - (visible.origin.y + visible.size.height),
            // AppKit measures from the bottom-left corner.
            origin: (frame.origin.x, top),
            scale: screen.backingScaleFactor(),
        }
    }
}

pub(super) fn screen_at(mtm: MainThreadMarker, point: NSPoint) -> Option<Retained<NSScreen>> {
    let holds = |screen: &Retained<NSScreen>| {
        let frame = screen.frame();
        // The upper edge belongs to the display, the lower one to the display below it.
        (frame.origin.x..frame.origin.x + frame.size.width).contains(&point.x)
            && point.y > frame.origin.y
            && point.y <= frame.origin.y + frame.size.height
    };
    NSScreen::screens(mtm).iter().find(holds).or_else(|| NSScreen::mainScreen(mtm))
}

/// The display with the menu bar.
pub fn main_screen(_window: &slint::Window) -> Option<Screen> {
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    Some(Screen::of(&*screens.firstObject()?))
}

/// Where all windows are that have one of these numbers under this key. Needs no permission.
pub(super) fn areas(option: CGWindowListOption, key: &CFString, numbers: &[i32]) -> Vec<CGRect> {
    let Some(windows) = CGWindowListCopyWindowInfo(option, 0) else {
        return Vec::new();
    };
    // SAFETY: the list has dictionaries, with strings for keys and Core Foundation objects for
    // values.
    let windows = unsafe { windows.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    // SAFETY: the constant is set by the system before any code runs.
    let bounds = unsafe { kCGWindowBounds };
    let area_of = |window: CFRetained<CFDictionary<CFString, CFType>>| {
        let number = window.get(key)?.downcast_ref::<CFNumber>()?.as_i32()?;
        if !numbers.contains(&number) {
            return None;
        }
        let bounds = window.get(bounds)?;
        let mut area = CGRect::ZERO;
        // SAFETY: the pointer is valid during the call.
        unsafe { CGRectMakeWithDictionaryRepresentation(bounds.downcast_ref(), &raw mut area) }
            .then_some(area)
    };
    windows.iter().filter_map(area_of).collect()
}

/// Whether the desktop is on this display and stands still there. An application in full screen has
/// none behind it. Finder has a window for the icons, and right above it lies the one behind the
/// menu bar. One of them is enough, because Finder can be told to show nothing.
pub(super) fn has_desktop(screen: &NSScreen) -> bool {
    let display = CGDisplayBounds(display_number(screen));
    // SAFETY: the constant is set by the system before any code runs.
    let layer = unsafe { kCGWindowLayer };
    let levels = [kCGDesktopIconWindowLevel, kCGDesktopIconWindowLevel + 1];
    areas(CGWindowListOption::OptionOnScreenOnly, layer, &levels)
        .iter()
        .any(|area| area.origin == display.origin && area.size.width == display.size.width)
}

/// Whether the menu bar is down on this display. It is away in full screen, or always when the user
/// wants it to hide, and then it comes to the pointer at the upper edge. A game can take it away
/// altogether. Its own window is no sign, because the system lists that all the time.
pub(super) fn bar_is_shown(screen: &NSScreen) -> bool {
    if presentation().contains(NSApplicationPresentationOptions::HideMenuBar) {
        return false;
    }
    let (point, frame) = (NSEvent::mouseLocation(), screen.frame());
    let is_asked_for = (frame.min().x..frame.max().x).contains(&point.x)
        && (0.0..BAR).contains(&(frame.max().y - point.y));
    let hides = || NSUserDefaults::standardUserDefaults().boolForKey(ns_string!("_HIHideMenuBar"));
    is_asked_for || (!hides() && has_desktop(screen))
}

/// The display with the pointer, and where the pointer is on it.
pub fn pointer(_window: &slint::Window) -> Option<(Screen, f64, f64)> {
    let point = NSEvent::mouseLocation();
    let screen = Screen::of(&*screen_at(MainThreadMarker::new()?, point)?);
    Some((screen, point.x - screen.origin.0, screen.origin.1 - point.y))
}

pub fn place_on(window: &slint::Window, screen: &Screen, rect: Rect) {
    if let Some(host) = window::find(window) {
        host.place_on(screen, rect);
    }
}
