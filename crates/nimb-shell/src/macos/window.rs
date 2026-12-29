//! One transparent, non-activating panel that shows a Slint window.

use std::{
    cell::{Cell, RefCell},
    ptr::{self, NonNull},
    rc::{Rc, Weak},
    time::Duration,
};

use block2::RcBlock;
use nimb_core::layout::Rect;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSApplicationActivationOptions, NSBackingStoreType, NSColor, NSEvent,
    NSEventMask, NSEventType, NSNormalWindowLevel, NSPanel, NSRunningApplication, NSScreen,
    NSStatusWindowLevel, NSView, NSWindowCollectionBehavior, NSWindowOrderingMode,
    NSWindowStyleMask, NSWindowTitleVisibility, NSWorkspace,
};
use objc2_core_foundation::CFData;
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CADisplayLink, CATransaction};
use slint::{
    LogicalSize, PhysicalSize, PlatformError, Timer, TimerMode, Window,
    platform::{
        Renderer, WindowAdapter, WindowEvent,
        software_renderer::{
            PremultipliedRgbaColor, RepaintBufferType, SoftwareRenderer, TargetPixel,
        },
    },
};

use super::{
    backdrop::NativeBackdrop, bubbles::NativeBubbles, drag, drops::NativeDrops, follow, shield,
    view::SurfaceView,
};
use crate::{Backdrop, DragItem, Drops, Event, Screen};

thread_local! {
    static WINDOWS: RefCell<Vec<Weak<PanelWindow>>> = const { RefCell::new(Vec::new()) };
}

/// The system notices a change of the spaces of a window only between two turns of the program.
const NOTICED: Duration = Duration::from_millis(50);

type EventCallback = Rc<dyn Fn(Event)>;

define_class!(
    // SAFETY: NSPanel has no subclassing rules beyond using it on the main thread, and this type
    // does not implement Drop.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "NimbPanel"]
    struct KeyPanel;

    /// The signature matches the NSWindow documentation.
    impl KeyPanel {
        // Borderless windows refuse the keyboard by default, and text fields need it.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }

        // A press into a view of the system, such as a document, would take the keys along, and
        // the ones that the window shows would do nothing any more.
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            // SAFETY: the class above has this method with the same signature.
            let () = unsafe { msg_send![super(self), sendEvent: event] };
            if event.r#type() != NSEventType::LeftMouseUp {
                return;
            }
            let Some(delegate) = self.delegate() else { return };
            let surface = AsRef::<AnyObject>::as_ref(&*delegate).downcast_ref::<SurfaceView>();
            if let Some(surface) = surface {
                self.makeFirstResponder(Some(surface));
            }
        }
    }
);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Kind {
    /// Borderless, above other windows, never takes focus.
    Panel,
    Standard {
        size: (f64, f64),
    },
}

/// Blue, green, red and alpha, premultiplied. Core Animation takes this order as it is, and would
/// first draw any other one into a new picture.
#[derive(Clone, Copy, Default)]
#[repr(transparent)]
struct Pixel([u8; 4]);

// SAFETY: four bytes without any rule about their values, and zeros are a transparent pixel.
unsafe impl bytemuck::Zeroable for Pixel {}
// SAFETY: the same, with neither padding nor pointers.
unsafe impl bytemuck::Pod for Pixel {}

impl TargetPixel for Pixel {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let under = u16::from(u8::MAX - color.alpha);
        let above = [color.blue, color.green, color.red, color.alpha];
        for (channel, above) in self.0.iter_mut().zip(above) {
            // Premultiplied colours never add up to more than a byte.
            *channel = ((u16::from(*channel) * under / 255) as u8).saturating_add(above);
        }
    }

    fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        Self([blue, green, red, u8::MAX])
    }

    fn background() -> Self {
        Self::default()
    }
}

thread_local! {
    static NEXT_KIND: Cell<Kind> = const { Cell::new(Kind::Panel) };
}

/// Windows created inside `create` get this kind.
pub(super) fn with_kind<T>(kind: Kind, create: impl FnOnce() -> T) -> T {
    let previous = NEXT_KIND.replace(kind);
    let result = create();
    NEXT_KIND.set(previous);
    result
}

