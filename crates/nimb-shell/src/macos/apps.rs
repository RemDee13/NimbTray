//! Which applications are open, and which one is in front.

use std::{
    path::{Path, PathBuf},
    ptr::NonNull,
};

use block2::RcBlock;
use objc2::{
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidActivateApplicationNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::{
    NSBundle, NSNotification, NSNotificationCenter, NSNotificationName, NSString,
};

/// The system tells when an application starts or ends.
pub const FOLLOWS_APPS: bool = true;

/// The identifier of the application in this folder, which stays the same when it moves.
pub fn bundle_id(app: &Path) -> Option<String> {
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(app.to_str()?))?;
    bundle.bundleIdentifier().map(|id| id.to_string())
}

/// Those of the applications that are open.
pub fn open_among(ids: &[String]) -> Vec<String> {
    if ids.is_empty() {
        return Vec::new();
    }
    let running = NSWorkspace::sharedWorkspace().runningApplications();
    let open: Vec<_> = running
        .iter()
        .filter(|app| !app.isTerminated())
        .filter_map(|app| app.bundleIdentifier())
        .map(|id| id.to_string())
        .collect();
    ids.iter().filter(|id| open.contains(id)).cloned().collect()
}

/// Where the application is that has the keyboard.
pub fn front_app() -> Option<PathBuf> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(app.bundleURL()?.path()?.to_string().into())
}

/// Calls back after an application has started or ended, while it lives.
pub struct AppWatch(#[allow(dead_code, reason = "stops when it is dropped")] Observers);

impl AppWatch {
    pub fn new(on_change: impl Fn() + 'static) -> Self {
        // SAFETY: the constants are set by AppKit before any code runs.
        let names = unsafe {
            [
                NSWorkspaceDidLaunchApplicationNotification,
                NSWorkspaceDidTerminateApplicationNotification,
            ]
        };
        Self(Observers::new(&names, on_change))
    }
}

/// Calls back after another application has come to the front, while it lives. See [`front_app`].
pub struct FrontWatch(#[allow(dead_code, reason = "stops when it is dropped")] Observers);

impl FrontWatch {
    pub fn new(on_change: impl Fn() + 'static) -> Self {
        // SAFETY: the constant is set by AppKit before any code runs.
        let name = unsafe { NSWorkspaceDidActivateApplicationNotification };
        Self(Observers::new(&[name], on_change))
    }
}

struct Observers {
    center: Retained<NSNotificationCenter>,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Observers {
    fn new(names: &[&NSNotificationName], on_change: impl Fn() + 'static) -> Self {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| on_change());
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let observe = |name| {
            // SAFETY: AppKit posts these on the main thread, where the callback was made.
            unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            }
        };
        let observers = names.iter().copied().map(observe).collect();
        Self { center, observers }
    }
}

impl Drop for Observers {
    fn drop(&mut self) {
        for observer in &self.observers {
            // SAFETY: the observer comes from the same center and is removed once.
            unsafe { self.center.removeObserver((**observer).as_ref()) };
        }
    }
}
