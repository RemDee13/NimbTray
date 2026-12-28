//! Which applications are open, which one is in front, and who listens to the keys.

use std::{
    path::{Path, PathBuf},
    ptr::{NonNull, null_mut},
};

use block2::RcBlock;
use objc2::{
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication,
    NSWorkspace, NSWorkspaceDidActivateApplicationNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::{
    NSBundle, NSNotification, NSNotificationCenter, NSNotificationName, NSString,
};

use crate::Program;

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

/// Where the user finds applications. The one with the windows of the system has its own place.
const PROGRAMS: [&str; 3] =
    ["/Applications", "/System/Applications", "/System/Library/CoreServices/Applications"];
const FINDER: &str = "/System/Library/CoreServices/Finder.app";
/// Folders of a manufacturer, such as the one with the utilities, and one more in them.
const DEEPEST: u32 = 2;

/// Every application that the user can open. It reads some folders, so call it on another thread.
pub fn programs() -> Vec<Program> {
    let own = std::env::home_dir().map(|home| home.join("Applications"));
    let folders = PROGRAMS.iter().map(PathBuf::from).chain(own);
    let mut found = vec![PathBuf::from(FINDER)];
    for folder in folders {
        collect(&folder, DEEPEST, &mut found);
    }
    let named = |path: PathBuf| Some(Program { name: super::bundle_name(&path)?, path });
    found.into_iter().filter_map(named).collect()
}

fn collect(folder: &Path, deep: u32, found: &mut Vec<PathBuf>) {
    // A folder that is missing or closed has nothing to show.
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_some_and(|extension| extension == "app") {
            found.push(path);
        } else if deep > 0 && path.is_dir() {
            collect(&path, deep - 1, found);
        }
    }
}

/// Where the applications are that are open and have windows.
pub fn running_programs() -> Vec<PathBuf> {
    let running = NSWorkspace::sharedWorkspace().runningApplications();
    let seen = running
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular);
    seen.filter_map(|app| Some(app.bundleURL()?.path()?.to_string().into())).collect()
}

/// Where the application is that has the keyboard.
pub fn front_app() -> Option<PathBuf> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(app.bundleURL()?.path()?.to_string().into())
}

/// The number of its process.
pub fn front_process() -> Option<u32> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    app.processIdentifier().try_into().ok()
}

/// The processes that the user can switch to.
pub fn processes_with_windows() -> Vec<u32> {
    let running = NSWorkspace::sharedWorkspace().runningApplications();
    let shown = running
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular);
    shown.filter_map(|app| app.processIdentifier().try_into().ok()).collect()
}

fn running(process: u32) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(process.try_into().ok()?)
}

/// Brings the windows of this process to the front.
pub fn bring_forward(process: u32) -> bool {
    running(process).is_some_and(|app| {
        app.unhide();
        app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows)
    })
}

/// Asks it to end, as its own menu does. It may ask the user about unsaved work, and stay.
pub fn ask_to_quit(process: u32) -> bool {
    running(process).is_some_and(|app| app.terminate())
}

/// Processes that every key or click has to pass before it arrives. One that stands still would
/// hold all of them up.
pub fn input_filters() -> Vec<u32> {
    let mut count = 0;
    // SAFETY: without a list the call only writes how many there are.
    unsafe { CGGetEventTapList(0, null_mut(), &raw mut count) };
    // Some may come between the two calls.
    let mut taps = vec![EventTap::default(); count as usize + 4];
    let room = taps.len() as u32;
    // SAFETY: the list has as much room as the call is told.
    if unsafe { CGGetEventTapList(room, taps.as_mut_ptr(), &raw mut count) } != 0 {
        return Vec::new();
    }
    taps.truncate(count as usize);
    // The others only listen, and nobody waits for them.
    let filters = taps.iter().filter(|tap| tap.enabled && tap.options == 0);
    filters.filter_map(|tap| tap.owner.try_into().ok()).collect()
}

/// `CGEventTapInformation`, whose generated form cannot be copied or be empty.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct EventTap {
    id: u32,
    point: u32,
    options: u32,
    events: u64,
    owner: libc::pid_t,
    target: libc::pid_t,
    enabled: bool,
    latencies: [f32; 3],
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetEventTapList(room: u32, taps: *mut EventTap, count: *mut u32) -> i32;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_filters_can_be_read() {
        // What is in it belongs to the computer of whoever runs this.
        assert!(input_filters().iter().all(|process| *process > 0));
        assert_eq!(size_of::<EventTap>(), 48);
    }

    #[test]
    fn nobody_has_this_number() {
        assert!(!bring_forward(u32::MAX) && !ask_to_quit(u32::MAX));
    }

    #[test]
    fn the_applications_of_the_system_are_found() {
        let programs = programs();
        let calculator = Path::new("/System/Applications/Calculator.app");
        let found = programs.iter().find(|program| program.path == calculator);
        assert!(found.is_some_and(|program| !program.name.is_empty()), "{programs:?}");
        assert!(programs.iter().any(|program| program.path.ends_with("Finder.app")));
        // Those inside of another one belong to it.
        let inside = |program: &Program| program.path.to_string_lossy().matches(".app").count() > 1;
        assert!(!programs.iter().any(inside), "{programs:?}");
    }
}
