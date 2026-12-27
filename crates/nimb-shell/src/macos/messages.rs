//! Catches the notifications of other applications: reads them, and moves the window that shows
//! them beside the displays. The system keeps its list of them, and it still ends them by itself.
//!
//! The window belongs to another program that answers slowly, so all of this has a thread of its
//! own. It sleeps until that program says that something has changed.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::NonNull,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use block2::RcBlock;
use dispatch2::{
    _dispatch_source_type_proc, DispatchObject, DispatchQueue, DispatchQueueAttr, DispatchRetained,
    DispatchSource, dispatch_source_proc_flags_t,
};
use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFBoolean, CFDictionary, CFNumber, CFRetained, CFRunLoop,
    CFRunLoopRunResult, CFRunLoopSource, CFRunLoopSourceContext, CFRunLoopTimer, CFString, CFType,
    CGPoint, CGRect, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGGetActiveDisplayList, CGRectMakeWithDictionaryRepresentation,
    CGSessionCopyCurrentDictionary, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGWindowBounds, kCGWindowOwnerPID,
};
use objc2_foundation::{NSBundle, NSString};

use super::{
    ax::{Element, Observer},
    bundle_name,
    keys::keys_allowed,
    open_file,
};
use crate::{Caught, Message};

pub const CATCHES_MESSAGES: bool = true;

const CENTER: &str = "com.apple.notificationcenterui";
const CENTER_FOLDER: &str = "/System/Library/CoreServices/NotificationCenter.app";
/// Whoever shows the clock in the menu bar, which opens the center. The newer systems first.
pub(super) const CLOCK_OWNERS: [&str; 2] = ["com.apple.MenuBarAgent", "com.apple.controlcenter"];
pub(super) const CLOCK: &str = "com.apple.menuextra.clock";
/// Of a window that holds notifications. It covers a whole display and is transparent.
const WINDOW: &str = "AXSystemDialog";
const PRESS: &str = "AXPress";
const CHANGES: [&str; 4] =
    ["AXWindowCreated", "AXCreated", "AXLayoutChanged", "AXUIElementDestroyed"];

/// One change brings dozens of messages. The first counts at once, the others together.
const PAUSE: Duration = Duration::from_millis(40);
/// A window without anything in it goes back after this time.
const UNDECIDED: Duration = Duration::from_millis(250);
/// The center has to open, and one that was not used for long needs almost a second.
const SEARCH: Duration = Duration::from_millis(2500);
const STEP: Duration = Duration::from_millis(15);
/// After the end of the other program, doubled every time.
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(60);
/// The window has to be back before the program ends. Most of the time that takes a moment.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// Deep enough for the center, whose lists are inside of scrolling areas.
const DEPTH: usize = 8;

/// What the system itself offers for a notification, as it is called in its own texts.
const CLOSING: [&str; 3] = ["Close", "Dismiss", "Clear"];
const USUAL: [&str; 7] =
    ["Clear All", "Dismiss All", "Show", "Show Details", "Hide Details", "Show less", "Options"];

enum Job {
    /// The program that shows notifications has ended.
    Attach,
    Open(Message),
    Act(Message, String),
    Dismiss(Message),
    End,
}

/// Reaches the thread from others.
#[derive(Clone)]
struct Line {
    jobs: Arc<Mutex<Vec<Job>>>,
    source: CFRetained<CFRunLoopSource>,
    run_loop: CFRetained<CFRunLoop>,
}

// SAFETY: signalling a source and waking a run loop are allowed on any thread, and nothing else
// is done with them outside of theirs. The jobs have a lock.
unsafe impl Send for Line {}
// SAFETY: as above.
unsafe impl Sync for Line {}

impl Line {
    fn send(&self, job: Job) {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner).push(job);
        self.source.signal();
        self.run_loop.wake_up();
    }
}

/// Nothing is ever sent through the second one. It breaks when the thread has ended.
pub struct MessageWatch(Line, mpsc::Receiver<()>);

