//! Charge, charging state, time remaining and power source.

use std::time::Duration;

use nimb_core::support::Support;

use crate::Result;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
mod linux_status;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, test))]
mod windows_status;

#[cfg(target_os = "linux")]
use linux as backend;
#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
use unsupported as backend;
#[cfg(windows)]
use windows as backend;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Status {
    pub source: PowerSource,
    /// `None` on a computer without a battery, which is a normal state.
    pub battery: Option<Battery>,
}

/// What the computer runs on now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSource {
    Mains,
    Battery,
    /// An external uninterruptible power supply.
    Ups,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    /// From 0.0 to 1.0. `None` when the system does not know it.
    pub charge: Option<f32>,
    pub state: ChargeState,
    /// Until full while charging, until empty while discharging. `None` in the
    /// other states and while the system is still working out an estimate.
    pub time_remaining: Option<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeState {
    Charging,
    Discharging,
    Full,
    /// Connected to power, not full and not charging, for example when the
    /// system holds the charge at a limit.
    Paused,
}

/// Stays available on a computer without a battery: the status says so.
pub fn support() -> Support {
    backend::support()
}

pub fn status() -> Result<Status> {
    backend::status()
}

/// Reports every change of [`Status`] while it lives.
pub struct PowerMonitor {
    _backend: backend::Backend,
}

impl PowerMonitor {
    /// See the crate documentation for the rules of `on_change`.
    pub fn new(on_change: impl Fn(Status) + Send + Sync + 'static) -> Result<Self> {
        Ok(Self { _backend: backend::Backend::new(Box::new(on_change))? })
    }
}

/// Remembers the last status, so that repeated notifications are dropped.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
struct Observer {
    on_change: crate::Callback<Status>,
    /// `None` once the monitor is closed.
    last: std::sync::Mutex<Option<Status>>,
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
impl Observer {
    fn new(on_change: crate::Callback<Status>, status: Status) -> Self {
        Self { on_change, last: std::sync::Mutex::new(Some(status)) }
    }

    fn last(&self) -> std::sync::MutexGuard<'_, Option<Status>> {
        self.last.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn refresh(&self) {
        // A failed read keeps the last value. The next notification tries again.
        if let Ok(status) = status() {
            self.update(status);
        }
    }

    fn update(&self, status: Status) {
        {
            let mut last = self.last();
            if last.is_none_or(|last| last == status) {
                return;
            }
            *last = Some(status);
        }
        (self.on_change)(status);
    }

    fn close(&self) {
        *self.last() = None;
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn repeated_and_late_notifications_are_dropped() {
        let on_mains = Status { source: PowerSource::Mains, battery: None };
        let on_battery = Status { source: PowerSource::Battery, battery: None };
        let (sender, changes) = mpsc::channel();
        let observer = Observer::new(
            Box::new(move |status| {
                let _ = sender.send(status);
            }),
            on_mains,
        );
        observer.update(on_mains);
        observer.update(on_battery);
        observer.update(on_battery);
        observer.close();
        observer.update(on_mains);
        assert_eq!(changes.try_iter().collect::<Vec<_>>(), [on_battery]);
    }
}
