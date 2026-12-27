//! System calls. Every system offers the same items.

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;

#[cfg(windows)]
#[path = "windows.rs"]
mod system;

#[cfg(not(any(target_os = "macos", windows)))]
#[path = "other.rs"]
mod system;

#[cfg(any(windows, test))]
mod windows_data;

pub use system::{
    Kept, Watcher, access, bring_back, count, keep, request_access, support, take, write,
};