pub(super) struct PanelWindow {
    kind: Kind,
    window: Window,
    renderer: SoftwareRenderer,
    panel: Retained<NSPanel>,
    container: Retained<NSView>,
    surface: Retained<SurfaceView>,
    link: Retained<CADisplayLink>,
    backdrop: RefCell<Option<NativeBackdrop>>,
    drops: RefCell<Option<NativeDrops>>,
    bubbles: RefCell<Option<NativeBubbles>>,
    pixels: RefCell<Vec<Pixel>>,
    size: Cell<PhysicalSize>,
    /// The interface is drawn so many times as large as usual.
    zoom: Cell<f64>,
    /// The display that the window always belongs to.
    pinned: RefCell<Option<String>>,
    dirty: Cell<bool>,
    visible: Cell<bool>,
    on_screen: Cell<bool>,
    /// The first picture has to be there before the system gives the keyboard to a window.
    waits_for_keyboard: Cell<bool>,
    /// Whether it may be seen over an application in full screen, once somebody has said it.
    over_full_screen: Cell<Option<bool>>,
    /// The second step of a change of that.
    settles: Timer,
    /// The system has shown it before, so it remembers where.
    was_shown: Cell<bool>,
    hovered: Cell<bool>,
    callback: RefCell<Option<EventCallback>>,
    /// Tell about presses in other applications and in our own ordinary windows.
    monitors: RefCell<Vec<Retained<AnyObject>>>,
    /// Gets focus back when a standard window closes.
    previous_app: RefCell<Option<Retained<NSRunningApplication>>>,
}

/// The host of a Slint window created by this platform.
pub(super) fn find(window: &Window) -> Option<Rc<PanelWindow>> {
    all().into_iter().find(|host| ptr::eq(&host.window, window))
}

pub(super) fn render_all() {
    for host in all() {
        host.render();
        host.link.setPaused(!(host.visible.get() && host.window.has_active_animations()));
    }
}

/// A panel belongs to every space.
fn everywhere() -> NSWindowCollectionBehavior {
    NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle
}

fn all() -> Vec<Rc<PanelWindow>> {
    WINDOWS.with_borrow_mut(|windows| {
        windows.retain(|window| window.strong_count() > 0);
        windows.iter().filter_map(Weak::upgrade).collect()
    })
}

impl PanelWindow {
    pub(super) fn new(mtm: MainThreadMarker) -> Rc<Self> {
        let kind = NEXT_KIND.get();
        let host = Rc::new_cyclic(|weak: &Weak<Self>| {
            let (size, style) = match kind {
                Kind::Panel => (
                    (1.0, 1.0),
                    NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                ),
                Kind::Standard { size } => (
                    size,
                    NSWindowStyleMask::Titled
                        | NSWindowStyleMask::Closable
                        | NSWindowStyleMask::FullSizeContentView,
                ),
            };
            let frame = NSRect::new(NSPoint::ZERO, NSSize::new(size.0, size.1));
            let panel: Retained<KeyPanel> = {
                let this = KeyPanel::alloc(mtm).set_ivars(());
                let backing = NSBackingStoreType::Buffered;
                // SAFETY: this is the designated initializer of NSWindow.
                unsafe {
                    msg_send![super(this), initWithContentRect: frame, styleMask: style, backing: backing, defer: true]
                }
            };
            let panel = Retained::into_super(panel);
            // SAFETY: the panel is owned by `Retained`, so closing must not release it.
            unsafe { panel.setReleasedWhenClosed(false) };
            panel.setHidesOnDeactivate(false);
            if kind == Kind::Panel {
                // Clicks leave the keyboard with the user's application.
                panel.setBecomesKeyOnlyIfNeeded(true);
                panel.setOpaque(false);
                panel.setBackgroundColor(Some(&NSColor::clearColor()));
                panel.setHasShadow(false);
                // Set explicitly, or AppKit lets clicks fall through transparent pixels.
                panel.setIgnoresMouseEvents(false);
                panel.setLevel(NSStatusWindowLevel + 1);
                panel.setCollectionBehavior(everywhere());
            } else {
                panel.setTitlebarAppearsTransparent(true);
                panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
                panel.setCollectionBehavior(NSWindowCollectionBehavior::MoveToActiveSpace);
            }

            let container = NSView::initWithFrame(NSView::alloc(mtm), frame);
            let surface = SurfaceView::new(mtm, frame, weak.clone());
            container.addSubview(&surface);
            panel.setContentView(Some(&container));
            panel.setDelegate(Some(ProtocolObject::from_ref(&*surface)));
            panel.makeFirstResponder(Some(&surface));
            let link = surface.paused_display_link();

            Self {
                kind,
                window: Window::new(weak.clone()),
                renderer: SoftwareRenderer::new(),
                panel,
                container,
                surface,
                link,
                backdrop: RefCell::default(),
                drops: RefCell::default(),
                bubbles: RefCell::default(),
                pixels: RefCell::default(),
                size: Cell::default(),
                zoom: Cell::new(1.0),
                pinned: RefCell::default(),
                dirty: Cell::new(true),
                visible: Cell::new(false),
                on_screen: Cell::new(false),
                waits_for_keyboard: Cell::new(false),
                over_full_screen: Cell::default(),
                settles: Timer::default(),
                was_shown: Cell::new(false),
                hovered: Cell::new(false),
                callback: RefCell::default(),
                monitors: RefCell::default(),
                previous_app: RefCell::default(),
            }
        });
        WINDOWS.with_borrow_mut(|windows| windows.push(Rc::downgrade(&host)));
        host
    }

