//! `NSPasteboard` access.
//!
//! AppKit hands out one shared object per pasteboard and process, and using it from two threads
//! at once crashes. The app's own text fields use it on the main thread, so everything here that
//! touches a pasteboard runs there too. Image conversion and the callback run on a private queue,
//! which has no thread while it is idle.

use crate::{
    Board, Content, Error, Result, Rich, RichKind, SourceApp,
    paste::Taken,
    privacy,
    watcher::{
        Access, Event, Options, Sink, text_content,
        tracker::{Next, Tracker},
    },
};
use block2::RcBlock;
use dispatch2::{
    _dispatch_source_type_timer, DispatchObject, DispatchQoS, DispatchQueue, DispatchQueueAttr,
    DispatchRetained, DispatchSource, DispatchTime,
};
use nimb_core::support::Support;
use objc2::{
    MainThreadMarker,
    rc::{Retained, autoreleasepool},
    runtime::{NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardAccessBehavior,
    NSPasteboardItem, NSPasteboardWriting, NSRunningApplication, NSWorkspace,
    NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSNotification, NSString, NSURL};
use std::{
    path::PathBuf,
    ptr::NonNull,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(1);
/// Lets the system fire the timer together with others instead of waking up just for it.
const TOLERANCE: Duration = Duration::from_millis(500);
/// More than this, or for longer, is not kept while the clipboard is lent.
const MAX_KEPT_BYTES: usize = 32 * 1024 * 1024;
const MAX_KEPT_TIME: Duration = Duration::from_millis(100);
/// Uncompressed images above this size are not converted.
const MAX_TIFF_BYTES: usize = 256 * 1024 * 1024;

const TEXT: &str = "public.utf8-plain-text";
const HTML: &str = "public.html";
const RTF: &str = "public.rtf";
const PNG: &str = "public.png";
const TIFF: &str = "public.tiff";
const FILE_URL: &str = "public.file-url";
/// Bundle identifier of the app that made the copy, if it chose to tell. See nspasteboard.org.
const SOURCE: &str = "org.nspasteboard.source";

pub struct Watcher {
    shared: Arc<Shared>,
    timer: DispatchRetained<DispatchSource>,
    observer: Observer,
}

struct Shared {
    options: Options,
    sink: Arc<Sink>,
    worker: DispatchRetained<DispatchQueue>,
    /// Used on the main thread only. The lock is there for the compiler.
    state: Mutex<State>,
}

struct State {
    tracker: Tracker,
    front: Option<SourceApp>,
    /// Whether [`Event::AccessNeeded`] was already sent.
    blocked: bool,
}

/// Contents as they come from the pasteboard.
enum Raw {
    Ready(Content),
    Tiff(Vec<u8>),
}

enum Outcome {
    Empty,
    Refused,
    AccessNeeded,
    Read(Raw, Option<SourceApp>),
}

impl Watcher {
    pub fn start(options: Options, sink: Sink) -> Result<Self> {
        MainThreadMarker::new().ok_or(Error::NotMainThread)?;

        let tracker = Tracker::new(open(&options.board).changeCount());
        let front = NSWorkspace::sharedWorkspace().frontmostApplication();
        let front = front.and_then(|app| source_app(&app));
        let attributes =
            DispatchQueueAttr::with_qos_class(DispatchQueueAttr::SERIAL, DispatchQoS::Utility, 0);
        let shared = Arc::new(Shared {
            options,
            sink: Arc::new(sink),
            worker: DispatchQueue::new("nimb-clipboard", Some(&attributes)),
            state: Mutex::new(State { tracker, front, blocked: false }),
        });

        let observer = Observer::new(Arc::downgrade(&shared));
        let timer = start_timer(Arc::downgrade(&shared));
        Ok(Self { shared, timer, observer })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.timer.cancel();
        self.observer.remove();
        // A step that is already queued on the main thread finds nobody to report to.
        self.shared.sink.close();
    }
}

fn start_timer(shared: Weak<Shared>) -> DispatchRetained<DispatchSource> {
    let handler = RcBlock::new(move || {
        if let Some(shared) = shared.upgrade() {
            shared.check();
        }
    });
    // SAFETY: The source type is a constant of the system library. A timer takes no handle, and
    // zero is a valid mask for it.
    let timer = unsafe {
        let kind = (&raw const _dispatch_source_type_timer).cast_mut();
        DispatchSource::new(kind, 0, 0, Some(DispatchQueue::main()))
    };
    // SAFETY: The block matches the expected signature, and the source keeps its own copy.
    unsafe { timer.set_event_handler_with_block(RcBlock::as_ptr(&handler)) };
    timer.set_timer(after(INTERVAL), INTERVAL.as_nanos() as u64, TOLERANCE.as_nanos() as u64);
    timer.resume();
    timer
}

impl Shared {
    /// The regular check. Reads one number and usually stops there.
    fn check(self: &Arc<Self>) {
        autoreleasepool(|_| {
            let count = open(&self.options.board).changeCount();
            let next = {
                let State { tracker, front, .. } = &mut *self.state();
                tracker.check(count, front, Instant::now())
            };
            self.follow(next);
        });
    }

    /// Checks right away when the user switches apps, so that a copy made just before is still
    /// credited to the app it came from.
    fn app_switched(self: &Arc<Self>, app: Option<SourceApp>) {
        self.check();
        self.state().front = app;
    }

    fn settle(self: &Arc<Self>) {
        if self.sink.is_closed() {
            return;
        }
        autoreleasepool(|_| {
            let pasteboard = open(&self.options.board);
            let next = {
                let State { tracker, front, .. } = &mut *self.state();
                tracker.settle(pasteboard.changeCount(), front, Instant::now())
            };
            let Next::Read(source) = next else { return self.follow(next) };

            // Not locked here: the system may process other events of this thread while it waits
            // for the app that owns the data, and those can end up in `check`.
            let outcome = read(&pasteboard, &self.options, source, false);

            let mut state = self.state();
            let State { tracker, front, blocked } = &mut *state;
            let was_empty = matches!(outcome, Outcome::Empty);
            let count = pasteboard.changeCount();
            let (usable, next) = tracker.finish(count, front, was_empty, Instant::now());
            match outcome {
                _ if !usable => {}
                Outcome::Read(raw, source) => {
                    *blocked = false;
                    self.deliver(raw, source);
                }
                Outcome::AccessNeeded if !*blocked => {
                    *blocked = true;
                    let sink = Arc::clone(&self.sink);
                    self.worker.exec_async(move || sink.send(Event::AccessNeeded));
                }
                Outcome::AccessNeeded | Outcome::Refused | Outcome::Empty => {}
            }
            drop(state);
            self.follow(next);
        });
    }

    fn follow(self: &Arc<Self>, next: Next) {
        if let Next::Wait(delay) = next {
            let shared = Arc::downgrade(self);
            let step = move || {
                if let Some(shared) = shared.upgrade() {
                    shared.settle();
                }
            };
            // The binding reports no failure on this path.
            let _ = DispatchQueue::main().after(after(delay), step);
        }
    }

    fn deliver(&self, raw: Raw, source: Option<SourceApp>) {
        let sink = Arc::clone(&self.sink);
        let max_bytes = self.options.max_bytes;
        self.worker.exec_async(move || {
            autoreleasepool(|_| {
                let content = match raw {
                    Raw::Ready(content) => content,
                    Raw::Tiff(tiff) => match tiff_to_png(tiff) {
                        Some(png) => Content::Image(png),
                        None => return,
                    },
                };
                if content.size() <= max_bytes {
                    sink.send(Event::Copied { content, source });
                }
            });
        });
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Applies the privacy rules first and touches the contents last.
///
/// `asked` means that the user wants this very moment to be read. Then the system may ask as well.
fn read(
    pasteboard: &NSPasteboard,
    options: &Options,
    front: Option<SourceApp>,
    asked: bool,
) -> Outcome {
    let items = pasteboard.pasteboardItems().map(|items| items.to_vec()).unwrap_or_default();
    let mut types: Vec<String> = Vec::new();
    let of_items = items.iter().map(|item| item.types());
    for list in pasteboard.types().into_iter().chain(of_items) {
        types.extend(list.to_vec().iter().map(|name| name.to_string()));
    }
    if types.is_empty() {
        return Outcome::Empty;
    }
    let names = types.iter().map(String::as_str);
    if !(if asked { privacy::may_take_types(names) } else { privacy::may_store_types(names) }) {
        return Outcome::Refused;
    }
    let is_excluded =
        |app: &Option<SourceApp>| app.as_ref().is_some_and(|app| options.excluded.contains(app));
    if is_excluded(&front) {
        return Outcome::Refused;
    }
    if !asked && options.board == Board::System && !may_read_silently(pasteboard) {
        return Outcome::AccessNeeded;
    }

    let has = |name: &str| types.iter().any(|other| other == name);
    let data = |name: &str| {
        let data = has(name).then(|| pasteboard.dataForType(&NSString::from_str(name)))??;
        (!data.is_empty()).then_some(data)
    };
    let string = |name: &str| {
        let text = has(name).then(|| pasteboard.stringForType(&NSString::from_str(name)))??;
        Some(text.to_string()).filter(|text| !text.is_empty())
    };

    let source = string(SOURCE).map(|id| SourceApp { id }).or(front);
    if is_excluded(&source) {
        return Outcome::Refused;
    }

    // Finder adds the file name and icon to a copied file, and spreadsheets add a picture of the
    // cells to the text. The first match is what the user meant.
    let paths: Vec<PathBuf> = items.iter().filter_map(|item| file_path(item)).collect();
    if !paths.is_empty() && !options.files {
        return Outcome::Refused;
    }
    let raw = if !paths.is_empty() {
        Raw::Ready(Content::Files(paths))
    } else if let Some(plain) = string(TEXT) {
        let rich = [(RichKind::Html, HTML), (RichKind::Rtf, RTF)].into_iter();
        let rich = rich.filter_map(|(kind, name)| Some(Rich { kind, data: data(name)?.to_vec() }));
        Raw::Ready(text_content(plain, rich))
    } else if !options.pictures {
        return Outcome::Refused;
    } else if let Some(png) = data(PNG) {
        Raw::Ready(Content::Image(png.to_vec()))
    } else if let Some(tiff) = data(TIFF).filter(|tiff| tiff.len() <= MAX_TIFF_BYTES) {
        Raw::Tiff(tiff.to_vec())
    } else {
        return Outcome::Refused;
    };
    Outcome::Read(raw, source)
}

fn file_path(item: &NSPasteboardItem) -> Option<PathBuf> {
    let url = NSURL::URLWithString(&*item.stringForType(&NSString::from_str(FILE_URL))?)?;
    // Finder may hand out a reference by file number. This turns it into a normal path.
    Some(url.filePathURL()?.path()?.to_string().into())
}

fn tiff_to_png(tiff: Vec<u8>) -> Option<Vec<u8>> {
    let image = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&tiff))?;
    drop(tiff);
    // SAFETY: The dictionary is empty, so it holds no value of a wrong type.
    let png = unsafe {
        image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    };
    Some(png?.to_vec())
}

pub fn take(board: &Board) -> Result<Taken> {
    MainThreadMarker::new().ok_or(Error::NotMainThread)?;
    let options = Options { board: board.clone(), ..Options::default() };
    let pasteboard = open(board);
    if behavior(&pasteboard) == Some(NSPasteboardAccessBehavior::AlwaysDeny) {
        return Ok(Taken::Denied);
    }
    Ok(autoreleasepool(|_| match read(&pasteboard, &options, None, true) {
        Outcome::Empty => Taken::Nothing,
        Outcome::Refused | Outcome::AccessNeeded => Taken::Refused,
        Outcome::Read(Raw::Ready(content), _) => Taken::Content(content),
        Outcome::Read(Raw::Tiff(tiff), _) => {
            tiff_to_png(tiff).map_or(Taken::Refused, |png| Taken::Content(Content::Image(png)))
        }
    }))
}

pub fn write(board: &Board, content: &Content) -> Result<()> {
    MainThreadMarker::new().ok_or(Error::NotMainThread)?;
    let set_text = |item: &NSPasteboardItem, name: &str, text: &str| {
        item.setString_forType(&NSString::from_str(text), &NSString::from_str(name))
    };
    let set_data = |item: &NSPasteboardItem, name: &str, data: &[u8]| {
        item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(name))
    };

    autoreleasepool(|_| {
        let mut items = Vec::new();
        let mut complete = true;
        match content {
            Content::Text(text) => {
                let item = NSPasteboardItem::new();
                complete &= set_text(&item, TEXT, &text.plain);
                for rich in &text.rich {
                    let name = match rich.kind {
                        RichKind::Html => HTML,
                        RichKind::Rtf => RTF,
                    };
                    complete &= set_data(&item, name, &rich.data);
                }
                items.push(item);
            }
            Content::Image(png) => {
                // macOS offers TIFF to older apps by itself.
                let item = NSPasteboardItem::new();
                complete &= set_data(&item, PNG, png);
                items.push(item);
            }
            Content::Files(paths) => {
                for path in paths {
                    let path = path.to_str().ok_or(Error::InvalidPath)?;
                    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
                    let url = url.absoluteString().ok_or(Error::InvalidPath)?;
                    let item = NSPasteboardItem::new();
                    complete &= set_text(&item, FILE_URL, &url.to_string());
                    items.push(item);
                }
            }
        }
        let first = items.first().ok_or(Error::Empty)?;
        complete &= set_text(first, privacy::OWN_COPY, "1");
        if !complete {
            return Err(Error::Platform("NSPasteboardItem"));
        }

        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
            items.into_iter().map(ProtocolObject::from_retained).collect();
        let pasteboard = open(board);
        pasteboard.clearContents();
        if pasteboard.writeObjects(&NSArray::from_retained_slice(&items)) {
            Ok(())
        } else {
            Err(Error::Platform("NSPasteboard writeObjects"))
        }
    })
}

/// What another application had put there, with everything that only this application knows.
pub struct Kept {
    items: Vec<Retained<NSPasteboardItem>>,
    /// The number of the change that replaced it.
    count: isize,
}

impl Kept {
    pub fn replaced(self, board: &Board) -> Self {
        Self { count: open(board).changeCount(), ..self }
    }
}

pub fn count(board: &Board) -> i64 {
    open(board).changeCount() as i64
}

/// `None` also for an empty clipboard.
pub fn keep(board: &Board) -> Option<Kept> {
    MainThreadMarker::new()?;
    // A clipboard of a test belongs to this application.
    if matches!(board, Board::System) && access() != Access::Allowed {
        return None;
    }
    autoreleasepool(|_| {
        let pasteboard = open(board);
        let begin = Instant::now();
        let mut size = 0;
        let mut items = Vec::new();
        for item in pasteboard.pasteboardItems()?.to_vec() {
            let copy = NSPasteboardItem::new();
            for name in item.types().to_vec() {
                // Some applications make the data only now, and that can take long.
                let Some(data) = item.dataForType(&name) else { continue };
                size += data.length();
                if size > MAX_KEPT_BYTES || begin.elapsed() > MAX_KEPT_TIME {
                    return None;
                }
                copy.setData_forType(&data, &name);
            }
            items.push(copy);
        }
        (!items.is_empty()).then_some(Kept { items, count: pasteboard.changeCount() })
    })
}

pub fn bring_back(board: &Board, kept: Kept) -> Result<bool> {
    MainThreadMarker::new().ok_or(Error::NotMainThread)?;
    autoreleasepool(|_| {
        let pasteboard = open(board);
        if pasteboard.changeCount() != kept.count {
            return Ok(false);
        }
        if let Some(first) = kept.items.first() {
            // The history has it already, or was not meant to have it.
            first.setString_forType(
                &NSString::from_str("1"),
                &NSString::from_str(privacy::OWN_COPY),
            );
        }
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
            kept.items.into_iter().map(ProtocolObject::from_retained).collect();
        pasteboard.clearContents();
        if pasteboard.writeObjects(&NSArray::from_retained_slice(&items)) {
            Ok(true)
        } else {
            Err(Error::Platform("NSPasteboard writeObjects"))
        }
    })
}

pub fn support() -> Support {
    if MainThreadMarker::new().is_none() {
        return Support::Unavailable("Can only be checked on the main thread".into());
    }
    match access() {
        Access::Blocked => Support::Limited(
            "Not allowed in System Settings, Privacy & Security, Paste from Other Apps".into(),
        ),
        Access::Allowed | Access::NotAsked => Support::Full,
    }
}

pub fn access() -> Access {
    if MainThreadMarker::new().is_none() {
        return Access::Blocked;
    }
    match behavior(&open(&Board::System)) {
        None | Some(NSPasteboardAccessBehavior::AlwaysAllow) => Access::Allowed,
        Some(NSPasteboardAccessBehavior::Ask | NSPasteboardAccessBehavior::AlwaysDeny) => {
            Access::Blocked
        }
        Some(_) => Access::NotAsked,
    }
}

pub fn request_access() {
    if MainThreadMarker::new().is_some() {
        let _ = open(&Board::System).stringForType(&NSString::from_str(TEXT));
    }
}

/// The first read ever may show the system question, which is also what adds the app to System
/// Settings. After that, reading while macOS is set to ask would show it for every single copy.
fn may_read_silently(pasteboard: &NSPasteboard) -> bool {
    !matches!(
        behavior(pasteboard),
        Some(NSPasteboardAccessBehavior::Ask | NSPasteboardAccessBehavior::AlwaysDeny)
    )
}

/// `None` before macOS 15.4, which has no such setting.
fn behavior(pasteboard: &NSPasteboard) -> Option<NSPasteboardAccessBehavior> {
    pasteboard.respondsToSelector(sel!(accessBehavior)).then(|| pasteboard.accessBehavior())
}

fn open(board: &Board) -> Retained<NSPasteboard> {
    match board {
        Board::System => NSPasteboard::generalPasteboard(),
        Board::Private(name) => NSPasteboard::pasteboardWithName(&NSString::from_str(name)),
    }
}

fn source_app(app: &NSRunningApplication) -> Option<SourceApp> {
    Some(SourceApp { id: app.bundleIdentifier()?.to_string() })
}

fn after(delay: Duration) -> DispatchTime {
    DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW)
}

