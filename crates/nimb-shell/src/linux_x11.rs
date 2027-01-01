//! What the window backend leaves out on X11. On Wayland the windows are those of X11 too, and the
//! compositor is their window manager.
//!
//! Large desktops know windows that are panels: these stand where they want, in front of ordinary
//! ones, on every desktop, and get the keyboard only when they ask for it. A tiling window manager
//! gives a panel a tile or stretches it over the whole display, so there the windows do not ask it
//! at all. Then nobody else takes care of the keyboard either, and this does.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::{CStr, c_int, c_ulong, c_void},
    mem::transmute,
    rc::{Rc, Weak},
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use nimb_core::shortcut::Shortcut;
use slint::winit_030::winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    platform::x11::{WindowAttributesExtX11, WindowType},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
    window::{Window, WindowAttributes, WindowId},
};
use x11rb::{
    CURRENT_TIME,
    connection::{Connection, RequestConnection},
    errors::ReplyError,
    properties::{WmSizeHints, WmSizeHintsSpecification},
    protocol::{
        Event,
        randr::{self, NotifyMask},
        res::{self, ClientIdMask, ClientIdSpec},
        xfixes::{self, SelectionEventMask},
        xinput::{self, XIEventMask},
        xkb,
        xproto::{
            self, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ColormapAlloc,
            ConfigureWindowAux, ConnectionExt, CreateWindowAux, EventMask, GrabMode, InputFocus,
            ModMask, PropMode, WindowClass,
        },
        xtest,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::{
    linux_keys,
    linux_typing::{self, BETWEEN, Key, LEARNS},
};

/// The name of the file that tells the desktop about this program. A window with this class gets
/// its icon and its name from there.
pub const CLASS: &str = "io.github.remdee13.nimbtray";

/// Window managers that leave a panel where it wants to be.
const WITH_PANELS: [&str; 9] =
    ["kwin", "gnome shell", "mutter", "muffin", "metacity", "marco", "xfwm4", "openbox", "compiz"];

/// The first number of the hints for a window manager says with this that the second one counts.
const INPUT: u32 = 1;

/// Window managers obey a program that acts for the user, as a taskbar does.
const FROM_USER: u32 = 2;

/// Several messages come for every change, and the window backend has to hear of it first.
const SETTLES: Duration = Duration::from_millis(200);

type Listener = dyn Fn(crate::Event);

/// What a window is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// With a frame, and the user can move it.
    Ordinary,
    /// Has no frame, and the user can type into it.
    Panel,
    /// Has no frame and never gets the keyboard.
    Quiet,
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_CLIENT_LIST_STACKING,
        _NET_CLOSE_WINDOW,
        _NET_CURRENT_DESKTOP,
        _NET_SUPPORTING_WM_CHECK,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_WINDOW_TYPE_TOOLTIP,
        _NET_WORKAREA,
        UTF8_STRING,
        XdndSelection,
    }
}

/// An own connection beside the one of the window backend, which keeps its one to itself.
struct Desk {
    connection: RustConnection,
    root: xproto::Window,
    atoms: Atoms,
}

/// A place on the whole desktop, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    pub fn new(corner: PhysicalPosition<i32>, size: PhysicalSize<u32>) -> Self {
        Self { x: corner.x, y: corner.y, width: size.width, height: size.height }
    }
}

#[derive(Debug, Clone, Copy)]
enum Taken {
    /// This window had it before.
    From(xproto::Window),
    Held(Hold),
}

/// All keys that reach X11 go to one window, whoever has the keyboard. Menus do the same.
#[derive(Debug, Clone, Copy)]
struct Hold {
    display: *mut c_void,
    end: EndHold,
}

/// The code of the kernel for a key begins later here.
pub const FIRST_KEY: u16 = 8;

/// Keys that go to this program from everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Grab {
    code: xproto::Keycode,
    held: ModMask,
    number: u32,
}

static GRABS: Mutex<Vec<Grab>> = Mutex::new(Vec::new());

/// How many want to know that another window is in front.
static FRONT_WATCHES: AtomicUsize = AtomicUsize::new(0);

type BeginHold = unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_int, c_int, c_ulong) -> c_int;
type EndHold = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;

thread_local! {
    /// For the window that is created next.
    static ROLE: Cell<Role> = const { Cell::new(Role::Panel) };
    static ON_DISPLAYS: RefCell<Vec<Rc<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    /// What the bars of the desktop leave free. Asked once after every change.
    static FREE: Cell<Option<Option<Area>>> = const { Cell::new(None) };
    /// The window that has taken the keyboard by itself, and how it is given back.
    static TAKEN: Cell<Option<(xproto::Window, Taken)>> = const { Cell::new(None) };
    /// A window that has given the keyboard back and is still on the screen, and who has it now.
    static RETURNED: Cell<Option<(xproto::Window, xproto::Window, Instant)>> =
        const { Cell::new(None) };
    /// When the user has chosen another window the last time.
    static CHOSEN: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Where the windows without a frame belong.
    static PLACES: RefCell<HashMap<xproto::Window, Area>> = RefCell::new(HashMap::new());
    /// Who hears of a window. The windows themselves keep them.
    static LISTENERS: RefCell<Vec<(WindowId, Weak<Listener>)>> = const { RefCell::new(Vec::new()) };
    /// Who wants to know that another window is in front.
    static ON_FRONT: RefCell<Vec<Weak<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    /// The window that wants to know about presses elsewhere.
    static WATCHED: Cell<Option<(WindowId, xproto::Window)>> = const { Cell::new(None) };
}

/// Whether windows of X11 can be had.
pub fn is_there() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty())
}

fn desk() -> Option<&'static Desk> {
    static DESK: OnceLock<Option<Desk>> = OnceLock::new();
    DESK.get_or_init(|| {
        let desk = Desk::open();
        desk.map_err(|error| nimb_core::log_error!("cannot talk to X11: {error}")).ok()
    })
    .as_ref()
}

impl Desk {
    fn open() -> Result<Self, Box<dyn std::error::Error>> {
        let (connection, screen) = x11rb::connect(None)?;
        let root = connection.setup().roots[screen].root;
        let atoms = Atoms::new(&connection)?.reply()?;
        Ok(Self { connection, root, atoms })
    }

    fn numbers(
        &self,
        window: xproto::Window,
        name: xproto::Atom,
        kind: AtomEnum,
    ) -> Result<Vec<u32>, ReplyError> {
        let request = self.connection.get_property(false, window, name, kind, 0, 1024)?;
        Ok(request.reply()?.value32().into_iter().flatten().collect())
    }