    /// Puts the window in the middle of the screen the user is working on.
    fn centre(&self, size: (f64, f64)) {
        let Some(screen) = NSScreen::mainScreen(self.panel.mtm()) else { return };
        let visible = screen.visibleFrame();
        let origin = NSPoint::new(
            (visible.origin.x + (visible.size.width - size.0) / 2.0).round(),
            (visible.origin.y + (visible.size.height - size.1) / 2.0).round(),
        );
        self.panel.setFrame_display(NSRect::new(origin, NSSize::new(size.0, size.1)), false);
        self.fit(size.0, size.1, screen.backingScaleFactor());
    }

    pub(super) fn scale_changed(&self) {
        let size = self.container.bounds().size;
        self.fit(size.width, size.height, self.panel.backingScaleFactor());
    }

    pub(super) fn place(&self, rect: Rect) {
        if let Some(screen) = self.target() {
            self.place_on(&Screen::of(&screen), rect);
        }
    }

    pub(super) fn target(&self) -> Option<Retained<NSScreen>> {
        follow::target(self.panel.mtm(), self.pinned.borrow().as_deref())
    }

    pub(super) fn pin(&self, id: &str) {
        self.pinned.replace(Some(id.to_owned()));
        // It goes away from under the pointer, and the system does not always tell.
        self.hovered.set(false);
    }

    pub(super) fn place_on(&self, screen: &Screen, rect: Rect) {
        let scale = screen.scale;
        // Whole pixels keep text sharp.
        let snap = |value: f64| (value * scale).round() / scale;
        let (width, height) = (snap(rect.width), snap(rect.height));
        // AppKit measures from the bottom-left corner.
        let (left, top) = screen.origin;
        let origin = NSPoint::new(left + snap(rect.x), top - snap(rect.y) - height);
        self.panel.setFrame_display(NSRect::new(origin, NSSize::new(width, height)), false);
        self.fit(width, height, scale);
    }

    /// Counts from the next time that the window gets a place.
    pub(super) fn set_zoom(&self, zoom: f64) {
        self.zoom.set(zoom);
    }

    pub(super) fn zoom(&self) -> f64 {
        self.zoom.get()
    }

    /// Tells the interface about the size and scale of its window.
    fn fit(&self, width: f64, height: f64, scale: f64) {
        self.surface.setFrame(self.container.bounds());
        let zoom = self.zoom.get();
        let scale_factor = (scale * zoom) as f32;
        let zoomed = self.window.scale_factor() != scale_factor;
        if zoomed {
            self.dispatch(WindowEvent::ScaleFactorChanged { scale_factor });
        }
        let size = PhysicalSize::new((width * scale) as u32, (height * scale) as u32);
        if self.size.replace(size) != size || zoomed {
            self.dispatch(WindowEvent::Resized {
                size: LogicalSize::new((width / zoom) as f32, (height / zoom) as f32),
            });
        }
        self.dirty.set(true);
    }

    pub(super) fn on_event(&self, callback: impl Fn(Event) + 'static) {
        self.callback.replace(Some(Rc::new(callback)));
    }