impl MessageWatch {
    /// `None` without the permission.
    pub fn new(on_caught: Box<dyn Fn(Caught) + Send>) -> Option<Self> {
        if !keys_allowed() {
            return None;
        }
        let (tell, line) = mpsc::channel();
        let (alive, end) = mpsc::channel();
        let work = move || {
            let _alive: mpsc::Sender<()> = alive;
            let Some(line) = line_of_this_thread() else { return };
            if tell.send(line.clone()).is_ok() {
                Worker::new(line, on_caught).run();
            }
        };
        thread::Builder::new().name("nimbtray.messages".into()).spawn(work).ok()?;
        line.recv().ok().map(|line| Self(line, end))
    }

    pub fn open(&self, message: &Message) {
        self.0.send(Job::Open(message.clone()));
    }

    pub fn act(&self, message: &Message, button: &str) {
        self.0.send(Job::Act(message.clone(), button.to_owned()));
    }

    pub fn dismiss(&self, message: &Message) {
        self.0.send(Job::Dismiss(message.clone()));
    }
}

impl Drop for MessageWatch {
    fn drop(&mut self) {
        self.0.send(Job::End);
        let _ = self.1.recv_timeout(LAST_WORDS);
    }
}

/// Puts the window back that a sudden end has left beside the displays, where nobody would ever
/// see a notification again.
pub fn mend_messages() {
    if !keys_allowed() || !is_lost() {
        return;
    }
    let work = || {
        let Some(line) = line_of_this_thread() else { return };
        let worker = Worker::new(line, Box::new(|_| {}));
        worker.attach();
        worker.mend();
        worker.bring_all_back();
    };
    // Without a thread it stays as it is until the next start.
    let _ = thread::Builder::new().name("nimbtray.mend".into()).spawn(work);
}

thread_local! {
    static WORKER: RefCell<Option<Rc<Worker>>> = const { RefCell::new(None) };
}

fn worker() -> Option<Rc<Worker>> {
    WORKER.with_borrow(Clone::clone)
}

fn line_of_this_thread() -> Option<Line> {
    unsafe extern "C-unwind" fn perform(_: *mut c_void) {
        if let Some(worker) = worker() {
            worker.work();
        }
    }
    let mut context = CFRunLoopSourceContext {
        version: 0,
        info: std::ptr::null_mut(),
        retain: None,
        release: None,
        copyDescription: None,
        equal: None,
        hash: None,
        schedule: None,
        cancel: None,
        perform: Some(perform),
    };
    // SAFETY: the context is copied, and its function needs no information.
    let source = unsafe { CFRunLoopSource::new(None, 0, &raw mut context) }?;
    let run_loop = CFRunLoop::current()?;
    // SAFETY: the constant is set by the system before any code runs.
    run_loop.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
    Some(Line { jobs: Arc::default(), source, run_loop })
}

/// The program that shows notifications, while it runs.
struct Center {
    program: Element,
    _observer: Observer,
    _end: End,
}

/// Says once that a process has ended.
struct End(DispatchRetained<DispatchSource>);

impl End {
    fn new(process: i32, line: Line) -> Option<Self> {
        let queue = DispatchQueue::new("nimbtray.messages", DispatchQueueAttr::SERIAL);
        let kind = (&raw const _dispatch_source_type_proc).cast_mut();
        let mask = dispatch_source_proc_flags_t::DISPATCH_PROC_EXIT.0;
        let process = usize::try_from(process).ok()?;
        // SAFETY: the handle of this kind is the number of a process, and the mask belongs to it.
        let source = unsafe { DispatchSource::new(kind, process, mask as usize, Some(&queue)) };
        let handler = RcBlock::new(move || line.send(Job::Attach));
        // SAFETY: the source copies the block and releases it after it is cancelled. The block
        // may run on any thread, because the line may be used on any.
        unsafe { source.set_event_handler_with_block(RcBlock::as_ptr(&handler)) };
        source.activate();
        Some(Self(source))
    }
}

