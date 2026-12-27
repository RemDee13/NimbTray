//! Keeps the island on the display with the pointer, if the user wants that.

use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    rc::{Rc, Weak},
    time::Duration,
};

use block2::RcBlock;
use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSScreen};
use slint::{Timer, TimerMode};

use super::screen::screen_at;

/// Windows can go to the display with the pointer.
pub const FOLLOWS_POINTER: bool = true;

/// A moving pointer reports up to a hundred times a second. One look in this time is enough.
const PAUSE: Duration = Duration::from_millis(250);

thread_local! {
    /// The lower left corner of the wanted display.
    static AIM: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
}

fn corner(screen: &NSScreen) -> (f64, f64) {
    let origin = screen.frame().origin;
    (origin.x, origin.y)
}

/// The wanted display, as long as it is there.
pub(super) fn aimed(mtm: MainThreadMarker) -> Option<Retained<NSScreen>> {
    let aim = AIM.get()?;
    NSScreen::screens(mtm).iter().find(|screen| corner(screen) == aim)
}

/// Takes the display with the pointer from now on, or the usual one again. Returns whether that is
/// another one than before.
pub fn aim_at_pointer(follow: bool) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let screen = if follow { screen_at(mtm, NSEvent::mouseLocation()) } else { None };
    let aim = screen.map(|screen| corner(&screen));
    AIM.replace(aim) != aim
}

/// Calls back while the pointer moves, but not more often than four times a second. Nothing runs
/// while it rests.
pub struct PointerWatch(#[allow(dead_code, reason = "stops when it is dropped")] Rc<Inner>);

struct Inner {
    on_moved: Box<dyn Fn()>,
    monitor: RefCell<Option<Retained<AnyObject>>>,
    pause: Timer,
}

impl PointerWatch {
    /// `None` with a single display, because then there is nowhere to go.
    pub fn new(on_moved: impl Fn() + 'static) -> Option<Self> {
        if NSScreen::screens(MainThreadMarker::new()?).count() < 2 {
            return None;
        }
        let inner = Rc::new(Inner {
            on_moved: Box::new(on_moved),
            monitor: RefCell::default(),
            pause: Timer::default(),
        });
        inner.listen();
        Some(Self(inner))
    }
}

impl Inner {
    fn listen(self: &Rc<Self>) {
        let moves = NSEventMask::MouseMoved | NSEventMask::LeftMouseDragged;
        let weak = Rc::downgrade(self);
        let moved = RcBlock::new(move |_: NonNull<NSEvent>| {
            let weak = Weak::clone(&weak);
            // Later, because the monitor must not end inside its own call.
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(inner) = weak.upgrade() {
                    inner.rest();
                }
            });
        });
        let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(moves, &moved);
        self.stop();
        self.monitor.replace(monitor);
    }

    /// Several moves may have been waiting, but only the first one counts.
    fn rest(self: &Rc<Self>) {
        if !self.stop() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.pause.start(TimerMode::SingleShot, PAUSE, move || {
            if let Some(inner) = weak.upgrade() {
                (inner.on_moved)();
                inner.listen();
            }
        });
    }

    fn stop(&self) -> bool {
        let monitor = self.monitor.take();
        if let Some(monitor) = &monitor {
            // SAFETY: the object came from the call above and is removed once.
            unsafe { NSEvent::removeMonitor(monitor) };
        }
        monitor.is_some()
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stop();
    }
}
