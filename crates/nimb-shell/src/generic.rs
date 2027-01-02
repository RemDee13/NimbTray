use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

#[cfg(not(windows))]
use nimb_core::tiling::{Stood, Target};
use nimb_core::{
    bar::Part,
    layout::{Display, Rect},
    panel::Monitor,
    screen_text::Line,
    shortcut::{Key, Shortcut},
    tiling,
};
use slint::{
    ComponentHandle, PhysicalPosition, PlatformError, Rgba8Pixel, SharedPixelBuffer,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            dpi::{LogicalPosition, LogicalSize},
            event::WindowEvent,
            keyboard::{KeyCode, ModifiersState, PhysicalKey},
            monitor::MonitorHandle,
            window::{Window, WindowId, WindowLevel},
        },
    },
};

#[cfg(not(windows))]
use slint::winit_030::winit::event::ElementState;
#[cfg(windows)]
use std::process::Command;

#[cfg(not(windows))]
use crate::Stuck;
use crate::{
    Backdrop, BackdropKind, BarPress, Caught, DragItem, Drops, Event, KeyPress, Message,
    Permission, Recorded, Screen, SoundSettings, SystemAction,
};

mod cut;
#[cfg(not(windows))]
mod gif;
#[cfg(not(windows))]
mod linux_apps;
#[cfg(not(windows))]
mod linux_desk;
#[cfg(not(windows))]
mod linux_emoji;
#[cfg(not(windows))]
mod linux_files;
#[cfg(not(windows))]
mod linux_kde;
#[cfg(not(windows))]
mod linux_keys;
#[cfg(not(windows))]
mod linux_kwin;
#[cfg(not(windows))]
mod linux_pictures;
#[cfg(not(windows))]
mod linux_portal;
#[cfg(not(windows))]
mod linux_running;
#[cfg(not(windows))]
mod linux_sway;
#[cfg(not(windows))]
mod linux_typing;
#[cfg(not(windows))]
mod linux_x11;
#[cfg(windows)]
#[path = "win.rs"]
mod win;
#[cfg(windows)]
mod win_apps;
#[cfg(windows)]
#[path = "win_files.rs"]
mod win_files;
#[cfg(windows)]
#[path = "win_focus.rs"]
mod win_focus;
#[cfg(windows)]
#[path = "win_marks.rs"]
mod win_marks;
#[cfg(windows)]
#[path = "win_pictures.rs"]
mod win_pictures;
#[cfg(windows)]
#[path = "win_presenting.rs"]
mod win_presenting;
#[cfg(windows)]
#[path = "win_shield.rs"]
mod win_shield;
#[cfg(windows)]
#[path = "win_tiling.rs"]
mod win_tiling;

#[cfg(windows)]
const OPENER: &str = "explorer";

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

    pub fn works(&self) -> bool {
        true
    }
}

#[cfg(windows)]
pub fn keys_allowed() -> bool {
    true
}

#[cfg(windows)]
pub fn request_keys() {}

#[cfg(not(windows))]
pub use linux_typing::is_allowed as keys_allowed;

#[cfg(not(windows))]
pub fn request_keys() {
    linux_typing::ask(|_| {});
}

/// Windows are ordinary ones here unless the interface asks for no frame. On Linux the window
/// manager wants to know it before.
pub fn create_standard_window<T>(
    _size: (f64, f64),
    create: impl FnOnce() -> Result<T, PlatformError>,
) -> Result<T, PlatformError> {
    #[cfg(windows)]
    return create();
    #[cfg(not(windows))]
    linux_x11::with_role(linux_x11::Role::Ordinary, create)
}

/// Runs `create` for a window that never gets the keyboard, see [`keep_inactive`].
pub fn create_quiet_window<T>(
    create: impl FnOnce() -> Result<T, PlatformError>,
) -> Result<T, PlatformError> {
    #[cfg(windows)]
    return create();
    #[cfg(not(windows))]
    linux_x11::with_role(linux_x11::Role::Quiet, create)
}

/// Whether [`thumbnail`] works.
pub const READS_PICTURES: bool = true;

#[cfg(not(windows))]
pub use linux_pictures::{animate, cover, file_icon, thumbnail};
#[cfg(windows)]
pub use win_pictures::{cover, file_icon, thumbnail, video_frame};

/// Not implemented yet, so nothing moves.
#[cfg(windows)]
pub fn animate(
    _encoded: &[u8],
    _size: (u32, u32),
    _radius: f64,
    _show: impl FnMut(SharedPixelBuffer<Rgba8Pixel>, Duration) -> bool,
) -> bool {
    false
}

/// Not implemented yet.
pub const PLAYS_VIDEOS: bool = false;

/// Not implemented yet: the interface shows its own symbol instead of a picture.
#[cfg(not(windows))]
pub fn video_frame(
    _path: &Path,
    _second: f64,
    _size: (u32, u32),
    _radius: f64,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    None
}

/// Not implemented yet, so there is never one.
pub enum Player {}

impl Player {
    pub fn new(_window: &slint::Window, _path: &Path) -> Option<Self> {
        None
    }

    pub fn place(&self, _rect: Rect, _radius: f64) {
        match *self {}
    }

    pub fn play(&self, _on: bool) {
        match *self {}
    }

    pub fn set_muted(&self, _muted: bool) {
        match *self {}
    }

    pub fn is_playing(&self) -> bool {
        match *self {}
    }

    pub fn seek(&self, _second: f64) {
        match *self {}
    }

    pub fn time(&self) -> f64 {
        match *self {}
    }

    pub fn length(&self) -> Option<f64> {
        match *self {}
    }
}

/// Not implemented yet.
pub const SHOWS_DOCUMENTS: bool = false;

/// Not implemented yet, so there is never one.
pub enum Document {}

impl Document {
    pub fn new(_window: &slint::Window, _path: &Path) -> Option<Self> {
        None
    }

    pub fn place(&self, _rect: Rect, _radius: f64) {
        match *self {}
    }
}

/// Not implemented yet.
pub fn app_for(_path: &Path) -> Option<PathBuf> {
    None
}

/// Not implemented yet.
pub fn throw_away(_path: &Path) -> bool {
    false
}