impl Drop for End {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// A notification that stands in its window now.
struct Shown {
    message: Message,
    element: Element,
}

/// What a window of the center holds.
enum Contents {
    /// The user has opened the whole center.
    Center,
    /// Notifications that have just come, or none yet.
    Banners(Vec<Element>),
}

struct Worker {
    line: Line,
    report: Box<dyn Fn(Caught) + Send>,
    center: RefCell<Option<Center>>,
    shown: RefCell<Vec<Shown>>,
    /// Windows beside the displays, and where they belong.
    away: RefCell<Vec<(Element, CGPoint)>>,
    /// Where the applications are, by name. They seldom move.
    programs: RefCell<HashMap<String, Option<PathBuf>>>,
    looked: Cell<Option<Instant>>,
    timer: RefCell<Option<CFRetained<CFRunLoopTimer>>>,
    retry: Cell<Duration>,
    ended: Cell<bool>,
}

unsafe extern "C-unwind" fn changed(
    _observer: NonNull<c_void>,
    _element: NonNull<c_void>,
    _name: NonNull<c_void>,
    _context: *mut c_void,
) {
    if let Some(worker) = worker() {
        worker.look_soon();
    }
}

impl Worker {
    fn new(line: Line, report: Box<dyn Fn(Caught) + Send>) -> Rc<Self> {
        Rc::new(Self {
            line,
            report,
            center: RefCell::default(),
            shown: RefCell::default(),
            away: RefCell::default(),
            programs: RefCell::default(),
            looked: Cell::default(),
            timer: RefCell::default(),
            retry: Cell::new(FIRST_RETRY),
            ended: Cell::default(),
        })
    }

    fn run(self: Rc<Self>) {
        WORKER.set(Some(self.clone()));
        self.attach();
        if self.shown.borrow().is_empty() && is_lost() {
            self.mend();
        }
        while !self.ended.get() {
            // SAFETY: the constant is set by the system before any code runs.
            let mode = unsafe { kCFRunLoopDefaultMode };
            // Until the next change. The source of the jobs is always there, so it never returns
            // without having waited.
            if CFRunLoop::run_in_mode(mode, 1.0e9, true) == CFRunLoopRunResult::Finished {
                break;
            }
        }
        self.after(None, |_| {});
        self.center.take();
        self.bring_all_back();
        WORKER.set(None);
    }

    fn bring_all_back(&self) {
        for (window, home) in self.away.take() {
            window.set_position(home);
        }
    }

    /// The window can only be moved while something is in it, so the center opens for a moment.
    fn mend(&self) {
        let Some(clock) = clock() else { return };
        if !clock.perform(PRESS) {
            return;
        }
        let wait = |goal: &dyn Fn(&[Element]) -> bool| {
            let start = Instant::now();
            while !goal(&self.windows()) && start.elapsed() < SEARCH {
                thread::sleep(STEP);
            }
        };
        wait(&|windows| windows.iter().any(|one| matches!(contents(one), Contents::Center)));
        self.windows().iter().for_each(|window| self.send_away(window));
        clock.perform(PRESS);
        // While it fades, because then it is gone.
        self.bring_all_back();
        // Otherwise the next look would take it for one of a banner.
        wait(&<[Element]>::is_empty);
    }

    fn work(&self) {
        let jobs =
            std::mem::take(&mut *self.line.jobs.lock().unwrap_or_else(PoisonError::into_inner));
        for job in jobs {
            match job {
                Job::Attach => self.attach(),
                Job::Open(message) => self.open(&message),
                Job::Act(message, button) => self.act(&message, &button),
                Job::Dismiss(message) => self.dismiss(&message),
                Job::End => self.ended.set(true),
            }
        }
    }

