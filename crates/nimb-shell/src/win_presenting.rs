//! Sees what is pressed in other applications. The system reports it beside the ordinary way, so no
//! application waits for this one.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    sync::{
        Once,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use nimb_core::presenting::{Button, Held, HoldKey, Named, Pressed, Stroke};
use slint::{Timer, TimerMode};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Globalization::{NormalizationC, NormalizeString},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Accessibility::{CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2},
            Input::{
                GetRawInputData, HRAWINPUT,
                KeyboardAndMouse::{
                    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, HKL, MAPVK_VK_TO_CHAR,
                    MapVirtualKeyExW, ToUnicodeEx, VIRTUAL_KEY, VK_APPS, VK_BACK, VK_CAPITAL,
                    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F24, VK_HOME,
                    VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
                    VK_NEXT, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT,
                    VK_RWIN, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_TAB, VK_UP,
                },
                RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RAWKEYBOARD, RAWMOUSE, RID_INPUT,
                RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
                RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, GetWindowRect,
                GetWindowThreadProcessId, HWND_MESSAGE, RI_KEY_BREAK, RI_KEY_E0,
                RI_MOUSE_BUTTON_1_DOWN, RI_MOUSE_BUTTON_1_UP, RI_MOUSE_BUTTON_2_DOWN,
                RI_MOUSE_BUTTON_2_UP, RI_MOUSE_BUTTON_3_DOWN, RI_MOUSE_BUTTON_3_UP,
                RegisterClassExW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WNDCLASSEXW,
            },
        },
    },
    core::{Interface, PCWSTR, w},
};

use crate::Input;

const CLASS: PCWSTR = w!("NimbTrayInput");
/// The page of ordinary devices, and the mouse and the keyboard on it.
const DEVICES: (u16, [u16; 2]) = (1, [2, 6]);
/// The right one of both. The system tells the others apart by a bit.
const RIGHT_SHIFT: u16 = 0x36;
/// Some keys arrive as two, and the first one means nothing.
const NO_KEY: u16 = 0xff;
/// Leaves the keyboard of other applications as it is.
const LOOK_ONLY: u32 = 4;

/// The keyboard goes to another field a moment after the click that has caused it. A page in a
/// browser takes longer.
const FIRST_LOOK: Duration = Duration::from_millis(120);
const SECOND_LOOK: Duration = Duration::from_millis(700);
/// Nothing tells when a field for a password is left. Only while there is one.
const SECRET_LOOK: Duration = Duration::from_millis(400);
/// An application that does not answer.
const WAIT: u32 = 500;
/// Nobody wants to see a key so late.
const LATE: Duration = Duration::from_secs(1);

thread_local! {
    /// The window gets its messages on this thread, without a word about whose it is.
    static WATCHER: RefCell<Option<Rc<Watcher>>> = const { RefCell::new(None) };
}

struct Watcher {
    on_input: Rc<dyn Fn(Input)>,
    hold: HoldKey,
    down: RefCell<HashSet<u16>>,
    /// The first half of a letter with an accent.
    accent: Cell<Option<char>>,
    follows: Cell<bool>,
    asks: Sender<Ask>,
    looks: [Timer; 2],
    lasts: Timer,
}

pub struct InputWatch {
    window: HWND,
}

impl InputWatch {
    pub fn new(hold: HoldKey, on_input: Rc<dyn Fn(Input)>) -> Option<Self> {
        let window = new_window()?;
        // Dropped if something fails.
        let watch = Self { window };
        register(Some(window)).ok()?;
        let (asks, asked) = channel();
        thread::Builder::new()
            .name("passwords".into())
            .spawn(move || look_for_secrets(&asked))
            .ok()?;
        let watcher = Watcher {
            on_input,
            hold,
            down: RefCell::default(),
            accent: Cell::default(),
            follows: Cell::default(),
            asks,
            looks: Default::default(),
            lasts: Timer::default(),
        };
        watcher.look_soon();
        WATCHER.set(Some(Rc::new(watcher)));
        Some(watch)
    }

    pub fn follow(&self, on: bool) {
        WATCHER.with_borrow(|watcher| {
            if let Some(watcher) = watcher {
                watcher.follows.set(on);
            }
        });
    }

