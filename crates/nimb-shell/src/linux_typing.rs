//! Presses keys for the user in the program that has the keyboard.
//!
//! | Session | How | Letters |
//! | --- | --- | --- |
//! | X11 | as if somebody presses them, over XTEST | keys without a meaning get them |
//! | Sway, Hyprland and others of this sort | a keyboard of its own | its keys have them |
//! | KDE and GNOME on Wayland | the portal, after the user has agreed once | over the clipboard |
//!
//! It takes longer than the interface may stand still, so short-lived threads do it.

use std::{
    cell::Cell,
    fs::File,
    io::Write,
    os::fd::{AsFd, FromRawFd},
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use nimb_core::{files, shortcut::Shortcut};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as Keyboards,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Pointers,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
};
use zbus::zvariant::{OwnedObjectPath, Value};

use super::{
    linux_apps,
    linux_desk::{self, PORTAL, PORTAL_PATH, REMOTE, inner},
    linux_portal::{self, AGREED, REFUSED, failure},
    linux_sway, linux_x11,
};

/// Codes of the kernel.
pub const ESCAPE: u16 = 1;
pub const CONTROL: u16 = 29;
pub const ALT: u16 = 56;
pub const SHIFT: u16 = 42;
pub const COMMAND: u16 = 125;
pub const RETURN: u16 = 28;

/// Programs need a moment to hear of new letters on the keys.
pub const LEARNS: Duration = Duration::from_millis(60);
/// Between two keys. Some programs lose them otherwise.
pub const BETWEEN: Duration = Duration::from_millis(4);

/// The answer of the user, for the next start.
const FILE: &str = "typing";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    X11,
    Keyboard,
    Portal,
    Nobody,
}

type Answer = Box<dyn FnOnce(bool)>;

/// What the portal has given.
#[derive(Default)]
struct Permission {
    /// Begins the next session without a question. Good for one.
    token: Option<String>,
    /// Stays open where the portal gives no token.
    session: Option<OwnedObjectPath>,
}

static PERMISSION: Mutex<Permission> = Mutex::new(Permission { token: None, session: None });
/// A session waits for keys.
static IS_OPEN: AtomicBool = AtomicBool::new(false);
static IS_REFUSED: AtomicBool = AtomicBool::new(false);
static KEPT_IN: OnceLock<PathBuf> = OnceLock::new();
/// One text after the other.
static TYPING: Mutex<()> = Mutex::new(());

fn permission() -> MutexGuard<'static, Permission> {
    PERMISSION.lock().unwrap_or_else(PoisonError::into_inner)
}

fn way() -> Way {
    static HAS_KEYBOARD: OnceLock<bool> = OnceLock::new();

    if !linux_x11::is_on_wayland() {
        if linux_x11::presses() { Way::X11 } else { Way::Nobody }
    } else if *HAS_KEYBOARD.get_or_init(|| Virtual::open().is_some()) {
        Way::Keyboard
    } else if linux_desk::has_remote() {
        Way::Portal
    } else {
        Way::Nobody
    }
}

/// Whether anything can be pressed here.
pub fn types() -> bool {
    way() != Way::Nobody
}

/// Whether [`type_text`] works. Otherwise a text goes over the clipboard.
pub fn writes() -> bool {
    matches!(way(), Way::X11 | Way::Keyboard)
}

/// The answer of the user is kept in this folder.
pub fn keep_permission(folder: &Path) {
    if KEPT_IN.set(folder.join(FILE)).is_err() {
        return;
    }
    let Some(file) = KEPT_IN.get() else { return };
    let kept = std::fs::read_to_string(file).unwrap_or_default();
    if let Some(token) = kept.lines().next().filter(|token| !token.is_empty()) {
        permission().token = Some(token.to_owned());
    }
}

fn keep(token: Option<&str>) {
    let Some(file) = KEPT_IN.get() else { return };
    let kept = match token {
        Some(token) => files::write_atomic(file, token.as_bytes()),
        None => files::remove_if_exists(file),
    };
    if let Err(error) = kept {
        nimb_core::log_error!("cannot keep the permission to press keys: {error}");
    }
}

/// False after the user has refused it.
pub fn is_allowed() -> bool {
    !IS_REFUSED.load(Ordering::Relaxed)
}

