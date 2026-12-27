//! Places that do not depend on the island.

use nimb_core::layout::Rect;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSEvent, NSScreen};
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

pub fn place_on(window: &slint::Window, screen: &Screen, rect: Rect) {
    if let Some(host) = window::find(window) {
        host.place_on(screen, rect);
    }
}