    /// Does something once after a time, instead of what was waiting.
    fn after(&self, delay: Option<Duration>, action: impl Fn(&Self) + 'static) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
        let Some(delay) = delay else { return };
        let block = RcBlock::new(move |_: *mut CFRunLoopTimer| {
            if let Some(worker) = worker() {
                worker.timer.take();
                action(&worker);
            }
        });
        let at = CFAbsoluteTimeGetCurrent() + delay.as_secs_f64();
        // SAFETY: the timer copies the block, which runs on this thread only.
        let timer = unsafe { CFRunLoopTimer::with_handler(None, at, 0.0, 0, 0, Some(&block)) };
        // SAFETY: the constant is set by the system before any code runs.
        self.line.run_loop.add_timer(timer.as_deref(), unsafe { kCFRunLoopDefaultMode });
        self.timer.replace(timer);
    }

    fn attach(&self) {
        self.center.take();
        self.away.take();
        self.forget(&[]);
        let center = process(CENTER).and_then(|process| {
            let program = Element::program(process)?;
            let observer = Observer::new(process, &program, &CHANGES, changed)?;
            Some(Center {
                program,
                _observer: observer,
                _end: End::new(process, self.line.clone())?,
            })
        });
        if center.is_some() {
            self.center.replace(center);
            self.retry.set(FIRST_RETRY);
            self.look(false);
        } else {
            let delay = self.retry.get();
            self.retry.set((delay * 2).min(LAST_RETRY));
            self.after(Some(delay), Self::attach);
        }
    }

    fn look_soon(&self) {
        let rest =
            self.looked.get().map_or(Duration::ZERO, |at| PAUSE.saturating_sub(at.elapsed()));
        if rest.is_zero() {
            self.look(false);
        } else if self.timer.borrow().is_none() {
            self.after(Some(rest), |worker| worker.look(false));
        }
    }

    fn windows(&self) -> Vec<Element> {
        let center = self.center.borrow();
        let Some(center) = center.as_ref() else { return Vec::new() };
        let mut windows = center.program.values(&["AXWindows"]).elements(0);
        windows.retain(|window| window.values(&["AXSubrole"]).text(0) == WINDOW);
        windows
    }

    /// `late` when an empty window has had its time.
    fn look(&self, late: bool) {
        let windows = self.windows();
        self.away.borrow_mut().retain(|(window, _)| windows.contains(window));
        let (mut now, mut opened, mut undecided) = (Vec::new(), false, false);
        // While the screen is locked, the system shows them there, and nobody sees ours.
        let locked = !windows.is_empty() && is_locked();
        for window in &windows {
            match contents(window) {
                Contents::Center => {
                    opened = true;
                    self.bring_back(window);
                }
                Contents::Banners(banners) => {
                    // It may stand beside the displays since before the lock.
                    if locked || (late && banners.is_empty()) {
                        self.bring_back(window);
                    } else {
                        self.send_away(window);
                        undecided |= banners.is_empty();
                    }
                    now.extend(banners);
                }
            }
        }
        self.looked.set(Some(Instant::now()));
        if undecided {
            self.after(Some(UNDECIDED), |worker| worker.look(true));
        }
        // Then the user has all of them before the eyes.
        if opened {
            return;
        }
        let mut ids = Vec::new();
        for element in now {
            let Some(read) = Read::new(&element) else { continue };
            ids.push(read.id.clone());
            let mut shown = self.shown.borrow_mut();
            let place = shown.iter().position(|one| one.message.id == read.id);
            if place.is_some_and(|place| read.is(&shown[place].message)) {
                continue;
            }
            let message = read.message(&element, locked, |name| self.program(name));
            let one = Shown { message: message.clone(), element };
            match place {
                Some(place) => shown[place] = one,
                None => shown.push(one),
            }
            drop(shown);
            (self.report)(Caught::Came(message));
        }
        self.forget(&ids);
    }

    /// Those that are not on this list stand no longer in their window.
    fn forget(&self, still: &[String]) {
        let mut gone = Vec::new();
        self.shown.borrow_mut().retain(|one| {
            let stays = still.contains(&one.message.id);
            if !stays {
                gone.push(one.message.id.clone());
            }
            stays
        });
        for id in gone {
            (self.report)(Caught::Gone(id));
        }
    }