    /// The name of the window manager or compositor.
    fn manager(&self) -> Option<String> {
        let atoms = &self.atoms;
        let own = self.numbers(self.root, atoms._NET_SUPPORTING_WM_CHECK, AtomEnum::WINDOW);
        let own = *own.ok()?.first()?;
        let request =
            self.connection.get_property(false, own, atoms._NET_WM_NAME, atoms.UTF8_STRING, 0, 64);
        let name = request.ok()?.reply().ok()?.value;
        Some(String::from_utf8_lossy(&name).into_owned())
    }

    fn free_area(&self) -> Option<Area> {
        let atoms = &self.atoms;
        let areas = self.numbers(self.root, atoms._NET_WORKAREA, AtomEnum::CARDINAL).ok()?;
        let current = self.numbers(self.root, atoms._NET_CURRENT_DESKTOP, AtomEnum::CARDINAL);
        let current = current.ok().and_then(|numbers| numbers.first().copied()).unwrap_or(0);
        let (areas, _) = areas.as_chunks::<4>();
        // Some give a single area for all desktops.
        let [x, y, width, height] = *areas.get(current as usize).or_else(|| areas.first())?;
        Some(Area { x: x as i32, y: y as i32, width, height })
    }

    /// Whether the window manager knows nothing about this window.
    fn is_free(&self, window: xproto::Window) -> bool {
        let request = self.connection.get_window_attributes(window);
        request
            .ok()
            .and_then(|request| request.reply().ok())
            .is_some_and(|about| about.override_redirect)
    }

    /// Whether the window manager takes this window for a panel.
    fn is_dock(&self, window: xproto::Window) -> bool {
        let kinds = self.numbers(window, self.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM);
        kinds.is_ok_and(|kinds| kinds.contains(&self.atoms._NET_WM_WINDOW_TYPE_DOCK))
    }

    /// Whether this window never wants the keyboard, see [`keep_inactive`].
    fn is_quiet(&self, window: xproto::Window) -> bool {
        let hints = self.numbers(window, AtomEnum::WM_HINTS.into(), AtomEnum::WM_HINTS);
        hints.is_ok_and(|hints| matches!(hints.as_slice(), [flags, 0, ..] if flags & INPUT != 0))
    }

    /// In one step, so that nobody sees the window with a new place and its old size.
    fn put(&self, window: xproto::Window, place: Area) -> Result<(), ReplyError> {
        let place = ConfigureWindowAux::new()
            .x(place.x)
            .y(place.y)
            .width(place.width.max(1))
            .height(place.height.max(1));
        self.connection.configure_window(window, &place)?;
        Ok(self.connection.flush()?)
    }

    /// Tells the window manager that the place is chosen, and that there are no limits for the size.
    /// Without the first it finds a place of its own every time the window is shown again. True if
    /// that is new.
    fn unbind(&self, window: xproto::Window) -> Result<bool, ReplyError> {
        let hints = WmSizeHints::get_normal_hints(&self.connection, window)?.reply()?;
        let mut hints = hints.unwrap_or_default();
        // Only that there is one counts, the numbers are a relic.
        let chosen = Some((WmSizeHintsSpecification::UserSpecified, 0, 0));
        let limits = (hints.min_size.take(), hints.max_size.take());
        if limits == (None, None) && hints.position.is_some() {
            return Ok(false);
        }
        hints.position = hints.position.or(chosen);
        hints.set_normal_hints(&self.connection, window)?;
        self.connection.flush()?;
        Ok(true)
    }

    /// From now on the window is where this program wants it, and [`hints_changed`] hears of limits.
    fn adopt(&self, window: xproto::Window) -> Result<(), ReplyError> {
        if self.is_dock(window) {
            let properties =
                ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
            self.connection.change_window_attributes(window, &properties)?;
            self.unbind(window)?;
        }
        Ok(())
    }

    fn is_there(&self, window: xproto::Window) -> bool {
        let request = self.connection.get_window_attributes(window);
        request.is_ok_and(|request| request.reply().is_ok())
    }

    /// Hears when this window of another program loses the keyboard.
    fn hear_focus(&self, window: xproto::Window, hear: bool) -> Result<(), ReplyError> {
        // See `hear_changes`.
        if window == self.root {
            return Ok(());
        }
        let mask = if hear { EventMask::FOCUS_CHANGE } else { EventMask::NO_EVENT };
        let about = ChangeWindowAttributesAux::new().event_mask(mask);
        self.connection.change_window_attributes(window, &about)?;
        Ok(self.connection.flush()?)
    }

    fn focused(&self) -> Option<xproto::Window> {
        Some(self.connection.get_input_focus().ok()?.reply().ok()?.focus)
    }

    /// Asks the window manager for the keyboard, in the way of a taskbar: the user has just
    /// pressed something, so there is no doubt that it is wanted.
    fn ask_for_keyboard(&self, window: xproto::Window) -> Result<(), ReplyError> {
        self.ask_manager(window, self.atoms._NET_ACTIVE_WINDOW, [FROM_USER, CURRENT_TIME])
    }

    /// The same as a press on the cross of the window. The program may ask about its files then.
    fn ask_to_close(&self, window: xproto::Window) -> Result<(), ReplyError> {
        self.ask_manager(window, self.atoms._NET_CLOSE_WINDOW, [CURRENT_TIME, FROM_USER])
    }

    fn ask_manager(
        &self,
        window: xproto::Window,
        question: xproto::Atom,
        [first, second]: [u32; 2],
    ) -> Result<(), ReplyError> {
        let message = ClientMessageEvent::new(32, window, question, [first, second, 0, 0, 0]);
        let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.connection.send_event(false, self.root, to, message)?;
        Ok(self.connection.flush()?)
    }

    /// The windows of all programs that the window manager knows.
    fn windows(&self) -> Vec<xproto::Window> {
        self.numbers(self.root, self.atoms._NET_CLIENT_LIST, AtomEnum::WINDOW).unwrap_or_default()
    }

    /// The process that a window belongs to. The X server knows it best: a program in a sandbox
    /// has other numbers inside.
    fn process_of(&self, window: xproto::Window) -> Option<u32> {
        let wanted = ClientIdSpec { client: window, mask: ClientIdMask::LOCAL_CLIENT_PID };
        let told = || {
            let answer = res::query_client_ids(&self.connection, &[wanted]).ok()?.reply().ok()?;
            answer.ids.first()?.value.first().copied()
        };
        let written = || {
            let numbers = self.numbers(window, self.atoms._NET_WM_PID, AtomEnum::CARDINAL);
            numbers.ok()?.first().copied()
        };
        told().filter(|number| *number != 0).or_else(written)
    }

