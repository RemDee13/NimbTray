//! Our place in the menu bar: the icon and the readings behind it.
//!
//! All of it is one status item with one picture. A picture is made only when a text has changed,
//! and the system asks for it once for each appearance that it needs.
//!
//! The system hides a status item as a whole when it does not fit between the camera and its
//! neighbours. So the readings that have no room leave from the end, and the icon stays.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    ptr::{self, NonNull},
    rc::Rc,
    time::Duration,
};

use block2::RcBlock;
use nimb_core::{
    bar::{Part, PartText, Room, fitting, pressed},
    layout::Rect,
    outline::{self, Step},
};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSAppearance, NSApplication,
    NSApplicationDidChangeScreenParametersNotification, NSAttributedStringNSStringDrawing,
    NSBezierPath, NSCellImagePosition, NSColor, NSEvent, NSEventMask, NSEventType, NSFont,
    NSFontAttributeName, NSFontWeight, NSFontWeightMedium, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSImage, NSScreen, NSStatusBar, NSStatusBarButton,
    NSStatusItem, NSVariableStatusItemLength, NSWindingRule,
    NSWindowDidChangeOcclusionStateNotification, NSWindowDidMoveNotification,
    NSWindowOcclusionState,
};
use objc2_core_foundation::CFData;
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSNotification, NSNotificationCenter, NSObject, NSPoint,
    NSRect, NSSize, NSString,
};
use slint::{Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};

use super::{
    apps::{FrontWatch, front_app},
    banner::is_unseen,
    screen::{bar_is_shown, screen_at},
};
use crate::{BarPress, Screen};

/// The menu bar can hold more than an icon.
pub const HOLDS_READINGS: bool = true;

const HEIGHT: f64 = 22.0;
const ICON: f64 = 18.0;
const SIGN: f64 = 15.0;
/// Our outlines are drawn on this grid.
const GRID: f64 = 24.0;
/// Between a sign and its number, and between two readings.
const NEAR: f64 = 4.0;
const GAP: f64 = 15.0;
/// What the system keeps free beside a picture, both sides together.
const SIDES: f64 = 16.0;
const LARGE: f64 = 13.0;
const SMALL: f64 = 9.5;
/// As strong as the icons of the system beside it, which are not fully opaque either.
const STRENGTH: f64 = 0.9;
const NAME_STRENGTH: f64 = 0.65;
/// The orange of the panel on dark and on light, whatever colour the user has chosen for it.
const URGENT: [[u8; 3]; 2] = [[0xff, 0x94, 0x47], [0xb5, 0x48, 0x00]];
/// How near the upper edge the pointer is while the bar is down.
const NEAR_BAR: f64 = 60.0;
/// The system needs a moment to move everything after a change.
const SETTLED: Duration = Duration::from_millis(300);

/// The highest menu bar is the one around a camera.
const HIGHEST_BAR: f64 = 40.0;

/// Whether a press now is one in the menu bar, on whatever display.
pub fn pointer_in_bar() -> bool {
    let point = NSEvent::mouseLocation();
    let screen = MainThreadMarker::new().and_then(|mtm| screen_at(mtm, point));
    screen.is_some_and(|screen| screen.frame().max().y - point.y < HIGHEST_BAR)
}

type OnPress = Box<dyn Fn(BarPress)>;
type Observer = Retained<ProtocolObject<dyn NSObjectProtocol>>;

struct Fonts {
    large: Retained<NSFont>,
    small: Retained<NSFont>,
}

impl Fonts {
    fn new() -> Self {
        // SAFETY: the constants are set by AppKit before any code runs.
        let (medium, bold): (NSFontWeight, NSFontWeight) =
            unsafe { (NSFontWeightMedium, NSFontWeightSemibold) };
        Self {
            // Every digit is as wide as the others, so a number stays where it is.
            large: NSFont::monospacedDigitSystemFontOfSize_weight(LARGE, medium),
            small: NSFont::monospacedDigitSystemFontOfSize_weight(SMALL, bold),
        }
    }
}

