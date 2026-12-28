//! Whether somebody is at the computer, and how the computer does. None of it needs a permission.

use std::time::Duration;

use objc2_app_kit::NSWorkspaceScreensDidSleepNotification;
use objc2_core_graphics::{
    CGDisplayIsAsleep, CGEventSource, CGEventSourceStateID, CGEventType, CGMainDisplayID,
};
use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};

use super::banner::{QuietWatch, observe_workspace};

/// How long nobody has touched a key, the mouse or the trackpad.
pub fn untouched() -> Option<Duration> {
    const ANY: CGEventType = CGEventType(u32::MAX);
    let state = CGEventSourceStateID::HIDSystemState;
    Duration::try_from_secs_f64(CGEventSource::seconds_since_last_event_type(state, ANY)).ok()
}

pub fn display_off() -> bool {
    CGDisplayIsAsleep(CGMainDisplayID())
}

/// Whether the system asks everybody to do less.
pub fn is_hot() -> bool {
    NSProcessInfo::processInfo().thermalState().0 >= NSProcessInfoThermalState::Serious.0
}

/// Calls back when the displays go dark.
pub fn watch_dark(callback: impl Fn() + 'static) -> QuietWatch {
    // SAFETY: the constant is set by AppKit before any code runs.
    observe_workspace(unsafe { NSWorkspaceScreensDidSleepNotification }, callback)
}

/// Lets everything else on the computer go first, for the rest of this process.
pub fn step_back() {
    const LAST: i32 = 20;
    // SAFETY: changes only this process and this thread. A refusal changes nothing.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, LAST);
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
}
