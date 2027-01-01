//! Win32 clipboard access.
//!
//! The watcher is one thread that sleeps in `GetMessageW` until Windows reports a change.

use super::windows_data;
use crate::{
    Board, Content, Error, Result, Rich, RichKind, SourceApp, image,
    paste::Taken,
    privacy,
    watcher::{Access, Event, Options, Sink, text_content},
};
use nimb_core::support::Support;
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, WPARAM},
        System::{
            DataExchange::{
                AddClipboardFormatListener, CloseClipboard, CountClipboardFormats, EmptyClipboard,
                EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW, GetClipboardOwner,
                GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
                RemoveClipboardFormatListener, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::{
            Shell::{DragQueryFileW, HDROP},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, GetMessageW,
                GetWindowThreadProcessId, HWND_MESSAGE, KillTimer, MSG, PostMessageW, SetTimer,
                WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLIPBOARDUPDATE, WM_TIMER,
            },
        },
    },
    core::{HSTRING, PWSTR, w},
};

const TEXT: u32 = CF_UNICODETEXT.0 as u32;
const FILES: u32 = CF_HDROP.0 as u32;
const BITMAP: u32 = CF_DIB.0 as u32;
const HTML: &str = "HTML Format";
const RTF: &str = "Rich Text Format";
const PNG: &str = "PNG";

/// Formats from this number on have names. The ones below are fixed by Windows.
const FIRST_NAMED_FORMAT: u32 = 0xc000;
/// Asks the watcher thread to end.
const STOP: u32 = WM_APP + 1;
/// Another app may hold the clipboard open for a moment.
const OPEN_TRIES: u32 = 10;
const OPEN_PAUSE: Duration = Duration::from_millis(20);
/// Some hold it for longer. So many milliseconds later it is tried again.
const AGAIN: [u32; 3] = [300, 1000, 3000];
const AGAIN_TIMER: usize = 1;
/// Uncompressed images above this size are not read.
const MAX_BITMAP_BYTES: usize = 256 * 1024 * 1024;

pub struct Watcher {
    sink: Arc<Sink>,
    thread: JoinHandle<()>,
    /// The thread's window, as a number because handles are not `Send`.
    window: isize,
}

impl Watcher {
    pub fn start(options: Options, sink: Sink) -> Result<Self> {
        check(&options.board)?;
        let sink = Arc::new(sink);
        let (sender, receiver) = mpsc::sync_channel(1);
        let thread_sink = Arc::clone(&sink);
        let thread = thread::Builder::new().name("nimb-clipboard".into()).spawn(move || {
            let window = MessageWindow::new().and_then(|window| {
                // SAFETY: The window was just created by this thread.
                unsafe { AddClipboardFormatListener(window.0) }
                    .map_err(|_| Error::Platform("AddClipboardFormatListener"))?;
                Ok(window)
            });
            match window {
                Ok(window) => {
                    // The receiver waits for exactly this one message.
                    let _ = sender.send(Ok(window.0.0 as isize));
                    listen(&window, &options, &thread_sink);
                    // SAFETY: The window still exists and was registered above.
                    let _ = unsafe { RemoveClipboardFormatListener(window.0) };
                }
                Err(error) => {
                    let _ = sender.send(Err(error));
                }
            }
        })?;
        let window = receiver.recv().map_err(|_| Error::Platform("clipboard thread"))??;
        Ok(Self { sink, thread, window })
    }
}

impl Drop for Watcher {
    /// Does not wait for the thread: it may be waiting for another app to hand over its data.
    /// Whatever arrives after this is dropped.
    fn drop(&mut self) {
        self.sink.close();
        if !self.thread.is_finished() {
            // SAFETY: Posting is allowed from any thread. The window lives as long as the thread,
            // and no other window reacts to this message number in the unlikely race with its end.
            let _ =
                unsafe { PostMessageW(Some(HWND(self.window as _)), STOP, WPARAM(0), LPARAM(0)) };
        }
    }
}