    /// The window with the keyboard, if the window manager says which one it is.
    fn front(&self) -> Option<xproto::Window> {
        let front = self.numbers(self.root, self.atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW);
        front.ok()?.first().copied().filter(|window| *window != x11rb::NONE)
    }

    fn focus(&self, window: xproto::Window) -> Result<(), ReplyError> {
        self.connection.set_input_focus(InputFocus::POINTER_ROOT, window, CURRENT_TIME)?;
        Ok(self.connection.flush()?)
    }

    /// Hears what the window manager writes down for everybody.
    fn hear_changes(&self) -> Result<(), ReplyError> {
        let properties = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        self.connection.change_window_attributes(self.root, &properties)?;
        Ok(self.connection.flush()?)
    }

    /// Hears of presses anywhere or stops that.
    fn hear_presses(&self, on: bool) -> Result<(), ReplyError> {
        const ALL_POINTERS: u16 = 1;

        let mask = if on { XIEventMask::RAW_BUTTON_PRESS } else { XIEventMask::default() };
        let mask = xinput::EventMask { deviceid: ALL_POINTERS, mask: vec![mask] };
        xinput::xi_query_version(&self.connection, 2, 2)?.reply()?;
        xinput::xi_select_events(&self.connection, self.root, &[mask])?;
        Ok(self.connection.flush()?)
    }

    /// Whether the pointer is over a window of this program, if `own` is one. All windows of a
    /// program have the same beginning in their numbers. Most window managers put each one into
    /// some of their own.
    fn is_pointer_on(&self, own: xproto::Window) -> bool {
        const DEPTH: usize = 5;

        let rest = self.connection.setup().resource_id_mask;
        let mut around = self.root;
        for _ in 0..DEPTH {
            let request = self.connection.query_pointer(around);
            let inside = request.ok().and_then(|request| Some(request.reply().ok()?.child));
            match inside {
                None | Some(x11rb::NONE) => return false,
                Some(inside) if (inside ^ own) & !rest == 0 => return true,
                Some(inside) => around = inside,
            }
        }
        false
    }

    /// Takes the keys, or gives them back. Caps Lock and Num Lock count as held keys here, so each
    /// of them doubles the number of combinations.
    fn grab(&self, grab: Grab, take: bool) -> Result<(), ReplyError> {
        let locks = [ModMask::default(), ModMask::LOCK, NUM_LOCK, ModMask::LOCK | NUM_LOCK];
        let (connection, root, code) = (&self.connection, self.root, grab.code);
        let mut all = Vec::new();
        for lock in locks {
            let held = grab.held | lock;
            all.push(if take {
                let mode = GrabMode::ASYNC;
                connection.grab_key(false, root, held, code, mode, mode)?
            } else {
                connection.ungrab_key(code, root, held)?
            });
        }
        // Each of them has an answer of its own.
        all.into_iter().map(|one| one.check()).collect::<Vec<_>>().into_iter().collect()
    }

    /// Whoever drags something owns it from then on.
    fn hear_drags(&self) -> Result<(), ReplyError> {
        let connection = &self.connection;
        xfixes::query_version(connection, 5, 0)?.reply()?;
        let owner = SelectionEventMask::SET_SELECTION_OWNER;
        let dragged = self.atoms.XdndSelection;
        xfixes::select_selection_input(connection, self.root, dragged, owner)?.check()?;
        Ok(())
    }

    /// A key that is held comes only once, and not as if it was pressed again and again.
    fn hear_keys(&self) -> Result<(), ReplyError> {
        let (keyboard, once) = (xkb::ID::USE_CORE_KBD, xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT);
        let nothing = xkb::BoolCtrl::default();
        xkb::use_extension(&self.connection, 1, 0)?.reply()?;
        let flags = (keyboard.into(), once, once, nothing, nothing, nothing);
        let (device, change, value, a, b, c) = flags;
        xkb::per_client_flags(&self.connection, device, change, value, a, b, c)?.reply()?;
        Ok(())
    }

    /// Waits for what the others tell. Ends with the connection, and then the window backend has
    /// lost its one as well.
    fn listen(&self) {
        let mut held = None;
        while let Ok(event) = self.connection.wait_for_event() {
            match event {
                Event::KeyPress(event) => {
                    if held.replace(event.detail) != Some(event.detail) {
                        grabbed(event.detail, event.state.into());
                    }
                }
                Event::XfixesSelectionNotify(_) => {
                    DRAGS.fetch_add(1, Ordering::Relaxed);
                }
                Event::KeyRelease(event) => {
                    held.take_if(|held| *held == event.detail);
                }
                Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) => displays_changed(),
                Event::PropertyNotify(event) if event.atom == self.atoms._NET_WORKAREA => {
                    displays_changed();
                }
                Event::PropertyNotify(event)
                    if event.atom == u32::from(AtomEnum::WM_NORMAL_HINTS) =>
                {
                    let _ = slint::invoke_from_event_loop(move || hints_changed(event.window));
                }
                Event::PropertyNotify(event)
                    if event.atom == self.atoms._NET_ACTIVE_WINDOW
                        && FRONT_WATCHES.load(Ordering::Relaxed) > 0 =>
                {
                    let _ = slint::invoke_from_event_loop(front_changed);
                }
                Event::FocusOut(_) => {
                    let _ = slint::invoke_from_event_loop(return_again);
                }
                Event::UnmapNotify(event) => {
                    let _ = slint::invoke_from_event_loop(move || unmapped(event.window));
                }
                Event::XinputRawButtonPress(_) => {
                    // Fails only when the event loop has ended.
                    let _ = slint::invoke_from_event_loop(pressed);
                }
                _ => {}
            }
        }
    }
}

/// As every keyboard of X11 has it.
const NUM_LOCK: ModMask = ModMask::M2;

fn grabs() -> std::sync::MutexGuard<'static, Vec<Grab>> {
    GRABS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The code of a key, and what is held with it.
fn code_of(keys: &Shortcut) -> Option<(xproto::Keycode, ModMask)> {
    let held = [
        (keys.control, ModMask::CONTROL),
        (keys.option, ModMask::M1),
        (keys.shift, ModMask::SHIFT),
        (keys.command, ModMask::M4),
    ];
    let held = held.iter().filter(|(on, _)| *on);
    let held = held.fold(ModMask::default(), |all, (_, one)| all | *one);
    Some(((keys.key.linux + FIRST_KEY).try_into().ok()?, held))
}