    fn send_away(&self, window: &Element) {
        let Some(at) = window.position() else { return };
        let is_away = is_beside(at);
        let mut away = self.away.borrow_mut();
        if !away.iter().any(|(known, _)| known == window) {
            // An earlier run may have ended before it could bring it back. The main display begins
            // at 0.
            let home = if is_away { CGPoint::new(0.0, at.y) } else { at };
            away.push((window.clone(), home));
        }
        if !is_away {
            window.set_position(CGPoint::new(beside_displays(), at.y));
        }
    }

    fn bring_back(&self, window: &Element) {
        let mut away = self.away.borrow_mut();
        let known = away.iter().position(|(known, _)| known == window);
        let home = known.map(|place| away.remove(place).1).or_else(|| {
            // It has left for a moment and came back as another one, or an earlier run has moved it.
            let at = window.position().filter(|at| is_beside(*at))?;
            Some(CGPoint::new(0.0, at.y))
        });
        if let Some(home) = home {
            window.set_position(home);
        }
    }

    fn standing(&self, message: &Message) -> Option<Element> {
        let shown = self.shown.borrow();
        shown.iter().find(|one| one.message.id == message.id).map(|one| one.element.clone())
    }

    /// Does what a press on the notification itself does, also when it is long gone.
    fn open(&self, message: &Message) {
        let standing = self.standing(message);
        if standing.is_some_and(|element| element.perform(PRESS)) || self.open_later(message) {
            return;
        }
        if let Some(program) = &message.program {
            open_file(program);
        }
    }

    /// Finds it in the list of the system, which opens beside the displays for this moment.
    fn open_later(&self, message: &Message) -> bool {
        let Some(clock) = clock() else { return false };
        let user_has_it = || {
            let windows = self.windows();
            windows.iter().any(|window| matches!(contents(window), Contents::Center))
        };
        let open = user_has_it();
        if !open && !clock.perform(PRESS) {
            return false;
        }
        let (start, mut found, mut expanded) = (Instant::now(), false, Vec::new());
        while !found && start.elapsed() < SEARCH {
            let windows = self.windows();
            if !open {
                windows.iter().for_each(|window| self.send_away(window));
            }
            let entries: Vec<_> = windows.iter().flat_map(entries).collect();
            let wanted = entries.iter().find(|entry| {
                Read::new(entry).is_some_and(|read| {
                    read.id == message.id
                        || (read.title, read.body) == (message.title.clone(), message.body.clone())
                })
            });
            if let Some(entry) = wanted {
                // The first press on a stack only opens it.
                if is_stack(entry) && !expanded.contains(entry) {
                    expanded.push(entry.clone());
                    entry.perform(PRESS);
                } else {
                    found = entry.perform(PRESS);
                }
            } else if let Some(stack) = entries.iter().find(|entry| {
                is_stack(entry) && !expanded.contains(entry) && app_in(entry) == message.app
            }) {
                expanded.push(stack.clone());
                stack.perform(PRESS);
            }
            thread::sleep(STEP);
        }
        if !open {
            self.close_center(&clock);
        }
        found
    }

    /// It closes by itself after a press on a notification, and otherwise with the clock.
    fn close_center(&self, clock: &Element) {
        for pressed in [false, true] {
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(900) {
                let windows = self.windows();
                windows.iter().for_each(|window| self.send_away(window));
                if !windows.iter().any(|window| matches!(contents(window), Contents::Center)) {
                    return;
                }
                thread::sleep(STEP);
            }
            if !pressed {
                clock.perform(PRESS);
            }
        }
    }