fn listen(window: &MessageWindow, options: &Options, sink: &Sink) {
    // SAFETY: Takes no arguments and only returns a number.
    let mut seen = unsafe { GetClipboardSequenceNumber() };
    let mut message = MSG::default();
    let mut misses = 0;
    // SAFETY: `message` is valid for writing. Without a window filter all messages of this
    // thread arrive.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            STOP => return,
            kind @ (WM_CLIPBOARDUPDATE | WM_TIMER) => {
                if kind == WM_TIMER {
                    // SAFETY: The window belongs to this thread. Without the timer nothing happens.
                    let _ = unsafe { KillTimer(Some(window.0), AGAIN_TIMER) };
                } else {
                    misses = 0;
                }
                // One copy can cause several messages.
                // SAFETY: Takes no arguments and only returns a number.
                let current = unsafe { GetClipboardSequenceNumber() };
                if current == seen {
                    continue;
                }
                if let Some((content, source, number)) =
                    read(window, options, || sink.is_closed(), false)
                {
                    seen = number;
                    if let Some(content) = content
                        && content.size() <= options.max_bytes
                    {
                        sink.send(Event::Copied { content, source });
                    }
                } else if let Some(pause) = AGAIN.get(misses) {
                    misses += 1;
                    // SAFETY: The window belongs to this thread. A timer of the same number is
                    // replaced.
                    unsafe { SetTimer(Some(window.0), AGAIN_TIMER, *pause, None) };
                }
            }
            // SAFETY: The message came from `GetMessageW`.
            _ => _ = unsafe { DispatchMessageW(&message) },
        }
    }
}

type Reading = (Option<Content>, Option<SourceApp>, u32);

/// Applies the privacy rules first and touches the contents last. Nobody can change the
/// clipboard while it is open here, so the check and the contents belong together.
///
/// Returns `None` if the clipboard could not be opened, and no content if there is nothing to
/// store.
///
/// `asked` means that the user wants this very moment to be read, and then our own copies are as
/// good as others.
fn read(
    window: &MessageWindow,
    options: &Options,
    is_closed: impl Fn() -> bool,
    asked: bool,
) -> Option<Reading> {
    let clipboard = OpenedClipboard::new(window, is_closed)?;
    // SAFETY: Takes no arguments and only returns a number.
    let number = unsafe { GetClipboardSequenceNumber() };
    let nothing = Some((None, None, number));

    let formats = clipboard.formats();
    let find = |name: &str| {
        formats.iter().find(|format| format.name.eq_ignore_ascii_case(name)).map(|format| format.id)
    };
    let history = find(privacy::HISTORY_FORMAT).map(|id| {
        let bytes = clipboard.bytes(id, usize::MAX)?;
        Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
    });
    let own = |name: &str| asked && name.eq_ignore_ascii_case(privacy::OWN_COPY);
    let names = formats.iter().map(|format| format.name.as_str()).filter(|name| !own(name));
    if !privacy::may_store_formats(names, history) {
        return nothing;
    }
    let source = clipboard.source();
    if source.as_ref().is_some_and(|app| options.excluded.contains(app)) {
        return nothing;
    }

    let max_bytes = usize::try_from(options.max_bytes).unwrap_or(usize::MAX);
    let has = |id: u32| formats.iter().any(|format| format.id == id);
    let named = |name: &str| clipboard.bytes(find(name)?, max_bytes);
    let text = || {
        // UTF-16 takes up to twice the space of the text that is stored.
        let bytes = has(TEXT).then(|| clipboard.bytes(TEXT, max_bytes.saturating_mul(2)))??;
        Some(windows_data::decode_text(&bytes)).filter(|text| !text.is_empty())
    };

    // Explorer adds the file name to a copied file, and spreadsheets add a picture of the cells
    // to the text. The first match is what the user meant.
    let paths = if has(FILES) { clipboard.paths() } else { Vec::new() };
    if !paths.is_empty() && !options.files {
        return nothing;
    }
    let content = if !paths.is_empty() {
        Some(Content::Files(paths))
    } else if let Some(plain) = text() {
        let rich = [(RichKind::Html, HTML), (RichKind::Rtf, RTF)].into_iter();
        let rich = rich.filter_map(|(kind, name)| Some(Rich { kind, data: named(name)? }));
        Some(text_content(plain, rich))
    } else if !options.pictures {
        None
    } else if let Some(png) = named(PNG).filter(|png| image::dimensions(png).is_some()) {
        Some(Content::Image(png))
    } else if has(BITMAP) {
        let bitmap = clipboard.bytes(BITMAP, MAX_BITMAP_BYTES);
        // Converting takes a while. Let other apps use the clipboard meanwhile.
        drop(clipboard);
        bitmap.and_then(|bitmap| image::dib::to_png(&bitmap)).map(Content::Image)
    } else {
        None
    };
    Some((content, source, number))
}

/// Not implemented yet, so what was copied before is lost.
pub struct Kept;

impl Kept {
    pub fn replaced(self, _board: &Board) -> Self {
        self
    }
}

pub fn count(_board: &Board) -> i64 {
    // SAFETY: the function has no requirements.
    i64::from(unsafe { GetClipboardSequenceNumber() })
}