/// Whether [`ask`] comes before the keys. It is no question for the user when the portal knows the
/// answer, but it takes a moment, and the clipboard is not lent for so long.
pub fn has_to_ask() -> bool {
    way() == Way::Portal && !IS_OPEN.load(Ordering::Relaxed)
}

/// Lets the desktop ask the user. `then` gets the answer on the thread of the interface.
pub fn ask(then: impl FnOnce(bool) + 'static) {
    thread_local! {
        static NEXT: Cell<Vec<Answer>> = const { Cell::new(Vec::new()) };
    }

    let mut waiting = NEXT.take();
    waiting.push(Box::new(then));
    let is_asking = waiting.len() > 1;
    NEXT.set(waiting);
    if is_asking {
        return;
    }
    let work = move || {
        let agreed = match begin(&mut permission()) {
            Ok(session) => session.is_some(),
            Err(error) => {
                nimb_core::log_error!("cannot ask for the permission to press keys: {error}");
                false
            }
        };
        IS_OPEN.store(agreed, Ordering::Relaxed);
        IS_REFUSED.store(!agreed, Ordering::Relaxed);
        // Fails only when the event loop has ended.
        let _ = slint::invoke_from_event_loop(move || {
            NEXT.take().into_iter().for_each(|then| then(agreed));
        });
    };
    if let Err(error) = thread::Builder::new().name("permission".into()).spawn(work) {
        nimb_core::log_error!("cannot ask for the permission to press keys: {error}");
        NEXT.take();
    }
}

/// An open session, or `None` if the user does not want it.
fn begin(permission: &mut Permission) -> zbus::Result<Option<OwnedObjectPath>> {
    const KEYBOARD: u32 = 1;
    const UNTIL_TAKEN_BACK: u32 = 2;

    if let Some(session) = &permission.session {
        return Ok(Some(session.clone()));
    }
    let session = linux_portal::begin(REMOTE)?;
    let (how, _) = linux_portal::ask(|connection, mut options| {
        options.insert("types", KEYBOARD.into());
        options.insert("persist_mode", UNTIL_TAKEN_BACK.into());
        if let Some(token) = permission.token.take() {
            options.insert("restore_token", token.into());
        }
        let about = (&session, options);
        connection.call_method(Some(PORTAL), PORTAL_PATH, Some(REMOTE), "SelectDevices", &about)
    })?;
    if how != AGREED {
        return Err(failure("the portal knows no keyboard"));
    }
    let (how, results) = linux_portal::ask(|connection, options| {
        let about = (&session, "", options);
        connection.call_method(Some(PORTAL), PORTAL_PATH, Some(REMOTE), "Start", &about)
    })?;
    // The window of GNOME has a switch for it, and a button that can be pressed without.
    let has_keyboard = match results.get("devices").map(|value| inner(value)) {
        Some(Value::U32(devices)) => devices & KEYBOARD != 0,
        _ => true,
    };
    if how != AGREED || !has_keyboard {
        linux_portal::end(&session);
        keep(None);
        return if [AGREED, REFUSED].contains(&how) {
            Ok(None)
        } else {
            Err(failure("the portal does not begin"))
        };
    }
    permission.token = match results.get("restore_token").map(|value| inner(value)) {
        Some(Value::Str(token)) => Some(token.to_string()),
        _ => None,
    };
    keep(permission.token.as_deref());
    permission.session = Some(session.clone());
    Ok(Some(session))
}

/// Does it on a thread of its own. True if it can be done at all.
fn soon(work: impl FnOnce() -> Result<(), Box<dyn std::error::Error>> + Send + 'static) -> bool {
    let work = move || {
        let _one = TYPING.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = work() {
            nimb_core::log_error!("cannot press keys: {error}");
        }
    };
    thread::Builder::new().name("typing".into()).spawn(work).is_ok()
}

/// The clipboard is not touched.
pub fn type_text(text: &str) -> bool {
    let text = text.to_owned();
    match way() {
        Way::X11 => soon(move || linux_x11::write(&text)),
        Way::Keyboard => soon(move || {
            Virtual::open().ok_or("there is no keyboard")?.write(&text);
            Ok(())
        }),
        Way::Portal | Way::Nobody => false,
    }
}

