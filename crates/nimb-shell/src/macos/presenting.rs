//! Sees what is pressed in other applications, and draws around the pointer in front of them.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use nimb_core::presenting::{
    Button, Held, HoldKey, Mark, Named, Point, Pressed, Shape, Stroke, outline,
};
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSEventModifierFlags, NSScreen, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
    NSWorkspaceDidActivateApplicationNotification,
};
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGColor, CGDisplayBounds, CGEvent, CGEventField, CGEventFlags, CGEventType, CGMutablePath,
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGWindowBounds, kCGWindowLayer, kCGWindowOwnerPID,
};
use objc2_foundation::{NSArray, NSNumber, NSRect, NSSize};
use objc2_quartz_core::{
    CAGradientLayer, CALayer, CAShapeLayer, CATransaction, kCAFillRuleEvenOdd, kCAFillRuleNonZero,
    kCAGradientLayerRadial,
};
use slint::{Timer, TimerMode};

use super::{
    banner::{QuietWatch, observe_workspace},
    follow::{display_number, ids},
    shield,
    spaces::{self, everywhere},
    tap::{Tap, one},
    window,
};
use crate::{Input, Screen};

pub const SEES_INPUT: bool = true;

const PRESSES: [CGEventType; 8] = [
    CGEventType::LeftMouseDown,
    CGEventType::LeftMouseUp,
    CGEventType::RightMouseDown,
    CGEventType::RightMouseUp,
    CGEventType::OtherMouseDown,
    CGEventType::OtherMouseUp,
    CGEventType::KeyDown,
    CGEventType::FlagsChanged,
];
const MOVES: [CGEventType; 4] = [
    CGEventType::MouseMoved,
    CGEventType::LeftMouseDragged,
    CGEventType::RightMouseDragged,
    CGEventType::OtherMouseDragged,
];

const CAPS_LOCK: u16 = 57;

/// The keyboard goes to another field a moment after the key or the click that has caused it. A
/// page in a browser takes longer.
const FIRST_LOOK: Duration = Duration::from_millis(120);
const SECOND_LOOK: Duration = Duration::from_millis(700);
/// Nothing tells when a field for a password is left. Only while there is one.
const SECRET_LOOK: Duration = Duration::from_millis(400);

// SAFETY: the declaration matches `CarbonEventsCore.h`.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    safe fn IsSecureEventInputEnabled() -> u8;
}

type OnInput = Rc<dyn Fn(Input)>;

/// A field for a password. The system gives its keys to nobody else, so this only tells about it.
struct Secret {
    on_input: OnInput,
    known: Cell<bool>,
    looks: [Timer; 2],
    lasts: Timer,
}

impl Secret {
    fn look(self: &Rc<Self>) {
        let now = IsSecureEventInputEnabled() != 0;
        if self.known.replace(now) == now {
            return;
        }
        if now {
            let weak = Rc::downgrade(self);
            self.lasts.start(TimerMode::Repeated, SECRET_LOOK, move || {
                if let Some(secret) = weak.upgrade() {
                    secret.look();
                }
            });
        } else {
            self.lasts.stop();
        }
        (self.on_input)(Input::Secret(now));
    }

    /// The keyboard may go somewhere else now.
    fn look_soon(self: &Rc<Self>) {
        for (timer, wait) in self.looks.iter().zip([FIRST_LOOK, SECOND_LOOK]) {
            let weak = Rc::downgrade(self);
            timer.start(TimerMode::SingleShot, wait, move || {
                if let Some(secret) = weak.upgrade() {
                    secret.look();
                }
            });
        }
    }
}

pub struct InputWatch {
    presses: Tap,
    moves: Tap,
    _front: QuietWatch,
    _secret: Rc<Secret>,
}

