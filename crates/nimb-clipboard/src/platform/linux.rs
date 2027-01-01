//! The clipboard of Linux. On X11 and on Wayland it belongs to a program and not to the system: the
//! one that has copied something hands it over as often as somebody asks. So what this program
//! copies has to be served for as long as it is the newest copy.
//!
//! One thread does everything for a clipboard. It begins with the first question and sleeps until
//! somebody copies, asks or pastes.

use super::{
    linux_data::{self, Part},
    linux_wayland, linux_x11,
};
use crate::{
    Board, Content, Error, Result, Rich, RichKind, SourceApp, image,
    paste::Taken,
    watcher::{Access, Event, Options, Sink, text_content},
};
use nimb_core::support::Support;
use std::{
    cell::Cell,
    collections::VecDeque,
    io,
    os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// A program that hands something over and then says nothing for so long has hung.
const SILENCE: Duration = Duration::from_secs(2);
/// For something that is only borrowed the user should not wait.
const MAX_KEPT_TIME: Duration = Duration::from_millis(300);
const MAX_KEPT_BYTES: usize = 32 * 1024 * 1024;
/// Longer than everything that the thread does without looking for new orders.
const ANSWER: Duration = Duration::from_secs(4);

pub type Parts = Arc<[Part]>;

/// What X11 and Wayland do each in its own way.
pub trait Clipboard {
    /// Can be read when something has happened.
    fn file(&self) -> BorrowedFd<'_>;
    /// Does everything that waits, without waiting itself. Returns how often something was copied.
    fn work(&mut self) -> Result<usize>;
    /// The forms of what is copied. Empty if there is nothing.
    fn names(&mut self, patience: &Patience) -> Option<Vec<String>>;
    /// One of them, from the program that has copied it. `None` if it is larger than `most`.
    fn read(&mut self, name: &str, most: usize, patience: &Patience) -> Option<Vec<u8>>;
    /// What this program has copied, while it is the newest copy.
    fn own(&self) -> Option<Parts>;
    /// Copies. When this returns, [`Self::work`] knows about the change.
    fn offer(&mut self, parts: Parts) -> Result<()>;
    /// The program that has copied, if anybody knows it.
    fn source(&mut self) -> Option<String>;
}

/// How long something may take.
#[derive(Default)]
pub struct Patience<'a> {
    until: Option<Instant>,
    /// Ends the wait as soon as this can be read.
    bell: Option<BorrowedFd<'a>>,
    has_rung: Cell<bool>,
}

impl Patience<'_> {
    /// Waits until the file can be read. False if that takes too long or something else has come
    /// up. What is there already is always taken first.
    pub fn wait(&self, file: BorrowedFd) -> bool {
        let left = |until: Instant| until.saturating_duration_since(Instant::now()).min(SILENCE);
        let silence = self.until.map_or(SILENCE, left);
        match wait([file, self.bell.unwrap_or(file)], Some(silence)) {
            Ok([true, _]) => true,
            Ok([false, rang]) => {
                self.has_rung.set(rang);
                false
            }
            Err(_) => false,
        }
    }
}

