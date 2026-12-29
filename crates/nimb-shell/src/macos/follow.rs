//! The displays, and which of them a window belongs to.

use std::{
    cell::RefCell,
    ptr::NonNull,
    rc::{Rc, Weak},
    time::Duration,
};

use block2::RcBlock;
use nimb_core::panel::Monitor;
use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSScreen};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayModelNumber, CGDisplaySerialNumber, CGDisplayVendorNumber,
};
use objc2_foundation::{NSNumber, ns_string};
use slint::{ComponentHandle, Timer, TimerMode};

use super::{screen::screen_at, window};

/// Windows can go to the display with the pointer.
pub const FOLLOWS_POINTER: bool = true;

/// A moving pointer reports up to a hundred times a second. One look in this time is enough.
const PAUSE: Duration = Duration::from_millis(250);

thread_local! {
    /// The display for all windows that have none of their own.
    static AIM: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Two displays of one kind may have the same numbers, so the second one is counted.
pub(super) fn ids(screens: &[Retained<NSScreen>]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::with_capacity(screens.len());
    for screen in screens {
        let display = display_number(screen);
        let numbers = [
            CGDisplayVendorNumber(display),
            CGDisplayModelNumber(display),
            CGDisplaySerialNumber(display),
        ];
        let id = numbers.map(|number| format!("{number:x}")).join("-");
        let same = ids.iter().filter(|known| known.split('+').next() == Some(&id)).count();
        ids.push(if same == 0 { id } else { format!("{id}+{same}") });
    }
    ids
}

pub(super) fn display_number(screen: &NSScreen) -> CGDirectDisplayID {
    let number = screen.deviceDescription().objectForKey(ns_string!("NSScreenNumber"));
    number.and_then(|number| number.downcast::<NSNumber>().ok()).map_or(0, |it| it.as_u32())
}

/// All displays, the one with the menu bar first.
pub fn monitors(_window: &slint::Window) -> Vec<Monitor> {
    let Some(mtm) = MainThreadMarker::new() else { return Vec::new() };
    let screens = NSScreen::screens(mtm).to_vec();
    let known = screens.iter().zip(ids(&screens)).enumerate();
    known
        .map(|(index, (screen, id))| {
            let (size, scale) = (screen.frame().size, screen.backingScaleFactor());
            let pixels = |points: f64| (points * scale) as u32;
            Monitor {
                id,
                name: screen.localizedName().to_string(),
                size: (pixels(size.width), pixels(size.height)),
                primary: index == 0,
            }
        })
        .collect()
}

fn find(mtm: MainThreadMarker, id: &str) -> Option<Retained<NSScreen>> {
    let screens = NSScreen::screens(mtm).to_vec();
    let at = ids(&screens).iter().position(|known| known == id)?;
    screens.into_iter().nth(at)
}

/// The display for a window: its own one, or the one for all, as long as it is there.
pub(super) fn target(mtm: MainThreadMarker, own: Option<&str>) -> Option<Retained<NSScreen>> {
    own.and_then(|id| find(mtm, id))
        .or_else(|| AIM.with_borrow(|aim| aim.as_deref().and_then(|id| find(mtm, id))))
        .or_else(|| NSScreen::screens(mtm).firstObject())
}

/// All windows go to this display from now on, except for those with one of their own, see
/// [`pin`]. Returns whether that is another one than before.
pub fn aim(id: &str) -> bool {
    AIM.with_borrow_mut(|aim| {
        let other = aim.as_deref() != Some(id);
        if other {
            *aim = Some(id.to_owned());
        }
        other
    })
}

/// Calls `act` as soon as the window exists. Here it does from the beginning.
pub fn once_there<C: ComponentHandle + 'static>(component: &C, act: impl FnOnce(&C) + 'static) {
    act(component);
}

/// Gives a window a display of its own.
pub fn pin(window: &slint::Window, id: &str) {
    if let Some(host) = window::find(window) {
        host.pin(id);
    }
}

/// Call it before a window with a display of its own goes. Here nothing is left of it.
pub fn unpin(_window: &slint::Window) {}

/// The display with the pointer.
pub fn pointer_monitor(_window: &slint::Window) -> Option<String> {
    let mtm = MainThreadMarker::new()?;
    let screen = screen_at(mtm, NSEvent::mouseLocation())?;
    let screens = NSScreen::screens(mtm).to_vec();
    let at = screens.iter().position(|known| known.frame() == screen.frame())?;
    ids(&screens).into_iter().nth(at)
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
    pub fn new(_window: &slint::Window, on_moved: impl Fn() + 'static) -> Option<Self> {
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
