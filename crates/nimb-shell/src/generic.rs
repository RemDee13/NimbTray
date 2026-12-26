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

use crate::{Backdrop, BackdropKind, DragItem, Drops, Event, KeyPress, Permission};

const OPENER: &str = if cfg!(windows) { "explorer" } else { "xdg-open" };

/// The system draws the title bar outside the content.
pub const TITLE_BAR: f64 = 0.0;

/// Presses outside are visible only as a loss of the keyboard.
pub const SEES_PRESSES: bool = false;

/// Not done yet, so the display of the system stays.
pub const TAKES_KEYS: bool = false;

pub struct LevelKeys;

impl LevelKeys {
    pub fn new(_on_press: Box<dyn Fn(KeyPress) -> bool>) -> Option<Self> {
        None
    }
}

pub fn keys_allowed() -> bool {
    true
}

pub fn request_keys() {}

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

/// The interface has to fade its own picture.
pub const FADES_WINDOWS: bool = false;

pub fn set_opacity(_window: &slint::Window, _opacity: f64) {}

pub fn set_drops(_window: &slint::Window, _drops: Option<Drops>) {}

/// Windows shown later are in front here.
pub fn set_in_front(_window: &slint::Window, _front: bool) {}

/// Keeps the keyboard with the user's application when the banner is pressed. Call it after the
/// window was shown, because it does not exist earlier.
pub fn prepare_banner(window: &slint::Window) {
    #[cfg(windows)]
    window.with_winit_window(banner::keep_inactive);
    #[cfg(not(windows))]
    let _ = window;
}

pub fn play_sound() {
    #[cfg(windows)]
    banner::play_sound();
}

/// Whether an application is in full screen or the user gives a presentation. Do not disturb is
/// not included, because this interface does not report it.
pub fn is_quiet() -> bool {
    #[cfg(windows)]
    return banner::is_quiet();
    #[cfg(not(windows))]
    false
}

/// Watches while it lives.
pub struct QuietWatch(#[allow(dead_code, reason = "stops when it is dropped")] slint::Timer);

/// Calls back whenever [`is_quiet`] may have changed. Windows sends no event for that, so this
/// asks again from time to time. Use it only while something waits.
pub fn watch_quiet(callback: impl Fn() + 'static) -> QuietWatch {
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(10), callback);
    QuietWatch(timer)
}

/// Four functions do not justify another crate.
#[cfg(windows)]
mod banner {
    use slint::winit_030::winit::{
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::Window,
    };

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    const MB_ICONINFORMATION: u32 = 0x40;
    /// Locked, an application in full screen, a game in full screen, a presentation.
    const QUIET: std::ops::RangeInclusive<i32> = 1..=4;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowLongPtrW(window: isize, index: i32) -> isize;
        fn SetWindowLongPtrW(window: isize, index: i32, value: isize) -> isize;
        fn MessageBeep(kind: u32) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }

    pub fn keep_inactive(window: &Window) {
        let Ok(handle) = window.window_handle() else { return };
        if let RawWindowHandle::Win32(handle) = handle.as_raw() {
            let window = handle.hwnd.get();
            // SAFETY: the handle belongs to a living window of this thread.
            unsafe {
                let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
                SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_NOACTIVATE);
            }
        }
    }

    pub fn play_sound() {
        // SAFETY: the function has no requirements. Without sound nothing is lost.
        unsafe { MessageBeep(MB_ICONINFORMATION) };
    }

    pub fn is_quiet() -> bool {
        let mut state = 0;
        // SAFETY: the result is written to a local variable.
        let status = unsafe { SHQueryUserNotificationState(&raw mut state) };
        status >= 0 && QUIET.contains(&state)
    }
}