/// From now on the keys go to this program. False if another one has them.
pub fn grab(keys: &Shortcut, number: u32) -> bool {
    static HEARS: OnceLock<()> = OnceLock::new();

    let (Some(desk), Some((code, held))) = (desk(), code_of(keys)) else { return false };
    HEARS.get_or_init(|| {
        if let Err(error) = desk.hear_keys() {
            nimb_core::log_error!("held keys act again and again: {error}");
        }
    });
    let grab = Grab { code, held, number };
    // Known first, because somebody may press them at once.
    grabs().push(grab);
    listen(desk);
    let is_ours = desk.grab(grab, true).is_ok();
    if !is_ours {
        let_go(number);
    }
    is_ours
}

pub fn let_go(number: u32) {
    let found = {
        let mut grabs = grabs();
        let at = grabs.iter().position(|grab| grab.number == number);
        at.map(|at| grabs.remove(at))
    };
    if let (Some(desk), Some(grab)) = (desk(), found) {
        // Fails for those that were never given.
        let _ = desk.grab(grab, false);
    }
}

fn grabbed(code: xproto::Keycode, state: u16) {
    let counts = ModMask::CONTROL | ModMask::M1 | ModMask::SHIFT | ModMask::M4;
    let held = ModMask::from(state) & counts;
    let number = grabs().iter().find(|grab| (grab.code, grab.held) == (code, held)).copied();
    if let Some(grab) = number {
        linux_keys::tell(grab.number);
    }
}

/// Whether keys can be pressed for the user.
pub fn presses() -> bool {
    static PRESSES: OnceLock<bool> = OnceLock::new();
    *PRESSES.get_or_init(|| {
        let ask = || desk()?.connection.extension_information(xtest::X11_EXTENSION_NAME).ok()?;
        ask().is_some()
    })
}

impl Desk {
    fn press_one(&self, code: xproto::Keycode, down: bool) -> Result<(), ReplyError> {
        const NOW: u32 = 0;

        let kind = if down { xproto::KEY_PRESS_EVENT } else { xproto::KEY_RELEASE_EVENT };
        xtest::fake_input(&self.connection, kind, code, NOW, self.root, 0, 0, 0)?;
        self.connection.flush()?;
        thread::sleep(BETWEEN);
        Ok(())
    }

    /// Presses them in this order and lets them go in the opposite one.
    fn press_all(&self, codes: &[xproto::Keycode]) -> Result<(), ReplyError> {
        for code in codes {
            self.press_one(*code, true)?;
        }
        for code in codes.iter().rev() {
            self.press_one(*code, false)?;
        }
        Ok(())
    }

    /// The keys that type nothing in any layout.
    fn spare_keys(&self) -> Result<Vec<xproto::Keycode>, ReplyError> {
        let setup = self.connection.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let map = self.connection.get_keyboard_mapping(first, last - first + 1)?.reply()?;
        let width = usize::from(map.keysyms_per_keycode).max(1);
        let keys = (first..=last).zip(map.keysyms.chunks(width));
        // Those that this program has taught before are spare as well.
        let is_spare =
            |symbols: &[u32]| symbols.iter().all(|symbol| *symbol == 0) || is_taught(symbols);
        Ok(keys.filter(|(_, symbols)| is_spare(symbols)).map(|(code, _)| code).collect())
    }
}

/// Real keys never have the same letter four times.
fn is_taught(symbols: &[u32]) -> bool {
    symbols.len() >= TAUGHT && symbols[0] != 0 && symbols[..TAUGHT] == [symbols[0]; TAUGHT]
}

/// How many letters a taught key gets: with and without Shift, in two layouts.
const TAUGHT: usize = 4;

/// The codes of X11 for those of the kernel.
fn with_first(codes: &[u16]) -> Vec<xproto::Keycode> {
    codes.iter().filter_map(|code| (code + FIRST_KEY).try_into().ok()).collect()
}

type Done = Result<(), Box<dyn std::error::Error>>;

/// Presses keys for the user, as the kernel counts them. Takes a moment.
pub fn press(codes: &[u16]) -> Done {
    Ok(desk().ok_or("there is no X11")?.press_all(&with_first(codes))?)
}

/// Types a text for the user. Keys without a meaning learn its letters. They keep them, because a
/// program that is slow looks them up later.
pub fn write(text: &str) -> Done {
    const CAPS_LOCK: u16 = 58;

    let desk = desk().ok_or("there is no X11")?;
    let connection = &desk.connection;
    let spare = desk.spare_keys()?;
    if spare.is_empty() {
        return Err("every key has a meaning".into());
    }
    let state = connection.query_pointer(desk.root)?.reply()?.mask;
    let caps_lock = with_first(&[CAPS_LOCK]);
    let is_locked = state.contains(xproto::KeyButMask::LOCK);
    if is_locked {
        desk.press_all(&caps_lock)?;
    }
    let new_line = with_first(&[linux_typing::SHIFT, linux_typing::RETURN]);
    for (letters, keys) in linux_typing::lessons(text, spare.len()) {
        for (letter, code) in letters.iter().zip(&spare) {
            let symbols = [linux_typing::symbol_of(*letter); TAUGHT];
            connection.change_keyboard_mapping(1, *code, TAUGHT as u8, &symbols)?;
        }
        connection.get_input_focus()?.reply()?;
        thread::sleep(LEARNS);
        for key in keys {
            match key {
                Key::Letter(at) => desk.press_all(&spare[at..=at])?,
                Key::Line => desk.press_all(&new_line)?,
            }
        }
        // The next lesson changes the keys.
        thread::sleep(LEARNS);
    }
    if is_locked {
        desk.press_all(&caps_lock)?;
    }
    Ok(())
}

/// How often something was dragged from one program to another.
static DRAGS: AtomicIsize = AtomicIsize::new(0);

/// Whether the main button of the mouse is down, and a number that changes with every drag between
/// programs. On Wayland nobody tells about a button that is pressed over other windows.
pub fn press_state() -> (bool, isize) {
    static HEARS: OnceLock<()> = OnceLock::new();

    let Some(desk) = desk() else { return (false, 0) };
    HEARS.get_or_init(|| {
        let _ = desk.hear_drags();
        listen(desk);
    });
    let ask = || desk.connection.query_pointer(desk.root).ok()?.reply().ok();
    let is_down = ask().is_some_and(|state| state.mask.contains(xproto::KeyButMask::BUTTON1));
    (is_down, DRAGS.load(Ordering::Relaxed))
}