impl InputWatch {
    pub fn new(hold: HoldKey, on_input: OnInput) -> Option<Self> {
        let secret = Rc::new(Secret {
            on_input: on_input.clone(),
            known: Cell::new(false),
            looks: Default::default(),
            lasts: Timer::default(),
        });
        let kinds = |kinds: &[CGEventType]| kinds.iter().fold(0, |all, kind| all | one(kind.0));
        let holding = Cell::new(false);
        let presses = Tap::new(kinds(&PRESSES), true, {
            let (on_input, secret) = (on_input.clone(), secret.clone());
            move |kind, event| {
                match kind {
                    CGEventType::FlagsChanged => {
                        let flags = CGEvent::flags(Some(event));
                        if key_of(event) == CAPS_LOCK {
                            on_input(Input::Stroke(Stroke {
                                held: Held::default(),
                                key: Pressed::Named(Named::CapsLock),
                            }));
                            return false;
                        }
                        let down = is_down(hold, flags);
                        if holding.replace(down) != down {
                            on_input(Input::Hold(down));
                        }
                        on_input(Input::Held(held(flags)));
                    }
                    CGEventType::KeyDown => {
                        if let Some(stroke) = stroke(event) {
                            let leaves =
                                matches!(stroke.key, Pressed::Named(Named::Tab | Named::Return));
                            on_input(Input::Stroke(stroke));
                            if leaves {
                                secret.look_soon();
                            }
                        }
                    }
                    CGEventType::LeftMouseDown => {
                        on_input(Input::Down(Button::Left));
                        secret.look_soon();
                    }
                    CGEventType::LeftMouseUp => on_input(Input::Up(Button::Left)),
                    CGEventType::RightMouseDown => on_input(Input::Down(Button::Right)),
                    CGEventType::RightMouseUp => on_input(Input::Up(Button::Right)),
                    CGEventType::OtherMouseDown => on_input(Input::Down(Button::Other)),
                    CGEventType::OtherMouseUp => on_input(Input::Up(Button::Other)),
                    _ => {}
                }
                false
            }
        })?;
        let moves = Tap::new(kinds(&MOVES), true, move |_, _| {
            on_input(Input::Moved);
            false
        })?;
        moves.listen(false);
        // SAFETY: the constant is set by AppKit before any code runs.
        let front = observe_workspace(unsafe { NSWorkspaceDidActivateApplicationNotification }, {
            let secret = Rc::downgrade(&secret);
            move || {
                if let Some(secret) = secret.upgrade() {
                    secret.look_soon();
                }
            }
        });
        secret.look_soon();
        Some(Self { presses, moves, _front: front, _secret: secret })
    }

    pub fn follow(&self, on: bool) {
        self.moves.listen(on);
    }

    pub fn works(&self) -> bool {
        self.presses.works()
    }
}

fn key_of(event: &CGEvent) -> u16 {
    CGEvent::integer_value_field(Some(event), CGEventField::KeyboardEventKeycode) as u16
}

fn held(flags: CGEventFlags) -> Held {
    Held {
        control: flags.contains(CGEventFlags::MaskControl),
        option: flags.contains(CGEventFlags::MaskAlternate),
        shift: flags.contains(CGEventFlags::MaskShift),
        command: flags.contains(CGEventFlags::MaskCommand),
    }
}

/// The system tells both sides apart in the lower bits, see `IOLLEvent.h`.
fn is_down(key: HoldKey, flags: CGEventFlags) -> bool {
    let bit = match key {
        HoldKey::Nothing => return false,
        HoldKey::LeftControl => 0x1,
        HoldKey::LeftShift => 0x2,
        HoldKey::RightShift => 0x4,
        HoldKey::LeftCommand => 0x8,
        HoldKey::RightCommand => 0x10,
        HoldKey::LeftOption => 0x20,
        HoldKey::RightOption => 0x40,
        HoldKey::RightControl => 0x2000,
        HoldKey::Fn => CGEventFlags::MaskSecondaryFn.0,
    };
    flags.0 & bit != 0
}

fn named(key: u16) -> Option<Named> {
    const FUNCTIONS: [u16; 20] = [
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90,
    ];
    Some(match key {
        // The second one is among the numbers.
        36 | 76 => Named::Return,
        48 => Named::Tab,
        49 => Named::Space,
        51 => Named::Backspace,
        117 => Named::Delete,
        53 => Named::Escape,
        123 => Named::Left,
        124 => Named::Right,
        125 => Named::Down,
        126 => Named::Up,
        115 => Named::Home,
        119 => Named::End,
        116 => Named::PageUp,
        121 => Named::PageDown,
        114 => Named::Insert,
        110 => Named::Menu,
        key => {
            let index = FUNCTIONS.iter().position(|function| *function == key)?;
            Named::Function(index as u8 + 1)
        }
    })
}