/// Listens for app switches.
struct Observer(Retained<ProtocolObject<dyn NSObjectProtocol>>);

// SAFETY: The token is never used, only passed back to the notification center, which Apple
// documents as safe to use from any thread.
unsafe impl Send for Observer {}

impl Observer {
    fn new(shared: Weak<Shared>) -> Self {
        let handler = RcBlock::new(move |notification: NonNull<NSNotification>| {
            let Some(shared) = shared.upgrade() else { return };
            // SAFETY: The notification center passes a valid notification for the whole call.
            let notification = unsafe { notification.as_ref() };
            shared.app_switched(activated_app(notification));
        });
        // SAFETY: The name is a constant of the system library.
        let name = unsafe { NSWorkspaceDidActivateApplicationNotification };
        // SAFETY: The block owns only a `Weak<Shared>`, which can move between threads. Without
        // a queue it runs on the posting thread, which is the main thread for `NSWorkspace`.
        Self(unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .addObserverForName_object_queue_usingBlock(Some(name), None, None, &handler)
        })
    }

    fn remove(&self) {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: This is the token the same center returned.
        unsafe { center.removeObserver(self.0.as_ref()) };
    }
}

fn activated_app(notification: &NSNotification) -> Option<SourceApp> {
    // SAFETY: The key is a constant of the system library.
    let key = unsafe { NSWorkspaceApplicationKey };
    let app = notification.userInfo()?.objectForKey(key)?;
    source_app(app.downcast_ref::<NSRunningApplication>()?)
}