/// The codes of the kernel in the order in which they are pressed.
fn codes(keys: &Shortcut) -> Vec<u16> {
    let held =
        [(keys.control, CONTROL), (keys.option, ALT), (keys.shift, SHIFT), (keys.command, COMMAND)];
    let held = held.iter().filter(|(on, _)| *on).map(|(_, code)| *code);
    held.chain([keys.key.linux]).collect()
}

pub fn press_keys(keys: &Shortcut) -> bool {
    let (keys, codes) = (*keys, codes(keys));
    match way() {
        Way::X11 => soon(move || linux_x11::press(&codes)),
        Way::Keyboard => soon(move || {
            Virtual::open().ok_or("there is no keyboard")?.press(&keys);
            Ok(())
        }),
        Way::Portal => soon(move || Ok(press_over_portal(&codes)?)),
        Way::Nobody => false,
    }
}

/// Presses what pastes in the program in front. Terminals have other keys for it.
pub fn press_paste() -> bool {
    let front = match way() {
        Way::X11 => linux_x11::front_process(),
        Way::Keyboard => linux_sway::front_process(),
        // Nobody tells it there.
        Way::Portal | Way::Nobody => None,
    };
    let is_terminal = front.is_some_and(linux_apps::is_terminal);
    let keys = if is_terminal { "ctrl+shift+V" } else { "ctrl+V" };
    keys.parse().is_ok_and(|keys| press_keys(&keys))
}

/// Somebody holds a key that would change the meaning of the keys that are sent now.
pub fn holds_keys() -> bool {
    // A keyboard of its own has its own keys, and the desktops with the portal tell nobody.
    way() == Way::X11 && linux_x11::holds(&[CONTROL, ALT, SHIFT, COMMAND, 97, 100, 54, 126])
}

fn press_over_portal(codes: &[u16]) -> zbus::Result<()> {
    let mut permission = permission();
    let session = permission.session.clone().ok_or_else(|| failure("nobody has asked"))?;
    let connection = linux_desk::session().ok_or_else(|| failure("there is no bus"))?;
    let down = codes.iter().map(|code| (code, 1_u32));
    for (code, state) in down.chain(codes.iter().rev().map(|code| (code, 0))) {
        let about = (&session, linux_portal::Options::new(), i32::from(*code), state);
        let question = "NotifyKeyboardKeycode";
        let sent =
            connection.call_method(Some(PORTAL), PORTAL_PATH, Some(REMOTE), question, &about);
        if let Err(error) = sent {
            // The user has ended the session in the bar of the desktop. The next time begins anew.
            IS_OPEN.store(false, Ordering::Relaxed);
            permission.session = None;
            return Err(error);
        }
        thread::sleep(BETWEEN);
    }
    // The desktop shows that somebody else has the keys for as long as the session is open.
    if permission.token.is_some() {
        IS_OPEN.store(false, Ordering::Relaxed);
        permission.session = None;
        thread::sleep(LEARNS);
        linux_portal::end(&session);
    }
    Ok(())
}

/// The name of X11 for the key that types this letter. In keymaps it can be written everywhere.
pub fn symbol_of(letter: char) -> u32 {
    /// Letters that X11 had no number for get that of Unicode, beginning here.
    const UNICODE: u32 = 0x0100_0000;

    match letter {
        ' '..='~' | '\u{a0}'..='\u{ff}' => letter.into(),
        '\t' => 0xFF09,
        _ => UNICODE + u32::from(letter),
    }
}

/// A keyboard that exists only for a moment.
struct Virtual {
    connection: Connection,
    queue: EventQueue<Nothing>,
    keyboard: Keyboard,
}

/// Nobody has anything to tell.
struct Nothing;

