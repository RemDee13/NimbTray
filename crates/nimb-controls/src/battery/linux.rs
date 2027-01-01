//! UPower knows the battery on every desktop, and tells when something about it changes.

use std::sync::Arc;

use nimb_core::support::Support;

use super::{
    Observer, Status,
    linux_status::{Device, status_of},
};
use crate::{
    Callback, Result,
    bus::{self, Watch, changes_of, get, life_of, system, values},
};

const SERVICE: &str = "org.freedesktop.UPower";
const PATH: &str = "/org/freedesktop/UPower";
const DEVICE: &str = "org.freedesktop.UPower.Device";
/// All batteries of the computer together.
const ALL: &str = "/org/freedesktop/UPower/devices/DisplayDevice";

pub(super) fn support() -> Support {
    match status() {
        Ok(_) => Support::Full,
        Err(_) => Support::Unavailable("The service UPower does not answer".into()),
    }
}

/// The first question starts the service if it does not run.
pub(super) fn status() -> Result<Status> {
    let system = system()?;
    let computer = values(&system, SERVICE, PATH, SERVICE)?;
    let device = values(&system, SERVICE, ALL, DEVICE)?;
    let device = Device {
        kind: get(&device, "Type").unwrap_or_default(),
        is_present: get(&device, "IsPresent").unwrap_or_default(),
        state: get(&device, "State").unwrap_or_default(),
        percentage: get(&device, "Percentage"),
        to_empty: get(&device, "TimeToEmpty").unwrap_or_default(),
        to_full: get(&device, "TimeToFull").unwrap_or_default(),
    };
    Ok(status_of(get(&computer, "OnBattery").unwrap_or_default(), device))
}

pub(super) struct Backend {
    observer: Arc<Observer>,
    _watch: Watch,
}

impl Backend {
    pub(super) fn new(on_change: Callback<Status>) -> Result<Self> {
        let observer = Arc::new(Observer::new(on_change, status()?));
        let rules = [changes_of(SERVICE, PATH), changes_of(SERVICE, ALL), life_of(SERVICE)];
        let told = {
            let observer = observer.clone();
            move |_: &zbus::Message| observer.refresh()
        };
        let watch = Watch::new(bus::connect_system()?, &rules, told)?;
        // It may have changed before the watch began.
        observer.refresh();
        Ok(Self { observer, _watch: watch })
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.observer.close();
    }
}