fn stroke(event: &CGEvent) -> Option<Stroke> {
    let held = held(CGEvent::flags(Some(event)));
    if let Some(named) = named(key_of(event)) {
        return Some(Stroke { held, key: Pressed::Named(named) });
    }
    let event = NSEvent::eventWithCGEvent(event)?;
    let text = event.characters().map(|text| text.to_string()).unwrap_or_default();
    // In a layout without Latin letters the system uses those of another one for shortcuts, and so
    // does everybody who reads them.
    let letter = event.charactersByApplyingModifiers(NSEventModifierFlags::Command);
    let letter = letter.map(|letter| letter.to_string()).unwrap_or_default();
    Some(Stroke { held, key: Pressed::Letter { text, letter } })
}

/// The display with the window that has the keyboard. Needs no permission.
pub fn front_monitor(_window: &slint::Window) -> Option<String> {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication()?.processIdentifier();
    let option =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let windows = CGWindowListCopyWindowInfo(option, 0)?;
    // SAFETY: the list has dictionaries, with strings for keys and Core Foundation objects for
    // values.
    let windows = unsafe { windows.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    // SAFETY: the constants are set by the system before any code runs.
    let (owner, layer, bounds) = unsafe { (kCGWindowOwnerPID, kCGWindowLayer, kCGWindowBounds) };
    // The first one is in front.
    let area = windows.iter().find_map(|window| {
        let number = |key| window.get(key)?.downcast_ref::<CFNumber>()?.as_i32();
        if number(owner)? != front || number(layer)? != 0 {
            return None;
        }
        let bounds = window.get(bounds)?;
        let mut area = CGRect::ZERO;
        // SAFETY: the pointer is valid during the call.
        unsafe { CGRectMakeWithDictionaryRepresentation(bounds.downcast_ref(), &raw mut area) }
            .then_some(area)
    })?;
    let middle = area.mid();
    let screens = NSScreen::screens(MainThreadMarker::new()?).to_vec();
    let holds = |screen: &Retained<NSScreen>| {
        let display = CGDisplayBounds(display_number(screen));
        (display.min().x..display.max().x).contains(&middle.x)
            && (display.min().y..display.max().y).contains(&middle.y)
    };
    let at = screens.iter().position(holds)?;
    ids(&screens).into_iter().nth(at)
}

/// The place of a display, by its name in [`crate::monitors`].
pub fn screen_with(_window: &slint::Window, id: &str) -> Option<Screen> {
    let screens = NSScreen::screens(MainThreadMarker::new()?).to_vec();
    let at = ids(&screens).iter().position(|known| known == id)?;
    screens.get(at).map(|screen| Screen::of(screen))
}

/// In front of everything, also of what [`Overlay`] draws, and on every desktop. With `through`
/// the pointer does not feel it.
pub fn set_above_all(window: &slint::Window, through: bool) {
    super::banner::set_over_full_screen(window, true);
    if let Some(host) = window::find(window) {
        host.set_above_shield();
        host.set_through(through);
    }
}

/// A transparent window as large as a display. Presses go through it. Core Animation draws it, so
/// it takes no memory for its pixels.
pub struct Overlay {
    window: Retained<NSWindow>,
    root: Retained<CALayer>,
    shapes: RefCell<Vec<Retained<CAShapeLayer>>>,
    /// The soft edge of a spotlight.
    edge: RefCell<Option<Retained<CAGradientLayer>>>,
    screen: Cell<Option<Screen>>,
    settles: Timer,
}

const OVER_FULL_SCREEN: NSWindowCollectionBehavior =
    NSWindowCollectionBehavior::FullScreenAuxiliary;

impl Overlay {
    pub fn new() -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: this is the designated initializer of NSWindow.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::ZERO,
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
        window.setIgnoresMouseEvents(true);
        window.setLevel(shield::level());
        window.setCollectionBehavior(everywhere() | OVER_FULL_SCREEN);
        let view = window.contentView()?;
        view.setWantsLayer(true);
        let root = CALayer::new();
        // The marks are measured from the upper edge.
        root.setGeometryFlipped(true);
        view.layer()?.addSublayer(&root);
        Some(Self {
            window,
            root,
            shapes: RefCell::default(),
            edge: RefCell::default(),
            screen: Cell::default(),
            settles: Timer::default(),
        })
    }

    pub fn draw(&self, screen: &Screen, marks: &[Mark]) {
        if marks.is_empty() {
            return self.hide();
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let before = self.screen.replace(Some(*screen));
        let moved = before != Some(*screen);
        if moved {
            let (left, top) = screen.origin;
            let size = NSSize::new(screen.width, screen.height);
            let origin = CGPoint::new(left, top - screen.height);
            self.window.setFrame_display(NSRect::new(origin, size), false);
            self.root.setFrame(CGRect::new(CGPoint::ZERO, size));
            self.root.setContentsScale(screen.scale);
        }
        self.show(screen, marks);
        CATransaction::commit();
        if moved {
            self.window.orderFrontRegardless();
        }
        if before.is_none() {
            spaces::renew(self.window.clone(), OVER_FULL_SCREEN, &self.settles);
        }
    }

    pub fn hide(&self) {
        if self.screen.take().is_some() {
            self.window.orderOut(None);
        }
    }

    fn show(&self, screen: &Screen, marks: &[Mark]) {
        let mut shapes = self.shapes.borrow_mut();
        while shapes.len() < marks.len() {
            let shape = CAShapeLayer::new();
            self.root.addSublayer(&shape);
            shapes.push(shape);
        }
        for (index, shape) in shapes.iter().enumerate() {
            let Some(mark) = marks.get(index) else {
                shape.setHidden(true);
                continue;
            };
            shape.setHidden(false);
            shape.setContentsScale(screen.scale);
            shape.setOpacity(mark.alpha as f32);
            let colour = colour(mark, 1.0);
            let (path, line) = path(&mark.shape, screen);
            shape.setPath(Some(&path));
            shape.setLineWidth(line);
            let is_line = line > 0.0;
            shape.setFillColor((!is_line).then_some(&*colour));
            shape.setStrokeColor(is_line.then_some(&*colour));
            let around = matches!(mark.shape, Shape::Around { .. });
            // SAFETY: the constants are set by Core Animation before any code runs.
            shape.setFillRule(unsafe {
                if around { kCAFillRuleEvenOdd } else { kCAFillRuleNonZero }
            });
        }
        let edged = marks.iter().find(|mark| matches!(mark.shape, Shape::Around { .. }));
        self.show_edge(screen, edged);
    }

    /// The dark around a spotlight has a square hole, and this fills it up to the round one.
    fn show_edge(&self, screen: &Screen, mark: Option<&Mark>) {
        let mut edge = self.edge.borrow_mut();
        let Some((mark, Shape::Around { centre, radius, edge: soft })) =
            mark.map(|mark| (mark, &mark.shape))
        else {
            if let Some(edge) = edge.take() {
                edge.removeFromSuperlayer();
            }
            return;
        };
        let edge = edge.get_or_insert_with(|| {
            let edge = CAGradientLayer::new();
            // SAFETY: the constant is set by Core Animation before any code runs.
            edge.setType(unsafe { kCAGradientLayerRadial });
            edge.setStartPoint(CGPoint::new(0.5, 0.5));
            edge.setEndPoint(CGPoint::new(1.0, 1.0));
            self.root.addSublayer(&edge);
            edge
        });
        let hole = hole(*centre, radius + soft, screen);
        let whole = hole.size.width / 2.0;
        let colours = [colour(mark, 0.0), colour(mark, 1.0), colour(mark, 1.0)];
        let colours: Vec<_> = colours.iter().map(|colour| colour.as_ref()).collect();
        let places = [radius / whole, (radius + soft) / whole, 1.0];
        let places = places.map(|place| NSNumber::new_f64(place.min(1.0)));
        // SAFETY: the array has colours of Core Graphics only.
        unsafe { edge.setColors(Some(&NSArray::from_slice(&colours))) };
        edge.setLocations(Some(&NSArray::from_retained_slice(&places)));
        edge.setFrame(hole);
        edge.setOpacity(mark.alpha as f32);
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.window.orderOut(None);
        self.window.close();
    }
}

fn colour(mark: &Mark, alpha: f64) -> CFRetained<CGColor> {
    let [red, green, blue] = mark.colour.0.map(|part| f64::from(part) / 255.0);
    CGColor::new_srgb(red, green, blue, alpha)
}

/// On whole pixels, so that no line of light is left at its edges.
fn hole(centre: Point, reach: f64, screen: &Screen) -> CGRect {
    let snap = |value: f64| (value * screen.scale).round() / screen.scale;
    let side = snap(reach * 2.0);
    let origin = CGPoint::new(snap(centre.x - reach), snap(centre.y - reach));
    CGRect::new(origin, CGSize::new(side, side))
}

/// The path of a shape, and how wide its line is, or 0 if it is filled.
fn path(shape: &Shape, screen: &Screen) -> (CFRetained<CGMutablePath>, f64) {
    let path = CGMutablePath::new();
    let circle = |centre: &Point, radius: f64| {
        let origin = CGPoint::new(centre.x - radius, centre.y - radius);
        let area = CGRect::new(origin, CGSize::new(radius * 2.0, radius * 2.0));
        // SAFETY: without a transform every pointer is valid.
        unsafe { CGMutablePath::add_ellipse_in_rect(Some(&path), std::ptr::null(), area) };
    };
    let line = match shape {
        Shape::Disc { centre, radius } => {
            circle(centre, *radius);
            0.0
        }
        Shape::Ring { centre, radius, width } => {
            circle(centre, *radius);
            *width
        }
        Shape::Trail(points) => {
            for polygon in outline(points) {
                add_polygon(&path, &polygon);
            }
            0.0
        }
        Shape::Around { centre, radius, edge } => {
            let whole = CGRect::new(CGPoint::ZERO, CGSize::new(screen.width, screen.height));
            for area in [whole, hole(*centre, radius + edge, screen)] {
                // SAFETY: without a transform every pointer is valid.
                unsafe { CGMutablePath::add_rect(Some(&path), std::ptr::null(), area) };
            }
            0.0
        }
    };
    (path, line)
}

fn add_polygon(path: &CGMutablePath, polygon: &[Point]) {
    for (index, point) in polygon.iter().enumerate() {
        // SAFETY: without a transform every pointer is valid.
        unsafe {
            if index == 0 {
                CGMutablePath::move_to_point(Some(path), std::ptr::null(), point.x, point.y);
            } else {
                CGMutablePath::add_line_to_point(Some(path), std::ptr::null(), point.x, point.y);
            }
        }
    }
    CGMutablePath::close_subpath(Some(path));
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn press(key: u16, flags: CGEventFlags) -> Stroke {
        let event = CGEvent::new_keyboard_event(None, key, true).unwrap();
        CGEvent::set_flags(Some(&event), flags);
        stroke(&event).unwrap()
    }

    #[test]
    fn keys_without_letters_have_names() {
        // The letters of the layout can be read on the main thread only, and tests have another.
        let command = CGEventFlags::MaskCommand;
        assert_eq!(press(36, CGEventFlags::empty()).key, Pressed::Named(Named::Return));
        assert_eq!(press(96, CGEventFlags::empty()).key, Pressed::Named(Named::Function(5)));
        assert!(press(48, command).held.command);
    }

    #[test]
    fn both_sides_of_the_keyboard_are_told_apart() {
        let right = CGEventFlags(CGEventFlags::MaskAlternate.0 | 0x40);
        assert!(is_down(HoldKey::RightOption, right) && !is_down(HoldKey::LeftOption, right));
        assert!(held(right).option && !is_down(HoldKey::Nothing, right));
        assert!(is_down(HoldKey::Fn, CGEventFlags::MaskSecondaryFn));
    }
}