/// Whether the user holds the Escape key, in whatever program.
pub fn escape_pressed() -> bool {
    holds(&[linux_typing::ESCAPE])
}

/// Whether one of these keys is down.
pub fn holds(codes: &[u16]) -> bool {
    let ask = || Some(desk()?.connection.query_keymap().ok()?.reply().ok()?.keys);
    let Some(down) = ask() else { return false };
    let is_down = |code: &xproto::Keycode| down[usize::from(code / 8)] & (1 << (code % 8)) != 0;
    with_first(codes).iter().any(is_down)
}

/// Whether this window still has the keyboard. While the keys of a [`grab`] are down, X11 tells a
/// window that it has lost it. Sway does so at a press into a window that holds the keys: it gives
/// the keyboard to somebody else, but the keys still come to who holds them.
pub fn keeps_keyboard(window: &Window) -> bool {
    let Some(own) = number(window) else { return false };
    if is_on_wayland() {
        let holder = TAKEN.get().filter(|(_, taken)| matches!(taken, Taken::Held(_)));
        return holder.is_some_and(|(taker, _)| taker == own);
    }
    !grabs().is_empty() && desk().and_then(Desk::focused) == Some(own)
}

fn keeps_panels(manager: &str) -> bool {
    let manager = manager.to_lowercase();
    WITH_PANELS.iter().any(|known| manager.contains(known))
}

/// Everything that `create` makes has this role.
pub fn with_role<T>(role: Role, create: impl FnOnce() -> T) -> T {
    let before = ROLE.replace(role);
    let made = create();
    ROLE.set(before);
    made
}

/// What a new window tells the window manager before it is seen for the first time.
pub fn prepare(attributes: WindowAttributes) -> WindowAttributes {
    let attributes = WindowAttributesExtX11::with_name(attributes, CLASS, "nimbtray");
    let role = ROLE.get();
    if role == Role::Ordinary || !is_there() {
        return attributes;
    }
    let manager = desk().and_then(Desk::manager).unwrap_or_default();
    if keeps_panels(&manager) {
        return attributes.with_x11_window_type(vec![WindowType::Dock]);
    }
    // Some compositors give the keyboard to every new window of this sort, except for a few types.
    let kind = if role == Role::Quiet { WindowType::Notification } else { WindowType::Normal };
    let attributes = attributes.with_override_redirect(true).with_x11_window_type(vec![kind]);
    if attributes.position.is_some() { attributes } else { attributes.with_position(ASIDE) }
}

/// A new window is on the screen before it gets its place. In the upper left corner it would be
/// seen there, and if the pointer is below it, i3 takes that for a movement of the pointer and gives
/// the keyboard to the window that comes out again.
const ASIDE: PhysicalPosition<i32> = PhysicalPosition::new(-10_000, -10_000);

/// Where the pointer is on the whole desktop. On Wayland this is where X11 has seen it last.
pub fn pointer() -> Option<(i32, i32)> {
    let desk = desk()?;
    let place = desk.connection.query_pointer(desk.root).ok()?.reply().ok()?;
    Some((place.root_x.into(), place.root_y.into()))
}

/// Under Wayland X11 hears of the pointer only over its own windows. So for a moment there is one
/// over everything that nobody can see. Waits for the compositor, but not for long.
pub fn look_for_pointer() {
    if is_on_wayland()
        && let Err(error) = cover_everything()
    {
        nimb_core::log_error!("cannot look for the pointer: {error}");
    }
}

fn cover_everything() -> Result<(), Box<dyn std::error::Error>> {
    /// If it is where it was the last time, nobody says so.
    const PATIENCE: Duration = Duration::from_millis(400);
    const TRANSPARENT: u8 = 32;
    /// So many looks at the pointer before the next nudge by a window.
    const LOOKS: u32 = 4;

    let (connection, screen) = x11rb::connect(None)?;
    let screen = &connection.setup().roots[screen];
    let deep = screen.allowed_depths.iter().find(|one| one.depth == TRANSPARENT);
    let visual = deep.and_then(|deep| deep.visuals.first()).ok_or("everything is opaque")?;
    let visual = visual.visual_id;
    let atoms = Atoms::new(&connection)?.reply()?;
    let place = || -> Result<_, ReplyError> {
        let place = connection.query_pointer(screen.root)?.reply()?;
        Ok((place.root_x, place.root_y))
    };
    let before = place()?;
    let (cover, spot) = (connection.generate_id()?, connection.generate_id()?);
    let colours = connection.generate_id()?;
    connection.create_colormap(ColormapAlloc::NONE, colours, screen.root, visual)?;
    let about = CreateWindowAux::new()
        .override_redirect(1)
        .background_pixel(0)
        .border_pixel(0)
        .colormap(colours);
    let everything = (screen.width_in_pixels, screen.height_in_pixels);
    for (window, (width, height)) in [(cover, everything), (spot, (1, 1))] {
        let class = WindowClass::INPUT_OUTPUT;
        let (root, depth) = (screen.root, TRANSPARENT);
        connection
            .create_window(depth, window, root, 0, 0, width, height, 0, class, visual, &about)?;
        // A window of this kind never gets the keyboard.
        let (kind, kinds) = (atoms._NET_WM_WINDOW_TYPE, [atoms._NET_WM_WINDOW_TYPE_TOOLTIP]);
        connection.change_property32(PropMode::REPLACE, window, kind, AtomEnum::ATOM, &kinds)?;
    }
    connection.map_window(cover)?;
    let begun = Instant::now();
    let mut nudge = linux_typing::Nudge::new();
    let mut looks = 0;
    while place()? == before && begun.elapsed() < PATIENCE {
        looks += 1;
        if let Some(nudge) = &mut nudge {
            nudge.again();
        } else if looks % LOOKS == 0 {
            // KWin looks for the window under the pointer when a window appears, and by then that
            // one is not drawn yet. So another one appears after it.
            connection.unmap_window(spot)?;
            connection.map_window(spot)?;
        }
        thread::sleep(Duration::from_millis(4));
    }
    nimb_core::log_event!("DIAG pointer {before:?} {:?} after {:?}", place()?, begun.elapsed());
    connection.destroy_window(spot)?;
    connection.destroy_window(cover)?;
    // The others see where it is from now on.
    connection.get_input_focus()?.reply()?;
    Ok(())
}