/// Waits until one of the files can be read, and tells which.
fn wait(files: [BorrowedFd; 2], longest: Option<Duration>) -> io::Result<[bool; 2]> {
    let mut all =
        files.map(|file| libc::pollfd { fd: file.as_raw_fd(), events: libc::POLLIN, revents: 0 });
    let time = longest.map_or(-1, |time| i32::try_from(time.as_millis()).unwrap_or(i32::MAX));
    loop {
        // SAFETY: the list is valid for reading and writing, and its length is passed along.
        if unsafe { libc::poll(all.as_mut_ptr(), 2, time) } >= 0 {
            // A file that is closed at the other end counts as well: reading tells it.
            return Ok(all.map(|file| file.revents != 0));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

enum Order {
    Watch(Options, Arc<Sink>),
    Write(Parts, Sender<Result<()>>),
    Take(Sender<Taken>),
    Keep(Sender<Option<Kept>>),
    Count(Sender<i64>),
}

/// What the thread has to do, and the bell that wakes it up.
struct Orders {
    queue: Mutex<VecDeque<Order>>,
    bell: OwnedFd,
    /// The thread has ended.
    is_over: AtomicBool,
}

impl Orders {
    fn new() -> Result<Self> {
        // SAFETY: a plain system call.
        let bell = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if bell < 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: the file was just opened, and nobody else closes it.
        let bell = unsafe { OwnedFd::from_raw_fd(bell) };
        Ok(Self { queue: Mutex::default(), bell, is_over: AtomicBool::new(false) })
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<Order>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn give(&self, order: Order) {
        let mut queue = self.lock();
        queue.push_back(order);
        let one = 1_u64;
        // SAFETY: the number is valid for reading and has the size that the kernel wants.
        unsafe { libc::write(self.bell.as_raw_fd(), (&raw const one).cast(), size_of_val(&one)) };
    }

    fn next(&self) -> Option<Order> {
        let mut queue = self.lock();
        let order = queue.pop_front();
        if queue.is_empty() {
            let mut rings = 0_u64;
            let bell = self.bell.as_raw_fd();
            // SAFETY: the number is valid for writing and has the size that the kernel wants.
            unsafe { libc::read(bell, (&raw mut rings).cast(), size_of_val(&rings)) };
        }
        order
    }

    fn file(&self) -> BorrowedFd<'_> {
        use std::os::fd::AsFd;

        self.bell.as_fd()
    }

    /// Gives an order and waits for the answer.
    fn ask<T>(&self, order: impl FnOnce(Sender<T>) -> Order) -> Result<T> {
        let (sender, answer) = mpsc::channel();
        self.give(order(sender));
        answer.recv_timeout(ANSWER).map_err(|_| Error::Platform("clipboard thread"))
    }
}

/// The thread for a clipboard, which begins with the first question.
fn service(board: &Board) -> Result<Arc<Orders>> {
    static ALL: Mutex<Vec<(Board, Arc<Orders>)>> = Mutex::new(Vec::new());
    /// Pictures are made smaller on it.
    const ROOM: usize = 512 * 1024;

    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|(_, orders)| !orders.is_over.load(Ordering::Relaxed));
    if let Some((_, orders)) = all.iter().find(|(known, _)| known == board) {
        return Ok(orders.clone());
    }
    let orders = Arc::new(Orders::new()?);
    let (sender, is_ready) = mpsc::channel();
    let (own, name) = (orders.clone(), board.clone());
    let work = move || {
        match open(&name) {
            Ok(clipboard) => {
                // Somebody waits for exactly this one message.
                let _ = sender.send(Ok(()));
                serve(clipboard, &own);
            }
            Err(error) => _ = sender.send(Err(error)),
        }
        own.is_over.store(true, Ordering::Relaxed);
    };
    thread::Builder::new().name("nimb-clipboard".into()).stack_size(ROOM).spawn(work)?;
    is_ready.recv_timeout(ANSWER).map_err(|_| Error::Platform("clipboard thread"))??;
    all.push((board.clone(), orders.clone()));
    Ok(orders)
}

fn is_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Wayland shows the clipboard only to the window with the keyboard, unless the compositor has a
/// protocol for programs like this one. GNOME has none, but hands every copy on to X11.
fn open(board: &Board) -> Result<Box<dyn Clipboard>> {
    match board {
        Board::System if is_set("WAYLAND_DISPLAY") => match linux_wayland::Desk::open() {
            Ok(desk) => Ok(Box::new(desk)),
            Err(_) => Ok(Box::new(linux_x11::Desk::open("CLIPBOARD")?)),
        },
        Board::System => Ok(Box::new(linux_x11::Desk::open("CLIPBOARD")?)),
        // X11 has as many clipboards as there are names.
        Board::Private(name) => Ok(Box::new(linux_x11::Desk::open(name)?)),
    }
}

/// Ends only with the desktop.
fn serve(mut clipboard: Box<dyn Clipboard>, orders: &Orders) {
    let mut watches: Vec<(Options, Arc<Sink>)> = Vec::new();
    let mut count = 0_i64;
    let mut is_new = false;
    loop {
        let Ok(changes) = clipboard.work() else { return };
        if changes > 0 {
            count += i64::try_from(changes).unwrap_or(1);
            is_new = true;
        }
        if let Some(order) = orders.next() {
            match order {
                // What was copied before the start is not reported.
                Order::Watch(options, sink) => {
                    watches.push((options, sink));
                    is_new = false;
                }
                Order::Write(parts, answer) => _ = answer.send(clipboard.offer(parts)),
                Order::Take(answer) => {
                    let options = Options::default();
                    let taken = match read(&mut *clipboard, &options, true, &Patience::default()) {
                        Reading::Content(content, _) => Taken::Content(content),
                        Reading::Nothing => Taken::Nothing,
                        Reading::Refused | Reading::Interrupted => Taken::Refused,
                    };
                    let _ = answer.send(taken);
                }
                Order::Keep(answer) => {
                    let parts = keep_all(&mut *clipboard);
                    let _ = answer.send(parts.map(|parts| Kept { parts, count }));
                }
                Order::Count(answer) => _ = answer.send(count),
            }
            continue;
        }
        watches.retain(|(_, sink)| !sink.is_closed());
        if std::mem::take(&mut is_new) && !watches.is_empty() {
            for (options, sink) in &watches {
                let patience = Patience { bell: Some(orders.file()), ..Patience::default() };
                match read(&mut *clipboard, options, false, &patience) {
                    Reading::Content(content, source) if content.size() <= options.max_bytes => {
                        // Something else may have been copied while this was read, and then the
                        // marks of the first may stand beside the contents of the second.
                        let Ok(changes) = clipboard.work() else { return };
                        if changes > 0 {
                            count += i64::try_from(changes).unwrap_or(1);
                            is_new = true;
                            break;
                        }
                        sink.send(Event::Copied { content, source });
                    }
                    // Somebody wants something, and that comes first.
                    Reading::Interrupted => is_new = true,
                    _ => {}
                }
            }
            continue;
        }
        if wait([clipboard.file(), orders.file()], None).is_err() {
            return;
        }
    }
}

enum Reading {
    Content(Content, Option<SourceApp>),
    Nothing,
    Refused,
    /// Something else has come up, so it has to be read again.
    Interrupted,
}

/// Looks at the marks first and touches the contents last.
///
/// `asked` means that the user wants this very moment to be read, and then our own copies are as
/// good as others.
fn read(
    clipboard: &mut dyn Clipboard,
    options: &Options,
    asked: bool,
    patience: &Patience,
) -> Reading {
    let reading = read_now(clipboard, options, asked, patience);
    if patience.has_rung.get() { Reading::Interrupted } else { reading }
}

fn read_now(
    clipboard: &mut dyn Clipboard,
    options: &Options,
    asked: bool,
    patience: &Patience,
) -> Reading {
    let own = clipboard.own();
    if own.is_some() && !asked {
        return Reading::Refused;
    }
    let names = match &own {
        Some(parts) => Some(parts.iter().map(|part| part.name.clone()).collect()),
        None => clipboard.names(patience),
    };
    // Whoever has copied it does not answer.
    let Some(names) = names else { return Reading::Refused };
    if names.is_empty() {
        return Reading::Nothing;
    }
    if linux_data::is_private(&names) || (linux_data::is_own(&names) && !asked) {
        return Reading::Refused;
    }
    let source = clipboard.source().map(|program| SourceApp {
        id: options.app_of.and_then(|app_of| app_of(&program)).unwrap_or(program),
    });
    if source.as_ref().is_some_and(|app| options.excluded.contains(app)) {
        return Reading::Refused;
    }

    let most = usize::try_from(options.max_bytes).unwrap_or(usize::MAX);
    // The first one that is offered, with its contents.
    let mut find = |wanted: &[&'static str]| -> Option<(&'static str, Vec<u8>)> {
        let name = *wanted.iter().find(|name| names.iter().any(|known| known == **name))?;
        let data = match &own {
            Some(parts) => parts.iter().find(|part| part.name == name)?.data.to_vec(),
            None => clipboard.read(name, most, patience)?,
        };
        Some((name, data)).filter(|(_, data)| !data.is_empty())
    };
    // File managers add the path to a copied file, and spreadsheets a picture to the cells. The
    // first match is what the user meant.
    let files = find(&linux_data::FILE_LISTS).and_then(|(_, list)| linux_data::decode_paths(&list));
    if let Some(files) = files {
        return Reading::Content(Content::Files(files), source);
    }
    let text = find(&linux_data::TEXTS);
    if let Some(plain) = text.and_then(|(name, text)| linux_data::decode_text(name, &text)) {
        let html = find(&[linux_data::HTML]).map(|(_, data)| Rich { kind: RichKind::Html, data });
        let rtf = find(&linux_data::RTFS).map(|(_, data)| Rich { kind: RichKind::Rtf, data });
        return Reading::Content(text_content(plain, html.into_iter().chain(rtf)), source);
    }
    let picture = if options.pictures { find(&[linux_data::PNG]) } else { None };
    match picture.filter(|(_, png)| image::dimensions(png).is_some()) {
        Some((_, png)) => Reading::Content(Content::Image(png), source),
        None => Reading::Refused,
    }
}

/// Every form of what is copied now.
fn keep_all(clipboard: &mut dyn Clipboard) -> Option<Parts> {
    if let Some(own) = clipboard.own() {
        return Some(own);
    }
    let until = Some(Instant::now() + MAX_KEPT_TIME);
    let patience = Patience { until, ..Patience::default() };
    let names = clipboard.names(&patience)?;
    let mut room = MAX_KEPT_BYTES;
    let mut parts = Vec::new();
    for name in names.iter().filter(|name| linux_data::is_worth_keeping(name, &names)) {
        // Without one of them it would not be the same any more.
        let data = clipboard.read(name, room, &patience)?;
        room -= data.len();
        parts.push(Part::new(name, data));
    }
    if parts.is_empty() {
        return None;
    }
    // The history has it already, or was not meant to have it.
    parts.push(Part::own_mark());
    Some(parts.into())
}

pub struct Watcher {
    sink: Arc<Sink>,
}

impl Watcher {
    pub fn start(options: Options, sink: Sink) -> Result<Self> {
        let sink = Arc::new(sink);
        service(&options.board)?.give(Order::Watch(options, sink.clone()));
        Ok(Self { sink })
    }
}

impl Drop for Watcher {
    /// The thread goes on, because it may have to hand over what was copied here.
    fn drop(&mut self) {
        self.sink.close();
    }
}

pub struct Kept {
    parts: Parts,
    /// The number of the change that replaced it.
    count: i64,
}

impl Kept {
    pub fn replaced(self, board: &Board) -> Self {
        Self { count: count(board), ..self }
    }
}

pub fn count(board: &Board) -> i64 {
    service(board).and_then(|orders| orders.ask(Order::Count)).unwrap_or(0)
}

/// `None` also for an empty clipboard.
pub fn keep(board: &Board) -> Option<Kept> {
    service(board).ok()?.ask(Order::Keep).ok()?
}

pub fn bring_back(board: &Board, kept: Kept) -> Result<bool> {
    if count(board) != kept.count {
        return Ok(false);
    }
    service(board)?.ask(|answer| Order::Write(kept.parts, answer))??;
    Ok(true)
}

pub fn take(board: &Board) -> Result<Taken> {
    service(board)?.ask(Order::Take)
}

pub fn write(board: &Board, content: &Content) -> Result<()> {
    offer(board, linux_data::encode(content)?)
}

pub fn write_lent(board: &Board, content: &Content) -> Result<()> {
    offer(board, linux_data::encode_lent(content)?)
}

fn offer(board: &Board, parts: Vec<linux_data::Part>) -> Result<()> {
    let parts = parts.into();
    service(board)?.ask(|answer| Order::Write(parts, answer))?
}

/// There is no such permission here.
pub fn access() -> Access {
    Access::Allowed
}

pub fn request_access() {}

pub fn support() -> Support {
    if is_set("WAYLAND_DISPLAY") || is_set("DISPLAY") {
        Support::Full
    } else {
        Support::Unavailable("There is no desktop".into())
    }
}

/// Against a real X server, with a clipboard of its own that no program looks at:
///
/// ```text
/// xvfb-run -a cargo test -p nimb-clipboard -- --include-ignored
/// ```
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Text,
        paste::{self, lend},
        watcher,
    };
    use std::{path::PathBuf, sync::mpsc::Receiver};

    const PATIENCE: Duration = Duration::from_secs(5);
    const QUIET: Duration = Duration::from_millis(300);

    /// Another program with the same clipboard.
    struct Other(Arc<Orders>);

    impl Other {
        fn new(name: &str) -> Self {
            let orders = Arc::new(Orders::new().unwrap());
            let (own, desk) = (orders.clone(), linux_x11::Desk::open(name).unwrap());
            thread::spawn(move || serve(Box::new(desk), &own));
            Self(orders)
        }

        fn copy(&self, parts: &[(&str, &[u8])]) {
            let parts: Parts = parts.iter().map(|(name, data)| Part::new(name, *data)).collect();
            self.0.ask(|answer| Order::Write(parts, answer)).unwrap().unwrap();
        }

        fn paste(&self) -> Taken {
            self.0.ask(Order::Take).unwrap()
        }
    }

    struct Setup {
        board: Board,
        other: Other,
        events: Receiver<watcher::Event>,
        _watcher: watcher::Watcher,
    }

    impl Setup {
        fn new(name: &str) -> Self {
            Self::with(name, Options::default())
        }

        fn with(name: &str, options: Options) -> Self {
            let name = format!("NIMBTRAY_TEST_{name}_{}", std::process::id());
            let other = Other::new(&name);
            other.copy(&[("UTF8_STRING", b"from before the start")]);
            let board = Board::Private(name);
            let (sender, events) = mpsc::channel();
            let options = Options { board: board.clone(), ..options };
            let watcher =
                watcher::Watcher::start(options, move |event| _ = sender.send(event)).unwrap();
            // The order to watch has been carried out when the next one is answered.
            paste::count(&board);
            Self { board, other, events, _watcher: watcher }
        }

        fn next(&self) -> (Content, Option<SourceApp>) {
            match self.events.recv_timeout(PATIENCE) {
                Ok(watcher::Event::Copied { content, source }) => (content, source),
                other => panic!("{other:?}"),
            }
        }

        fn expect_nothing(&self) {
            assert!(self.events.recv_timeout(QUIET).is_err());
        }
    }

    /// Larger than what goes over in one piece, and no row is like the other.
    fn large_picture() -> Vec<u8> {
        let mut seed = 1_u32;
        let noise = (0..700 * 500 * 4).map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        });
        let png = image::encode(700, 500, png::ColorType::Rgba, &noise.collect::<Vec<_>>());
        png.filter(|png| png.len() > 1_000_000).unwrap()
    }

    #[test]
    #[ignore = "needs a display"]
    fn a_copy_is_reported_with_its_source() {
        let setup = Setup::new("TEXT");
        setup.expect_nothing();
        let text = "привет".as_bytes();
        setup.other.copy(&[("UTF8_STRING", text), ("text/html", b"<b>x</b>")]);
        let (content, source) = setup.next();
        let rich = vec![Rich { kind: RichKind::Html, data: b"<b>x</b>".to_vec() }];
        assert!(content == Content::Text(Text { plain: "привет".into(), rich }));
        let own = std::env::current_exe().unwrap();
        assert_eq!(source.unwrap().id, own.file_name().unwrap().to_str().unwrap());

        setup.other.copy(&[("text/uri-list", b"file:///a%20b\r\n"), ("text/plain", b"/a b")]);
        assert!(setup.next().0 == Content::Files(vec![PathBuf::from("/a b")]));
        setup.expect_nothing();
    }

    #[test]
    #[ignore = "needs a display"]
    fn a_large_picture_goes_both_ways() {
        let setup = Setup::new("PICTURE");
        let png = large_picture();
        setup.other.copy(&[("image/png", &png)]);
        assert!(setup.next().0 == Content::Image(png.clone()));
        paste::put(&setup.board, &Content::Image(png.clone())).unwrap();
        assert!(setup.other.paste() == Taken::Content(Content::Image(png)));
        setup.expect_nothing();
    }

    #[test]
    #[ignore = "needs a display"]
    fn what_is_private_stays_private() {
        let app_of = |_: &str| Some("org.example.Secrets".to_owned());
        let setup = Setup::new("PRIVATE");
        setup.other.copy(&[("UTF8_STRING", b"password"), ("x-kde-passwordManagerHint", b"secret")]);
        setup.expect_nothing();
        assert!(paste::take(&setup.board).unwrap() == Taken::Refused);

        let excluded = crate::privacy::ExcludedApps::new(["org.example.secrets"]);
        let options = Options { excluded, app_of: Some(app_of), ..Options::default() };
        let setup = Setup::with("EXCLUDED", options);
        setup.other.copy(&[("UTF8_STRING", b"word")]);
        setup.expect_nothing();

        let setup = Setup::with("SMALL", Options { max_bytes: 10, ..Options::default() });
        setup.other.copy(&[("UTF8_STRING", b"more than ten bytes")]);
        setup.expect_nothing();
        setup.other.copy(&[("UTF8_STRING", b"less")]);
        assert!(setup.next().0 == Content::text("less"));
    }

    #[test]
    #[ignore = "needs a display"]
    fn own_copies_are_served_and_not_reported() {
        let setup = Setup::new("OWN");
        let before = paste::count(&setup.board);
        for content in [Content::text("one"), Content::text("two")] {
            paste::put(&setup.board, &content).unwrap();
            assert!(setup.other.paste() == Taken::Content(content.clone()));
            assert!(paste::take(&setup.board).unwrap() == Taken::Content(content));
        }
        assert_eq!(paste::count(&setup.board), before + 2);
        setup.expect_nothing();
    }

    #[test]
    #[ignore = "needs a display"]
    fn what_was_there_before_comes_back() {
        let setup = Setup::new("LENT");
        setup.other.copy(&[("UTF8_STRING", b"before"), ("application/x-own", b"data")]);
        assert!(setup.next().0 == Content::text("before"));
        let lent = lend(&setup.board, &Content::text("for a moment")).unwrap();
        assert!(setup.other.paste() == Taken::Content(Content::text("for a moment")));
        assert!(lent.give_back(&setup.board).unwrap());
        assert!(setup.other.paste() == Taken::Content(Content::text("before")));
        setup.expect_nothing();

        // Something newer stays.
        let lent = lend(&setup.board, &Content::text("for a moment")).unwrap();
        setup.other.copy(&[("UTF8_STRING", b"newer")]);
        assert!(!lent.give_back(&setup.board).unwrap());
        assert!(setup.next().0 == Content::text("newer"));
        assert!(paste::take(&setup.board).unwrap() == Taken::Content(Content::text("newer")));
    }
}