    pub(super) fn report(&self, event: Event) {
        // Cloned first, because the callback may use this window again.
        let callback = self.callback.borrow().clone();
        if let Some(callback) = callback {
            callback(event);
        }
    }

    pub(super) fn set_hovered(&self, hovered: bool) {
        if self.hovered.replace(hovered) != hovered {
            self.report(Event::Hover(hovered));
        }
    }

    pub(super) fn is_panel(&self) -> bool {
        self.kind == Kind::Panel
    }

    pub(super) fn set_opacity(&self, opacity: f64) {
        self.panel.setAlphaValue(opacity);
    }

    pub(super) fn set_in_front(&self, front: bool) {
        self.panel.setLevel(NSStatusWindowLevel + if front { 1 } else { 0 });
    }

    pub(super) fn set_above_panels(&self, above: bool) {
        self.panel.setLevel(if above { NSStatusWindowLevel + 2 } else { NSNormalWindowLevel });
    }

    /// The pointer goes to whatever is behind it.
    pub(super) fn set_through(&self, through: bool) {
        self.panel.setIgnoresMouseEvents(through);
    }

    pub(super) fn set_above_shield(&self) {
        self.panel.setLevel(shield::level() + 1);
    }

    pub(super) fn set_drops(&self, drops: Option<Drops>) {
        let mut current = self.drops.borrow_mut();
        let Some(drops) = drops else {
            if let Some(native) = current.take() {
                native.remove();
            }
            return;
        };
        self.set_dark(drops.dark);
        if current.is_none() {
            *current = NativeDrops::new(self.panel.mtm(), &self.container, &self.surface);
        }
        if let Some(native) = current.as_ref() {
            native.update(self.container.bounds(), &drops);
        }
    }

    /// Replaces all pieces. They stay hidden until they get a place.
    pub(super) fn set_bubbles(&self, count: usize, dark: bool) {
        let mut current = self.bubbles.borrow_mut();
        if let Some(native) = current.take() {
            native.remove();
        }
        if count > 0 {
            self.set_dark(dark);
            *current = NativeBubbles::new(self.panel.mtm(), &self.container, &self.surface, count);
        }
    }

    pub(super) fn move_bubble(&self, index: usize, rect: Rect, radius: f64) {
        if let Some(native) = &*self.bubbles.borrow() {
            native.update(self.container.bounds(), index, rect, radius);
        }
    }

    /// Puts a view between the glass and the interface, and returns the one that holds both.
    pub(super) fn lay_below(&self, view: &NSView) -> Retained<NSView> {
        let order = NSWindowOrderingMode::Below;
        self.container.addSubview_positioned_relativeTo(view, order, Some(&self.surface));
        self.container.clone()
    }

    /// The same above the interface.
    pub(super) fn lay_above(&self, view: &NSView) -> Retained<NSView> {
        self.container.addSubview(view);
        self.container.clone()
    }

    fn set_dark(&self, dark: bool) {
        // SAFETY: both constants are set by AppKit before any code runs.
        let name = unsafe { if dark { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua } };
        self.panel.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    }

    /// A window that was shown before keeps the spaces it had, whatever is said here, also after
    /// it was away. The system gives it new ones only when it stops being a window of all spaces
    /// for a moment, and it has to notice that.
    pub(super) fn set_over_full_screen(self: &Rc<Self>, over: bool) {
        if self.over_full_screen.replace(Some(over)) == Some(over) {
            return;
        }
        let rule = if over {
            NSWindowCollectionBehavior::FullScreenAuxiliary
        } else {
            // Without it the system shows a window of all desktops there as well.
            NSWindowCollectionBehavior::FullScreenNone
        };
        if !self.was_shown.get() {
            self.panel.setCollectionBehavior(everywhere() | rule);
            return;
        }
        self.panel.setCollectionBehavior(rule);
        let weak = Rc::downgrade(self);
        self.settles.start(TimerMode::SingleShot, NOTICED, move || {
            if let Some(host) = weak.upgrade() {
                host.panel.setCollectionBehavior(everywhere() | rule);
            }
        });
    }

    pub(super) fn take_keyboard(&self) {
        if self.on_screen.get() {
            self.panel.makeKeyWindow();
        } else {
            self.waits_for_keyboard.set(true);
        }
    }