    #[allow(clippy::unused_self, reason = "other systems can take it away")]
    pub fn works(&self) -> bool {
        true
    }
}

impl Drop for InputWatch {
    fn drop(&mut self) {
        WATCHER.set(None);
        // Nothing arrives without the window either.
        let _ = register(None);
        // SAFETY: the window was created by this thread and is destroyed once.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

fn register(window: Option<HWND>) -> windows::core::Result<()> {
    let device = |usage| RAWINPUTDEVICE {
        usUsagePage: DEVICES.0,
        usUsage: usage,
        dwFlags: if window.is_some() { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: window.unwrap_or_default(),
    };
    // SAFETY: the size is the one of the structure.
    unsafe { RegisterRawInputDevices(&DEVICES.1.map(device), size_of::<RAWINPUTDEVICE>() as u32) }
}

fn new_window() -> Option<HWND> {
    static REGISTERED: Once = Once::new();
    // SAFETY: without a name it is the program itself.
    let module: HINSTANCE = unsafe { GetModuleHandleW(PCWSTR::null()) }.ok()?.into();
    REGISTERED.call_once(|| {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module,
            lpszClassName: CLASS,
            ..<_>::default()
        };
        // SAFETY: everything in the structure lives as long as the program.
        unsafe { RegisterClassExW(&raw const class) };
    });
    // SAFETY: the class exists, and nobody sees a window with this parent.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module),
            None,
        )
    }
    .ok()
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    if message == WM_INPUT
        // Cloned first, because the action may drop the watch.
        && let Some(watcher) = WATCHER.with_borrow(Clone::clone)
        && let Some(input) = read(HRAWINPUT(second.0 as *mut _))
    {
        // SAFETY: the type says which part of the union is there.
        unsafe {
            if input.header.dwType == RIM_TYPEKEYBOARD.0 {
                watcher.key(&input.data.keyboard);
            } else if input.header.dwType == RIM_TYPEMOUSE.0 {
                watcher.mouse(&input.data.mouse);
            }
        }
    }
    // SAFETY: these are the arguments of the system.
    unsafe { DefWindowProcW(window, message, first, second) }
}