pub fn keep(_board: &Board) -> Option<Kept> {
    None
}

pub fn bring_back(_board: &Board, _kept: Kept) -> Result<bool> {
    Ok(false)
}

pub fn take(board: &Board) -> Result<Taken> {
    check(board)?;
    // SAFETY: Takes no arguments and only returns a number.
    if unsafe { CountClipboardFormats() } == 0 {
        return Ok(Taken::Nothing);
    }
    let (content, ..) = read(&MessageWindow::new()?, &Options::default(), || false, true)
        .ok_or(Error::Platform("OpenClipboard"))?;
    Ok(content.map_or(Taken::Refused, Taken::Content))
}

pub fn write(board: &Board, content: &Content) -> Result<()> {
    check(board)?;
    // Everything is prepared first, so a failure does not leave the clipboard empty.
    let mut parts: Vec<(u32, Vec<u8>)> = vec![(register(privacy::OWN_COPY)?, vec![1])];
    match content {
        Content::Text(text) => {
            parts.push((TEXT, windows_data::encode_text(&text.plain)));
            for rich in &text.rich {
                let name = match rich.kind {
                    RichKind::Html => HTML,
                    RichKind::Rtf => RTF,
                };
                parts.push((register(name)?, rich.data.clone()));
            }
        }
        Content::Image(png) => {
            // Most apps understand only bitmaps. PNG is for those that keep transparency.
            let bitmap = image::dib::from_png(png).ok_or(Error::InvalidImage)?;
            parts.push((register(PNG)?, png.clone()));
            parts.push((BITMAP, bitmap));
        }
        Content::Files(paths) => {
            if paths.is_empty() {
                return Err(Error::Empty);
            }
            let paths: Option<Vec<&str>> = paths.iter().map(|path| path.to_str()).collect();
            parts.push((FILES, windows_data::encode_paths(paths.ok_or(Error::InvalidPath)?)));
        }
    }

    // Windows wants an owner window for writing. The data stays after the window is gone.
    let window = MessageWindow::new()?;
    let clipboard =
        OpenedClipboard::new(&window, || false).ok_or(Error::Platform("OpenClipboard"))?;
    // SAFETY: The clipboard is open and belongs to this thread's window.
    unsafe { EmptyClipboard() }.map_err(|_| Error::Platform("EmptyClipboard"))?;
    parts.iter().try_for_each(|(format, bytes)| clipboard.set(*format, bytes))
}

/// There is no such permission here.
pub fn access() -> Access {
    Access::Allowed
}

pub fn request_access() {}

pub fn support() -> Support {
    Support::Full
}

fn check(board: &Board) -> Result<()> {
    match board {
        Board::System => Ok(()),
        Board::Private(_) => Err(Error::Unsupported("named clipboards on Windows")),
    }
}

/// Returns the same number for the same name in every app.
fn register(name: &str) -> Result<u32> {
    // SAFETY: The string is valid and zero-terminated for the whole call.
    match unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) } {
        0 => Err(Error::Platform("RegisterClipboardFormatW")),
        id => Ok(id),
    }
}

/// An invisible window that only receives messages. Must stay on the thread that created it.
struct MessageWindow(HWND);

impl MessageWindow {
    fn new() -> Result<Self> {
        // SAFETY: `STATIC` is a window class of the system and needs no further data.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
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
        };
        window.map(Self).map_err(|_| Error::Platform("CreateWindowExW"))
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        // SAFETY: `HWND` is not `Send`, so this is the thread that created the window.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

struct Format {
    id: u32,
    /// Empty for the formats that are fixed by Windows.
    name: String,
}

/// Keeps the clipboard open until dropped.
struct OpenedClipboard;

impl OpenedClipboard {
    fn new(window: &MessageWindow, give_up: impl Fn() -> bool) -> Option<Self> {
        for attempt in 0..OPEN_TRIES {
            if attempt > 0 {
                thread::sleep(OPEN_PAUSE);
            }
            if give_up() {
                return None;
            }
            // SAFETY: The window exists and belongs to this thread.
            if unsafe { OpenClipboard(Some(window.0)) }.is_ok() {
                return Some(Self);
            }
        }
        None
    }

    fn formats(&self) -> Vec<Format> {
        let mut formats = Vec::new();
        let mut id = 0;
        loop {
            // SAFETY: The clipboard is open. Zero starts the list, and so does it end it.
            id = unsafe { EnumClipboardFormats(id) };
            if id == 0 {
                return formats;
            }
            let mut name = [0; 256];
            let length = if id >= FIRST_NAMED_FORMAT {
                // SAFETY: The buffer is valid for writing and its length is passed along.
                unsafe { GetClipboardFormatNameW(id, &mut name) }
            } else {
                0
            };
            let length = usize::try_from(length).unwrap_or(0).min(name.len());
            formats.push(Format { id, name: String::from_utf16_lossy(&name[..length]) });
        }
    }

