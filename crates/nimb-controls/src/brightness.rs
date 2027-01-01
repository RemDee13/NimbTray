//! Brightness of the built-in display. External displays are not covered.

use nimb_core::support::Support;

use crate::{Result, unit};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, test))]
mod windows_level;

#[cfg(target_os = "linux")]
use linux as backend;
#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
use unsupported as backend;
#[cfg(windows)]
use windows as backend;

/// Asks the system, so call it when the module starts and not on every frame. On
/// Windows it can take a noticeable part of a second.
pub fn support() -> Support {
    backend::support()
}

/// Controls the built-in display that is on when the handle is created. If the
/// display goes away, for example because the lid is closed, calls return an
/// error, and a new handle is needed once it is back.
pub struct Brightness(backend::Backend);

impl Brightness {
    /// See the crate documentation for the rules of `on_change`.
    pub fn new(on_change: impl Fn(f32) + Send + Sync + 'static) -> Result<Self> {
        backend::Backend::new(Box::new(on_change)).map(Self)
    }

    /// From 0.0 to 1.0, on the scale of the system's own slider.
    pub fn level(&self) -> Result<f32> {
        self.0.level()
    }

    /// Values outside 0.0..=1.0 are limited to that range.
    pub fn set_level(&self, level: f32) -> Result<()> {
        self.0.set_level(unit(level)?)
    }

    /// False if the system accepted no subscription. `on_change` then never
    /// runs, and the level has to be read when the control is shown.
    pub fn reports_changes(&self) -> bool {
        self.0.reports_changes()
    }
}