    pub(super) fn take_keys_on_press(&self) {
        self.panel.setBecomesKeyOnlyIfNeeded(false);
    }

    /// The application that was in front before keeps its place in the memory.
    pub(super) fn come_back(&self) -> bool {
        let is_there = self.kind != Kind::Panel && self.on_screen.get();
        if is_there {
            self.take_focus();
        }
        is_there
    }

    /// The system offers no other way than to take the window away for a moment.
    pub(super) fn return_keyboard(&self) {
        self.waits_for_keyboard.set(false);
        if self.panel.isKeyWindow() {
            self.panel.orderOut(None);
            self.panel.orderFrontRegardless();
        }
    }

    pub(super) fn watch_presses(self: &Rc<Self>, watch: bool) {
        let mut monitors = self.monitors.borrow_mut();
        if !watch {
            for monitor in monitors.drain(..) {
                // SAFETY: this object came from one of the calls below and is removed once.
                unsafe { NSEvent::removeMonitor(&monitor) };
            }
            return;
        }
        if !monitors.is_empty() {
            return;
        }
        let presses =
            NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
        let elsewhere = RcBlock::new({
            let weak = Rc::downgrade(self);
            move |_: NonNull<NSEvent>| {
                if let Some(host) = weak.upgrade() {
                    host.report(Event::PressedOutside);
                }
            }
        });
        monitors
            .extend(NSEvent::addGlobalMonitorForEventsMatchingMask_handler(presses, &elsewhere));
        let here = RcBlock::new({
            let weak = Rc::downgrade(self);
            move |event: NonNull<NSEvent>| {
                // SAFETY: AppKit passes an event that is valid during this call.
                let number = unsafe { event.as_ref() }.windowNumber();
                let on_panel =
                    all().iter().any(|host| host.is_panel() && host.panel.windowNumber() == number);
                if let Some(host) = weak.upgrade().filter(|_| !on_panel) {
                    host.report(Event::PressedOutside);
                }
                event.as_ptr()
            }
        });
        // SAFETY: the block returns the event it was given.
        monitors.extend(unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(presses, &here)
        });
    }

    pub(super) fn accept_drags(&self, accept: bool) {
        if accept {
            self.surface.registerForDraggedTypes(&drag::accepted_types());
        } else {
            self.surface.unregisterDraggedTypes();
        }
    }

    pub(super) fn start_drag(&self, item: &DragItem) {
        self.surface.start_drag(item);
    }

    pub(super) fn pointer_inside(&self) -> bool {
        let (pointer, frame) = (NSEvent::mouseLocation(), self.panel.frame());
        (frame.origin.x..frame.origin.x + frame.size.width).contains(&pointer.x)
            && (frame.origin.y..frame.origin.y + frame.size.height).contains(&pointer.y)
    }

    /// A window that has just come under the pointer hears about it only when the pointer moves.
    pub(super) fn feel_pointer(&self) {
        // It can also have been taken away from under the pointer, and nobody says that.
        self.set_hovered(self.pointer_inside());
    }

    pub(super) fn dispatch(&self, event: WindowEvent) {
        // An event the interface does not want is not a problem for the host.
        let _ = self.window.dispatch_event_with_result(event);
    }

    pub(super) fn set_backdrop(&self, backdrop: Option<Backdrop>) {
        let mut current = self.backdrop.borrow_mut();
        let Some(backdrop) = backdrop else {
            if let Some(native) = current.take() {
                native.remove();
            }
            return;
        };
        self.set_dark(backdrop.dark);
        if current.is_none() {
            *current = NativeBackdrop::new(self.panel.mtm(), &self.container, &self.surface);
        }
        if let Some(native) = current.as_ref() {
            native.update(self.container.bounds(), backdrop);
        }
    }

    fn render(&self) {
        let size = self.size.get();
        let (width, height) = (size.width as usize, size.height as usize);
        if !self.visible.get() || width * height == 0 || !self.dirty.replace(false) {
            return;
        }
        let mut pixels = self.pixels.borrow_mut();
        let fresh = pixels.len() != width * height;
        if fresh {
            pixels.clear();
            pixels.resize(width * height, Pixel::default());
        }
        self.renderer.set_repaint_buffer_type(if fresh {
            RepaintBufferType::NewBuffer
        } else {
            RepaintBufferType::ReusedBuffer
        });
        let changed = self.renderer.render(&mut pixels, width).iter().next().is_some();
        if fresh || changed {
            self.present(bytemuck::cast_slice(&pixels), width, height);
        }
        if !self.on_screen.replace(true) {
            match self.kind {
                Kind::Panel => {
                    self.was_shown.set(true);
                    self.panel.orderFrontRegardless();
                    if self.waits_for_keyboard.take() {
                        self.panel.makeKeyWindow();
                    }
                }
                Kind::Standard { .. } => self.take_focus(),
            }
        }
    }

    fn take_focus(&self) {
        let front = NSWorkspace::sharedWorkspace().frontmostApplication();
        // Going back to ourselves would leave the keyboard with nobody.
        let ourselves = NSRunningApplication::currentApplication();
        if let Some(front) = front.filter(|front| *front != ourselves) {
            self.previous_app.replace(Some(front));
        }
        #[allow(
            deprecated,
            reason = "the replacement may be refused for apps without a Dock icon"
        )]
        NSApplication::sharedApplication(self.panel.mtm()).activateIgnoringOtherApps(true);
        self.panel.makeKeyAndOrderFront(None);
    }

    fn give_focus_back(&self) {
        let Some(previous) = self.previous_app.take() else { return };
        let app = NSApplication::sharedApplication(self.panel.mtm());
        // The user may have moved on to another application already.
        if app.isActive() {
            app.yieldActivationToApplication(&previous);
            previous.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }

    fn present(&self, bytes: &[u8], width: usize, height: usize) {
        let provider = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(bytes)));
        // SAFETY: the constant is set by the system before any code runs.
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        // SAFETY: the provider holds exactly `height` rows of `width * 4` bytes, and a null
        // decode array asks for the default mapping.
        let image = unsafe {
            CGImage::new(
                width,
                height,
                8,
                32,
                width * 4,
                space.as_deref(),
                CGBitmapInfo(
                    CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
                ),
                provider.as_deref(),
                ptr::null(),
                false,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        };
        let (Some(image), Some(layer)) = (image, self.surface.layer()) else { return };
        CATransaction::begin();
        // Otherwise Core Animation fades between two frames.
        CATransaction::setDisableActions(true);
        layer.setContentsScale(f64::from(self.window.scale_factor()));
        // SAFETY: a CGImage is a documented type for layer contents.
        unsafe { layer.setContents(Some(image.as_ref())) };
        CATransaction::commit();
    }
}

