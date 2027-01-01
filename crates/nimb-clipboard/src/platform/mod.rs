//! System calls. Every system offers the same items.

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;

#[cfg(windows)]
#[path = "windows.rs"]
mod system;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
#[path = "other.rs"]
mod system;

#[cfg(any(target_os = "linux", all(test, unix)))]
mod linux_data;
#[cfg(target_os = "linux")]
mod linux_wayland;
#[cfg(target_os = "linux")]
mod linux_x11;
#[cfg(any(windows, test))]
mod windows_data;

/// For something that is pasted at once.
#[cfg(not(target_os = "linux"))]
pub use system::write as write_lent;
#[cfg(target_os = "linux")]
pub use system::write_lent;
pub use system::{
    Kept, Watcher, access, bring_back, count, keep, request_access, support, take, write,
};
