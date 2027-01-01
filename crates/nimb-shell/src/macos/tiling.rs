//! The window that the user works with, and how it gets to another place. Windows of other
//! programs are moved through the accessibility of the system, our own ones directly.

use std::path::PathBuf;

use nimb_core::{
    layout::Rect,
    tiling::{self, Stood, Target},
};
use objc2::{AnyThread, MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSRunningApplication, NSScreen, NSWindow, NSWindowStyleMask};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_core_graphics::CGDisplayBounds;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSUserDefaults, ns_string};

use super::{apps::front_process, ax::Element, follow::display_number};
use crate::Stuck;

pub const MOVES_WINDOWS: bool = true;

/// What the other windows of Stage Manager take at the side of a display.
const STRIP: f64 = 190.0;
/// Steps from a sheet to the window that it belongs to.
const DEEPEST: usize = 4;

#[derive(Clone, PartialEq)]
pub struct FrontWindow {
    process: u32,
    kind: Kind,
}

#[derive(Clone, PartialEq)]
enum Kind {
    Other(Element),
    Own(Retained<NSWindow>),
}

impl FrontWindow {
    /// Nothing while the desktop is in front, or a program without a window.
    pub fn find() -> Option<Self> {
        let process = front_process()?;
        let kind = if process == std::process::id() {
            Kind::Own(own_window()?)
        } else {
            Kind::Other(window_of(process)?)
        };
        Some(Self { process, kind })
    }

    /// Where its program is.
    pub fn program(&self) -> Option<PathBuf> {
        let process = self.process.try_into().ok()?;
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(process)?;
        Some(app.bundleURL()?.path()?.to_string().into())
    }

    pub fn title(&self) -> String {
        match &self.kind {
            Kind::Other(window) => window.values(&["AXTitle"]).text(0),
            Kind::Own(window) => window.title().to_string(),
        }
    }

    pub fn stood(&self) -> Option<Stood> {
        Some(Stood { frame: self.frame()?, maximized: false })
    }

    fn frame(&self) -> Option<Rect> {
        match &self.kind {
            Kind::Other(window) => {
                let values = window.values(&["AXPosition", "AXSize"]);
                let (CGPoint { x, y }, CGSize { width, height }) =
                    (values.point(0)?, values.size(1)?);
                Some(Rect { x, y, width, height })
            }
            Kind::Own(window) => Some(from_below(window.frame(), upper_edge()?)),
        }
    }

    /// Whether it has a desktop of its own.
    pub fn is_full_screen(&self) -> bool {
        match &self.kind {
            Kind::Other(window) => window.values(&["AXFullScreen"]).flag(0) == Some(true),
            Kind::Own(window) => window.styleMask().contains(NSWindowStyleMask::FullScreen),
        }
    }

    /// Takes a moment after this call. [`Self::is_full_screen`] tells when it is over.
    pub fn leave_full_screen(&self) -> bool {
        match &self.kind {
            // The button that the user would press.
            Kind::Other(window) => window
                .values(&["AXFullScreenButton"])
                .element(0)
                .is_some_and(|button| button.perform("AXPress")),
            Kind::Own(window) => {
                window.toggleFullScreen(None);
                true
            }
        }
    }

    pub fn put(&self, target: &Target) -> Result<Rect, Stuck> {
        let before = self.frame().ok_or(Stuck::Refused)?;
        let Rect { x, y, width, height } = target.frame;
        // The system makes a window only as large as its display, so the size comes again after the
        // place. Before it, a large window would not fit on a small display.
        self.set_size(width, height);
        self.set_corner(x, y);
        self.set_size(width, height);
        let mut real = self.frame().ok_or(Stuck::Refused)?;
        let (x, y) = target.settle((real.width, real.height));
        if (x, y) != (real.x, real.y) {
            self.set_corner(x, y);
            real = self.frame().ok_or(Stuck::Refused)?;
        }
        if real == before && !target.is_reached(real) { Err(Stuck::Refused) } else { Ok(real) }
    }

    pub fn put_back(&self, stood: &Stood) -> Result<Rect, Stuck> {
        let Rect { x, y, width, height } = stood.frame;
        self.set_size(width, height);
        self.set_corner(x, y);
        self.set_size(width, height);
        self.frame().ok_or(Stuck::Refused)
    }

