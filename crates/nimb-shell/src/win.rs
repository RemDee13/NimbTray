//! What Windows offers beyond the window backend: the pointer, keys that work everywhere, and
//! typing into the application in front.

use std::{cell::RefCell, rc::Rc, time::Duration};

use nimb_core::shortcut::Shortcut;
use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, WPARAM},
        Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME},
        Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW},
        System::{
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
            SystemInformation::GetTickCount,
            Threading::{GetCurrentProcess, IDLE_PRIORITY_CLASS, SetPriorityClass},
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetLastInputInfo, HOT_KEY_MODIFIERS, INPUT, INPUT_0,
                INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
                LASTINPUTINFO, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
                RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY, VK_CONTROL, VK_LWIN,
                VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, GW_OWNER,
                GWLP_WNDPROC, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowTextLengthW,
                GetWindowThreadProcessId, HWND_MESSAGE, IsIconic, IsWindowVisible, PostMessageW,
                SW_RESTORE, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, WINDOW_EX_STYLE,
                WINDOW_STYLE, WM_CLOSE, WM_DISPLAYCHANGE, WM_HOTKEY,
            },
        },
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR, w},
};

/// The pointer, in pixels of the whole desktop.
/// What the system calls the screen on this display. It stays the same after a restart and in
/// another order, unlike the name of the display, which is only a number.
pub fn screen_id(display: &str) -> Option<String> {
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
    let mut screen = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..<_>::default() };
    let display = HSTRING::from(display);
    // SAFETY: the name ends with a zero, and the structure tells its own size.
    let found =
        unsafe { EnumDisplayDevicesW(&display, 0, &raw mut screen, EDD_GET_DEVICE_INTERFACE_NAME) };
    let id = screen.DeviceID.split(|unit| *unit == 0).next().unwrap_or_default();
    (found.as_bool() && !id.is_empty()).then(|| String::from_utf16_lossy(id))
}

pub fn pointer() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: the result is written to a local variable.
    unsafe { GetCursorPos(&raw mut point) }.ok()?;
    Some((point.x, point.y))
}

/// The number that tells one Windows from another. The functions for the version say whatever the
/// program claims to know.
pub fn build() -> Option<String> {
    let mut text = [0_u16; 32];
    let mut size = u32::try_from(size_of_val(&text)).ok()?;
    let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let (name, data) = (w!("CurrentBuildNumber"), text.as_mut_ptr().cast());
    // SAFETY: `size` is the length of the buffer, and the system writes no more than that.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(data),
            Some(&mut size),
        )
    };
    let text = text.split(|unit| *unit == 0).next().unwrap_or_default();
    (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(text))
}

/// How long nobody has touched a key or the mouse.
pub fn untouched() -> Option<Duration> {
    let mut last =
        LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..LASTINPUTINFO::default() };
    // SAFETY: the result is written to a local variable that knows its size.
    unsafe { GetLastInputInfo(&raw mut last) }.ok().ok()?;
    // SAFETY: the function takes nothing. Both clocks begin again after 49 days.
    let now = unsafe { GetTickCount() };
    Some(Duration::from_millis(now.wrapping_sub(last.dwTime).into()))
}

/// Lets everything else on the computer go first, for the rest of this process.
pub fn step_back() {
    // SAFETY: the handle always stands for this process, and needs no closing.
    let done = unsafe { SetPriorityClass(GetCurrentProcess(), IDLE_PRIORITY_CLASS) };
    if let Err(error) = done {
        nimb_core::log_error!("cannot step back: {error}");
    }
}

/// The first language that the user has chosen for windows and menus, such as `ru-RU`.
pub fn language() -> Option<String> {
    let ask = |buffer, length: &mut u32| {
        let mut count = 0;
        // SAFETY: the buffer, if there is one, has room for `length` units, and the numbers are
        // written to local variables.
        unsafe {
            GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &raw mut count, buffer, &raw mut *length)
        }
        .ok()
    };
    let mut length = 0;
    ask(None, &mut length)?;
    let mut names = vec![0; usize::try_from(length).ok()?];
    ask(Some(PWSTR(names.as_mut_ptr())), &mut length)?;
    // The others follow after a zero.
    let first = names.split(|unit| *unit == 0).next()?;
    (!first.is_empty()).then(|| String::from_utf16_lossy(first))
}

type Action = Rc<dyn Fn()>;

thread_local! {
    /// The window that hears about each key or about the displays, and what happens then.
    static ACTIONS: RefCell<Vec<(HWND, Action)>> = const { RefCell::new(Vec::new()) };
}

/// The number of the only key that a window hears about.
const ID: i32 = 1;

/// Has a window of its own without a place on the screen. The window backend passes messages on
/// to every window of this thread, but not to the thread itself.
pub struct HotKey(HWND);