fn styled(text: &str, font: &NSFont, colour: &NSColor) -> Retained<NSAttributedString> {
    // SAFETY: the constants are set by AppKit before any code runs.
    let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let values: [&AnyObject; 2] = [font, colour];
    let attributes = NSDictionary::from_slices(&keys, &values);
    // SAFETY: both attributes have a value of their documented type.
    unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(text), &attributes) }
}

fn width_of(text: &str, font: &NSFont) -> f64 {
    if text.is_empty() {
        0.0
    } else {
        styled(text, font, &NSColor::blackColor()).size().width.ceil()
    }
}

/// How wide a reading is with the room that it keeps for longer numbers.
fn width(part: &Part, fonts: &Fonts) -> f64 {
    let text = match &part.text {
        PartText::None => 0.0,
        PartText::Large(text) => {
            width_of(text, &fonts.large).max(width_of(&part.least, &fonts.large))
        }
        PartText::Named(first, second) | PartText::Pair(first, second) => {
            let widths = [first, second, &part.least].map(|text| width_of(text, &fonts.small));
            widths.into_iter().fold(0.0, f64::max)
        }
    };
    match (part.sign.is_empty(), text > 0.0) {
        (true, _) => text,
        (false, true) => SIGN + NEAR + text,
        (false, false) => SIGN,
    }
}

/// Everything that a picture needs, so that it can be drawn again for another appearance.
struct Drawing {
    icon: Rc<Icon>,
    parts: Vec<Part>,
    widths: Vec<f64>,
    fonts: Rc<Fonts>,
}

struct Icon {
    for_dark: Option<Retained<NSImage>>,
    for_light: Option<Retained<NSImage>>,
}

impl Icon {
    fn new(icons: [SharedPixelBuffer<Rgba8Pixel>; 2]) -> Rc<Self> {
        let [for_dark, for_light] = icons.map(|icon| image(&icon));
        Rc::new(Self { for_dark, for_light })
    }
}

fn image(icon: &SharedPixelBuffer<Rgba8Pixel>) -> Option<Retained<NSImage>> {
    let (width, height) = (icon.width() as usize, icon.height() as usize);
    let provider = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(icon.as_bytes())));
    // SAFETY: the constant is set by the system before any code runs.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    // SAFETY: the provider holds exactly `height` rows of `width * 4` bytes, and a null decode
    // array asks for the default mapping.
    let image = unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            width * 4,
            space.as_deref(),
            CGBitmapInfo(CGImageAlphaInfo::PremultipliedLast.0),
            provider.as_deref(),
            ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }?;
    let size = NSSize::new(ICON, ICON);
    Some(NSImage::initWithCGImage_size(NSImage::alloc(), &image, size))
}

impl Drawing {
    fn size(&self) -> NSSize {
        let readings: f64 = self.widths.iter().map(|width| GAP + width).sum();
        NSSize::new(ICON + readings, HEIGHT)
    }

    /// Into the current context, whose vertical axis points down.
    fn draw(&self, dark: bool) {
        let icon = if dark { &self.icon.for_dark } else { &self.icon.for_light };
        if let Some(icon) = icon {
            let place = NSPoint::new(0.0, (HEIGHT - ICON) / 2.0);
            icon.drawInRect(NSRect::new(place, NSSize::new(ICON, ICON)));
        }
        let mut x = ICON;
        for (part, width) in self.parts.iter().zip(&self.widths) {
            x += GAP;
            self.draw_part(part, x, *width, dark);
            x += width;
        }
    }