    fn act(&self, message: &Message, button: &str) {
        let Some(element) = self.standing(message) else { return };
        let actions = element.actions();
        let Some(action) = actions.iter().find(|action| name_of(action) == Some(button)) else {
            return;
        };
        element.perform(action);
        // A button that asks for a text keeps the notification, and nobody sees where to type.
        thread::sleep(Duration::from_millis(500));
        self.look(false);
        if let Some(element) = self.standing(message) {
            element.perform(PRESS);
        }
    }

    fn dismiss(&self, message: &Message) {
        let Some(element) = self.standing(message) else { return };
        let closing = in_both_languages(&CLOSING);
        let actions = element.actions();
        let close = actions.iter().find(|action| {
            name_of(action).is_some_and(|name| closing.iter().any(|known| known == name))
        });
        if let Some(close) = close {
            element.perform(close);
        }
    }

    /// Where the application with this name is, if it is on this computer.
    fn program(&self, name: &str) -> Option<PathBuf> {
        if let Some(Some(known)) = self.programs.borrow().get(name)
            && known.exists()
        {
            return Some(known.clone());
        }
        let program = running_program(name).or_else(|| installed_program(name));
        self.programs.borrow_mut().insert(name.to_owned(), program.clone());
        program
    }
}

pub(super) fn process(id: &str) -> Option<i32> {
    let id = NSString::from_str(id);
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    running.firstObject().map(|program| program.processIdentifier())
}

fn is_locked() -> bool {
    let Some(session) = CGSessionCopyCurrentDictionary() else { return false };
    // SAFETY: the dictionary has strings for keys and Core Foundation objects for values.
    let session = unsafe { session.cast_unchecked::<CFString, CFType>() };
    let locked = session.get(&CFString::from_static_str("CGSSessionScreenIsLocked"));
    locked.is_some_and(|locked| locked.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
}

fn displays() -> Vec<CGRect> {
    const MOST: usize = 16;
    let (mut displays, mut count) = ([0; MOST], 0);
    // SAFETY: the list has room for as many displays as it says.
    unsafe { CGGetActiveDisplayList(MOST as u32, displays.as_mut_ptr(), &raw mut count) };
    displays.iter().take(count as usize).map(|display| CGDisplayBounds(*display)).collect()
}

/// To the right of all displays.
fn beside_displays() -> f64 {
    let edges = displays().into_iter().map(|area| area.origin.x + area.size.width);
    edges.fold(0.0, f64::max) + 200.0
}

fn is_beside(place: CGPoint) -> bool {
    (place.x - beside_displays()).abs() < 1.0
}

/// Whether the window of the notifications, which is as large as a display, is on none of them.
fn is_lost() -> bool {
    let Some(center) = process(CENTER) else { return false };
    let displays = displays();
    areas_of(center).iter().any(|area| {
        displays.iter().any(|display| display.size == area.size)
            && displays.iter().all(|display| {
                area.origin.x >= display.origin.x + display.size.width
                    || area.origin.x + area.size.width <= display.origin.x
            })
    })
}

/// Where the windows of a program are, also the hidden ones. Needs no permission.
fn areas_of(process: i32) -> Vec<CGRect> {
    let Some(windows) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionAll, 0) else {
        return Vec::new();
    };
    // SAFETY: the list has dictionaries, with strings for keys and Core Foundation objects for
    // values.
    let windows = unsafe { windows.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    // SAFETY: the constants are set by the system before any code runs.
    let (owner, bounds) = unsafe { (kCGWindowOwnerPID, kCGWindowBounds) };
    let area_of = |window: CFRetained<CFDictionary<CFString, CFType>>| {
        if window.get(owner)?.downcast_ref::<CFNumber>()?.as_i32() != Some(process) {
            return None;
        }
        let bounds = window.get(bounds)?;
        let mut area = CGRect::ZERO;
        // SAFETY: the pointer is valid during the call.
        unsafe { CGRectMakeWithDictionaryRepresentation(bounds.downcast_ref(), &raw mut area) }
            .then_some(area)
    };
    windows.iter().filter_map(area_of).collect()
}

/// Notifications and stacks of them, not what is inside of them.
fn is_entry(subrole: &str) -> bool {
    subrole.starts_with("AXNotificationCenterBanner")
        || subrole.starts_with("AXNotificationCenterAlert")
}

fn is_stack(element: &Element) -> bool {
    element.values(&["AXSubrole"]).text(0).ends_with("Stack")
}

fn app_in(element: &Element) -> String {
    Read::new(element).map(|read| read.app).unwrap_or_default()
}

/// The parts of a window level by level. `visit` returns false to stop.
fn walk(window: &Element, mut visit: impl FnMut(&str, &str, &Element) -> bool) {
    let mut level = window.values(&["AXChildren"]).elements(0);
    for _ in 0..DEPTH {
        let mut next = Vec::new();
        for element in level {
            let values = element.values(&["AXRole", "AXSubrole", "AXChildren"]);
            let (role, subrole) = (values.text(0), values.text(1));
            if !visit(&role, &subrole, &element) {
                return;
            }
            if !is_entry(&subrole) {
                next.extend(values.elements(2));
            }
        }
        level = next;
    }
}

fn contents(window: &Element) -> Contents {
    let (mut banners, mut center) = (Vec::new(), false);
    walk(window, |role, subrole, element| {
        if is_entry(subrole) {
            banners.push(element.clone());
        }
        // Notifications that come alone have nothing around them.
        center = matches!(role, "AXButton" | "AXHeading" | "AXMenuButton") && !is_entry(subrole);
        !center
    });
    if center { Contents::Center } else { Contents::Banners(banners) }
}

fn entries(window: &Element) -> Vec<Element> {
    let mut entries = Vec::new();
    walk(window, |_, subrole, element| {
        if is_entry(subrole) {
            entries.push(element.clone());
        }
        true
    });
    entries
}

/// The texts of a notification.
struct Read {
    id: String,
    app: String,
    title: String,
    subtitle: String,
    body: String,
    stays: bool,
}

impl Read {
    /// `None` while it is still empty.
    fn new(element: &Element) -> Option<Self> {
        let values = element.values(&["AXIdentifier", "AXSubrole", "AXDescription", "AXChildren"]);
        let (mut title, mut subtitle, mut body) = <(String, String, String)>::default();
        for part in values.elements(3) {
            let part = part.values(&["AXIdentifier", "AXValue"]);
            match part.text(0).as_str() {
                "title" => title = part.text(1),
                "subtitle" => subtitle = part.text(1),
                "body" => body = part.text(1),
                _ => {}
            }
        }
        let app = app_of(&values.text(2), [&title, &subtitle, &body])?.to_owned();
        let stays = values.text(1).starts_with("AXNotificationCenterAlert");
        Some(Self { id: values.text(0), app, title, subtitle, body, stays })
    }

    fn is(&self, message: &Message) -> bool {
        (&self.title, &self.subtitle, &self.body)
            == (&message.title, &message.subtitle, &message.body)
    }

    fn message(
        self,
        element: &Element,
        locked: bool,
        program: impl Fn(&str) -> Option<PathBuf>,
    ) -> Message {
        let buttons = if self.stays { own_buttons(&element.actions()) } else { Vec::new() };
        Message {
            program: program(&self.app),
            id: self.id,
            app: self.app,
            title: self.title,
            subtitle: self.subtitle,
            body: self.body,
            stays: self.stays,
            buttons,
            locked,
        }
    }
}

/// The system describes a notification as "Application, title, subtitle, text".
fn app_of<'a>(description: &'a str, texts: [&str; 3]) -> Option<&'a str> {
    let first = texts.into_iter().find(|text| !text.is_empty())?;
    let app = description.split_once(&format!(", {first}")).map(|(app, _)| app);
    // A long text may be cut there.
    let app = app.or_else(|| description.split_once(", ").map(|(app, _)| app))?;
    (!app.is_empty()).then_some(app)
}

