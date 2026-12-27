//! Places that do not depend on the island: the pointer and the icon in the menu bar.

use nimb_core::layout::Rect;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSEvent, NSScreen};
use objc2_foundation::NSPoint;

use super::window;
use crate::Screen;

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

/// The display with the pointer, and where the pointer is on it.
pub fn pointer(_window: &slint::Window) -> Option<(Screen, f64, f64)> {
    let point = NSEvent::mouseLocation();
    let screen = Screen::of(&*screen_at(MainThreadMarker::new()?, point)?);
    Some((screen, point.x - screen.origin.0, screen.origin.1 - point.y))
}

/// The icon in the menu bar that is being pressed right now, and its display. Call it while the
/// press is handled.
pub fn pressed_icon() -> Option<(Screen, Rect)> {
    let mtm = MainThreadMarker::new()?;
    let frame = NSApplication::sharedApplication(mtm).currentEvent()?.window(mtm)?.frame();
    let (x, top) = (frame.origin.x, frame.origin.y + frame.size.height);
    let middle = NSPoint::new(x + frame.size.width / 2.0, frame.origin.y + frame.size.height / 2.0);
    let screen = Screen::of(&*screen_at(mtm, middle)?);
    let icon = Rect {
        x: x - screen.origin.0,
        y: screen.origin.1 - top,
        width: frame.size.width,
        height: frame.size.height,
    };
    Some((screen, icon))
}

pub fn place_on(window: &slint::Window, screen: &Screen, rect: Rect) {
    if let Some(host) = window::find(window) {
        host.place_on(screen, rect);
    }
}