fn read(input: HRAWINPUT) -> Option<RAWINPUT> {
    let mut result = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: the pointers are valid, and the size is the one of the structure.
    let read = unsafe {
        GetRawInputData(
            input,
            RID_INPUT,
            Some((&raw mut result).cast()),
            &raw mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    (read != u32::MAX && read > 0).then_some(result)
}

/// Both sides of the keys that change others.
fn sided(key: &RAWKEYBOARD) -> u16 {
    let right = u32::from(key.Flags) & RI_KEY_E0 != 0;
    let side = |left: VIRTUAL_KEY, other: VIRTUAL_KEY, right| if right { other.0 } else { left.0 };
    match VIRTUAL_KEY(key.VKey) {
        VK_CONTROL => side(VK_LCONTROL, VK_RCONTROL, right),
        VK_MENU => side(VK_LMENU, VK_RMENU, right),
        VK_SHIFT => side(VK_LSHIFT, VK_RSHIFT, key.MakeCode == RIGHT_SHIFT),
        VIRTUAL_KEY(other) => other,
    }
}

fn holds_others(key: u16) -> bool {
    [VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN]
        .contains(&VIRTUAL_KEY(key))
}

fn key_of(hold: HoldKey) -> Option<VIRTUAL_KEY> {
    Some(match hold {
        HoldKey::RightOption => VK_RMENU,
        HoldKey::RightCommand => VK_RWIN,
        HoldKey::RightControl => VK_RCONTROL,
        HoldKey::RightShift => VK_RSHIFT,
        HoldKey::LeftOption => VK_LMENU,
        HoldKey::LeftCommand => VK_LWIN,
        HoldKey::LeftControl => VK_LCONTROL,
        HoldKey::LeftShift => VK_LSHIFT,
        // The keyboard keeps it to itself.
        HoldKey::Fn | HoldKey::Nothing => return None,
    })
}

fn named(key: u16) -> Option<Named> {
    Some(match VIRTUAL_KEY(key) {
        VK_RETURN => Named::Return,
        VK_TAB => Named::Tab,
        VK_SPACE => Named::Space,
        VK_BACK => Named::Backspace,
        VK_DELETE => Named::Delete,
        VK_ESCAPE => Named::Escape,
        VK_LEFT => Named::Left,
        VK_RIGHT => Named::Right,
        VK_UP => Named::Up,
        VK_DOWN => Named::Down,
        VK_HOME => Named::Home,
        VK_END => Named::End,
        VK_PRIOR => Named::PageUp,
        VK_NEXT => Named::PageDown,
        VK_CAPITAL => Named::CapsLock,
        VK_INSERT => Named::Insert,
        VK_SNAPSHOT => Named::PrintScreen,
        VK_APPS => Named::Menu,
        VIRTUAL_KEY(key @ 0x70..=0x87) => Named::Function((key - VK_F1.0) as u8 + 1),
        _ => return None,
    })
}

const _: () = assert!(VK_F1.0 == 0x70 && VK_F24.0 == 0x87);

impl Watcher {
    fn key(&self, key: &RAWKEYBOARD) {
        if key.VKey == NO_KEY {
            return;
        }
        let (code, up) = (sided(key), u32::from(key.Flags) & RI_KEY_BREAK != 0);
        if holds_others(code) {
            let changed = if up {
                self.down.borrow_mut().remove(&code)
            } else {
                self.down.borrow_mut().insert(code)
            };
            if changed {
                if key_of(self.hold).is_some_and(|hold| hold.0 == code) {
                    (self.on_input)(Input::Hold(!up));
                }
                (self.on_input)(Input::Held(self.held()));
            }
            return;
        }
        if up {
            return;
        }
        self.forget_missed();
        if let Some(stroke) = self.stroke(code, key.MakeCode) {
            // Whether it belongs to a password is another application's to know.
            let _ = self.asks.send(Ask::Stroke(stroke, Instant::now()));
        }
    }

    /// The end of a key is not seen if it was let go on a screen of the system.
    fn forget_missed(&self) {
        // SAFETY: the function reads the state of a key.
        self.down.borrow_mut().retain(|key| unsafe { GetAsyncKeyState((*key).into()) } < 0);
    }

    fn held(&self) -> Held {
        let down = self.down.borrow();
        let any = |keys: [VIRTUAL_KEY; 2]| keys.iter().any(|key| down.contains(&key.0));
        Held {
            control: any([VK_LCONTROL, VK_RCONTROL]),
            option: any([VK_LMENU, VK_RMENU]),
            shift: any([VK_LSHIFT, VK_RSHIFT]),
            command: any([VK_LWIN, VK_RWIN]),
        }
    }

    fn stroke(&self, code: u16, scan: u16) -> Option<Stroke> {
        let mut held = self.held();
        let named = named(code);
        if let Some(named) = named {
            let accent = self.accent.take().filter(|_| named == Named::Space);
            let key = match accent {
                Some(accent) => Pressed::Letter { text: accent.to_string(), letter: String::new() },
                None => Pressed::Named(named),
            };
            return Some(Stroke { held, key });
        }
        // SAFETY: both functions accept any window, also none.
        let layout =
            unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) };
        let (mut text, is_accent) = written(code, scan, held, layout);
        // The right Alt of many keyboards counts as both, and writes letters.
        if held.control && held.option && !text.is_empty() && !held.command {
            (held.control, held.option) = (false, false);
        }
        if is_accent {
            self.accent.set(text.chars().next());
            text.clear();
        } else if let Some(accent) = self.accent.take() {
            text = with_accent(&text, accent);
        }
        let letter = letter(code, layout);
        if text.is_empty() && letter.is_empty() {
            return None;
        }
        Some(Stroke { held, key: Pressed::Letter { text, letter } })
    }

    fn mouse(&self, mouse: &RAWMOUSE) {
        const BUTTONS: [(u32, u32, Button); 3] = [
            (RI_MOUSE_BUTTON_1_DOWN, RI_MOUSE_BUTTON_1_UP, Button::Left),
            (RI_MOUSE_BUTTON_2_DOWN, RI_MOUSE_BUTTON_2_UP, Button::Right),
            (RI_MOUSE_BUTTON_3_DOWN, RI_MOUSE_BUTTON_3_UP, Button::Other),
        ];
        // SAFETY: every part of the union is a number, and any number is valid.
        let flags = u32::from(unsafe { mouse.Anonymous.Anonymous.usButtonFlags });
        if self.follows.get() && (mouse.lLastX != 0 || mouse.lLastY != 0) {
            (self.on_input)(Input::Moved);
        }
        for (down, up, button) in BUTTONS {
            if flags & down != 0 {
                (self.on_input)(Input::Down(button));
                self.look_soon();
            }
            if flags & up != 0 {
                (self.on_input)(Input::Up(button));
            }
        }
    }

    /// The keyboard may go somewhere else now.
    fn look_soon(&self) {
        for (timer, wait) in self.looks.iter().zip([FIRST_LOOK, SECOND_LOOK]) {
            let asks = self.asks.clone();
            timer.start(TimerMode::SingleShot, wait, move || {
                let _ = asks.send(Ask::Look);
            });
        }
    }

    fn answer(&self, answer: Answer) {
        match answer {
            Answer::Stroke(stroke) => (self.on_input)(Input::Stroke(stroke)),
            Answer::Secret(secret) => {
                if secret {
                    let asks = self.asks.clone();
                    self.lasts.start(TimerMode::Repeated, SECRET_LOOK, move || {
                        let _ = asks.send(Ask::Look);
                    });
                } else {
                    self.lasts.stop();
                }
                (self.on_input)(Input::Secret(secret));
            }
        }
    }
}