    fn draw_part(&self, part: &Part, x: f64, width: f64, dark: bool) {
        let plain = if dark { [0xff; 3] } else { [0; 3] };
        let tone = if part.urgent { URGENT[usize::from(!dark)] } else { plain };
        let strength = if part.urgent { 1.0 } else { STRENGTH };
        let colour = |strength: f64| {
            let [red, green, blue] = tone.map(|part| f64::from(part) / 255.0);
            NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, strength)
        };
        let mut left = x;
        if !part.sign.is_empty() {
            colour(strength).set();
            fill_sign(&part.sign, left, (HEIGHT - SIGN) / 2.0);
            left += SIGN + NEAR;
        }
        // Where in its place a line begins: at the left, in the middle or at the right.
        let line = |text: &str, font: &NSFont, colour: &NSColor, row: (f64, f64), share: f64| {
            let text = styled(text, font, colour);
            let size = text.size();
            let (top, height) = row;
            let spare = x + width - left - size.width;
            text.drawAtPoint(NSPoint::new(
                left + (spare * share).max(0.0),
                top + (height - size.height) / 2.0,
            ));
        };
        let half = HEIGHT / 2.0;
        let (first, second) = ((0.0, half), (half, half));
        match &part.text {
            PartText::None => {}
            PartText::Large(text) => {
                line(text, &self.fonts.large, &colour(strength), (0.0, HEIGHT), 0.0);
            }
            PartText::Named(name, text) => {
                let faint = colour(strength * NAME_STRENGTH);
                line(name, &self.fonts.small, &faint, first, 0.5);
                line(text, &self.fonts.small, &colour(strength), second, 0.5);
            }
            PartText::Pair(top, bottom) => {
                line(top, &self.fonts.small, &colour(strength), first, 1.0);
                line(bottom, &self.fonts.small, &colour(strength), second, 1.0);
            }
        }
    }
}

fn fill_sign(sign: &str, x: f64, y: f64) {
    let Some(steps) = outline::steps(sign) else { return };
    let scale = SIGN / GRID;
    let point = |(across, down): (f64, f64)| NSPoint::new(x + across * scale, y + down * scale);
    let path = NSBezierPath::bezierPath();
    for step in steps {
        match step {
            Step::Move(to) => path.moveToPoint(point(to)),
            Step::Line(to) => path.lineToPoint(point(to)),
            Step::Curve(a, b, to) => {
                path.curveToPoint_controlPoint1_controlPoint2(point(to), point(a), point(b));
            }
            Step::Close => path.closePath(),
        }
    }
    path.setWindingRule(NSWindingRule::EvenOdd);
    path.fill();
}

struct Ivars {
    pressed: RefCell<Option<Box<dyn Fn()>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing rules, and this type does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NimbBarTarget"]
    #[ivars = Ivars]
    struct Target;

    impl Target {
        #[unsafe(method(press:))]
        fn press(&self, _sender: &AnyObject) {
            if let Some(pressed) = &*self.ivars().pressed.borrow() {
                pressed();
            }
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars { pressed: RefCell::default() });
        // SAFETY: the initialiser of NSObject has no requirements.
        unsafe { msg_send![super(this), init] }
    }
}

/// Our place in the menu bar, while it lives.
pub struct BarItem(Rc<Inner>);

struct Inner {
    item: Retained<NSStatusItem>,
    /// The button does not keep it.
    target: Retained<Target>,
    icon: RefCell<Rc<Icon>>,
    /// What the icon says besides the name, for those who hear it.
    news: RefCell<String>,
    fonts: Rc<Fonts>,
    /// All that are wanted, and how wide they are.
    parts: RefCell<Vec<Part>>,
    widths: RefCell<Vec<f64>>,
    /// Those that are in the bar now, and their widths.
    drawn: RefCell<Option<Vec<Part>>>,
    shown: RefCell<Vec<f64>>,
    room: RefCell<Room<Option<PathBuf>>>,
    /// It was missing from the bar at the last look, so the next one counts.
    missing: Cell<bool>,
    /// The bar itself is away, so nothing is drawn.
    away: Cell<bool>,
    settle: Timer,
    observers: RefCell<Vec<Observer>>,
    front: RefCell<Option<FrontWatch>>,
    on_press: OnPress,
}