impl HotKey {
    /// The system gives the same keys to nobody else, whether or not that is wanted.
    pub fn new(shortcut: &Shortcut, _alone: bool, action: Rc<dyn Fn()>) -> Option<Self> {
        // SAFETY: the class exists in every process, and the name may be missing.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .ok()?;
        // From here on the window is destroyed with this object.
        let this = Self(window);
        // SAFETY: the window belongs to this thread, and the procedure has the right signature.
        unsafe { SetWindowLongPtrW(window, GWLP_WNDPROC, procedure as *const () as isize) };
        let held = [
            (shortcut.control, MOD_CONTROL),
            (shortcut.option, MOD_ALT),
            (shortcut.shift, MOD_SHIFT),
            (shortcut.command, MOD_WIN),
        ];
        let held = held.iter().filter(|(on, _)| *on);
        let modifiers = held.fold(MOD_NOREPEAT, |all: HOT_KEY_MODIFIERS, (_, one)| all | *one);
        // SAFETY: the window belongs to this thread.
        unsafe { RegisterHotKey(Some(window), ID, modifiers, shortcut.key.windows.into()) }.ok()?;
        ACTIONS.with_borrow_mut(|known| known.push((window, action)));
        Some(this)
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        ACTIONS.with_borrow_mut(|known| known.retain(|(window, _)| *window != self.0));
        // Both fail only if there is nothing left to undo.
        // SAFETY: the window was created by this thread and is destroyed once.
        let _ = unsafe { UnregisterHotKey(Some(self.0), ID) };
        // SAFETY: the same.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Calls back when displays are added, removed or changed. The system tells this only to windows
/// that could be on one, so this one is never shown. It is needed for as long as the application
/// runs.
pub fn watch_displays(action: Rc<dyn Fn()>) {
    // SAFETY: the class exists in every process, and the name may be missing.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    };
    let Ok(window) = window else { return };
    // SAFETY: the window belongs to this thread, and the procedure has the right signature.
    unsafe { SetWindowLongPtrW(window, GWLP_WNDPROC, procedure as *const () as isize) };
    ACTIONS.with_borrow_mut(|known| known.push((window, action)));
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    if message == WM_HOTKEY || message == WM_DISPLAYCHANGE {
        // Cloned first, because the action may register other keys.
        let action = ACTIONS.with_borrow(|known| {
            known.iter().find(|(known, _)| *known == window).map(|(_, action)| action.clone())
        });
        if let Some(action) = action {
            action();
        }
        return LRESULT(0);
    }
    // SAFETY: these are the arguments of the system.
    unsafe { DefWindowProcW(window, message, first, second) }
}

fn input(key: VIRTUAL_KEY, letter: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let ki = KEYBDINPUT { wVk: key, wScan: letter, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn send(inputs: &[INPUT]) -> bool {
    // SAFETY: the size belongs to the type of the list.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

fn press(held: &[VIRTUAL_KEY], key: VIRTUAL_KEY) -> Vec<INPUT> {
    let all = || held.iter().chain([&key]);
    let down = all().map(|key| input(*key, 0, KEYBD_EVENT_FLAGS(0)));
    down.chain(all().rev().map(|key| input(*key, 0, KEYEVENTF_KEYUP))).collect()
}

/// The clipboard is not touched.
pub fn type_text(text: &str) -> bool {
    let mut inputs = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            // Return alone would send the message in many applications.
            inputs.extend(press(&[VK_SHIFT], VK_RETURN));
        }
        for letter in line.encode_utf16() {
            for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                inputs.push(input(VIRTUAL_KEY(0), letter, flags));
            }
        }
    }
    send(&inputs)
}

/// Somebody holds a key that would change the meaning of the keys that are sent now.
pub fn holds_keys() -> bool {
    // SAFETY: a plain system call. The highest bit says that the key is down.
    let is_down = |key: &VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0;
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(is_down)
}

pub fn press_keys(shortcut: &Shortcut) -> bool {
    let held = [
        (shortcut.control, VK_CONTROL),
        (shortcut.option, VK_MENU),
        (shortcut.shift, VK_SHIFT),
        (shortcut.command, VK_LWIN),
    ];
    let held: Vec<_> = held.iter().filter(|(on, _)| *on).map(|(_, key)| *key).collect();
    send(&press(&held, VIRTUAL_KEY(shortcut.key.windows)))
}

/// The number of the process whose window is in front.
pub fn front_process() -> Option<u32> {
    // SAFETY: a plain system call.
    owner(unsafe { GetForegroundWindow() })
}

/// The processes that the user can switch to.
pub fn processes_with_windows() -> Vec<u32> {
    let mut processes: Vec<_> = windows().into_iter().map(|(_, process)| process).collect();
    processes.sort_unstable();
    processes.dedup();
    processes
}

/// Brings a window of this process to the front.
pub fn bring_forward(process: u32) -> bool {
    let window = windows().into_iter().find(|(_, owner)| *owner == process);
    window.is_some_and(|(window, _)| {
        // SAFETY: plain system calls. The window may be gone by now, and then they do nothing.
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window).as_bool()
        }
    })
}

/// Closes its windows as the user would. It may ask about unsaved work, and stay.
pub fn ask_to_quit(process: u32) -> bool {
    let own = windows().into_iter().filter(|(_, owner)| *owner == process);
    let close = |(window, _): &(HWND, u32)| {
        // SAFETY: the message has no parameters.
        unsafe { PostMessageW(Some(*window), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
    };
    own.filter(close).count() > 0
}

fn owner(window: HWND) -> Option<u32> {
    let mut process = 0;
    // SAFETY: the number is written to a local variable.
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    (thread != 0 && process != 0).then_some(process)
}

/// Those that have a place in the task bar, the front one first, and their processes.
fn windows() -> Vec<(HWND, u32)> {
    unsafe extern "system" fn found(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: plain system calls.
        let shown = unsafe {
            IsWindowVisible(window).as_bool()
                && GetWindowTextLengthW(window) > 0
                // One without an owner is reported as an error.
                && GetWindow(window, GW_OWNER).is_err()
        };
        if shown && let Some(process) = owner(window) {
            // SAFETY: the list below, which nobody else uses during the call.
            unsafe { &mut *(list.0 as *mut Vec<(HWND, u32)>) }.push((window, process));
        }
        BOOL(1)
    }
    let mut list: Vec<(HWND, u32)> = Vec::new();
    // SAFETY: the list lives longer than the call, which does not return before the last window.
    let _ = unsafe { EnumWindows(Some(found), LPARAM((&raw mut list) as isize)) };
    list
}