/// Not implemented on Windows yet.
pub fn choose_pictures(folder: &Path, on_done: impl Fn(Vec<PathBuf>) + 'static) {
    #[cfg(windows)]
    let _ = (folder, on_done);
    #[cfg(not(windows))]
    linux_files::ask(linux_files::Wish::Files, folder, on_done);
}

/// Not implemented yet.
#[cfg(windows)]
pub fn press_state() -> (bool, isize) {
    (false, 0)
}

/// Not implemented yet.
#[cfg(windows)]
pub fn escape_pressed() -> bool {
    false
}

#[cfg(not(windows))]
pub use linux_x11::{escape_pressed, look_for_pointer, press_state};

/// Opens the folder with this file chosen in it.
#[cfg(windows)]
pub fn show_file(path: &Path) -> bool {
    use std::os::windows::process::CommandExt;

    // It does not take the path in quotes together with the word before it. A path has none.
    let wanted = format!("/select,\"{}\"", path.display());
    Command::new(OPENER).raw_arg(wanted).spawn().is_ok()
}

#[cfg(not(windows))]
pub use linux_apps::show_file;

/// The alert of the system is the only sound here.
pub fn tunes() -> Vec<String> {
    Vec::new()
}

pub fn play_tune(_tune: &str, _volume: f32) -> bool {
    false
}

/// First choice of the user, such as `ru-RU`.
pub fn preferred_language() -> Option<String> {
    #[cfg(windows)]
    let language = win::language().or_else(|| {
        std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).ok().filter(|v| !v.is_empty())
    });
    #[cfg(not(windows))]
    let language = linux_apps::locale();
    language
}

pub fn install(_backdrop: Option<BackdropKind>) -> Result<(), PlatformError> {
    let selector = slint::BackendSelector::new();
    // Wayland lets no ordinary window say where it stands. Its windows of X11 can do that.
    #[cfg(not(windows))]
    let selector = if linux_x11::is_there() {
        use slint::winit_030::winit::{
            event_loop::EventLoop, platform::x11::EventLoopBuilderExtX11,
        };
        let mut events = EventLoop::with_user_event();
        events.with_x11();
        selector.with_winit_event_loop_builder(events)
    } else {
        selector
    };
    selector
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(|attributes| {
            let attributes = attributes.with_active(false);
            #[cfg(windows)]
            let attributes = {
                use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
                attributes.with_skip_taskbar(true)
            };
            #[cfg(not(windows))]
            let attributes = linux_x11::prepare(attributes);
            attributes
        })
        .select()?;
    #[cfg(not(windows))]
    linux_desk::start();
    Ok(())
}

thread_local! {
    /// The display for all windows that have none of their own.
    static AIM: RefCell<Option<String>> = const { RefCell::new(None) };
    static PINNED: RefCell<HashMap<WindowId, String>> = RefCell::default();
    /// See [`set_zoom`].
    static ZOOMS: RefCell<HashMap<WindowId, f64>> = RefCell::default();
    /// See [`id_of`].
    #[cfg(windows)]
    static IDS: RefCell<HashMap<String, String>> = RefCell::default();
}

/// Asking the system takes a while, and windows are moved often. So the answers are kept until the
/// displays are listed again.
fn id_of(monitor: &MonitorHandle) -> Option<String> {
    let name = monitor.name()?;
    #[cfg(windows)]
    return Some(IDS.with_borrow_mut(|ids| {
        let ask = || win::screen_id(&name).unwrap_or_else(|| name.clone());
        ids.entry(name.clone()).or_insert_with(ask).clone()
    }));
    #[cfg(not(windows))]
    Some(name)
}

fn target_monitor(window: &Window) -> Option<MonitorHandle> {
    let find = |id: String| window.available_monitors().find(|it| id_of(it).as_ref() == Some(&id));
    let own = PINNED.with_borrow(|pinned| pinned.get(&window.id()).cloned());
    own.and_then(find)
        .or_else(|| AIM.with_borrow(Clone::clone).and_then(find))
        .or_else(|| main_monitor(window))
}

fn main_monitor(window: &Window) -> Option<MonitorHandle> {
    // Without a main display the window backend invents one of a single pixel on X11.
    let is_real = |monitor: &MonitorHandle| monitor.size().width > 1;
    let main = window.primary_monitor().filter(is_real);
    let main = main.or_else(|| window.current_monitor().filter(is_real));
    main.or_else(|| window.available_monitors().next())
}

/// What a bar at the upper edge takes of a display, in pixels. Only Linux has desktops with one.
fn bar_above(monitor: &MonitorHandle) -> u32 {
    #[cfg(windows)]
    {
        let _ = monitor;
        0
    }
    #[cfg(not(windows))]
    {
        linux_x11::bar_above(linux_x11::Area::new(monitor.position(), monitor.size()))
    }
}

/// All displays, the main one first. `window` has to be visible. Only Windows lets a program put
/// its windows on any of them.
pub fn monitors(window: &slint::Window) -> Vec<Monitor> {
    #[cfg(windows)]
    IDS.with_borrow_mut(HashMap::clear);
    let known = window.with_winit_window(|window| {
        let primary = main_monitor(window);
        let mut known: Vec<_> = window
            .available_monitors()
            .filter_map(|monitor| {
                Some(Monitor {
                    // The system says `\\.\DISPLAY1`.
                    name: monitor.name()?.trim_start_matches(['\\', '.']).to_owned(),
                    id: id_of(&monitor)?,
                    size: (monitor.size().width, monitor.size().height),
                    primary: primary.as_ref() == Some(&monitor),
                })
            })
            .collect();
        known.sort_by_key(|monitor| !monitor.primary);
        known
    });
    let mut known = known.unwrap_or_default();
    if !cfg!(windows) {
        known.truncate(1);
    }
    known
}

/// All windows go to this display from now on, except for those with one of their own, see
/// [`pin`]. Returns whether that is another one than before.
pub fn aim(id: &str) -> bool {
    AIM.with_borrow_mut(|aim| {
        let other = aim.as_deref() != Some(id);
        if other {
            *aim = Some(id.to_owned());
        }
        other
    })
}

