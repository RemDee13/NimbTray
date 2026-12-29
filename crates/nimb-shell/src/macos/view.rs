//! Receives pointer events and carries the rendered picture.

use std::{cell::Cell, rc::Weak};

use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::ProtocolObject, sel,
};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingDestination, NSDraggingInfo,
    NSDraggingSession, NSDraggingSource, NSEvent, NSEventModifierFlags, NSEventType,
    NSTrackingArea, NSTrackingAreaOptions, NSView, NSViewLayerContentsRedrawPolicy, NSWindow,
    NSWindowDelegate, NSWindowOcclusionState,
};
use objc2_foundation::{
    NSArray, NSNotification, NSObjectProtocol, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes,
};
use objc2_quartz_core::CADisplayLink;
use slint::{
    LogicalPosition, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};

use super::{drag, window::PanelWindow};
use crate::{DragItem, Event};

/// Distance of one notch on a wheel that reports whole lines.
const LINE: f64 = 20.0;

pub(super) struct Ivars {
    host: Weak<PanelWindow>,
    pressed: Cell<bool>,
    modifiers: Cell<NSEventModifierFlags>,
}

define_class!(
    // SAFETY: NSView has no subclassing rules beyond using it on the main thread, and this
    // type does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NimbSurfaceView"]
    #[ivars = Ivars]
    pub(super) struct SurfaceView;

    // SAFETY: NSObjectProtocol has no extra rules.
    unsafe impl NSObjectProtocol for SurfaceView {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSWindowDelegate for SurfaceView {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, _sender: &NSWindow) -> bool {
            // The interface hides the window itself.
            self.send(WindowEvent::CloseRequested);
            false
        }

        #[unsafe(method(windowDidChangeBackingProperties:))]
        fn window_did_change_backing_properties(&self, _notification: &NSNotification) {
            if let Some(host) = self.ivars().host.upgrade() {
                host.scale_changed();
            }
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {
            self.send(WindowEvent::WindowActiveChanged(true));
            self.report(Event::Keyboard(true));
        }

        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn window_did_change_occlusion_state(&self, _notification: &NSNotification) {
            if let Some(window) = self.window() {
                let state = window.occlusionState();
                self.report(Event::Seen(state.contains(NSWindowOcclusionState::Visible)));
            }
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _notification: &NSNotification) {
            self.send(WindowEvent::WindowActiveChanged(false));
            // The interface forgets held modifiers at this point too.
            self.ivars().modifiers.set(NSEventModifierFlags::empty());
            self.report(Event::Keyboard(false));
        }
    }

    // SAFETY: the signatures match the protocol.
    unsafe impl NSDraggingDestination for SurfaceView {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            // Our own items are on the shelf already.
            if info.draggingSource().is_some() {
                return NSDragOperation::None;
            }
            self.report(Event::DragOver(true));
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            if info.is_none_or(|info| info.draggingSource().is_none()) {
                self.report(Event::DragOver(false));
            }
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let items = drag::read(&info.draggingPasteboard());
            let accepted = !items.is_empty();
            self.report(Event::Dropped(items));
            accepted
        }
    }

    // SAFETY: the signatures match the protocol.
    unsafe impl NSDraggingSource for SurfaceView {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn source_operation_mask(
            &self,
            _session: &NSDraggingSession,
            _context: NSDraggingContext,
        ) -> NSDragOperation {
            // Never a move: the shelf must not take files away from their folder.
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn dragging_session_ended(
            &self,
            _session: &NSDraggingSession,
            _point: NSPoint,
            operation: NSDragOperation,
        ) {
            // AppKit keeps the release of the button to itself. Reported far outside, or the
            // interface would take it for a click.
            self.ivars().pressed.set(false);
            self.send(WindowEvent::PointerReleased {
                position: LogicalPosition::new(-1000.0, -1000.0),
                button: PointerEventButton::Left,
            });
            if !self.ivars().host.upgrade().is_some_and(|host| host.pointer_inside()) {
                self.leave();
            }
            self.report(Event::DraggedOut(operation != NSDragOperation::None));
        }
    }

    /// Signatures match the NSView and NSResponder documentation.
    impl SurfaceView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // Tells AppKit that the layer contents are ours, so it does not clear them.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {}

        // Also comes for windows that have an appearance of their own. They do not listen.
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn view_did_change_effective_appearance(&self) {
            self.report(Event::Appearance);
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if let Some(text) = key_text(event) {
                self.send(if event.isARepeat() {
                    WindowEvent::KeyPressRepeated { text }
                } else {
                    WindowEvent::KeyPressed { text }
                });
            }
        }

        #[unsafe(method(keyUp:))]
        fn key_up(&self, event: &NSEvent) {
            if let Some(text) = key_text(event) {
                self.send(WindowEvent::KeyReleased { text });
            }
        }

        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, event: &NSEvent) {
            let now = event.modifierFlags();
            let before = self.ivars().modifiers.replace(now);
            for (flag, key) in MODIFIERS {
                if now.contains(flag) != before.contains(flag) {
                    let text = key.into();
                    self.send(if now.contains(flag) {
                        WindowEvent::KeyPressed { text }
                    } else {
                        WindowEvent::KeyReleased { text }
                    });
                }
            }
        }

        // There is no menu bar to provide this shortcut.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let command = event.modifierFlags().contains(NSEventModifierFlags::Command);
            // Panels are closed by the application, which has to update its own state.
            let standard = self.ivars().host.upgrade().is_some_and(|host| !host.is_panel());
            let close = standard && command && event.keyCode() == KEY_W;
            if close {
                self.send(WindowEvent::CloseRequested);
            }
            close
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.set_hovered(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            // Dragging a level past the edge must not close the panel.
            if !self.ivars().pressed.get() {
                self.leave();
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.set_hovered(true);
            self.send(WindowEvent::PointerMoved { position: self.position(event) });
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.send(WindowEvent::PointerMoved { position: self.position(event) });
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().pressed.set(true);
            self.send(WindowEvent::PointerPressed {
                position: self.position(event),
                button: PointerEventButton::Left,
            });
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.ivars().pressed.set(false);
            let position = self.position(event);
            self.send(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
            let (point, size) = (self.point(event), self.bounds().size);
            let inside =
                (0.0..size.width).contains(&point.x) && (0.0..size.height).contains(&point.y);
            if !inside {
                self.leave();
            }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let unit = if event.hasPreciseScrollingDeltas() { 1.0 } else { LINE } / self.zoom();
            self.send(WindowEvent::PointerScrolled {
                position: self.position(event),
                delta_x: (event.scrollingDeltaX() * unit) as f32,
                delta_y: (event.scrollingDeltaY() * unit) as f32,
            });
        }

        // The wakeup is all that is needed. Drawing happens before the run loop sleeps.
        #[unsafe(method(frame:))]
        fn frame_tick(&self, _link: &CADisplayLink) {}
    }
);

/// Position of W on the keyboard, which does not depend on the layout.
const KEY_W: u16 = 13;

/// Slint calls the Command key "Control" on macOS, and the other way round.
const MODIFIERS: [(NSEventModifierFlags, Key); 4] = [
    (NSEventModifierFlags::Command, Key::Control),
    (NSEventModifierFlags::Control, Key::Meta),
    (NSEventModifierFlags::Option, Key::Alt),
    (NSEventModifierFlags::Shift, Key::Shift),
];

/// Dead keys and input methods are not supported yet: every press is taken as it is.
fn key_text(event: &NSEvent) -> Option<SharedString> {
    let flags = event.modifierFlags();
    let plain = event.charactersIgnoringModifiers()?.to_string();
    // Function keys already use the same private characters in AppKit and Slint.
    let text = match plain.as_str() {
        "\r" | "\u{3}" => Key::Return.into(),
        "\u{7f}" => Key::Backspace.into(),
        "\t" | "\u{19}" if flags.contains(NSEventModifierFlags::Shift) => Key::Backtab.into(),
        // The Control key turns letters into control characters.
        _ if flags.contains(NSEventModifierFlags::Control) => plain.into(),
        // Includes letters typed with Option. With Command, layouts such as Russian give the
        // Latin letter here, which is what shortcuts need.
        _ => event.characters()?.to_string().into(),
    };
    Some(text)
}

impl SurfaceView {
    pub(super) fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        host: Weak<PanelWindow>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            host,
            pressed: Cell::new(false),
            modifiers: Cell::new(NSEventModifierFlags::empty()),
        });
        // SAFETY: this is the designated initializer of NSView.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setWantsLayer(true);
        this.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::Never);
        // SAFETY: the view outlives its own tracking areas and implements the messages.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::MouseMoved
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&area);
        this
    }

    pub(super) fn paused_display_link(&self) -> Retained<CADisplayLink> {
        // SAFETY: `frame:` is implemented above and takes the link as its only argument.
        let link = unsafe { self.displayLinkWithTarget_selector(self, sel!(frame:)) };
        link.setPaused(true);
        // SAFETY: called on the main thread, and the constant is a valid mode.
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
        link
    }

    fn point(&self, event: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(event.locationInWindow(), None)
    }

    /// The same place in the units of the interface.
    fn position(&self, event: &NSEvent) -> LogicalPosition {
        let (point, zoom) = (self.point(event), self.zoom());
        LogicalPosition::new((point.x / zoom) as f32, (point.y / zoom) as f32)
    }

    fn zoom(&self) -> f64 {
        self.ivars().host.upgrade().map_or(1.0, |host| host.zoom())
    }

    fn send(&self, event: WindowEvent) {
        if let Some(host) = self.ivars().host.upgrade() {
            host.dispatch(event);
        }
    }

    fn report(&self, event: Event) {
        if let Some(host) = self.ivars().host.upgrade() {
            host.report(event);
        }
    }

    pub(super) fn start_drag(&self, item: &DragItem) {
        let app = NSApplication::sharedApplication(self.mtm());
        // AppKit needs the movement that started the drag.
        let Some(event) = app.currentEvent() else { return };
        if event.r#type() != NSEventType::LeftMouseDragged {
            return;
        }
        let centre = self.point(&event);
        let items = NSArray::from_retained_slice(&[drag::dragging_item(item, centre)]);
        self.beginDraggingSessionWithItems_event_source(
            &items,
            &event,
            ProtocolObject::from_ref(self),
        );
    }

    fn set_hovered(&self, hovered: bool) {
        if let Some(host) = self.ivars().host.upgrade() {
            host.set_hovered(hovered);
        }
    }

    fn leave(&self) {
        self.send(WindowEvent::PointerExited);
        self.set_hovered(false);
    }
}