/// What a key writes, and whether that is only the first half of a letter.
fn written(code: u16, scan: u16, held: Held, layout: HKL) -> (String, bool) {
    let mut state = [0; 256];
    let mut set = |key: VIRTUAL_KEY, value: u8| state[usize::from(key.0)] = value;
    if held.shift {
        set(VK_SHIFT, 0x80);
    }
    if held.control && held.option {
        set(VK_CONTROL, 0x80);
        set(VK_MENU, 0x80);
    }
    // SAFETY: the function reads the state of a key.
    if unsafe { GetKeyState(VK_CAPITAL.0.into()) } & 1 != 0 {
        set(VK_CAPITAL, 1);
    }
    let mut text = [0; 8];
    // SAFETY: the slices are as long as they say.
    let length = unsafe {
        ToUnicodeEx(code.into(), scan.into(), &state, &mut text, LOOK_ONLY, Some(layout))
    };
    let count = (length.unsigned_abs() as usize).min(text.len());
    let text = String::from_utf16_lossy(&text[..count]);
    let text = if text.chars().any(char::is_control) { String::new() } else { text };
    (text, length < 0)
}

/// The letter that shortcuts know a key by. It is a Latin one in every layout.
fn letter(code: u16, layout: HKL) -> String {
    if let Some(letter) = u8::try_from(code).ok().filter(u8::is_ascii_alphanumeric) {
        // The codes of the small letters belong to other keys.
        if !letter.is_ascii_lowercase() {
            return char::from(letter).to_string();
        }
    }
    // SAFETY: the function has no requirements.
    let letter = unsafe { MapVirtualKeyExW(code.into(), MAPVK_VK_TO_CHAR, Some(layout)) };
    let letter = char::from_u32(letter & 0xffff).filter(|letter| !letter.is_control());
    letter.map(String::from).unwrap_or_default()
}

fn with_accent(text: &str, accent: char) -> String {
    let above = match accent {
        '`' => '\u{300}',
        '´' | '\'' => '\u{301}',
        '^' => '\u{302}',
        '~' => '\u{303}',
        '¯' => '\u{304}',
        '˘' => '\u{306}',
        '˙' => '\u{307}',
        '¨' | '"' => '\u{308}',
        '°' => '\u{30a}',
        '˝' => '\u{30b}',
        'ˇ' => '\u{30c}',
        '¸' => '\u{327}',
        '˛' => '\u{328}',
        _ => return format!("{accent}{text}"),
    };
    let apart: Vec<u16> = format!("{text}{above}").encode_utf16().collect();
    let mut together = [0; 16];
    // SAFETY: the slices are as long as they say.
    let length = unsafe { NormalizeString(NormalizationC, &apart, Some(&mut together)) };
    let together = usize::try_from(length).ok().and_then(|length| together.get(..length));
    let together = together.map(String::from_utf16_lossy).unwrap_or_default();
    // Not every letter has every accent.
    if together.chars().count() == 1 { together } else { format!("{accent}{text}") }
}

