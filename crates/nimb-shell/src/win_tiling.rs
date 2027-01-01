//! The window that the user works with, and how it gets to another place. All places are in pixels
//! of the whole desktop.

use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, time::Duration};

use nimb_core::{
    layout::Rect,
    tiling::{Stood, Target},
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HWND, LPARAM, RECT, SetLastError,
            WIN32_ERROR, WPARAM,
        },
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
            },
        },
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, FindWindowExW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GetAncestor,
            GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
            GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible,
            IsZoomed, SET_WINDOW_POS_FLAGS, SMTO_ABORTIFHUNG, SW_MAXIMIZE, SW_RESTORE,
            SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW,
            SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_NULL, WS_CAPTION,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_THICKFRAME,
        },
    },
    core::{BOOL, PCWSTR, PWSTR, w},
};

use crate::Stuck;

/// So long a program has for an answer.
const PATIENCE: Duration = Duration::from_millis(500);
/// The desktop, the task bar, the start menu and the list of open windows.
const SYSTEM: [&str; 7] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
];
/// The frame around an application of the store belongs to a program of the system.
const STORE_FRAME: &str = "ApplicationFrameWindow";

#[derive(Clone, PartialEq)]
pub struct FrontWindow(HWND);

impl FrontWindow {
    /// The one with the keyboard. While that is our panel, the next one behind it.
    pub fn find() -> Option<Self> {
        // SAFETY: plain system calls.
        let front = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
        if !front.is_invalid() && is_usual(front) {
            return Some(Self(front));
        }
        unsafe extern "system" fn found(window: HWND, first: LPARAM) -> BOOL {
            if !is_usual(window) {
                return BOOL(1);
            }
            // SAFETY: the variable below, which nobody else uses during the call.
            unsafe { *(first.0 as *mut Option<HWND>) = Some(window) };
            BOOL(0)
        }
        let mut first: Option<HWND> = None;
        // The windows come from the front to the back. Stopping early counts as an error.
        // SAFETY: the variable lives longer than the call, which does not return before the last
        // window.
        let _ = unsafe { EnumWindows(Some(found), LPARAM((&raw mut first) as isize)) };
        first.map(Self)
    }

    /// Where its program is.
    pub fn program(&self) -> Option<PathBuf> {
        let window = if class(self.0) == STORE_FRAME {
            let name = w!("Windows.UI.Core.CoreWindow");
            // SAFETY: the name is a constant.
            unsafe { FindWindowExW(Some(self.0), None, name, PCWSTR::null()) }.unwrap_or(self.0)
        } else {
            self.0
        };
        program(process(window)?)
    }

    pub fn title(&self) -> String {
        let mut text = [0; 512];
        // The system has the title of a window of another program itself, so nobody is waited for.
        // SAFETY: the buffer knows its own length.
        let length = unsafe { GetWindowTextW(self.0, &mut text) };
        String::from_utf16_lossy(&text[..usize::try_from(length).unwrap_or(0)])
    }

    pub fn stood(&self) -> Option<Stood> {
        // SAFETY: plain system calls.
        let (is_there, maximized) = unsafe { (IsWindow(Some(self.0)), IsZoomed(self.0)) };
        let frame = is_there.as_bool().then(|| self.frame())??;
        Some(Stood { frame, maximized: maximized.as_bool() })
    }

    /// What the user sees. The system adds borders that are not drawn.
    fn frame(&self) -> Option<Rect> {
        let mut seen = RECT::default();
        let size = size_of::<RECT>() as u32;
        // SAFETY: the result has the kind and the size that this attribute needs.
        unsafe {
            DwmGetWindowAttribute(self.0, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size)
        }
        .ok()?;
        Some(rect(seen))
    }

    /// Only macOS gives a window in full screen a desktop of its own, see [`Stuck::FullScreen`].
    pub fn is_full_screen(&self) -> bool {
        false
    }

    pub fn leave_full_screen(&self) -> bool {
        false
    }

    pub fn put(&self, target: &Target) -> Result<Rect, Stuck> {
        self.ask()?;
        if self.covers_display() {
            return Err(Stuck::FullScreen);
        }
        // SAFETY: a plain system call.
        if unsafe { IsZoomed(self.0) }.as_bool() {
            // SAFETY: as above.
            let _ = unsafe { ShowWindow(self.0, SW_RESTORE) };
        }
        let before = self.frame().ok_or(Stuck::Refused)?;
        // A window without a border to pull has one size. The system would change it all the same.
        let keeps_size = !self.has_style(WS_THICKFRAME);
        let mut wanted = target.frame;
        // Another display can have another scale, and then the program changes the size and the
        // borders once it is there.
        for _ in 0..2 {
            if keeps_size {
                let now = self.frame().ok_or(Stuck::Refused)?;
                (wanted.width, wanted.height) = (now.width, now.height);
                (wanted.x, wanted.y) = target.settle((now.width, now.height));
            }
            self.set_frame(wanted, keeps_size)?;
        }
        let mut real = self.frame().ok_or(Stuck::Refused)?;
        let (x, y) = target.settle((real.width, real.height));
        if (x, y) != (real.x, real.y) {
            self.set_frame(Rect { x, y, ..real }, true)?;
            real = self.frame().ok_or(Stuck::Refused)?;
        }
        if real == before && !target.is_reached(real) { Err(Stuck::Refused) } else { Ok(real) }
    }

    pub fn put_back(&self, stood: &Stood) -> Result<Rect, Stuck> {
        self.ask()?;
        for _ in 0..2 {
            self.set_frame(stood.frame, false)?;
        }
        if stood.maximized {
            // It is on the right display by now.
            // SAFETY: a plain system call.
            let _ = unsafe { ShowWindow(self.0, SW_MAXIMIZE) };
        }
        self.frame().ok_or(Stuck::Refused)
    }

