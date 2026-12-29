//! Which window has the keyboard.

use std::{cell::RefCell, mem};

use slint::winit_030::winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GWL_EXSTYLE, GWLP_WNDPROC, GetForegroundWindow,
        GetWindowLongPtrW, IsWindowVisible, MA_NOACTIVATE, STYLESTRUCT, SetForegroundWindow,
        SetWindowLongPtrW, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_STYLECHANGING, WNDPROC,
        WS_EX_NOACTIVATE,
    },
};

thread_local! {
    /// Which procedure each window had before. Only a few windows get the one below. The helpers
    /// of the system for this are missing in the library that a program without a manifest gets.
    static BEFORE: RefCell<Vec<(HWND, WNDPROC)>> = const { RefCell::new(Vec::new()) };
}

pub fn handle(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// The window can be pressed, but it never gets the keyboard by that.
pub fn keep_inactive(window: &Window) {
    let Some(window) = handle(window) else { return };
    if BEFORE.with_borrow(|before| before.iter().any(|(known, _)| *known == window)) {
        return;
    }
    // SAFETY: the handle belongs to a living window of this thread, and the number that the system
    // gives is its procedure or stands for it. The new one has the right signature and stays as
    // long as the program. It finds the old one, because no message arrives between these lines.
    unsafe {
        let own = procedure as *const () as isize;
        let before = SetWindowLongPtrW(window, GWLP_WNDPROC, own);
        if before == 0 {
            return;
        }
        let before = mem::transmute::<isize, WNDPROC>(before);
        BEFORE.with_borrow_mut(|all| all.push((window, before)));
        // The procedure adds what is missing.
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        SetWindowLongPtrW(window, GWL_EXSTYLE, style);
    }
}

/// The window backend writes the whole style anew whenever a part of it changes, so this one is
/// added each time.
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    let before = BEFORE.try_with(|before| {
        let mut before = before.borrow_mut();
        let place = before.iter().position(|(known, _)| *known == window)?;
        // It is the last message of a window, and the system may use its number again.
        Some(if message == WM_NCDESTROY { before.swap_remove(place).1 } else { before[place].1 })
    });
    let Ok(Some(before)) = before else {
        // SAFETY: these are the arguments of the system.
        return unsafe { DefWindowProcW(window, message, first, second) };
    };
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // The system passes a negative number here.
        WM_STYLECHANGING if first.0 as i32 == GWL_EXSTYLE.0 => {
            let style = second.0 as *mut STYLESTRUCT;
            // SAFETY: with this message the system passes a structure that may be changed.
            unsafe { (*style).styleNew |= WS_EX_NOACTIVATE.0 };
        }
        _ => {}
    }
    // SAFETY: these are the arguments of the system, and the procedure was the one of this window.
    unsafe { CallWindowProcW(before, window, message, first, second) }
}

/// Gives the keyboard to a window that can be seen. The window backend presses Alt for that, and
/// Alt opens the menu of a window. So this asks for it first, which is enough right after a press
/// on something of this program.
pub fn come_forward(window: &Window) {
    let Some(own) = handle(window) else { return };
    // SAFETY: the handle belongs to a living window of this thread.
    let is_there = unsafe {
        IsWindowVisible(own).as_bool()
            && SetForegroundWindow(own).as_bool()
            && GetForegroundWindow() == own
    };
    if !is_there {
        window.focus_window();
    }
}