impl BarItem {
    /// `icons` are for a dark and for a light bar, premultiplied.
    pub fn new(
        icons: [SharedPixelBuffer<Rgba8Pixel>; 2],
        on_press: impl Fn(BarPress) + 'static,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let button = item.button(mtm)?;
        button.setImagePosition(NSCellImagePosition::ImageOnly);
        let target = Target::new(mtm);
        // SAFETY: the target has this method, and it lives as long as the item.
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(press:)));
        }
        button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        let inner = Rc::new(Inner {
            item,
            target,
            icon: RefCell::new(Icon::new(icons)),
            news: RefCell::default(),
            fonts: Rc::new(Fonts::new()),
            parts: RefCell::default(),
            widths: RefCell::default(),
            drawn: RefCell::default(),
            shown: RefCell::default(),
            room: RefCell::default(),
            missing: Cell::default(),
            away: Cell::default(),
            settle: Timer::default(),
            observers: RefCell::default(),
            front: RefCell::default(),
            on_press: Box::new(on_press),
        });
        let weak = Rc::downgrade(&inner);
        inner.target.ivars().pressed.replace(Some(Box::new(move || {
            if let Some(inner) = weak.upgrade() {
                inner.press();
            }
        })));
        inner.fit();
        Some(Self(inner))
    }

    /// Another icon of the same size, and what it says.
    pub fn set_icons(&self, icons: [SharedPixelBuffer<Rgba8Pixel>; 2], news: &str) {
        self.0.icon.replace(Icon::new(icons));
        self.0.news.replace(news.to_owned());
        let parts = self.0.drawn.borrow().clone();
        if let Some(parts) = parts {
            let widths = self.0.shown.borrow().clone();
            self.0.draw(&parts, &widths);
        }
    }

    /// Shows these readings, as many of them as there is room for.
    pub fn show(&self, parts: Vec<Part>) {
        self.0.expect_bar();
        if *self.0.parts.borrow() == parts {
            return;
        }
        self.0.widths.replace(parts.iter().map(|part| width(part, &self.0.fonts)).collect());
        let before = self.0.parts.replace(parts);
        let same = {
            let parts = self.0.parts.borrow();
            parts.iter().map(|part| part.reading).eq(before.iter().map(|part| part.reading))
        };
        if !same {
            self.0.room.borrow_mut().forget();
            self.0.watch();
            self.0.wait();
            // Others are drawn even now. Without any, nobody looks for the bar any more.
            self.0.away.set(false);
        }
        self.0.fit();
    }
}

impl Inner {
    fn button(&self) -> Option<Retained<NSStatusBarButton>> {
        self.item.button(MainThreadMarker::new()?)
    }