    fn set_corner(&self, x: f64, y: f64) {
        match &self.kind {
            Kind::Other(window) => {
                window.set_position(CGPoint { x, y });
            }
            Kind::Own(window) => {
                if let Some(upper) = upper_edge() {
                    window.setFrameTopLeftPoint(NSPoint::new(x, upper - y));
                }
            }
        }
    }

    fn set_size(&self, width: f64, height: f64) {
        match &self.kind {
            Kind::Other(window) => {
                window.set_size(CGSize { width, height });
            }
            Kind::Own(window) => {
                let (old, least) = (window.frame(), window.minSize());
                let size = NSSize::new(width.max(least.width), height.max(least.height));
                // The upper left corner stays, as it does with the windows of other programs.
                let y = old.origin.y + old.size.height - size.height;
                let frame = NSRect::new(NSPoint::new(old.origin.x, y), size);
                window.setFrame_display(frame, true);
            }
        }
    }
}

/// Such as the settings, and not the panel, which is no window for the user.
fn own_window() -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let window = app.keyWindow().or_else(|| app.mainWindow())?;
    let is_usual = window.styleMask().contains(NSWindowStyleMask::Titled);
    (is_usual && window.isVisible()).then_some(window)
}

fn window_of(process: u32) -> Option<Element> {
    let program = Element::program(process.try_into().ok()?)?;
    let values = program.values(&["AXFocusedWindow", "AXMainWindow"]);
    let mut window = values.element(0).or_else(|| values.element(1))?;
    for _ in 0..DEEPEST {
        let values = window.values(&["AXRole", "AXParent", "AXMinimized"]);
        if values.text(0) == "AXWindow" {
            return (values.flag(2) != Some(true)).then_some(window);
        }
        // A sheet belongs to the window behind it, and goes with it.
        window = values.element(1)?;
    }
    None
}

/// AppKit measures from the lower edge of the first display, everything else from its upper one.
fn upper_edge() -> Option<f64> {
    Some(NSScreen::screens(MainThreadMarker::new()?).firstObject()?.frame().size.height)
}

fn from_below(frame: NSRect, upper: f64) -> Rect {
    let NSRect { origin, size } = frame;
    let y = upper - origin.y - size.height;
    Rect { x: origin.x, y, width: size.width, height: size.height }
}

/// Every display with the room for windows. With `keep_strip` the other windows of Stage Manager
/// stay free as well.
pub fn tiling_screens(_window: &slint::Window, keep_strip: bool) -> Vec<tiling::Screen> {
    let (Some(mtm), Some(upper)) = (MainThreadMarker::new(), upper_edge()) else {
        return Vec::new();
    };
    let strip = keep_strip && has_strip();
    let screens = NSScreen::screens(mtm).to_vec();
    let known = screens.iter().map(|screen| {
        let bounds = CGDisplayBounds(display_number(screen));
        let (CGPoint { x, y }, CGSize { width, height }) = (bounds.origin, bounds.size);
        let mut room = from_below(screen.visibleFrame(), upper);
        if strip {
            room.width -= STRIP;
            if !dock_is_left() {
                room.x += STRIP;
            }
        }
        tiling::Screen { frame: Rect { x, y, width, height }, room, scale: 1.0 }
    });
    known.collect()
}

/// Whether Stage Manager is on and shows the windows that are not in front.
pub fn has_strip() -> bool {
    let choices = NSUserDefaults::initWithSuiteName(
        NSUserDefaults::alloc(),
        Some(ns_string!("com.apple.WindowManager")),
    );
    choices.is_some_and(|choices| {
        choices.boolForKey(ns_string!("GloballyEnabled"))
            && !choices.boolForKey(ns_string!("AutoHide"))
    })
}

/// The strip is on the other side then.
fn dock_is_left() -> bool {
    let choices = NSUserDefaults::initWithSuiteName(
        NSUserDefaults::alloc(),
        Some(ns_string!("com.apple.dock")),
    );
    let side = choices.and_then(|choices| choices.stringForKey(ns_string!("orientation")));
    side.is_some_and(|side| side.to_string() == "left")
}