fn number(window: &Window) -> Option<xproto::Window> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => xproto::Window::try_from(handle.window).ok(),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

/// Puts a window without a frame where it belongs.
pub fn place(window: &Window, place: Area) {
    let (Some(own), Some(desk)) = (number(window), desk()) else { return };
    let is_known = PLACES.with_borrow_mut(|places| places.insert(own, place).is_some());
    let adopted = if is_known { Ok(()) } else { desk.adopt(own) };
    if !is_known {
        PLACES.with_borrow_mut(|places| places.retain(|known, _| desk.is_there(*known)));
    }
    if let Err(error) = adopted.and_then(|()| desk.put(own, place)) {
        nimb_core::log_error!("cannot place a window: {error}");
    }
}

/// The window backend makes the smallest and the largest size of a window from what is inside, and
/// for some windows that is too little. A window manager insists on it. This program knows the size
/// of its panels, so they have no limits.
fn hints_changed(own: xproto::Window) {
    let Some(desk) = desk() else { return };
    // The window may be gone by now.
    if let (Ok(true), Some(place)) =
        (desk.unbind(own), PLACES.with_borrow(|places| places.get(&own).copied()))
    {
        let _ = desk.put(own, place);
    }
}

/// Compositors of Wayland do not let a window take the keyboard that they do not manage.
pub fn is_on_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty())
}

impl Hold {
    /// Only the connection of the window backend can ask for it, because the keys go to who asks.
    fn begin(window: &Window, own: xproto::Window) -> Option<Self> {
        const WINDOW_ONLY: c_int = 0;
        const GO_ON: c_int = 1;
        const NOW: c_ulong = 0;
        const DONE: c_int = 0;

        let RawDisplayHandle::Xlib(display) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        let display = display.display?.as_ptr();
        // SAFETY: the window backend has loaded this library as well and keeps it until the end, so
        // the functions stay valid. Their types are those of its header.
        let (begin, end) = unsafe {
            let library = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY);
            if library.is_null() {
                return None;
            }
            let find = |name: &CStr| {
                let found = libc::dlsym(library, name.as_ptr());
                (!found.is_null()).then_some(found)
            };
            let (begin, end) = (find(c"XGrabKeyboard")?, find(c"XUngrabKeyboard")?);
            (transmute::<*mut c_void, BeginHold>(begin), transmute::<*mut c_void, EndHold>(end))
        };
        // SAFETY: the connection belongs to the window backend, which never closes it. All windows
        // live on this thread.
        let answer = unsafe { begin(display, own.into(), WINDOW_ONLY, GO_ON, GO_ON, NOW) };
        (answer == DONE).then_some(Self { display, end })
    }

    fn end(self) {
        const NOW: c_ulong = 0;

        // SAFETY: see `begin`.
        unsafe { (self.end)(self.display, NOW) };
    }
}

/// Gives the keyboard to a window that is shown.
pub fn take_keyboard(window: &Window) {
    let (Some(own), Some(desk)) = (number(window), desk()) else { return window.focus_window() };
    nimb_core::log_event!("DIAG take {own} focus {:?} taken {:?}", desk.focused(), TAKEN.get());
    // The answer comes after everything that the window backend has asked for before, so the window
    // is on the screen by then, or its window manager knows about it.
    let _ = window.inner_size();
    if !desk.is_free(own) {
        if let Err(error) = desk.ask_for_keyboard(own) {
            nimb_core::log_error!("cannot ask for the keyboard: {error}");
        }
        return;
    }
    if is_on_wayland() {
        // Asking again would look like a loss to the window.
        if TAKEN.get().is_some_and(|(taker, _)| taker == own) {
            return;
        }
        // From one window of this program to another it goes without a pause.
        match Hold::begin(window, own) {
            Some(hold) => {
                nimb_core::log_event!("DIAG held {own}");
                TAKEN.set(Some((own, Taken::Held(hold))));
            }
            None => nimb_core::log_error!("the keyboard is not free"),
        }
        return;
    }
    stay_returned();
    if let Some(before) = desk.focused().filter(|before| *before != own) {
        // The first window of this program has it from somebody else. Where the keyboard follows the
        // pointer, this one may have lost it on the way of the pointer over other windows.
        let first = TAKEN.get().filter(|(taker, _)| [before, own].contains(taker));
        TAKEN.set(Some((own, first.map_or(Taken::From(before), |(_, first)| first))));
        // For `unmapped`, and still for `hints_changed`.
        let mask = EventMask::STRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE;
        let its_own = ChangeWindowAttributesAux::new().event_mask(mask);
        let _ = desk.connection.change_window_attributes(own, &its_own);
        listen(desk);
    }
    if let Err(error) = desk.focus(own) {
        nimb_core::log_error!("cannot take the keyboard: {error}");
    }
}

/// Gives the keyboard back to whom it belonged, if this window has taken it and no window manager
/// does that.
fn give_back(own: xproto::Window) {
    let Some((_, before)) = TAKEN.get().filter(|(taker, _)| *taker == own) else { return };
    TAKEN.set(None);
    match (before, desk()) {
        (Taken::Held(hold), _) => hold.end(),
        (Taken::From(before), Some(desk)) if desk.focused() == Some(own) => {
            // The other window may be gone. Then nobody has the keyboard until the next press.
            let _ = desk.hear_focus(before, true);
            let _ = desk.focus(before);
            RETURNED.set(Some((own, before, Instant::now())));
        }
        _ => {}
    }
}

/// So long after a press or a return the other window is what the user wants.
const MEANT: Duration = Duration::from_secs(1);

/// Somebody else has the keyboard so soon after it went back. Where it follows the pointer, the
/// window manager takes it for a movement of the pointer when our window lets presses through or
/// goes, and gives the keyboard to the window that comes out below it. The user has moved nothing.
fn return_again() {
    let Some((_, before, _)) = RETURNED.get().filter(|(_, _, when)| when.elapsed() < MEANT) else {
        return;
    };
    let is_chosen = CHOSEN.get().is_some_and(|when| when.elapsed() < MEANT);
    let Some(desk) = desk().filter(|_| !is_chosen && TAKEN.get().is_none()) else { return };
    nimb_core::log_event!("DIAG again {before} focus {:?}", desk.focused());
    if desk.focused() != Some(before) && desk.is_there(before) {
        let _ = desk.focus(before);
    }
}