    /// Follows the room in the bar, but only for readings. The icon alone needs none of it.
    fn watch(self: &Rc<Self>) {
        let wanted = !self.parts.borrow().is_empty();
        if wanted == self.front.borrow().is_some() {
            return;
        }
        self.unwatch();
        let window = self.button().and_then(|button| button.window());
        let Some(window) = window.filter(|_| wanted) else { return };
        let weak = Rc::downgrade(self);
        self.front.replace(Some(FrontWatch::new(move || {
            if let Some(this) = weak.upgrade() {
                this.fit();
                this.wait();
            }
        })));
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the constants are set by AppKit before any code runs.
        let events = unsafe {
            [
                (NSWindowDidMoveNotification, Some(&**window)),
                (NSWindowDidChangeOcclusionStateNotification, Some(&**window)),
                (NSApplicationDidChangeScreenParametersNotification, None),
            ]
        };
        let observers = events.map(|(name, object)| {
            let (weak, is_other_display) = (Rc::downgrade(self), object.is_none());
            let block = RcBlock::new(move |_: NonNull<NSNotification>| {
                if let Some(this) = weak.upgrade() {
                    if is_other_display {
                        this.room.borrow_mut().forget();
                    }
                    this.come_back();
                    this.wait();
                }
            });
            // SAFETY: AppKit posts these on the main thread, where the callback was made.
            unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    object.map(|object| object.as_ref()),
                    None,
                    &block,
                )
            }
        });
        self.observers.replace(observers.into());
    }

    fn unwatch(&self) {
        self.front.take();
        let center = NSNotificationCenter::defaultCenter();
        for observer in self.observers.take() {
            // SAFETY: the observer comes from this center and is removed once.
            unsafe { center.removeObserver((*observer).as_ref()) };
        }
    }

    /// An item with too little room gets no event when the bar comes down. The pointer brings the
    /// bar, so it is enough to look for it there.
    fn expect_bar(self: &Rc<Self>) {
        if !self.away.get() || self.settle.running() {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else { return };
        let point = NSEvent::mouseLocation();
        let top = screen_at(mtm, point).map(|screen| screen.frame().max().y);
        if top.is_some_and(|top| top - point.y < NEAR_BAR) {
            self.wait();
        }
    }

    /// The numbers have to be right as soon as the bar is there again.
    fn come_back(self: &Rc<Self>) {
        if self.away.get() && self.is_visible() {
            self.away.set(false);
            self.fit();
        }
    }

    /// Draws what fits, if that is not what is there already.
    fn fit(self: &Rc<Self>) {
        if self.away.get() {
            return;
        }
        let count = self.count();
        let parts = self.parts.borrow();
        let parts = &parts[..count];
        if self.drawn.borrow().as_deref() == Some(parts) {
            return;
        }
        let widths = self.widths.borrow()[..count].to_vec();
        self.draw(parts, &widths);
        // Another number of the same width moves nothing.
        if self.shown.replace(widths.clone()) != widths {
            self.wait();
        }
    }

    /// Looks where the item is, but not before everything stands still. On the way there, the
    /// system reports places where the item never stays.
    fn wait(self: &Rc<Self>) {
        if self.parts.borrow().is_empty() {
            self.settle.stop();
            return;
        }
        let weak = Rc::downgrade(self);
        self.settle.start(TimerMode::SingleShot, SETTLED, move || {
            if let Some(this) = weak.upgrade() {
                this.look();
            }
        });
    }

    /// The system hides the whole item when there is too little room, and says nothing else.
    fn look(self: &Rc<Self>) {
        let window = self.button().and_then(|button| button.window());
        // Without a height it has no place yet, and an event follows when it has.
        let Some(window) = window.filter(|window| window.frame().size.height > 0.0) else {
            return;
        };
        if self.is_visible() {
            let frame = window.frame();
            self.missing.set(false);
            self.away.set(false);
            self.room.borrow_mut().seen(frame.origin.x + frame.size.width);
        } else if is_unseen() || !window.screen().is_some_and(|screen| bar_is_shown(&screen)) {
            // The bar itself is away, as in full screen. The readings stay as they are, so that
            // they come back with it. An event follows when the item can be seen again.
            self.missing.set(false);
            // On another display there may be a bar with a copy of the item.
            let alone = MainThreadMarker::new().is_some_and(|mtm| NSScreen::screens(mtm).len() < 2);
            self.away.set(alone);
            return self.fit();
        } else if !self.missing.replace(true) {
            // It may only be on its way, for example from one desktop to another.
            self.away.set(false);
            self.wait();
            return;
        } else {
            self.room.borrow_mut().hidden(self.shown.borrow().len(), front_app());
        }
        self.fit();
    }

    fn is_visible(&self) -> bool {
        let window = self.button().and_then(|button| button.window());
        window
            .is_some_and(|window| window.occlusionState().contains(NSWindowOcclusionState::Visible))
    }

    /// How many readings there is room for.
    fn count(&self) -> usize {
        let (widths, room) = (self.widths.borrow(), self.room.borrow());
        let Some(right) = room.right().filter(|_| !widths.is_empty()) else { return 0 };
        let screen = self.button().and_then(|button| button.window()?.screen());
        let camera = screen.filter(|screen| screen.safeAreaInsets().top > 0.0);
        let free = camera.map_or(f64::INFINITY, |screen| {
            right - screen.auxiliaryTopRightArea().origin.x - SIDES
        });
        fitting(ICON, &widths, GAP, free).min(room.most(front_app))
    }

    fn draw(&self, parts: &[Part], widths: &[f64]) {
        let Some(button) = self.button() else { return };
        let drawing = Drawing {
            icon: self.icon.borrow().clone(),
            parts: parts.to_vec(),
            widths: widths.to_vec(),
            fonts: self.fonts.clone(),
        };
        let size = drawing.size();
        let draw = RcBlock::new(move |_: NSRect| {
            // The bar has its own colours, which follow the wallpaper and not the theme.
            let name = NSAppearance::currentDrawingAppearance().name().to_string();
            drawing.draw(name.contains("Dark"));
            Bool::YES
        });
        button.setImage(Some(&NSImage::imageWithSize_flipped_drawingHandler(size, true, &draw)));
        let spoken = parts.iter().map(|part| &*part.spoken);
        let news = self.news.borrow();
        let news = Some(&**news).filter(|news| !news.is_empty());
        let spoken: Vec<_> = std::iter::once("NimbTray").chain(news).chain(spoken).collect();
        button.setAccessibilityLabel(Some(&NSString::from_str(&spoken.join(", "))));
        self.drawn.replace(Some(parts.to_vec()));
    }

    fn press(&self) {
        if let Some(press) = self.find_press() {
            (self.on_press)(press);
        }
    }

    /// What was pressed, and where it is. Works only while the press is handled.
    fn find_press(&self) -> Option<BarPress> {
        let mtm = MainThreadMarker::new()?;
        let button = self.button()?;
        let window = button.window()?;
        let event = NSApplication::sharedApplication(mtm).currentEvent();
        let kind = event.as_ref().map(|event| event.r#type());
        let is_mouse = matches!(kind, Some(NSEventType::LeftMouseUp | NSEventType::RightMouseUp));
        let drawn = self.drawn.borrow();
        let drawn = drawn.as_deref().unwrap_or_default();
        let widths = &*self.shown.borrow();
        let picture: f64 = ICON + widths.iter().map(|width| GAP + width).sum::<f64>();
        let frame = window.frame();
        let side = (frame.size.width - picture) / 2.0;
        // Whoever presses with the keyboard means the icon.
        let index = event
            .filter(|_| is_mouse)
            .and_then(|event| pressed(ICON, widths, GAP, event.locationInWindow().x - side));
        let (before, width) = match index {
            Some(index) => {
                let before: f64 = widths[..index].iter().map(|width| width + GAP).sum();
                (ICON + GAP + before, widths[index])
            }
            None => (0.0, ICON),
        };
        let x = frame.origin.x + side + before;
        let (top, height) = (frame.origin.y + frame.size.height, frame.size.height);
        let middle = NSPoint::new(x + width / 2.0, frame.origin.y + height / 2.0);
        let screen = Screen::of(&*screen_at(mtm, middle)?);
        let place = Rect { x: x - screen.origin.0, y: screen.origin.1 - top, width, height };
        Some(BarPress {
            reading: index.map(|index| drawn[index].reading),
            menu: kind == Some(NSEventType::RightMouseUp),
            screen,
            place,
        })
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.unwatch();
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

#[cfg(test)]
mod tests {
    use nimb_core::bar::Reading;
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::NSGraphicsContext;
    use objc2_core_graphics::CGContext;

    use super::*;
    use crate::imp::picture::canvas;

    /// The signs of the interface, which draws them itself.
    const SIGNS: &str = include_str!("../../../nimb-ui/ui/controls.slint");

    fn sign(name: &str) -> &'static str {
        let line = SIGNS.split_once(&format!("<string> {name}: \"")).expect("a sign").1;
        line.split_once('"').expect("its end").0
    }

    fn part(sign: &str, text: PartText, least: &str, urgent: bool) -> Part {
        let (sign, least) = (sign.to_owned(), least.to_owned());
        Part { reading: Reading::Processor, sign, text, least, urgent, spoken: String::new() }
    }

    fn large(text: &str, urgent: bool) -> Part {
        part(sign("chip"), PartText::Large(text.to_owned()), "00%", urgent)
    }

    fn drawing(parts: Vec<Part>) -> Drawing {
        let fonts = Rc::new(Fonts::new());
        let widths = parts.iter().map(|part| width(part, &fonts)).collect();
        // Only its upper half is there.
        let mut half = SharedPixelBuffer::new(36, 36);
        half.make_mut_slice()[..36 * 18].fill(Rgba8Pixel::new(9, 9, 9, 255));
        let icon = Rc::new(Icon { for_dark: image(&half), for_light: image(&half) });
        Drawing { icon, parts, widths, fonts }
    }

    /// At two pixels per point, as wide as it is in the bar.
    fn picture(drawing: &Drawing, dark: bool) -> SharedPixelBuffer<Rgba8Pixel> {
        let size = drawing.size();
        let (width, height) = ((size.width * 2.0).ceil(), size.height * 2.0);
        let paint = |context: &CGContext| {
            CGContext::translate_ctm(Some(context), 0.0, height);
            CGContext::scale_ctm(Some(context), 2.0, -2.0);
            let context = NSGraphicsContext::graphicsContextWithCGContext_flipped(context, true);
            NSGraphicsContext::setCurrentContext(Some(&context));
            drawing.draw(dark);
            NSGraphicsContext::setCurrentContext(None);
        };
        autoreleasepool(|_| canvas(width as usize, height as usize, paint)).expect("a picture")
    }

    #[test]
    fn our_signs_can_be_drawn_by_the_system() {
        for name in ["chip", "stick", "heat", "battery", "disk", "gauge", "clock", "cup"] {
            assert!(outline::steps(sign(name)).is_some_and(|steps| steps.len() > 8), "{name}");
        }
    }

    #[test]
    fn the_icon_stands_upright() {
        let picture = picture(&drawing(Vec::new()), true);
        assert_eq!((picture.width(), picture.height()), (36, 44));
        let at = |x: usize, y: usize| picture.as_slice()[y * 36 + x].a;
        assert_eq!((at(18, 2), at(18, 8), at(18, 18), at(18, 30)), (0, 255, 255, 0));
    }

    /// Writes how it looks into the folder in `NIMB_BAR`.
    #[test]
    fn both_looks_fit_into_the_bar() {
        let named = |name: &str, text: &str, urgent| {
            part("", PartText::Named(name.to_owned(), text.to_owned()), "00%", urgent)
        };
        let signed = |name: &str, text: &str, least: &str, urgent| {
            part(sign(name), PartText::Large(text.to_owned()), least, urgent)
        };
        let network = || {
            let text = PartText::Pair("1,2 МБ ↓".to_owned(), "86 КБ ↑".to_owned());
            part("", text, "000 КБ ↓", false)
        };
        let signs = |busy: &str, heat: &str, left: &str, urgent| {
            vec![
                signed("chip", busy, "00%", urgent),
                signed("stick", "61%", "00%", false),
                signed("heat", heat, "00°", urgent),
                network(),
                signed("battery", left, "0:00", urgent),
                signed("disk", "128 ГБ", "000 ГБ", false),
                signed("gauge", "29%", "00%", false),
                signed("clock", "24 мин", "", false),
                part(sign("cup"), PartText::None, "", false),
            ]
        };
        let lines = vec![
            named("ЦП", "14%", false),
            named("ПАМ", "61%", false),
            named("ТЕМП", "94°", true),
            network(),
            named("ЗАРЯД", "3:42", false),
            named("CLAUDE", "29%", false),
        ];
        let calm = signs("14%", "48°", "3:42", false);
        let urgent = signs("97%", "94°", "0:18", true);
        for (name, parts) in [("signs", calm), ("urgent", urgent), ("lines", lines)] {
            let drawing = drawing(parts);
            for dark in [true, false] {
                let picture = picture(&drawing, dark);
                let row = picture.width() as usize;
                let (first, last) = (&picture.as_slice()[..row], picture.as_slice().rchunks(row));
                let empty = |row: &[Rgba8Pixel]| row.iter().all(|pixel| pixel.a == 0);
                assert!(empty(first) && last.take(1).all(empty), "{name}: nothing is cut off");
                let Some(folder) = std::env::var_os("NIMB_BAR") else { continue };
                let ground = if dark { 40 } else { 225 };
                let over = |tone: u8, alpha: u8| {
                    (u32::from(tone) + ground * (255 - u32::from(alpha)) / 255).min(255) as u8
                };
                let pixels = picture
                    .as_slice()
                    .iter()
                    .flat_map(|pixel| [pixel.r, pixel.g, pixel.b].map(|tone| over(tone, pixel.a)));
                let head = format!("P6 {} {} 255\n", picture.width(), picture.height());
                let bytes: Vec<u8> = head.into_bytes().into_iter().chain(pixels).collect();
                let file = std::path::Path::new(&folder).join(format!("{name}-{dark}.ppm"));
                std::fs::write(file, bytes).expect("a picture");
            }
        }
    }

    #[test]
    #[ignore = "measures the time that one picture takes"]
    fn one_picture_is_cheap() {
        let names = ["chip", "stick", "heat", "battery", "disk"];
        let parts =
            names.map(|name| part(sign(name), PartText::Large("61%".to_owned()), "00%", false));
        let start = std::time::Instant::now();
        for _ in 0..500 {
            picture(&drawing(parts.to_vec()), true);
        }
        println!("{:?} for a picture with {} readings", start.elapsed() / 500, parts.len());
    }

    #[test]
    fn a_number_keeps_its_place() {
        let fonts = Fonts::new();
        let wide = |text: &str| width(&large(text, false), &fonts);
        assert_eq!(wide("8%"), wide("11%"));
        assert_eq!(wide("11%"), wide("88%"), "every digit is as wide as the others");
        assert!(wide("100%") > wide("88%"));
        let cup = part(sign("chip"), PartText::None, "", false);
        assert_eq!(width(&cup, &fonts), SIGN);
        let network = |first: &str| {
            let text = PartText::Pair(first.to_owned(), "0 KB ↑".to_owned());
            width(&part("", text, "000 KB ↓", false), &fonts)
        };
        assert_eq!(network("86 KB ↓"), network("1.2 MB ↓"));
    }

    #[test]
    fn only_what_is_urgent_is_orange() {
        let orange = |pixel: &&Rgba8Pixel| pixel.a == 255 && pixel.r > pixel.b.saturating_add(90);
        // Behind the icon, which has a colour of its own.
        let behind = |picture: &SharedPixelBuffer<Rgba8Pixel>| -> Vec<Rgba8Pixel> {
            let width = picture.width() as usize;
            let rows = picture.as_slice().chunks(width);
            rows.flat_map(|row| &row[2 * ICON as usize..]).copied().collect()
        };
        for dark in [true, false] {
            let calm = behind(&picture(&drawing(vec![large("97%", false)]), dark));
            assert_eq!(calm.iter().filter(orange).count(), 0);
            let full = calm.iter().max_by_key(|pixel| pixel.a).copied();
            let tone = if dark { 229..=230 } else { 0..=0 };
            assert!(full.is_some_and(|pixel| tone.contains(&pixel.r)), "{dark}: {full:?}");
            let urgent = behind(&picture(&drawing(vec![large("97%", true)]), dark));
            assert!(urgent.iter().filter(orange).count() > 60);
        }
    }
}