    /// `frame` is what the user should see.
    fn set_frame(&self, frame: Rect, keeps_size: bool) -> Result<(), Stuck> {
        let mut whole = RECT::default();
        // SAFETY: the result is written to a local variable.
        unsafe { GetWindowRect(self.0, &raw mut whole) }.map_err(|_| Stuck::Refused)?;
        let (whole, seen) = (rect(whole), self.frame().ok_or(Stuck::Refused)?);
        let (left, above) = (seen.x - whole.x, seen.y - whole.y);
        let (x, y) = ((frame.x - left) as i32, (frame.y - above) as i32);
        let width = (frame.width + whole.width - seen.width) as i32;
        let height = (frame.height + whole.height - seen.height) as i32;
        let mut how = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
        how |= if keeps_size { SWP_NOSIZE } else { SET_WINDOW_POS_FLAGS(0) };
        // SAFETY: a plain system call.
        unsafe { SetWindowPos(self.0, None, x, y, width, height, how) }.map_err(|error| {
            if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
                Stuck::Administrator
            } else {
                Stuck::Refused
            }
        })
    }

    /// Everything after this waits for the program, so one that stands still must not get that far.
    fn ask(&self) -> Result<(), Stuck> {
        // SAFETY: plain system calls. The message does nothing.
        unsafe {
            if IsHungAppWindow(self.0).as_bool() {
                return Err(Stuck::Refused);
            }
            SetLastError(WIN32_ERROR(0));
            let patience = PATIENCE.as_millis() as u32;
            let (none, nothing) = (WPARAM(0), LPARAM(0));
            let answer = SendMessageTimeoutW(
                self.0,
                WM_NULL,
                none,
                nothing,
                SMTO_ABORTIFHUNG,
                patience,
                None,
            );
            if answer.0 != 0 {
                return Ok(());
            }
            let denied = GetLastError() == ERROR_ACCESS_DENIED;
            Err(if denied { Stuck::Administrator } else { Stuck::Refused })
        }
    }

    /// As videos and games do. A maximized window leaves the task bar free, and has a title.
    fn covers_display(&self) -> bool {
        // SAFETY: a plain system call.
        let monitor = unsafe { MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST) };
        !self.has_style(WS_CAPTION)
            && self.frame().zip(places(monitor)).is_some_and(|(frame, (whole, _))| {
                frame.x <= whole.x
                    && frame.y <= whole.y
                    && frame.x + frame.width >= whole.x + whole.width
                    && frame.y + frame.height >= whole.y + whole.height
            })
    }

    fn has_style(&self, style: WINDOW_STYLE) -> bool {
        // SAFETY: a plain system call.
        let styles = WINDOW_STYLE(unsafe { GetWindowLongPtrW(self.0, GWL_STYLE) } as u32);
        styles.contains(style)
    }
}

/// The whole display, and the part of it that the task bar leaves free.
pub fn places(monitor: HMONITOR) -> Option<(Rect, Rect)> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..<_>::default() };
    // SAFETY: the structure tells its own size.
    unsafe { GetMonitorInfoW(monitor, &raw mut info) }
        .as_bool()
        .then(|| (rect(info.rcMonitor), rect(info.rcWork)))
}

fn rect(RECT { left, top, right, bottom }: RECT) -> Rect {
    let [x, y, right, bottom] = [left, top, right, bottom].map(f64::from);
    Rect { x, y, width: right - x, height: bottom - y }
}

/// Whether the user would call it a window.
fn is_usual(window: HWND) -> bool {
    // SAFETY: plain system calls.
    let (is_shown, more) = unsafe {
        let is_shown = IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool();
        (is_shown, WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32))
    };
    // Our settings are a window, but not the panel and the menu, which are in front of everything.
    let is_panel = || more.contains(WS_EX_TOPMOST) && process(window) == Some(std::process::id());
    is_shown
        && !more.contains(WS_EX_TOOLWINDOW)
        && !more.contains(WS_EX_NOACTIVATE)
        && !is_cloaked(window)
        && !is_panel()
        && !SYSTEM.contains(&class(window).as_str())
}

/// On another desktop, or an application of the store that sleeps.
fn is_cloaked(window: HWND) -> bool {
    let mut cloaked = 0_u32;
    let size = size_of::<u32>() as u32;
    // SAFETY: the result has the kind and the size that this attribute needs.
    let known =
        unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size) };
    known.is_ok() && cloaked != 0
}

fn class(window: HWND) -> String {
    let mut name = [0; 128];
    // SAFETY: the buffer knows its own length.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or(0)])
}

fn process(window: HWND) -> Option<u32> {
    let mut process = 0;
    // SAFETY: the number is written to a local variable.
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    (thread != 0 && process != 0).then_some(process)
}

fn program(process: u32) -> Option<PathBuf> {
    // SAFETY: a plain system call. The handle is closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok()?;
    let mut path = vec![0; 1024];
    let mut length = path.len() as u32;
    let text = PWSTR(path.as_mut_ptr());
    // SAFETY: the buffer has as much room as the call is told.
    let done =
        unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, text, &raw mut length) };
    // SAFETY: the handle belongs to this function.
    let _ = unsafe { CloseHandle(handle) };
    done.ok()?;
    Some(OsString::from_wide(path.get(..length as usize)?).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_for_the_front_window_changes_nothing() {
        // A build server may have no window at all.
        let Some(window) = FrontWindow::find() else { return };
        let stood = window.stood();
        assert!(stood.is_some_and(|stood| stood.frame.width > 0.0), "it has a place");
        assert!(!SYSTEM.contains(&class(window.0).as_str()));
        assert_eq!(window.stood(), stood);
    }
}