fn unmapped(window: xproto::Window) {
    /// The window manager has done it by then, and nothing has been typed yet.
    const ANSWERS: Duration = Duration::from_millis(30);

    let is_ours = move || RETURNED.get().is_some_and(|(own, _, _)| own == window);
    if is_ours() {
        slint::Timer::single_shot(ANSWERS, move || {
            if is_ours() {
                return_again();
                stay_returned();
            }
        });
    }
}

/// From now on the keyboard goes where the desktop wants.
fn stay_returned() {
    if let (Some((_, before, _)), Some(desk)) = (RETURNED.take(), desk()) {
        let _ = desk.hear_focus(before, false);
    }
}

/// Somebody presses into a window that does not have the keyboard. A window manager gives it only to
/// windows with a frame.
pub fn pressed_inside(window: &Window) {
    let (Some(own), Some(desk)) = (number(window), desk()) else { return };
    if (desk.is_free(own) || desk.is_dock(own)) && !desk.is_quiet(own) {
        take_keyboard(window);
        watch_presses(window, true);
    }
}

/// A new window is there, and this is who hears of it. For [`watch_presses`].
pub fn hear(window: &Window, listener: &Rc<Listener>) {
    LISTENERS.with_borrow_mut(|all| {
        all.retain(|(known, listener)| *known != window.id() && listener.strong_count() > 0);
        all.push((window.id(), Rc::downgrade(listener)));
    });
    if let (Some(own), Some(desk)) = (number(window), desk()) {
        // Without that it only keeps its limits.
        let _ = desk.adopt(own);
    }
}

/// Something has changed for the whole program.
pub fn tell_all(event: &crate::Event) {
    // Cloned first, because a listener may open a window.
    let all: Vec<_> = LISTENERS
        .with_borrow(|all| all.iter().filter_map(|(_, listener)| listener.upgrade()).collect());
    for listener in all {
        listener(event.clone());
    }
}

/// The window of this program that has the keyboard.
pub fn own_front() -> Option<u32> {
    let desk = desk()?;
    let front = desk.front()?;
    (desk.process_of(front)? == std::process::id()).then_some(front)
}

/// The process whose window the user looks at. While a window of this program has the keyboard, it
/// is the uppermost one of the others. On Wayland only windows of X11 are seen.
pub fn front_process() -> Option<u32> {
    let desk = desk()?;
    let own = std::process::id();
    let front = desk.process_of(desk.front()?)?;
    if front != own {
        return Some(front);
    }
    let windows =
        desk.numbers(desk.root, desk.atoms._NET_CLIENT_LIST_STACKING, AtomEnum::WINDOW).ok()?;
    let others = windows.into_iter().rev().filter(|window| !desk.is_dock(*window));
    others.filter_map(|window| desk.process_of(window)).find(|process| *process != own)
}

/// Every process with a window.
pub fn processes_with_windows() -> Vec<u32> {
    let Some(desk) = desk() else { return Vec::new() };
    desk.windows().into_iter().filter_map(|window| desk.process_of(window)).collect()
}

/// The windows of a process, the newest one last.
fn windows_of(desk: &Desk, process: u32) -> Vec<xproto::Window> {
    let mut windows = desk.windows();
    windows.retain(|window| desk.process_of(*window) == Some(process));
    windows
}

/// Shows the window of a process. False if it has none.
pub fn bring_forward(process: u32) -> bool {
    let Some(desk) = desk() else { return false };
    let window = windows_of(desk, process).pop();
    CHOSEN.set(Some(Instant::now()));
    window.is_some_and(|window| desk.ask_for_keyboard(window).is_ok())
}

/// Closes the windows of a process as the user would. False if it has none.
pub fn ask_to_quit(process: u32) -> bool {
    let Some(desk) = desk() else { return false };
    let windows = windows_of(desk, process);
    !windows.is_empty() && windows.into_iter().all(|window| desk.ask_to_close(window).is_ok())
}

