use std::{path::Path, process::Command};

use nimb_core::layout::{Display, Rect};
use slint::{
    PlatformError, Rgba8Pixel, SharedPixelBuffer,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            dpi::{LogicalPosition, LogicalSize},
            event::WindowEvent,
            monitor::MonitorHandle,
            window::Window,
        },
    },
};

use crate::{Backdrop, BackdropKind, DragItem, Event, Permission};

const OPENER: &str = if cfg!(windows) { "explorer" } else { "xdg-open" };

/// The system draws the title bar outside the content.
pub const TITLE_BAR: f64 = 0.0;

/// Presses outside are visible only as a loss of the keyboard.
pub const SEES_PRESSES: bool = false;

/// Windows are ordinary ones here unless the interface asks for no frame.
pub fn create_standard_window<T>(
    _size: (f64, f64),
    create: impl FnOnce() -> Result<T, PlatformError>,
) -> Result<T, PlatformError> {
    create()
}

/// Not implemented yet: the interface shows its own symbol instead of a picture.
pub fn thumbnail(_encoded: &[u8], _side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    None
}

/// Not implemented yet: the interface shows its own symbol instead of an icon.
pub fn file_icon(_path: &Path, _side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    None
}

/// First choice of the user, such as `ru-RU`.
pub fn preferred_language() -> Option<String> {
    std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).ok().filter(|v| !v.is_empty())
}

pub fn install(_backdrop: Option<BackdropKind>) -> Result<(), PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(|attributes| {
            let attributes = attributes.with_active(false);
            #[cfg(windows)]
            let attributes = {
                use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
                attributes.with_skip_taskbar(true)
            };
            attributes
        })
        .select()
}

fn target_monitor(window: &Window) -> Option<MonitorHandle> {
    window.primary_monitor().or_else(|| window.current_monitor())
}

pub fn target_display(window: &slint::Window) -> Option<Display> {
    window.with_winit_window(|window| {
        let monitor = target_monitor(window)?;
        let size = monitor.size().to_logical::<f64>(monitor.scale_factor());
        Some(Display { width: size.width, height: size.height, cutout: None, top_inset: 0.0 })
    })?
}

pub fn place(window: &slint::Window, rect: Rect) {
    window.with_winit_window(|window| {
        let Some(monitor) = target_monitor(window) else { return };
        let scale = monitor.scale_factor();
        let origin = monitor.position().to_logical::<f64>(scale);
        let position = LogicalPosition::new(origin.x + rect.x, origin.y + rect.y);
        let size = LogicalSize::new(rect.width, rect.height);
        window.set_outer_position(position.to_physical::<i32>(scale));
        // The new size arrives later as a resize event, so the result is not needed.
        let _ = window.request_inner_size(size.to_physical::<u32>(scale));
    });
}

pub fn on_event(window: &slint::Window, callback: impl Fn(Event) + 'static) {
    window.on_winit_window_event(move |_, event| {
        match event {
            WindowEvent::CursorEntered { .. } => callback(Event::Hover(true)),
            WindowEvent::CursorLeft { .. } => callback(Event::Hover(false)),
            WindowEvent::Focused(focused) => {
                callback(Event::Keyboard(*focused));
                // A press elsewhere is seen only as a loss of the keyboard.
                if !focused {
                    callback(Event::PressedOutside);
                }
            }
            WindowEvent::HoveredFile(_) => callback(Event::DragOver(true)),
            WindowEvent::HoveredFileCancelled => callback(Event::DragOver(false)),
            // Sent once for every file.
            WindowEvent::DroppedFile(path) => {
                callback(Event::Dropped(vec![DragItem::File(path.clone())]));
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

/// Directs the keyboard to this window.
pub fn take_keyboard(window: &slint::Window) {
    window.with_winit_window(Window::focus_window);
}

/// Takes the keyboard, because losing it is the only sign of a press outside.
pub fn watch_presses(window: &slint::Window, watch: bool) {
    if watch {
        take_keyboard(window);
    }
}

/// Windows always accept files here. Links and texts are not implemented yet.
pub fn accept_drags(_window: &slint::Window, _accept: bool) {}

/// Not implemented yet: items can be opened, but not dragged out.
pub fn start_drag(_window: &slint::Window, _item: &DragItem) {}

/// Not known here. The next movement reports the pointer again.
pub fn pointer_inside(_window: &slint::Window) -> bool {
    false
}

/// Not implemented yet.
pub fn app_name(_id: &str) -> Option<String> {
    None
}

/// Not implemented yet.
pub fn bundle_name(_app: &Path) -> Option<String> {
    None
}

pub fn open_file(path: &Path) -> bool {
    Command::new(OPENER).arg(path).spawn().is_ok()
}

/// Nothing needs a permission here.
pub fn open_permission(_permission: Permission) -> bool {
    false
}

/// Takes every kind of address, so it must not get one from outside.
pub fn open_address(address: &str) -> bool {
    Command::new(OPENER).arg(address).spawn().is_ok()
}

pub fn backdrop_kind() -> BackdropKind {
    BackdropKind::None
}

pub fn set_backdrop(_window: &slint::Window, _backdrop: Option<Backdrop>) {}

/// Not implemented yet: panels follow display changes the next time they open.
pub fn on_display_change(_callback: impl Fn() + 'static) {}

pub fn reduce_motion() -> bool {
    false
}
