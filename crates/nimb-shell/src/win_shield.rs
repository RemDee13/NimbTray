//! Takes everything that is pressed and covers the displays with black.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Once,
    time::{Duration, Instant},
};

use nimb_core::cleaning::{Downs, Press};
use slint::{
    Timer, TimerMode,
    winit_030::winit::{
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::Window,
    },
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{BLACK_BRUSH, EnumDisplayMonitors, GetStockObject, HBRUSH, HDC, HMONITOR},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_SPACE, VK_XBUTTON1,
            },
            WindowsAndMessaging::{
                CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
                GetForegroundWindow, HC_ACTION, HHOOK, HWND_TOPMOST, KBDLLHOOKSTRUCT, LWA_ALPHA,
                RegisterClassExW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowPos,
                SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
                WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
                WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSKEYDOWN, WM_SYSKEYUP,
                WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{BOOL, PCWSTR, w},
};

const CLASS: PCWSTR = w!("NimbTrayShield");
/// As many key codes as there are. The buttons of the mouse are among them.
const KEYS: i32 = 255;
const FRAME: Duration = Duration::from_millis(16);

struct Taker {
    downs: RefCell<Downs>,
    on_press: Box<dyn Fn(Press)>,
}

thread_local! {
    /// The system calls the hooks on the thread that has set them, without a word about whose they
    /// are.
    static TAKER: RefCell<Option<Rc<Taker>>> = const { RefCell::new(None) };
}

pub struct Shield {
    hooks: Vec<HHOOK>,
    covers: Rc<Covers>,
    fade: Rc<Timer>,
    /// Gets the keyboard back.
    front: HWND,
}

#[derive(Default)]
struct Covers {
    windows: RefCell<Vec<HWND>>,
    black: Cell<f64>,
}

impl Shield {
    pub fn new(on_press: Box<dyn Fn(Press)>) -> Option<Self> {
        // SAFETY: the function reads the state of a key.
        let down = |key: &i32| unsafe { GetAsyncKeyState(*key) } < 0;
        let before = (1..KEYS).filter(down).map(i32::cast_unsigned).collect();
        let taker = Taker { downs: RefCell::new(Downs::new(before)), on_press };
        TAKER.set(Some(Rc::new(taker)));
        // SAFETY: the function has no requirements.
        let front = unsafe { GetForegroundWindow() };
        let mut shield =
            Self { hooks: Vec::new(), covers: Rc::default(), fade: Rc::default(), front };
        let module = module()?;
        // SAFETY: both functions have the right signature and live as long as the program.
        let (keys, mouse) = unsafe {
            (
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_arrived), Some(module), 0),
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_arrived), Some(module), 0),
            )
        };
        let complete = keys.is_ok() && mouse.is_ok();
        shield.hooks.extend([keys, mouse].into_iter().flatten());
        // Half of it would be worse than nothing. What is there goes with the shield.
        if !complete {
            return None;
        }
        shield.covers.cover();
        Some(shield)
    }

    pub fn darken(&self, black: f64, takes: Duration) {
        let (covers, start, from) = (self.covers.clone(), Instant::now(), self.covers.black.get());
        if takes.is_zero() {
            self.fade.stop();
            return covers.paint(black);
        }
        let fade = Rc::downgrade(&self.fade);
        self.fade.start(TimerMode::Repeated, FRAME, move || {
            let share = (start.elapsed().as_secs_f64() / takes.as_secs_f64()).min(1.0);
            covers.paint(from + (black - from) * share);
            if share >= 1.0
                && let Some(fade) = fade.upgrade()
            {
                fade.stop();
            }
        });
    }

    pub fn cover_displays(&self) {
        self.covers.cover();
    }

    pub fn is_touched(&self) -> bool {
        TAKER.with_borrow(|taker| {
            taker.as_ref().is_some_and(|taker| taker.downs.borrow().is_touched())
        })
    }

    /// The system does not tell when it drops a hook.
    pub fn holds(&self) -> bool {
        !super::banner::is_locked()
    }
}

impl Drop for Shield {
    fn drop(&mut self) {
        for hook in self.hooks.drain(..) {
            // SAFETY: the hook was set by this thread and is removed once.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
        TAKER.set(None);
        self.covers.remove();
        // Fails if the window is gone.
        // SAFETY: the function accepts any handle.
        let _ = unsafe { SetForegroundWindow(self.front) };
    }
}

impl Covers {
    fn cover(&self) {
        let before = self.windows.take();
        self.windows.replace(displays().iter().filter_map(new_cover).collect());
        self.paint(self.black.get());
        before.into_iter().for_each(destroy);
    }

    fn paint(&self, black: f64) {
        self.black.set(black);
        for window in &*self.windows.borrow() {
            let alpha = (black.clamp(0.0, 1.0) * 255.0).round() as u8;
            // SAFETY: the window belongs to this thread and is a layered one.
            let _ = unsafe { SetLayeredWindowAttributes(*window, COLORREF(0), alpha, LWA_ALPHA) };
        }
    }