impl WindowAdapter for PanelWindow {
    fn window(&self) -> &Window {
        &self.window
    }

    fn size(&self) -> PhysicalSize {
        self.size.get()
    }

    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }

    fn request_redraw(&self) {
        self.dirty.set(true);
    }

    fn set_visible(&self, visible: bool) -> Result<(), PlatformError> {
        self.visible.set(visible);
        if visible {
            if let Kind::Standard { size } = self.kind {
                self.centre(size);
            }
            self.dirty.set(true);
        } else {
            self.on_screen.set(false);
            self.waits_for_keyboard.set(false);
            self.panel.orderOut(None);
            self.give_focus_back();
            // A hidden window gets no exit event and needs no picture.
            self.hovered.set(false);
            self.pixels.replace(Vec::new());
            if let Some(layer) = self.surface.layer() {
                // SAFETY: empty contents are always valid.
                unsafe { layer.setContents(None) };
            }
        }
        Ok(())
    }
}

impl Drop for PanelWindow {
    fn drop(&mut self) {
        for monitor in self.monitors.take() {
            // SAFETY: this object came from `watch_presses` and is removed once.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
        self.panel.setDelegate(None);
        // The link keeps its view alive until it is stopped.
        self.link.invalidate();
        self.panel.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_keep_their_places() {
        let mut pixel = Pixel::background();
        pixel.blend(PremultipliedRgbaColor { red: 200, green: 100, blue: 50, alpha: 255 });
        assert_eq!(pixel.0, Pixel::from_rgb(200, 100, 50).0);
        assert_eq!(pixel.0, [50, 100, 200, 255]);
        // Half of white over it.
        pixel.blend(PremultipliedRgbaColor { red: 127, green: 127, blue: 127, alpha: 127 });
        assert_eq!(pixel.0, [152, 177, 227, 255]);
    }
}