macro_rules! silent {
    ($($kind:ty, $about:ty);*) => {
        $(impl Dispatch<$kind, $about> for Nothing {
            fn event(
                _: &mut Self,
                _: &$kind,
                _: <$kind as wayland_client::Proxy>::Event,
                _: &$about,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        })*
    };
}

silent!(WlRegistry, GlobalListContents; WlSeat, (); Keyboards, (); Keyboard, (); Pointers, (); Pointer, ());

/// A mouse that moves by nothing. Sway looks for the window under the pointer only when the pointer
/// moves, and not when a window appears there.
pub struct Nudge {
    queue: EventQueue<Nothing>,
    pointer: Pointer,
}

impl Nudge {
    /// `None` where the compositor lets nobody have one.
    pub fn new() -> Option<Self> {
        let connection = Connection::connect_to_env().ok()?;
        let (globals, queue) = registry_queue_init::<Nothing>(&connection).ok()?;
        let handle = queue.handle();
        let pointers: Pointers = globals.bind(&handle, 1..=1, ()).ok()?;
        let pointer = pointers.create_virtual_pointer(None, &handle, ());
        Some(Self { queue, pointer })
    }

    pub fn again(&mut self) {
        const TIME: u32 = 0;

        self.pointer.motion(TIME, 0.0, 0.0);
        self.pointer.frame();
        // Without an answer everything stays as it is.
        let _ = self.queue.roundtrip(&mut Nothing);
    }
}

impl Drop for Nudge {
    fn drop(&mut self) {
        self.pointer.destroy();
        let _ = self.queue.roundtrip(&mut Nothing);
    }
}

impl Virtual {
    /// `None` where the compositor lets nobody have one.
    fn open() -> Option<Self> {
        let connection = Connection::connect_to_env().ok()?;
        let (globals, queue) = registry_queue_init::<Nothing>(&connection).ok()?;
        let handle = queue.handle();
        let keyboards: Keyboards = globals.bind(&handle, 1..=1, ()).ok()?;
        let seat: WlSeat = globals.bind(&handle, 1..=1, ()).ok()?;
        let keyboard = keyboards.create_virtual_keyboard(&seat, &handle, ());
        let mut this = Self { connection, queue, keyboard };
        // An error comes back here if this program may not have one.
        this.queue.roundtrip(&mut Nothing).ok()?;
        Some(this)
    }

    fn wait(&mut self, pause: Duration) {
        let _ = self.queue.roundtrip(&mut Nothing);
        thread::sleep(pause);
    }

    fn learn(&mut self, map: &str) -> bool {
        const XKB: u32 = 1;

        // SAFETY: the name ends with a zero. What comes back is a new file or below 0.
        let file = unsafe { libc::memfd_create(c"nimbtray".as_ptr(), libc::MFD_CLOEXEC) };
        if file < 0 {
            return false;
        }
        // SAFETY: the file is open and belongs to nobody else.
        let mut file = unsafe { File::from_raw_fd(file) };
        // The other side reads it as a text of C.
        let text = [map.as_bytes(), &[0]].concat();
        let Ok(size) = u32::try_from(text.len()) else { return false };
        if file.write_all(&text).is_err() {
            return false;
        }
        self.keyboard.keymap(XKB, file.as_fd(), size);
        self.wait(LEARNS);
        true
    }

    fn tap(&mut self, code: u32, held: u32) {
        const TIME: u32 = 0;

        self.keyboard.modifiers(held, 0, 0, 0);
        self.keyboard.key(TIME, code, 1);
        self.keyboard.key(TIME, code, 0);
        self.keyboard.modifiers(0, 0, 0, 0);
        self.wait(BETWEEN);
    }

    fn press(&mut self, keys: &Shortcut) {
        const USUAL: &str = "xkb_keymap {
xkb_keycodes { include \"evdev+aliases(qwerty)\" };
xkb_types { include \"complete\" };
xkb_compat { include \"complete\" };
xkb_symbols { include \"pc+us+inet(evdev)\" };
};";
        let held = [(keys.shift, 1_u32), (keys.control, 4), (keys.option, 8), (keys.command, 64)];
        let held = held.iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum();
        if self.learn(USUAL) {
            self.tap(keys.key.linux.into(), held);
        }
        self.wait(LEARNS);
    }

    fn write(&mut self, text: &str) {
        const SHIFT: u32 = 1;

        for (letters, keys) in lessons(text, MOST_KEYS) {
            if !self.learn(&keymap(&letters)) {
                return;
            }
            for key in keys {
                match key {
                    Key::Letter(index) => self.tap(FIRST_OWN + index as u32, 0),
                    Key::Line => self.tap(OWN_RETURN, SHIFT),
                }
            }
        }
        // Programs read the last ones before the keyboard is gone.
        self.wait(LEARNS);
    }
}

impl Drop for Virtual {
    fn drop(&mut self) {
        self.keyboard.destroy();
        let _ = self.connection.flush();
    }
}

/// A keymap has room for 247, and one of them begins a new line.
const MOST_KEYS: usize = 240;
const OWN_RETURN: u32 = 1;
const FIRST_OWN: u32 = 2;

/// What to press for a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// The letter at this place in the list.
    Letter(usize),
    /// Return alone would send the message in many programs, so this is with Shift.
    Line,
}

/// Cuts a text into parts with no more than `most` different letters, which the keys have to learn
/// before each of them.
pub fn lessons(text: &str, most: usize) -> Vec<(Vec<char>, Vec<Key>)> {
    let mut all: Vec<(Vec<char>, Vec<Key>)> = Vec::new();
    for letter in text.chars().filter(|letter| *letter != '\r') {
        if all.is_empty() {
            all.push(<_>::default());
        }
        let Some((letters, keys)) = all.last_mut() else { break };
        if letter == '\n' {
            keys.push(Key::Line);
        } else if let Some(at) = letters.iter().position(|known| *known == letter) {
            keys.push(Key::Letter(at));
        } else if letters.len() < most {
            letters.push(letter);
            keys.push(Key::Letter(letters.len() - 1));
        } else {
            all.push((vec![letter], vec![Key::Letter(0)]));
        }
    }
    all
}

fn keymap(letters: &[char]) -> String {
    /// The codes of the kernel begin later in keymaps.
    const FIRST: u32 = 8;

    let (mut codes, mut symbols) = (String::new(), String::new());
    let all = letters.iter().map(|letter| format!("0x{:x}", symbol_of(*letter)));
    for (code, symbol) in (OWN_RETURN..).zip(std::iter::once("Return".to_owned()).chain(all)) {
        codes.push_str(&format!("<K{code}> = {};\n", code + FIRST));
        symbols.push_str(&format!("key <K{code}> {{ [ {symbol} ] }};\n"));
    }
    format!(
        "xkb_keymap {{\nxkb_keycodes \"nimbtray\" {{\nminimum = 8;\nmaximum = 255;\n{codes}}};\n\
         xkb_types \"nimbtray\" {{ include \"complete\" }};\n\
         xkb_compat \"nimbtray\" {{ include \"complete\" }};\n\
         xkb_symbols \"nimbtray\" {{\n{symbols}}};\n}};\n"
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_where_the_keys_end() {
        use Key::{Letter, Line};

        assert_eq!(
            lessons("aba\nc", 3),
            [(vec!['a', 'b', 'c'], vec![Letter(0), Letter(1), Letter(0), Line, Letter(2)])]
        );
        assert_eq!(
            lessons("abca", 2),
            [
                (vec!['a', 'b'], vec![Letter(0), Letter(1)]),
                (vec!['c', 'a'], vec![Letter(0), Letter(1)]),
            ]
        );
        assert!(lessons("", 2).is_empty());
    }

    #[test]
    fn letters_have_the_numbers_of_x11() {
        assert_eq!(symbol_of('a'), 0x61);
        assert_eq!(symbol_of('é'), 0xE9);
        assert_eq!(symbol_of('я'), 0x0100_044F);
        assert_eq!(symbol_of('😀'), 0x0101_F600);
    }

    #[test]
    fn a_keymap_has_every_letter() {
        let map = keymap(&['a', 'я']);
        assert!(map.contains("<K1> = 9;\n<K2> = 10;\n<K3> = 11;"), "{map}");
        assert!(map.contains("key <K1> { [ Return ] };"), "{map}");
        assert!(map.contains("key <K3> { [ 0x100044f ] };"), "{map}");
    }

    #[test]
    fn keys_are_pressed_in_their_order() {
        assert_eq!(codes(&"ctrl+shift+V".parse().unwrap()), [CONTROL, SHIFT, 47]);
        assert_eq!(codes(&"cmd+.".parse().unwrap()), [COMMAND, 52]);
    }
}
