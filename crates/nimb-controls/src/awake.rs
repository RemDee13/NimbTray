//! Keeps the computer awake while a guard object lives.

use nimb_core::support::Support;

use crate::Result;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(not(any(target_os = "macos", windows)))]
use unsupported as backend;
#[cfg(windows)]
use windows as backend;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The computer keeps running, the display may turn off.
    System,
    /// The display stays on, and the computer keeps running.
    Display,
}

pub fn support() -> Support {
    backend::support()
}

/// Prevents idle sleep until it is dropped. It does not stop sleep the user asks
/// for, such as closing the lid. The system also ends the effect when the
/// process exits, even after a crash.
pub struct KeepAwake {
    _backend: backend::Backend,
}

impl KeepAwake {
    pub fn new(scope: Scope) -> Result<Self> {
        Ok(Self { _backend: backend::Backend::new(scope)? })
    }
}
