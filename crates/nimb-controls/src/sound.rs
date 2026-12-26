//! A short sound of the system that asks for attention.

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

/// Returns at once, while the sound plays. Its volume is what the user has chosen for alerts.
pub fn play() -> Result<()> {
    backend::play()
}
