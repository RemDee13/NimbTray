//! Writes down what the system does around the program, because its own mistakes often begin there.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use nimb_core::{log_error, log_event};
use objc2_app_kit::{
    NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceDidWakeNotification,
    NSWorkspaceScreensDidSleepNotification, NSWorkspaceScreensDidWakeNotification,
    NSWorkspaceWillSleepNotification,
};
use objc2_foundation::NSProcessInfo;

use super::banner::{observe_workspace, shows_desktop};

/// Longer than that, and the user has noticed.
const BUSY: Duration = Duration::from_secs(1);

pub fn system_version() -> String {
    format!("macOS {}", NSProcessInfo::processInfo().operatingSystemVersionString())
}

/// From now on, for as long as the program runs. Events only, nothing is asked regularly.
pub fn log_surroundings() {
    // SAFETY: the constants are set by AppKit before any code runs.
    let events = unsafe {
        [
            (NSWorkspaceWillSleepNotification, "the computer goes to sleep"),
            (NSWorkspaceDidWakeNotification, "the computer wakes up"),
            (NSWorkspaceScreensDidSleepNotification, "the displays go to sleep"),
            (NSWorkspaceScreensDidWakeNotification, "the displays wake up"),
        ]
    };
    let watches = events.map(|(name, text)| observe_workspace(name, move || log_event!("{text}")));
    // SAFETY: the same.
    let space = unsafe { NSWorkspaceActiveSpaceDidChangeNotification };
    let space = observe_workspace(space, || {
        let what = if shows_desktop() { "a desktop" } else { "an application in full screen" };
        log_event!("{what} is in front");
    });
    std::mem::forget((watches, space));
}

thread_local! {
    static AWAKE_SINCE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The event loop begins to work. The time of a sleeping computer does not count.
pub(super) fn wakes() {
    AWAKE_SINCE.set(Some(Instant::now()));
}

/// The event loop has done everything.
pub(super) fn sleeps() {
    let busy = AWAKE_SINCE.take().map(|since| since.elapsed());
    if let Some(busy) = busy.filter(|busy| *busy > BUSY) {
        log_error!("nothing could be pressed for {:.1} s", busy.as_secs_f64());
    }
}