/// Own actions are described as "Name:Answer", with more in the next lines.
fn name_of(action: &str) -> Option<&str> {
    action.lines().next()?.strip_prefix("Name:")
}

/// What the application has added to a notification, without what the system offers for all.
fn own_buttons(actions: &[String]) -> Vec<String> {
    let mut usual = in_both_languages(&CLOSING);
    usual.extend(in_both_languages(&USUAL));
    let names = actions.iter().filter_map(|action| name_of(action));
    names.filter(|name| !usual.iter().any(|known| known == name)).map(str::to_owned).collect()
}

/// In English and as the system calls them now.
fn in_both_languages(names: &[&str]) -> Vec<String> {
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(CENTER_FOLDER));
    let mut all: Vec<_> = names.iter().map(ToString::to_string).collect();
    if let Some(bundle) = bundle {
        all.extend(names.iter().map(|name| {
            bundle
                .localizedStringForKey_value_table(&NSString::from_str(name), None, None)
                .to_string()
        }));
    }
    all
}

fn clock() -> Option<Element> {
    fn find(element: &Element, depth: usize) -> Option<Element> {
        let values = element.values(&["AXIdentifier", "AXChildren"]);
        if values.text(0) == CLOCK {
            return Some(element.clone());
        }
        let parts = if depth > 0 { values.elements(1) } else { Vec::new() };
        parts.iter().find_map(|part| find(part, depth - 1))
    }
    CLOCK_OWNERS.iter().find_map(|owner| find(&Element::program(process(owner)?)?, 4))
}