/// Calls `act` as soon as the window exists, and right away if it does already. The first `show`
/// only asks for it, and until then nothing here has any effect.
pub fn once_there<C: ComponentHandle + 'static>(component: &C, act: impl FnOnce(&C) + 'static) {
    if component.window().has_winit_window() {
        return act(component);
    }
    let component = component.clone_strong();
    // Fails only without an event loop, and then there will be no window either.
    let _ = slint::spawn_local(async move {
        if component.window().winit_window().await.is_ok() {
            act(&component);
        }
    });
}

/// Gives a window a display of its own. It has to be there, see [`once_there`].
pub fn pin(window: &slint::Window, id: &str) {
    if let Some(window) = window.with_winit_window(Window::id) {
        PINNED.with_borrow_mut(|pinned| pinned.insert(window, id.to_owned()));
    }
}

/// Call it before a window with a display of its own goes. The system can give its number to
/// another one.
pub fn unpin(window: &slint::Window) {
    if let Some(window) = window.with_winit_window(Window::id) {
        PINNED.with_borrow_mut(|pinned| pinned.remove(&window));
    }
}

/// The display with the pointer.
pub fn pointer_monitor(window: &slint::Window) -> Option<String> {
    window.with_winit_window(|window| id_of(&under_pointer(window)?.0))?
}

fn monitor_at(window: &Window, x: i32, y: i32) -> Option<MonitorHandle> {
    window.available_monitors().find(|monitor| {
        let (origin, size) = (monitor.position(), monitor.size());
        (origin.x..origin.x + size.width as i32).contains(&x)
            && (origin.y..origin.y + size.height as i32).contains(&y)
    })
}

/// The display with the pointer, and where the pointer is on the whole desktop.
fn under_pointer(window: &Window) -> Option<(MonitorHandle, (i32, i32))> {
    #[cfg(windows)]
    let (x, y) = win::pointer()?;
    #[cfg(not(windows))]
    let (x, y) = linux_x11::pointer()?;
    Some((monitor_at(window, x, y)?, (x, y)))
}

/// A bar at the upper edge does not belong to the display here: everything begins below it.
pub fn target_display(window: &slint::Window) -> Option<Display> {
    window.with_winit_window(|window| {
        let monitor = target_monitor(window)?;
        let scale = monitor.scale_factor();
        let size = monitor.size().to_logical::<f64>(scale);
        let height = size.height - f64::from(bar_above(&monitor)) / scale;
        Some(Display { width: size.width, height, cutout: None, top_inset: 0.0 })
    })?
}

pub fn place(window: &slint::Window, rect: Rect) {
    window.with_winit_window(|window| {
        let Some(monitor) = target_monitor(window) else { return };
        let scale = monitor.scale_factor();
        let origin = monitor.position().to_logical::<f64>(scale);
        let top = origin.y + f64::from(bar_above(&monitor)) / scale;
        let position = LogicalPosition::new(origin.x + rect.x, top + rect.y);
        let size = LogicalSize::new(rect.width, rect.height);
        let (position, size) = (position.to_physical::<i32>(scale), size.to_physical::<u32>(scale));
        #[cfg(windows)]
        {
            window.set_outer_position(position);
            // The new size arrives later as a resize event, so the result is not needed.
            let _ = window.request_inner_size(size);
        }
        #[cfg(not(windows))]
        linux_x11::place(window, linux_x11::Area::new(position, size));
    });
}