    /// A copy of the data, or `None` if it is missing, empty or larger than `max_bytes`.
    fn bytes(&self, format: u32, max_bytes: usize) -> Option<Vec<u8>> {
        // SAFETY: The clipboard is open. The handle stays valid until it is closed.
        let memory = HGLOBAL(unsafe { GetClipboardData(format) }.ok()?.0);
        // SAFETY: Every format this function is used for is stored as global memory.
        let size = unsafe { GlobalSize(memory) };
        if size == 0 || size > max_bytes {
            return None;
        }
        // SAFETY: As above. The lock is released below.
        let start = unsafe { GlobalLock(memory) }.cast::<u8>();
        if start.is_null() {
            return None;
        }
        // SAFETY: The locked block holds `size` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(start, size) }.to_vec();
        // SAFETY: Matches the lock above. The result only says whether other locks remain.
        let _ = unsafe { GlobalUnlock(memory) };
        Some(bytes)
    }

    fn paths(&self) -> Vec<PathBuf> {
        // SAFETY: The clipboard is open. The handle stays valid until it is closed.
        let Ok(handle) = (unsafe { GetClipboardData(FILES) }) else { return Vec::new() };
        let drop = HDROP(handle.0);
        // SAFETY: The handle is a file list. This index asks for the number of files.
        let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
        let path = |index| {
            // SAFETY: Without a buffer the call returns the length without the closing zero.
            let length = unsafe { DragQueryFileW(drop, index, None) } as usize;
            let mut buffer = vec![0; length + 1];
            // SAFETY: The buffer has room for the path and its closing zero.
            let written = unsafe { DragQueryFileW(drop, index, Some(&mut buffer)) } as usize;
            let path = String::from_utf16(buffer.get(..written)?).ok()?;
            (!path.is_empty()).then(|| PathBuf::from(path))
        };
        (0..count).filter_map(path).collect()
    }

    /// The app that wrote the data, or the app in front if the writer did not say.
    fn source(&self) -> Option<SourceApp> {
        // SAFETY: Neither call takes arguments.
        let window = unsafe { GetClipboardOwner().unwrap_or_else(|_| GetForegroundWindow()) };
        let mut process_id = 0;
        // SAFETY: `process_id` is valid for writing. A window that is gone leaves it at zero.
        unsafe { GetWindowThreadProcessId(window, Some(&mut process_id)) };
        if process_id == 0 {
            return None;
        }
        // SAFETY: Asks for the least access there is. The handle is closed below.
        let process =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }.ok()?;
        let mut path = [0; 1024];
        let mut length = path.len() as u32;
        // SAFETY: The buffer is valid for writing and `length` holds its size.
        let result = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut length,
            )
        };
        // SAFETY: The handle was opened above and is not used again.
        let _ = unsafe { CloseHandle(process) };
        result.ok()?;
        let path = String::from_utf16_lossy(path.get(..length as usize)?);
        Some(SourceApp { id: windows_data::file_name(&path).into() })
    }

    fn set(&self, format: u32, bytes: &[u8]) -> Result<()> {
        // SAFETY: Allocates movable memory, the kind the clipboard requires.
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }
            .map_err(|_| Error::Platform("GlobalAlloc"))?;
        let free = || {
            // SAFETY: The clipboard has not taken the memory, so it is still ours to free.
            let _ = unsafe { GlobalFree(Some(memory)) };
        };
        // SAFETY: The memory was just allocated.
        let start = unsafe { GlobalLock(memory) }.cast::<u8>();
        if start.is_null() {
            free();
            return Err(Error::Platform("GlobalLock"));
        }
        // SAFETY: The block has room for all bytes and does not overlap them.
        unsafe { start.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        // SAFETY: Matches the lock above. The result only says whether other locks remain.
        let _ = unsafe { GlobalUnlock(memory) };
        // SAFETY: The clipboard is open and owned. On success it takes over the memory.
        if unsafe { SetClipboardData(format, Some(HANDLE(memory.0))) }.is_err() {
            free();
            return Err(Error::Platform("SetClipboardData"));
        }
        Ok(())
    }
}

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        // SAFETY: This value exists only while the clipboard is open.
        let _ = unsafe { CloseClipboard() };
    }
}