fn running_program(name: &str) -> Option<PathBuf> {
    let running = NSWorkspace::sharedWorkspace().runningApplications();
    let program = running
        .iter()
        .find(|program| program.localizedName().is_some_and(|known| known.to_string() == name))?;
    Some(PathBuf::from(program.bundleURL()?.path()?.to_string()))
}

fn installed_program(name: &str) -> Option<PathBuf> {
    let mut folders: Vec<_> = [
        "/Applications",
        "/System/Applications",
        "/System/Applications/Utilities",
        "/System/Library/CoreServices",
    ]
    .map(PathBuf::from)
    .into();
    folders.extend(std::env::home_dir().map(|home| home.join("Applications")));
    folders.iter().find_map(|folder| program_in(folder, name, 1))
}

fn program_in(folder: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    let mut deeper = Vec::new();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|end| end == "app") {
            if bundle_name(&path).is_some_and(|known| known == name) {
                return Some(path);
            }
        } else if depth > 0 && path.is_dir() {
            deeper.push(path);
        }
    }
    deeper.iter().find_map(|folder| program_in(folder, name, depth - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_application_is_in_front_of_the_texts() {
        let app = |description, texts| app_of(description, texts);
        assert_eq!(app("Mail, Anna, Trip, At six?", ["Anna", "Trip", "At six?"]), Some("Mail"));
        assert_eq!(app("Chat, One, Chat, Hello", ["Chat", "", "Hello"]), Some("Chat, One"));
        assert_eq!(app("Notes, Only this", ["", "", "Only this"]), Some("Notes"));
        assert_eq!(app("Notes, A long te…", ["", "", "A long text"]), Some("Notes"));
        assert_eq!(app("Notes", ["", "", ""]), None);
        assert_eq!(app("", ["Anna", "", ""]), None);
    }

    #[test]
    fn buttons_of_the_system_are_not_those_of_the_application() {
        let actions = ["AXPress", "Name:Show\nTarget:0x0", "Name:Answer\nTarget:0x0", "Name:Close"];
        assert_eq!(own_buttons(&actions.map(str::to_owned)), ["Answer"]);
    }

    #[test]
    fn programs_are_found_by_the_name_that_the_user_sees() {
        let program = installed_program(
            &bundle_name(Path::new("/System/Applications/Notes.app")).unwrap_or_default(),
        );
        assert_eq!(program.as_deref(), Some(Path::new("/System/Applications/Notes.app")));
        assert_eq!(installed_program("No such application"), None);
    }
}