enum Ask {
    Look,
    Stroke(Stroke, Instant),
}

#[derive(Debug)]
enum Answer {
    Stroke(Stroke),
    Secret(bool),
}

/// Asks other applications whether a password is being typed, and lets a key through only if not.
/// They may take their time, so this has a thread of its own. It ends with the watch.
fn look_for_secrets(asked: &Receiver<Ask>) {
    // SAFETY: the thread is a new one, and it ends with the program at the latest.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let automation = automation();
    let mut before = false;
    while let Ok(ask) = asked.recv() {
        // Nobody knows, so nobody sees it.
        let secret = automation.as_ref().and_then(is_secret).unwrap_or(true);
        if secret != before {
            tell(Answer::Secret(secret));
        }
        if let Ask::Stroke(stroke, since) = ask {
            let Held { control, option, command, .. } = stroke.held;
            // The field may have changed since the key went down.
            let hidden = (secret || before) && !control && !option && !command;
            if !hidden && since.elapsed() < LATE {
                tell(Answer::Stroke(stroke));
            }
        }
        before = secret;
    }
}

fn automation() -> Option<IUIAutomation> {
    // SAFETY: COM is ready on this thread.
    let automation: IUIAutomation = unsafe {
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
            .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
    }
    .ok()?;
    if let Ok(newer) = automation.cast::<IUIAutomation2>() {
        // SAFETY: the object is a living one.
        unsafe {
            let _ = newer.SetConnectionTimeout(WAIT);
            let _ = newer.SetTransactionTimeout(WAIT);
        }
    }
    Some(automation)
}

fn is_secret(automation: &IUIAutomation) -> Option<bool> {
    // SAFETY: both objects are living ones.
    unsafe { automation.GetFocusedElement().ok()?.CurrentIsPassword().ok().map(Into::into) }
}

fn tell(answer: Answer) {
    // Fails only at the end of the program.
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(watcher) = WATCHER.with_borrow(Clone::clone) {
            watcher.answer(answer);
        }
    });
}

/// The middle of the window that has the keyboard, in pixels of the whole desktop.
pub fn front_place() -> Option<(i32, i32)> {
    let mut place = RECT::default();
    // SAFETY: the function accepts any window, and the pointer is valid.
    unsafe { GetWindowRect(GetForegroundWindow(), &raw mut place) }.ok()?;
    Some(((place.left + place.right) / 2, (place.top + place.bottom) / 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_accent_and_a_letter_become_one() {
        assert_eq!(with_accent("e", '´'), "é");
        assert_eq!(with_accent("N", '~'), "Ñ");
        assert_eq!(with_accent("k", '^'), "^k");
        assert_eq!(with_accent("a", '!'), "!a");
    }

    #[test]
    fn keys_have_names() {
        assert_eq!(named(VK_F1.0 + 4), Some(Named::Function(5)));
        assert_eq!(named(VK_RETURN.0), Some(Named::Return));
        assert_eq!(named(0x41), None);
        assert_eq!(letter(0x41, HKL::default()), "A");
    }

    #[test]
    fn both_sides_are_told_apart() {
        let key = |code: VIRTUAL_KEY, scan, flags: u32| {
            sided(&RAWKEYBOARD {
                VKey: code.0,
                MakeCode: scan,
                Flags: flags as u16,
                ..Default::default()
            })
        };
        assert_eq!(key(VK_CONTROL, 0x1d, 0), VK_LCONTROL.0);
        assert_eq!(key(VK_CONTROL, 0x1d, RI_KEY_E0), VK_RCONTROL.0);
        assert_eq!(key(VK_SHIFT, RIGHT_SHIFT, 0), VK_RSHIFT.0);
        assert!(holds_others(key(VK_MENU, 0x38, RI_KEY_E0)));
    }
}