/// Calls back when another window is in front, while it lives.
pub struct FrontWatch(#[allow(dead_code, reason = "stops when it is dropped")] Rc<dyn Fn()>);

impl FrontWatch {
    pub fn new(callback: impl Fn() + 'static) -> Self {
        let callback: Rc<dyn Fn()> = Rc::new(callback);
        ON_FRONT.with_borrow_mut(|all| all.push(Rc::downgrade(&callback)));
        FRONT_WATCHES.fetch_add(1, Ordering::Relaxed);
        if let Some(desk) = desk() {
            if let Err(error) = desk.hear_changes() {
                nimb_core::log_error!("cannot follow the windows: {error}");
            }
            listen(desk);
        }
        Self(callback)
    }
}

impl Drop for FrontWatch {
    fn drop(&mut self) {
        FRONT_WATCHES.fetch_sub(1, Ordering::Relaxed);
    }
}

fn front_changed() {
    // Cloned first, because a callback may begin or end a watch.
    let all: Vec<_> = ON_FRONT.with_borrow_mut(|all| {
        all.retain(|callback| callback.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    });
    for callback in all {
        callback();
    }
}

/// Tells the window of every press outside the windows of this program. Not every one takes the
/// keyboard away: on the empty desktop and on most bars there is nobody to get it. On Wayland only
/// presses on windows of X11 are heard.
pub fn watch_presses(window: &Window, watch: bool) {
    let (Some(own), Some(desk)) = (number(window), desk()) else { return };
    if watch {
        WATCHED.set(Some((window.id(), own)));
        listen(desk);
    } else {
        give_back(own);
        // Another one may be watched by now.
        if WATCHED.get().is_none_or(|(watched, _)| watched != window.id()) {
            return;
        }
        WATCHED.set(None);
    }
    if let Err(error) = desk.hear_presses(watch) {
        nimb_core::log_error!("cannot hear of presses: {error}");
    }
}

fn pressed() {
    let (Some((window, own)), Some(desk)) = (WATCHED.get(), desk()) else { return };
    let about = desk.connection.query_pointer(desk.root).ok().and_then(|it| it.reply().ok());
    nimb_core::log_event!(
        "DIAG pressed own {own} under {:?} focus {:?}",
        about.map(|it| (it.child, it.root_x, it.root_y)),
        desk.focused()
    );
    if desk.is_pointer_on(own) {
        return;
    }
    CHOSEN.set(Some(Instant::now()));
    let listener = LISTENERS.with_borrow(|all| {
        let known = all.iter().find(|(known, _)| *known == window);
        known.and_then(|(_, listener)| listener.upgrade())
    });
    if let Some(listener) = listener {
        // In this order, as when somebody else takes the keyboard: with it a window takes the press
        // for one inside.
        listener(crate::Event::Keyboard(false));
        listener(crate::Event::PressedOutside);
    }
}

/// The window manager never gives the keyboard to this window.
pub fn keep_inactive(window: &Window) {
    let (Some(own), Some(desk)) = (number(window), desk()) else { return };
    let (name, kind) = (AtomEnum::WM_HINTS, AtomEnum::WM_HINTS);
    // The second number is the answer: no.
    let hints = [INPUT, 0, 0, 0, 0, 0, 0, 0, 0];
    let _ = desk.connection.change_property32(PropMode::REPLACE, own, name, kind, &hints);
    let _ = desk.connection.flush();
}

/// Calls back when displays are added, removed or changed, and when a bar of the desktop comes or
/// goes.
pub fn watch_displays(action: Rc<dyn Fn()>) {
    ON_DISPLAYS.with_borrow_mut(|all| all.push(action));
    let Some(desk) = desk() else { return };
    let ask = || -> Result<(), ReplyError> {
        let connection = &desk.connection;
        desk.hear_changes()?;
        randr::query_version(connection, 1, 3)?.reply()?;
        let changes = NotifyMask::SCREEN_CHANGE | NotifyMask::CRTC_CHANGE;
        randr::select_input(connection, desk.root, changes)?;
        Ok(connection.flush()?)
    };
    if let Err(error) = ask() {
        nimb_core::log_error!("cannot follow the displays: {error}");
    }
    listen(desk);
}

/// One thread hears everything. It sleeps until something happens.
fn listen(desk: &'static Desk) {
    static LISTENS: AtomicBool = AtomicBool::new(false);
    const ROOM: usize = 128 * 1024;

    if LISTENS.swap(true, Ordering::Relaxed) {
        return;
    }
    let thread = thread::Builder::new().name("x11".into()).stack_size(ROOM);
    if let Err(error) = thread.spawn(|| desk.listen()) {
        nimb_core::log_error!("cannot listen to X11: {error}");
    }
}

fn displays_changed() {
    static IS_COMING: AtomicBool = AtomicBool::new(false);

    if IS_COMING.swap(true, Ordering::Relaxed) {
        return;
    }
    // Fails only when the event loop has ended.
    let _ = slint::invoke_from_event_loop(|| {
        slint::Timer::single_shot(SETTLES, || {
            IS_COMING.store(false, Ordering::Relaxed);
            FREE.set(None);
            // Cloned first, because an action may add another one.
            let all = ON_DISPLAYS.with_borrow(Clone::clone);
            for action in all {
                action();
            }
        });
    });
}

/// How much of this display a bar of the desktop takes at the upper edge. On GNOME it is in front
/// of every window, so nothing can stand in it.
pub fn bar_above(display: Area) -> u32 {
    let ask = || desk().and_then(Desk::free_area);
    let free = FREE.get().unwrap_or_else(|| {
        let free = ask();
        FREE.set(Some(free));
        free
    });
    free.map_or(0, |free| covered(display, free))
}

/// The free area is that of the whole desktop, so it says something about a display only if it
/// begins inside.
fn covered(display: Area, free: Area) -> u32 {
    /// Nobody has a bar that is higher. Then it is the edge of another display.
    const HIGHEST: u32 = 4;

    let beside = free.x >= display.x.saturating_add_unsigned(display.width)
        || free.x.saturating_add_unsigned(free.width) <= display.x;
    let bar = u32::try_from(free.y.saturating_sub(display.y)).unwrap_or(0);
    if beside || bar > display.height / HIGHEST { 0 } else { bar }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area { x, y, width, height }
    }

    #[test]
    fn a_bar_at_the_upper_edge_takes_its_height() {
        let display = area(0, 0, 1920, 1080);
        assert_eq!(covered(display, area(0, 0, 1920, 1080)), 0);
        assert_eq!(covered(display, area(0, 32, 1920, 1048)), 32);
        // Below, or at the left.
        assert_eq!(covered(display, area(0, 0, 1920, 1036)), 0);
        assert_eq!(covered(display, area(60, 0, 1860, 1080)), 0);
        assert_eq!(covered(display, area(60, 27, 1860, 1053)), 27);
    }

    #[test]
    fn an_area_of_other_displays_says_nothing() {
        // The second display is lower than the first one.
        let second = area(1920, 300, 1280, 720);
        assert_eq!(covered(second, area(0, 32, 3200, 1048)), 0);
        assert_eq!(covered(second, area(0, 32, 1920, 1048)), 0);
        // The free area begins far below the edge of this one.
        assert_eq!(covered(area(0, 0, 1920, 1080), area(0, 600, 1920, 480)), 0);
        assert_eq!(covered(area(0, 0, 1920, 1080), area(1920, 32, 1280, 720)), 0);
    }

    #[test]
    fn panels_are_known_to_the_large_desktops() {
        for manager in ["KWin", "GNOME Shell", "Mutter (Muffin)", "Xfwm4", "Openbox", "Marco"] {
            assert!(keeps_panels(manager), "{manager}");
        }
        for manager in ["i3", "wlroots wm", "Hyprland", "bspwm", "awesome", ""] {
            assert!(!keeps_panels(manager), "{manager}");
        }
    }

    #[test]
    fn keys_have_the_numbers_of_x11() {
        let code = |text: &str| code_of(&text.parse().unwrap()).unwrap();
        assert_eq!(code("ctrl+alt+Space"), (65, ModMask::CONTROL | ModMask::M1));
        assert_eq!(code("shift+cmd+A"), (38, ModMask::SHIFT | ModMask::M4));
        assert_eq!(code("F12"), (96, ModMask::default()));
    }

    #[test]
    fn taught_keys_are_known_again() {
        assert!(is_taught(&[0x61, 0x61, 0x61, 0x61, 0, 0]));
        assert!(!is_taught(&[0x61, 0x41, 0x61, 0x41]));
        assert!(!is_taught(&[0x20, 0x20]));
        assert!(!is_taught(&[0, 0, 0, 0]));
    }

    #[test]
    fn a_role_ends_with_its_window() {
        assert_eq!(ROLE.get(), Role::Panel);
        let inside = with_role(Role::Ordinary, || with_role(Role::Quiet, || ROLE.get()));
        assert_eq!(inside, Role::Quiet);
        assert_eq!(ROLE.get(), Role::Panel);
    }
}
