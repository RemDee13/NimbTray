//! Draws around the pointer in front of every application.

use std::{cell::RefCell, sync::Once};

use nimb_core::presenting::{Area, Canvas, Mark, bounds, changed, paint};
use windows::{
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
            HBITMAP, HDC, HGDIOBJ, SelectObject,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_TOPMOST, RegisterClassExW,
            SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
            ShowWindow, ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect,
            WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{PCWSTR, w},
};

use crate::Screen;

const CLASS: PCWSTR = w!("NimbTrayMarks");
/// The picture grows in steps, so that a trail does not need a new one every time.
const STEP: usize = 128;

/// A transparent window that is as large as what it shows. Presses go through it.
pub struct Overlay {
    window: HWND,
    shown: RefCell<Option<Shown>>,
}

struct Shown {
    picture: Picture,
    screen: Screen,
    frame: Area,
    marks: Vec<Mark>,
}

impl Overlay {
    pub fn new() -> Option<Self> {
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
        let style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // SAFETY: the class exists, and the name may be missing.
        let window = unsafe {
            CreateWindowExW(
                style,
                CLASS,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module),
                None,
            )
        }
        .ok()?;
        Some(Self { window, shown: RefCell::default() })
    }

    pub fn draw(&self, screen: &Screen, marks: &[Mark]) {
        if marks.is_empty() {
            return self.hide();
        }
        let pixels = |length: f64| (length * screen.scale).round() as usize;
        let size = (pixels(screen.width), pixels(screen.height));
        let frame = bounds(marks, screen.scale, size);
        if frame.is_empty() {
            return self.hide();
        }
        let mut shown = self.shown.borrow_mut();
        let before = shown.take();
        let is_new = before.is_none();
        let same = before.as_ref().is_some_and(|it| it.frame == frame && it.screen == *screen);
        let needed = (frame.right - frame.left, frame.bottom - frame.top);
        let (picture, dirty) = match before {
            Some(before) if same => {
                let dirty = changed(&before.marks, marks, screen.scale, size);
                (before.picture, dirty)
            }
            Some(before) if before.picture.holds(needed) => (before.picture, frame),
            _ => match Picture::new(needed) {
                Some(picture) => (picture, frame),
                None => return,
            },
        };
        let mut picture = picture;
        let width = picture.size.0;
        let mut canvas =
            Canvas { pixels: picture.pixels(), width, left: frame.left, top: frame.top };
        paint(marks, screen.scale, dirty, &mut canvas);
        self.update(&picture, screen, frame, dirty);
        if is_new {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            // SAFETY: the window belongs to this thread.
            let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
        }
        *shown = Some(Shown { picture, screen: *screen, frame, marks: marks.to_vec() });
    }

    fn update(&self, picture: &Picture, screen: &Screen, frame: Area, dirty: Area) {
        let along = |origin: f64, place: usize| origin.round() as i32 + place as i32;
        let place =
            POINT { x: along(screen.origin.0, frame.left), y: along(screen.origin.1, frame.top) };
        let size =
            SIZE { cx: (frame.right - frame.left) as i32, cy: (frame.bottom - frame.top) as i32 };
        let dirty = RECT {
            left: dirty.left as i32 - frame.left as i32,
            top: dirty.top as i32 - frame.top as i32,
            right: dirty.right as i32 - frame.left as i32,
            bottom: dirty.bottom as i32 - frame.top as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let start = POINT::default();
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC::default(),
            pptDst: &raw const place,
            psize: &raw const size,
            hdcSrc: picture.context,
            pptSrc: &raw const start,
            crKey: COLORREF(0),
            pblend: &raw const blend,
            dwFlags: ULW_ALPHA,
            prcDirty: &raw const dirty,
        };
        // SAFETY: every pointer is valid during the call, and the window is a layered one. If it
        // fails, the next picture may succeed.
        let _ = unsafe { UpdateLayeredWindowIndirect(self.window, &raw const info) };
    }

    fn hide(&self) {
        // The picture of a whole display is not kept for later.
        if self.shown.take().is_some() {
            // SAFETY: the window belongs to this thread.
            let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        // SAFETY: the window was created by this thread and is destroyed once.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    first: windows::Win32::Foundation::WPARAM,
    second: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    // SAFETY: these are the arguments of the system.
    unsafe { DefWindowProcW(window, message, first, second) }
}

/// Pixels that both the system and we can reach.
struct Picture {
    context: HDC,
    bitmap: HBITMAP,
    /// Has to be there again before the context goes.
    first: HGDIOBJ,
    bits: *mut u8,
    size: (usize, usize),
}

impl Picture {
    fn new(needed: (usize, usize)) -> Option<Self> {
        let size = (needed.0.next_multiple_of(STEP), needed.1.next_multiple_of(STEP));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.0 as i32,
                // From the top to the bottom.
                biHeight: -(size.1 as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: the pointers are valid during the call.
        let bitmap = unsafe {
            CreateDIBSection(None, &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0)
        }
        .ok()?;
        // SAFETY: the bitmap is not in use anywhere else.
        let (context, first) = unsafe {
            let context = CreateCompatibleDC(None);
            (context, SelectObject(context, bitmap.into()))
        };
        // Dropped if something is missing.
        let picture = Self { context, bitmap, first, bits: bits.cast(), size };
        (!picture.bits.is_null() && !context.is_invalid()).then_some(picture)
    }

    fn holds(&self, needed: (usize, usize)) -> bool {
        self.size.0 >= needed.0 && self.size.1 >= needed.1
    }

    fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: the system has made four bytes for each pixel. They live as long as the bitmap,
        // and after the flush it does not touch them.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.size.0 * self.size.1 * 4)
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: all of them were made here and go once, the bitmap after nobody uses it.
        unsafe {
            SelectObject(self.context, self.first);
            let _ = DeleteDC(self.context);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}