pub fn on_event(window: &slint::Window, callback: impl Fn(Event) + 'static) {
    #[cfg(not(windows))]
    let (callback, is_known) = (Rc::new(callback) as Rc<dyn Fn(Event)>, Cell::new(false));
    #[cfg(not(windows))]
    let (has_keyboard, held) = (Cell::new(false), Cell::new(ModifiersState::empty()));
    window.on_winit_window_event(move |window, event| {
        #[cfg(not(windows))]
        if !is_known.replace(true) {
            window.with_winit_window(|window| linux_x11::hear(window, &callback));
        }
        if record(event) {
            return EventResult::PreventDefault;
        }
        #[cfg(not(windows))]
        if let WindowEvent::ModifiersChanged(now) = event {
            held.set(now.state());
        } else if let Some(event) = with_latin_letter(event, held.get()) {
            window.dispatch_event(event);
            return EventResult::PreventDefault;
        }
        // The window backend would forget the size that the user has chosen.
        if let WindowEvent::ScaleFactorChanged { scale_factor, .. } = event
            && let Some(id) = window.with_winit_window(Window::id)
            && let Some(zoom) = ZOOMS.with_borrow(|zooms| zooms.get(&id).copied())
        {
            zoom_to(window, scale_factor * zoom);
            return EventResult::PreventDefault;
        }
        match event {
            WindowEvent::CursorEntered { .. } => callback(Event::Hover(true)),
            WindowEvent::CursorLeft { .. } => callback(Event::Hover(false)),
            // X11 tells a window that has just been shown that it has no keyboard, before it gets it.
            // That is no loss, and nobody has pressed anything.
            #[cfg(not(windows))]
            WindowEvent::Focused(false) if !has_keyboard.get() => {}
            #[cfg(not(windows))]
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } if !has_keyboard.get() => {
                window.with_winit_window(linux_x11::pressed_inside);
            }
            // It has only heard of keys that go to this program from everywhere.
            #[cfg(not(windows))]
            WindowEvent::Focused(false)
                if window.with_winit_window(linux_x11::keeps_keyboard) == Some(true) => {}
            WindowEvent::Focused(focused) => {
                #[cfg(not(windows))]
                has_keyboard.set(*focused);
                callback(Event::Keyboard(*focused));
                // A press elsewhere is seen only as a loss of the keyboard.
                if !focused {
                    callback(Event::PressedOutside);
                }
            }
            WindowEvent::ThemeChanged(_) => callback(Event::Appearance),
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

/// Copying and pasting are looked for by their letters, and other alphabets have none of these at
/// their places.
#[cfg(not(windows))]
fn with_latin_letter(
    event: &WindowEvent,
    held: ModifiersState,
) -> Option<slint::platform::WindowEvent> {
    use slint::{platform::WindowEvent as Slint, winit_030::winit::keyboard::Key as Typed};

    let WindowEvent::KeyboardInput { event, is_synthetic: false, .. } = event else { return None };
    let (Typed::Character(typed), PhysicalKey::Code(code)) =
        (&event.logical_key, event.physical_key)
    else {
        return None;
    };
    if !held.control_key() || held.alt_key() || typed.is_ascii() {
        return None;
    }
    let letter = Key::from_place(&format!("{code:?}"))?.letter()?;
    let text = letter.is_ascii_alphabetic().then(|| letter.to_ascii_lowercase().into())?;
    Some(match (event.state, event.repeat) {
        (ElementState::Pressed, false) => Slint::KeyPressed { text },
        (ElementState::Pressed, true) => Slint::KeyPressRepeated { text },
        (ElementState::Released, _) => Slint::KeyReleased { text },
    })
}

/// Windows can go to the display with the pointer.
pub const FOLLOWS_POINTER: bool = cfg!(windows);

/// The system tells nobody about a pointer over other windows.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Looks for the pointer twice a second while it lives.
pub struct PointerWatch(#[allow(dead_code, reason = "stops when it is dropped")] slint::Timer);

impl PointerWatch {
    /// `None` with a single display, because then there is nowhere to go.
    pub fn new(window: &slint::Window, on_moved: impl Fn() + 'static) -> Option<Self> {
        if monitors(window).len() < 2 {
            return None;
        }
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, LOOK_EVERY, on_moved);
        Some(Self(timer))
    }
}

#[cfg(not(windows))]
pub use linux_running::{
    AppWatch, FOLLOWS_APPS, app_of_sound, bundle_id, front_app, front_process, knows_front,
    open_among, running_programs,
};

/// Not done yet: nobody tells when an application starts or ends.
#[cfg(windows)]
pub const FOLLOWS_APPS: bool = false;

#[cfg(windows)]
pub fn bundle_id(_app: &Path) -> Option<String> {
    None
}

#[cfg(windows)]
pub fn open_among(_ids: &[String]) -> Vec<String> {
    Vec::new()
}

#[cfg(not(windows))]
pub use linux_apps::programs;
#[cfg(windows)]
pub use win_apps::programs;

/// Not implemented yet.
#[cfg(windows)]
pub fn running_programs() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
pub struct AppWatch;

#[cfg(windows)]
impl AppWatch {
    pub fn new(_on_change: impl Fn() + 'static) -> Self {
        Self
    }
}

#[cfg(windows)]
pub fn front_app() -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub use win::{ask_to_quit, bring_forward, front_process, processes_with_windows};

#[cfg(not(windows))]
pub use linux_x11::{FrontWatch, ask_to_quit, bring_forward, processes_with_windows};

/// No other system tells who listens to the keys.
pub fn input_filters() -> Vec<u32> {
    Vec::new()
}

#[cfg(windows)]
pub struct FrontWatch;

#[cfg(windows)]
impl FrontWatch {
    pub fn new(_on_change: impl Fn() + 'static) -> Self {
        Self
    }
}

/// The display with the pointer, and where the pointer is on it. `window` has to be visible.
pub fn pointer(window: &slint::Window) -> Option<(Screen, f64, f64)> {
    window.with_winit_window(|window| {
        let (monitor, (x, y)) = under_pointer(window)?;
        let screen = screen_of(&monitor);
        let along = |place: i32, origin: f64| (f64::from(place) - origin) / screen.scale;
        Some((screen, along(x, screen.origin.0), along(y, screen.origin.1)))
    })?
}

/// The main display. `window` has to be visible.
pub fn main_screen(window: &slint::Window) -> Option<Screen> {
    window.with_winit_window(|window| Some(screen_of(&main_monitor(window)?)))?
}

fn screen_of(monitor: &MonitorHandle) -> Screen {
    let scale = monitor.scale_factor();
    let size = monitor.size().to_logical::<f64>(scale);
    let origin = (f64::from(monitor.position().x), f64::from(monitor.position().y));
    let top_inset = f64::from(bar_above(monitor)) / scale;
    Screen { width: size.width, height: size.height, top_inset, origin, scale }
}

/// The icon and its menu belong to the interface here, and there is no room beside it.
pub const HOLDS_READINGS: bool = false;

pub struct BarItem;

impl BarItem {
    pub fn new(
        _icons: [SharedPixelBuffer<Rgba8Pixel>; 2],
        _on_press: impl Fn(BarPress) + 'static,
    ) -> Option<Self> {
        None
    }

    pub fn set_icons(&self, _icons: [SharedPixelBuffer<Rgba8Pixel>; 2], _news: &str) {}

    pub fn show(&self, _parts: Vec<Part>) {}
}

/// Not known here, and the icon is somewhere else.
pub fn pointer_in_bar() -> bool {
    true
}

/// Works before the window is there as well.
pub fn place_on(window: &slint::Window, screen: &Screen, rect: Rect) {
    let along = |origin: f64, place: f64| (origin + place * screen.scale).round() as i32;
    let (left, top) = screen.origin;
    window.set_position(PhysicalPosition::new(along(left, rect.x), along(top, rect.y)));
    // Not in pixels: a new window begins on another display and may change its scale on the way.
    window.set_size(slint::LogicalSize::new(rect.width as f32, rect.height as f32));
    #[cfg(not(windows))]
    window.with_winit_window(|window| {
        let size = LogicalSize::new(rect.width, rect.height).to_physical(screen.scale);
        let position = (along(left, rect.x), along(top, rect.y)).into();
        linux_x11::place(window, linux_x11::Area::new(position, size));
    });
}

pub const HAS_SHORTCUTS: bool = true;
/// Windows gives keys to one application only, whether it asks for that or not.
pub const KEEPS_KEYS: bool = false;

#[cfg(windows)]
pub use win::HotKey;

#[cfg(not(windows))]
pub use {
    linux_desk::{ask_running, on_act},
    linux_keys::{HotKey, by_command, on_answer},
};

struct Recording {
    number: u32,
    on_key: Rc<dyn Fn(Recorded)>,
    held: ModifiersState,
}

thread_local! {
    static RECORDING: RefCell<Option<Recording>> = const { RefCell::new(None) };
    static RECORDINGS: Cell<u32> = const { Cell::new(0) };
}

/// Gets every key of the windows that report events while it lives.
pub struct KeyRecorder(u32);

impl KeyRecorder {
    pub fn new(on_key: impl Fn(Recorded) + 'static) -> Self {
        let number = RECORDINGS.get().wrapping_add(1);
        RECORDINGS.set(number);
        let held = ModifiersState::empty();
        RECORDING.set(Some(Recording { number, on_key: Rc::new(on_key), held }));
        Self(number)
    }
}

impl Drop for KeyRecorder {
    fn drop(&mut self) {
        // The next one may have begun already.
        RECORDING.with_borrow_mut(|recording| {
            recording.take_if(|recording| recording.number == self.0);
        });
    }
}

/// True for a key that belongs to a recording.
fn record(event: &WindowEvent) -> bool {
    let found = RECORDING.with_borrow_mut(|recording| {
        let recording = recording.as_mut()?;
        match event {
            WindowEvent::ModifiersChanged(held) => {
                recording.held = held.state();
                None
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state.is_pressed() && !event.repeat;
                let key = pressed.then(|| read(event.physical_key, recording.held)).flatten();
                Some((recording.on_key.clone(), key))
            }
            _ => None,
        }
    });
    let Some((on_key, key)) = found else { return false };
    if let Some(key) = key {
        on_key(key);
    }
    true
}

fn read(key: PhysicalKey, held: ModifiersState) -> Option<Recorded> {
    let PhysicalKey::Code(code) = key else { return None };
    match code {
        KeyCode::Escape if held.is_empty() => return Some(Recorded::Cancelled),
        KeyCode::Backspace if held.is_empty() => return Some(Recorded::Cleared),
        _ => {}
    }
    let shortcut = Shortcut {
        control: held.control_key(),
        option: held.alt_key(),
        shift: held.shift_key(),
        command: held.super_key(),
        // The names are those of the standard for browsers.
        key: Key::from_place(&format!("{code:?}"))?,
    };
    shortcut.is_safe().then_some(Recorded::Keys(shortcut))
}

#[cfg(windows)]
pub const TYPES: bool = true;

#[cfg(windows)]
pub use win::{holds_keys, press_keys, type_text};

#[cfg(not(windows))]
pub use linux_typing::{
    ask as ask_keys, has_to_ask as has_to_ask_keys, holds_keys, keep_permission, press_keys,
    press_paste, type_text, types, writes,
};

/// The renderer has no coloured letters. Windows has a window of its own with all emoji.
pub const DRAWS_EMOJI: bool = cfg!(not(windows));

#[cfg(not(windows))]
pub use linux_emoji::EmojiFont;

#[cfg(windows)]
pub struct EmojiFont;

#[cfg(windows)]
impl EmojiFont {
    pub fn open() -> Option<Self> {
        None
    }

    pub fn knows(&self, _emoji: &str) -> bool {
        false
    }

    pub fn draw(&self, _emoji: &str, _side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
        None
    }
}

/// Only a trackpad driver knows about four fingers here.
pub const CATCHES_MESSAGES: bool = false;

/// Not done yet for these systems.
pub const LOCKS: bool = false;

pub fn system_keys(_: SystemAction) -> Option<Shortcut> {
    None
}

pub fn press_system_keys(_: SystemAction) -> bool {
    false
}

pub fn open_system_keys() -> bool {
    false
}

pub fn lock_screen() -> bool {
    false
}

pub fn focus_is_on() -> Option<bool> {
    None
}

/// Focus modes belong to macOS.
pub const SEES_FOCUS: bool = false;

pub struct FocusWatch;

impl FocusWatch {
    pub fn new(_: impl Fn(bool) + Send + 'static) -> Option<Self> {
        None
    }
}

pub fn mend_messages() {}

pub struct MessageWatch;

impl MessageWatch {
    pub fn new(_on_caught: Box<dyn Fn(Caught) + Send>) -> Option<Self> {
        None
    }

    pub fn open(&self, _message: &Message) {}

    pub fn act(&self, _message: &Message, _button: &str) {}

    pub fn dismiss(&self, _message: &Message) {}
}

pub const FEELS_FINGERS: bool = false;

pub struct FingerWatch;

impl FingerWatch {
    pub fn new(_on_tap: impl Fn() + 'static) -> Option<Self> {
        None
    }

    pub fn works(&self) -> bool {
        true
    }
}

#[cfg(windows)]
pub const CHOOSES_FILES: bool = true;

/// Without such a window the path has to be typed.
#[cfg(not(windows))]
pub use linux_files::is_there as chooses_files;

/// On Windows it opens where the user was last.
pub fn choose_file(folder: &Path, on_chosen: impl Fn(PathBuf) + 'static) {
    #[cfg(windows)]
    {
        let _ = folder;
        win_files::choose_file(on_chosen);
    }
    #[cfg(not(windows))]
    linux_files::ask(linux_files::Wish::File, folder, first(on_chosen));
}

pub fn choose_folder(folder: &Path, on_chosen: impl Fn(PathBuf) + 'static) {
    #[cfg(windows)]
    {
        let _ = folder;
        win_files::choose_folder(on_chosen);
    }
    #[cfg(not(windows))]
    linux_files::ask(linux_files::Wish::Folder, folder, first(on_chosen));
}

/// For a window that gives a single one.
#[cfg(not(windows))]
fn first(on_chosen: impl Fn(PathBuf) + 'static) -> impl Fn(Vec<PathBuf>) + 'static {
    move |chosen| {
        if let Some(path) = chosen.into_iter().next() {
            on_chosen(path);
        }
    }
}

pub fn choose_program(on_chosen: impl Fn(PathBuf) + 'static) {
    choose_file(Path::new(""), on_chosen);
}

/// Without a window of the system the file goes to the downloads, and the folder opens.
pub fn save_file(name: &str, on_chosen: impl Fn(PathBuf) + 'static) {
    #[cfg(windows)]
    win_files::save_file(name, on_chosen);
    #[cfg(not(windows))]
    {
        let downloads = crate::path_of(&nimb_core::search::files::Place::Downloads);
        let folder = downloads.filter(|path| path.is_dir()).or_else(std::env::home_dir);
        if chooses_files() {
            let wish = linux_files::Wish::Place(name.to_owned());
            linux_files::ask(wish, &folder.unwrap_or_default(), first(on_chosen));
        } else if let Some(folder) = folder {
            on_chosen(free_place(&folder, name));
            open_file(&folder);
        }
    }
}

/// Nothing that is already there gets lost.
#[cfg(any(test, not(windows)))]
fn free_place(folder: &Path, name: &str) -> PathBuf {
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    let other = |number: u32| match ending {
        "" => format!("{stem} {number}"),
        _ => format!("{stem} {number}.{ending}"),
    };
    let names = std::iter::once(name.to_owned()).chain((2..).map(other));
    let mut places = names.map(|name| folder.join(name));
    places.find(|place| !place.exists()).unwrap_or_else(|| folder.join(name))
}

/// Everything that arrives from the system is measured with this scale as well.
pub fn set_zoom(window: &slint::Window, zoom: f64) {
    let scale = window.with_winit_window(|window| {
        ZOOMS.with_borrow_mut(|zooms| zooms.insert(window.id(), zoom));
        Some(target_monitor(window)?.scale_factor())
    });
    if let Some(scale) = scale.flatten() {
        zoom_to(window, scale * zoom);
    }
}

fn zoom_to(window: &slint::Window, scale: f64) {
    let scale_factor = scale as f32;
    if window.scale_factor() != scale_factor {
        // A window that does not want it keeps its scale, and nothing else depends on it.
        let event = slint::platform::WindowEvent::ScaleFactorChanged { scale_factor };
        let _ = window.dispatch_event_with_result(event);
    }
}

#[cfg(windows)]
pub const FOLLOWS_APPEARANCE: bool = true;

#[cfg(windows)]
pub fn is_dark(window: &slint::Window) -> bool {
    let theme = window.with_winit_window(Window::theme).flatten();
    theme == Some(slint::winit_030::winit::window::Theme::Dark)
}

/// The desktop says it for all windows at once.
#[cfg(not(windows))]
pub fn is_dark(_window: &slint::Window) -> bool {
    linux_desk::is_dark()
}

#[cfg(not(windows))]
pub use linux_apps::app_of;
#[cfg(not(windows))]
pub use linux_desk::{has_dark_bar, has_scheme as follows_appearance, on_icons, shows_icons};

pub fn set_bubbles(_window: &slint::Window, _count: usize, _dark: bool) {}

pub fn move_bubble(_window: &slint::Window, _index: usize, _rect: Rect, _radius: f64) {}

/// Directs the keyboard to this window. It has to be there, see [`once_there`].
pub fn take_keyboard(window: &slint::Window) {
    #[cfg(windows)]
    window.with_winit_window(win_focus::come_forward);
    #[cfg(not(windows))]
    window.with_winit_window(linux_x11::take_keyboard);
}

/// Brings an open window back to the front. False if it has to be hidden and shown for that.
pub fn come_back(window: &slint::Window) -> bool {
    let come = |window: &Window| {
        let is_there = window.is_visible() == Some(true);
        if is_there {
            if window.is_minimized() == Some(true) {
                window.set_minimized(false);
            }
            #[cfg(windows)]
            win_focus::come_forward(window);
            #[cfg(not(windows))]
            linux_x11::take_keyboard(window);
        }
        is_there
    };
    window.with_winit_window(come) == Some(true)
}

/// A press on this window gives it the keyboard. All windows are like that here.
pub fn take_keys_on_press(_window: &slint::Window) {}

/// A press on this window leaves the keyboard where it is. The window has to be there, see
/// [`once_there`].
pub fn keep_inactive(window: &slint::Window) {
    #[cfg(windows)]
    window.with_winit_window(win_focus::keep_inactive);
    #[cfg(not(windows))]
    window.with_winit_window(linux_x11::keep_inactive);
}

/// The window has to close instead.
pub fn return_keyboard(_window: &slint::Window) {}

/// Takes the keyboard, because losing it is a sign of a press outside, and on Windows the only one.
pub fn watch_presses(window: &slint::Window, watch: bool) {
    if watch {
        take_keyboard(window);
    }
    #[cfg(not(windows))]
    window.with_winit_window(|window| linux_x11::watch_presses(window, watch));
}

/// Windows always accept files here. Links and texts are not implemented yet.
pub fn accept_drags(_window: &slint::Window, _accept: bool) {}

/// Not implemented yet: items can be opened, but not dragged out.
pub const DRAGS_OUT: bool = false;

pub fn start_drag(_window: &slint::Window, _item: &DragItem) {}

/// Not known here. The next movement reports the pointer again.
/// The system tells the window by itself.
pub fn feel_pointer(_window: &slint::Window) {}

pub fn pointer_inside(_window: &slint::Window) -> bool {
    false
}

/// Not implemented on Windows yet.
#[cfg(windows)]
pub fn app_name(_id: &str) -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn app_name(id: &str) -> Option<String> {
    bundle_name(&app_path(id)?)
}

/// The path is already what a program is known by.
#[cfg(windows)]
pub fn app_path(id: &str) -> Option<PathBuf> {
    Some(PathBuf::from(id)).filter(|path| path.is_file())
}

#[cfg(not(windows))]
pub use linux_apps::{app_name as bundle_name, app_path};

/// Not implemented on Windows yet.
#[cfg(windows)]
pub fn bundle_name(_app: &Path) -> Option<String> {
    None
}

#[cfg(windows)]
fn open(what: &OsStr) -> bool {
    use std::{ffi::OsString, os::windows::process::CommandExt};

    // Without quotes a comma ends the name for it.
    let mut quoted = OsString::from("\"");
    quoted.push(what);
    quoted.push("\"");
    let is_one = !what.to_string_lossy().contains('"');
    is_one && Command::new(OPENER).raw_arg(quoted).spawn().is_ok()
}

#[cfg(not(windows))]
use linux_apps::open;

pub fn open_file(path: &Path) -> bool {
    open(path.as_os_str())
}

/// Not implemented yet.
pub const EJECTS: bool = false;

pub fn eject(_path: &Path, _device: bool, on_answer: impl FnOnce(crate::Ejected) + 'static) {
    on_answer(crate::Ejected::Failed);
}

/// Not implemented yet.
pub const READS_TEXT: bool = false;

pub fn prepare_text(_language: Option<&str>) {}

pub fn read_text(_picture: &[u8], _language: Option<&str>) -> Option<Vec<Line>> {
    None
}

/// Whether [`Shield`] works.
pub const SHIELDS: bool = cfg!(windows);

#[cfg(windows)]
pub use win_shield::Shield;

#[cfg(not(windows))]
pub struct Shield;

#[cfg(not(windows))]
impl Shield {
    pub fn new(_on_press: Box<dyn Fn(nimb_core::cleaning::Press)>) -> Option<Self> {
        None
    }

    pub fn darken(&self, _black: f64, _takes: Duration) {}

    pub fn cover_displays(&self) {}

    pub fn is_touched(&self) -> bool {
        false
    }

    pub fn holds(&self) -> bool {
        false
    }
}

/// Lets a window appear in front of the shield. It has to be there, see [`once_there`].
pub fn set_above_shield(window: &slint::Window) {
    #[cfg(windows)]
    window.with_winit_window(win_shield::raise);
    #[cfg(not(windows))]
    let _ = window;
}

/// Whether [`InputWatch`] and [`Overlay`] work.
pub const SEES_INPUT: bool = cfg!(windows);

#[cfg(windows)]
pub use win_marks::Overlay;
#[cfg(windows)]
pub use win_presenting::InputWatch;

#[cfg(not(windows))]
pub struct InputWatch;

#[cfg(not(windows))]
impl InputWatch {
    pub fn new(
        _hold: nimb_core::presenting::HoldKey,
        _on_input: Rc<dyn Fn(crate::Input)>,
    ) -> Option<Self> {
        None
    }

    pub fn follow(&self, _on: bool) {}

    pub fn works(&self) -> bool {
        false
    }
}

#[cfg(not(windows))]
pub struct Overlay;

#[cfg(not(windows))]
impl Overlay {
    pub fn new() -> Option<Self> {
        None
    }

    pub fn draw(&self, _screen: &Screen, _marks: &[nimb_core::presenting::Mark]) {}
}

/// The display with the window that has the keyboard.
pub fn front_monitor(window: &slint::Window) -> Option<String> {
    #[cfg(windows)]
    {
        let (x, y) = win_presenting::front_place()?;
        window.with_winit_window(|window| id_of(&monitor_at(window, x, y)?))?
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

#[cfg(windows)]
pub use win_tiling::FrontWindow;

pub const MOVES_WINDOWS: bool = cfg!(windows);

/// Not done yet, so there is never one.
#[cfg(not(windows))]
#[derive(Clone, PartialEq)]
pub struct FrontWindow(std::convert::Infallible);

#[cfg(not(windows))]
impl FrontWindow {
    pub fn find() -> Option<Self> {
        None
    }

    pub fn program(&self) -> Option<PathBuf> {
        match self.0 {}
    }

    pub fn title(&self) -> String {
        match self.0 {}
    }

    pub fn stood(&self) -> Option<Stood> {
        match self.0 {}
    }

    pub fn is_full_screen(&self) -> bool {
        match self.0 {}
    }

    pub fn leave_full_screen(&self) -> bool {
        match self.0 {}
    }

    pub fn put(&self, _target: &Target) -> Result<Rect, Stuck> {
        match self.0 {}
    }

    pub fn put_back(&self, _stood: &Stood) -> Result<Rect, Stuck> {
        match self.0 {}
    }
}

/// Every display with the room for windows, in pixels of the whole desktop.
pub fn tiling_screens(window: &slint::Window, _keep_strip: bool) -> Vec<tiling::Screen> {
    let screen = |monitor: &MonitorHandle| {
        #[cfg(windows)]
        {
            use slint::winit_030::winit::platform::windows::MonitorHandleExtWindows;
            let handle = monitor.hmonitor();
            let (frame, room) =
                win_tiling::places(windows::Win32::Graphics::Gdi::HMONITOR(handle as _))?;
            Some(tiling::Screen { frame, room, scale: monitor.scale_factor() })
        }
        #[cfg(not(windows))]
        {
            let (origin, size) = (monitor.position(), monitor.size());
            let frame = Rect {
                x: origin.x.into(),
                y: origin.y.into(),
                width: size.width.into(),
                height: size.height.into(),
            };
            Some(tiling::Screen { frame, room: frame, scale: monitor.scale_factor() })
        }
    };
    let screens = window.with_winit_window(|window| {
        window.available_monitors().filter_map(|it| screen(&it)).collect()
    });
    screens.unwrap_or_default()
}

/// Only macOS has Stage Manager.
pub fn has_strip() -> bool {
    false
}

/// The place of a display, by its name in [`monitors`].
pub fn screen_with(window: &slint::Window, id: &str) -> Option<Screen> {
    window.with_winit_window(|window| {
        let is_it = |monitor: &MonitorHandle| id_of(monitor).as_deref() == Some(id);
        window.available_monitors().find(is_it).map(|monitor| screen_of(&monitor))
    })?
}

/// In front of everything. With `through` the pointer does not feel it. It has to be there, see
/// [`once_there`].
pub fn set_above_all(window: &slint::Window, through: bool) {
    set_above_shield(window);
    // Fails where the system does not know this, and then the window can be pressed.
    let _ = window.with_winit_window(|window| window.set_cursor_hittest(!through));
}

pub fn read_languages() -> Vec<&'static str> {
    Vec::new()
}

/// Nothing needs a permission here.
pub fn open_permission(permission: Permission) -> bool {
    // A desktop of Linux asks by itself, and there is no page for it.
    cfg!(not(windows)) && permission == Permission::Keys
}

#[cfg(windows)]
pub fn open_sound_settings(page: SoundSettings) -> bool {
    let address = match page {
        SoundSettings::Microphone => "ms-settings:sound",
        SoundSettings::Programs => "ms-settings:apps-volume",
    };
    open_address(address)
}

/// One page has all of it.
#[cfg(not(windows))]
pub fn open_sound_settings(_page: SoundSettings) -> bool {
    linux_apps::open_sound_settings()
}

/// Takes every kind of address, so it must not get one from outside.
pub fn open_address(address: &str) -> bool {
    open(OsStr::new(address))
}

pub fn backdrop_kind() -> BackdropKind {
    BackdropKind::None
}

pub fn set_backdrop(_window: &slint::Window, _backdrop: Option<Backdrop>) {}

/// Calls back when displays are added, removed, moved or rescaled.
pub fn on_display_change(callback: impl Fn() + 'static) {
    #[cfg(windows)]
    win::watch_displays(Rc::new(callback));
    #[cfg(not(windows))]
    linux_x11::watch_displays(Rc::new(callback));
}

/// How long nobody has touched a key or the mouse.
pub fn untouched() -> Option<std::time::Duration> {
    #[cfg(windows)]
    return win::untouched();
    #[cfg(not(windows))]
    None
}

/// This system tells it only to windows of a session, so the time without a key has to do.
pub fn display_off() -> bool {
    false
}

/// It is not known here. The system slows the computer down by itself.
pub fn is_hot() -> bool {
    false
}

/// Never calls back, see [`display_off`].
pub fn watch_dark(_callback: impl Fn() + 'static) -> QuietWatch {
    #[cfg(windows)]
    return QuietWatch(slint::Timer::default());
    #[cfg(not(windows))]
    QuietWatch::never()
}

/// Lets everything else on the computer go first, for the rest of this process.
pub fn step_back() {
    #[cfg(windows)]
    win::step_back();
}

/// Nothing needs it on this system.
pub fn run_as_administrator(_script: &str, _prompt: &str) -> bool {
    false
}

/// Not implemented yet: what was typed in the last seconds before the user logs out can be lost.
pub fn on_terminate(_callback: impl Fn() + 'static) {}

pub fn system_version() -> String {
    #[cfg(windows)]
    return format!("Windows, build {}", win::build().unwrap_or_default());
    #[cfg(not(windows))]
    linux_apps::system_version()
}

/// Not implemented yet.
pub fn log_surroundings() {}

pub fn reduce_motion() -> bool {
    false
}

/// The interface has to fade its own picture.
pub const FADES_WINDOWS: bool = false;

pub fn set_opacity(_window: &slint::Window, _opacity: f64) {}

pub fn set_drops(_window: &slint::Window, _drops: Option<Drops>) {}

/// Keeps an ordinary window in front of the panels, for as long as it needs to be seen with them.
pub fn set_above_panels(window: &slint::Window, above: bool) {
    let level = if above { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
    window.with_winit_window(|window| {
        window.set_window_level(level);
        if above {
            window.focus_window();
        }
    });
}

/// Windows shown later are in front here.
pub fn set_in_front(_window: &slint::Window, _front: bool) {}

/// Windows of this program are in front of every application here.
pub fn prepare_banner(_window: &slint::Window) {}

pub fn play_sound() {
    #[cfg(windows)]
    banner::play_sound();
}

/// Windows of this program are in front of every application here, see [`is_covered`].
pub fn set_over_full_screen(_window: &slint::Window, _over: bool) {}

/// Whether [`is_covered`] ever says yes.
pub const SEES_FULL_SCREEN: bool = cfg!(windows);

/// Whether an application is in full screen or the user gives a presentation.
pub fn is_covered(_window: &slint::Window) -> bool {
    #[cfg(windows)]
    return banner::is_covered();
    #[cfg(not(windows))]
    false
}

/// Whether the screen is locked, or covered, if that counts. Do not disturb is not included,
/// because this interface does not report it.
pub fn is_quiet(full_screen: bool) -> bool {
    #[cfg(windows)]
    return banner::is_locked() || (full_screen && banner::is_covered());
    #[cfg(not(windows))]
    {
        let _ = full_screen;
        linux_desk::is_locked()
    }
}

/// Only the readings in a menu bar ask for this, see [`HOLDS_READINGS`].
pub fn is_unseen() -> bool {
    false
}

#[cfg(not(windows))]
pub use linux_desk::LockWatch as QuietWatch;

/// Watches while it lives.
#[cfg(windows)]
pub struct QuietWatch(#[allow(dead_code, reason = "stops when it is dropped")] slint::Timer);

/// Calls back when [`is_quiet`] has changed.
#[cfg(not(windows))]
pub fn watch_quiet(callback: impl Fn() + 'static) -> QuietWatch {
    QuietWatch::new(callback)
}

/// Calls back whenever [`is_quiet`] or [`is_covered`] may have changed. Windows sends no event for
/// that, so this asks again from time to time. Use it only while something depends on it.
#[cfg(windows)]
pub fn watch_quiet(callback: impl Fn() + 'static) -> QuietWatch {
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(10), callback);
    QuietWatch(timer)
}

#[cfg(windows)]
mod banner {
    const MB_ICONINFORMATION: u32 = 0x40;
    const LOCKED: i32 = 1;
    /// An application in full screen, a game in full screen, a presentation.
    const COVERED: std::ops::RangeInclusive<i32> = 2..=4;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBeep(kind: u32) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }

    pub fn play_sound() {
        // SAFETY: the function has no requirements. Without sound nothing is lost.
        unsafe { MessageBeep(MB_ICONINFORMATION) };
    }

    fn state() -> Option<i32> {
        let mut state = 0;
        // SAFETY: the result is written to a local variable.
        let status = unsafe { SHQueryUserNotificationState(&raw mut state) };
        (status >= 0).then_some(state)
    }

    pub fn is_locked() -> bool {
        state() == Some(LOCKED)
    }

    pub fn is_covered() -> bool {
        state().is_some_and(|state| COVERED.contains(&state))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_file_takes_no_place_of_another_one() {
        let folder = std::env::temp_dir().join(format!("nimbtray-save-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(free_place(&folder, "Notes.txt"), folder.join("Notes.txt"));
        std::fs::write(folder.join("Notes.txt"), "").unwrap();
        assert_eq!(free_place(&folder, "Notes.txt"), folder.join("Notes 2.txt"));
        std::fs::write(folder.join("Notes 2.txt"), "").unwrap();
        assert_eq!(free_place(&folder, "Notes.txt"), folder.join("Notes 3.txt"));
        std::fs::write(folder.join("Notes"), "").unwrap();
        assert_eq!(free_place(&folder, "Notes"), folder.join("Notes 2"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
