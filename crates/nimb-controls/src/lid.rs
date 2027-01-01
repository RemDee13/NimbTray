//! Keeps a portable computer awake with the lid closed.
//!
//! On macOS no request of a program is stronger than the lid. Only the system-wide setting that
//! `pmset` calls `disablesleep` is, and it needs administrator rights. The user gives them once, for
//! exactly two commands: one that sets it and one that takes it back.
//!
//! The setting would outlive a crash, and a computer that cannot sleep gets hot in a bag. So a
//! small process of its own holds it. That one waits for the end of the app and then takes the
//! setting back, whatever the app ended from. It never wakes up in between.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{
    Hold, is_allowed, is_left_over, is_portable, keep, permission_script, removal_script,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{
    Hold, is_allowed, is_left_over, is_portable, keep, permission_script, removal_script,
};

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod unsupported;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub use unsupported::{
    Hold, is_allowed, is_left_over, is_portable, keep, permission_script, removal_script,
};

/// The first argument of the process that holds the setting. The folder follows.
pub const ARGUMENT: &str = "--hold-awake";
