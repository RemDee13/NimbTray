//! Keeps windows on every space.

use std::time::Duration;

use nimb_core::log_event;
use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
use slint::{Timer, TimerMode};

/// The system notices a change of the spaces of a window only between two turns of the program.
const NOTICED: Duration = Duration::from_millis(50);

/// For a window that belongs to every space.
pub(super) fn everywhere() -> NSWindowCollectionBehavior {
    NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle
}

/// Puts a window on every space again. `rule` says whether that includes the ones in full screen.
///
/// The system remembers the spaces of a window that was shown before. A hidden one can lose all of
/// them when an application leaves the full screen: from then on the system takes it for shown,
/// and nobody sees it. It gets new ones only when it stops being a window of all spaces for a
/// moment, and the system has to notice that.
pub(super) fn renew(window: Retained<NSWindow>, rule: NSWindowCollectionBehavior, settles: &Timer) {
    if !window.isOnActiveSpace() {
        // The first of the two steps brings it back to the user.
        log_event!("a window was taken from the space in front");
    }
    window.setCollectionBehavior(rule);
    settles.start(TimerMode::SingleShot, NOTICED, move || {
        window.setCollectionBehavior(everywhere() | rule);
    });
}