    fn remove(&self) {
        self.windows.take().into_iter().for_each(destroy);
    }
}

fn destroy(window: HWND) {
    // SAFETY: the window was created by this thread and is destroyed once.
    let _ = unsafe { DestroyWindow(window) };
}

fn module() -> Option<HINSTANCE> {
    // SAFETY: without a name it is the program itself.
    unsafe { GetModuleHandleW(PCWSTR::null()) }.ok().map(Into::into)
}

/// The places of all displays, in pixels of the whole desktop.
fn displays() -> Vec<RECT> {
    unsafe extern "system" fn found(
        _display: HMONITOR,
        _context: HDC,
        place: *mut RECT,
        places: LPARAM,
    ) -> BOOL {
        // SAFETY: the system passes a valid place, and the list of the call below.
        unsafe { (*(places.0 as *mut Vec<RECT>)).push(*place) };
        true.into()
    }
    let mut places: Vec<RECT> = Vec::new();
    // SAFETY: the list outlives the call, and only `found` uses it.
    let _ =
        unsafe { EnumDisplayMonitors(None, None, Some(found), LPARAM(&raw mut places as isize)) };
    places
}

fn new_cover(place: &RECT) -> Option<HWND> {
    static REGISTERED: Once = Once::new();
    let module = module()?;
    REGISTERED.call_once(|| {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module,
            // SAFETY: the brush belongs to the system.
            hbrBackground: HBRUSH(unsafe { GetStockObject(BLACK_BRUSH) }.0),
            lpszClassName: CLASS,
            ..<_>::default()
        };
        // SAFETY: everything in the structure lives as long as the program.
        unsafe { RegisterClassExW(&raw const class) };
    });
    // SAFETY: the class exists, and the name may be missing.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
            PCWSTR::null(),
            WS_POPUP,
            place.left,
            place.top,
            place.right - place.left,
            place.bottom - place.top,
            None,
            None,
            Some(module),
            None,
        )
    }
    .ok()?;
    // SAFETY: the window belongs to this thread. It was hidden before, which is no error.
    unsafe {
        let _ = SetLayeredWindowAttributes(window, COLORREF(0), 0, LWA_ALPHA);
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
    }
    Some(window)
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    if message == WM_SETCURSOR {
        // SAFETY: no pointer is always valid.
        unsafe { SetCursor(None) };
        return LRESULT(1);
    }
    // SAFETY: these are the arguments of the system.
    unsafe { DefWindowProcW(window, message, first, second) }
}

/// Whether to keep the key or the button from everybody else.
fn take(key: u32, down: bool) -> bool {
    // Cloned first, because the action may drop the shield.
    let Some(taker) = TAKER.with_borrow(Clone::clone) else { return false };
    if !down {
        return taker.downs.borrow_mut().release(key);
    }
    let press = if key == VK_SPACE.0.into() { Press::Space } else { Press::Other };
    let press = taker.downs.borrow_mut().press(key, press);
    if let Some(press) = press {
        (taker.on_press)(press);
    }
    true
}

unsafe extern "system" fn key_arrived(code: i32, first: WPARAM, second: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: with this code the system passes a valid structure.
        let key = unsafe { (*(second.0 as *const KBDLLHOOKSTRUCT)).vkCode };
        let taken = match first.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => take(key, true),
            WM_KEYUP | WM_SYSKEYUP => take(key, false),
            _ => false,
        };
        if taken {
            return LRESULT(1);
        }
    }
    // SAFETY: these are the arguments of the system.
    unsafe { CallNextHookEx(None, code, first, second) }
}

unsafe extern "system" fn mouse_arrived(code: i32, first: WPARAM, second: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let button = |key: u16, down| take(key.into(), down);
        let taken = match first.0 as u32 {
            WM_LBUTTONDOWN => button(VK_LBUTTON.0, true),
            WM_LBUTTONUP => button(VK_LBUTTON.0, false),
            WM_RBUTTONDOWN => button(VK_RBUTTON.0, true),
            WM_RBUTTONUP => button(VK_RBUTTON.0, false),
            WM_MBUTTONDOWN => button(VK_MBUTTON.0, true),
            WM_MBUTTONUP => button(VK_MBUTTON.0, false),
            // The two of them are rarely held together.
            WM_XBUTTONDOWN => button(VK_XBUTTON1.0, true),
            WM_XBUTTONUP => button(VK_XBUTTON1.0, false),
            // The pointer moves, or the wheel. Nobody has pressed anything.
            _ => true,
        };
        if taken {
            return LRESULT(1);
        }
    }
    // SAFETY: these are the arguments of the system.
    unsafe { CallNextHookEx(None, code, first, second) }
}

/// Lets a window appear in front of the shield.
pub fn raise(window: &Window) {
    let Ok(handle) = window.window_handle() else { return };
    if let RawWindowHandle::Win32(handle) = handle.as_raw() {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let window = HWND(handle.hwnd.get() as *mut _);
        // SAFETY: the handle belongs to a living window of this thread.
        let _ = unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
    }
}
