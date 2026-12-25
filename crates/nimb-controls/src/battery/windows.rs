//! The power status API. Power setting notifications call back on a system
//! thread, so this needs neither a window nor a thread of its own.

use std::{cell::Cell, ffi::c_void, ptr, sync::Arc, thread};

use nimb_core::support::Support;
use windows::Win32::{
    Foundation::HANDLE,
    System::{
        Power::{
            DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, GetSystemPowerStatus, HPOWERNOTIFY,
            PowerSettingRegisterNotification, PowerSettingUnregisterNotification,
            SYSTEM_POWER_STATUS,
        },
        SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING},
    },
    UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK,
};
use windows_core::GUID;

use super::{Observer, Status, windows_status};
use crate::{Callback, Error, Result, com::os, registry::Registry};

pub(super) fn support() -> Support {
    Support::Full
}

pub(super) fn status() -> Result<Status> {
    let mut raw = SYSTEM_POWER_STATUS::default();
    // SAFETY: `raw` outlives the call.
    unsafe { GetSystemPowerStatus(&mut raw) }.map_err(os("GetSystemPowerStatus"))?;
    Ok(windows_status::decode(
        raw.ACLineStatus,
        raw.BatteryFlag,
        raw.BatteryLifePercent,
        raw.BatteryLifeTime,
    ))
}

static OBSERVERS: Registry<Observer> = Registry::new();

thread_local! {
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
}

pub(super) struct Backend {
    id: usize,
    subscriptions: Vec<Subscription>,
}

impl Backend {
    pub(super) fn new(on_change: Callback<Status>) -> Result<Self> {
        let id = OBSERVERS.insert(Arc::new(Observer::new(on_change, status()?)));
        let mut backend = Self { id, subscriptions: Vec::new() };
        for setting in [GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING] {
            // Windows reports the current value right away, which also covers a
            // change after the first read.
            backend.subscriptions.push(Subscription::new(&setting, id)?);
        }
        Ok(backend)
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        if let Some(observer) = OBSERVERS.remove(self.id) {
            observer.close();
        }
        let subscriptions = std::mem::take(&mut self.subscriptions);
        if IN_CALLBACK.get() {
            // It is not documented whether unregistering waits for the running
            // callback, which is this one. A short-lived thread can wait. If it
            // cannot start, the closure is dropped and unregisters here.
            let _ = thread::Builder::new().spawn(move || drop(subscriptions));
        }
    }
}

struct Subscription(HPOWERNOTIFY);

impl Subscription {
    fn new(setting: &GUID, id: usize) -> Result<Self> {
        let parameters = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(power_changed),
            Context: id as *mut c_void,
        };
        let mut handle = ptr::null_mut();
        // SAFETY: with DEVICE_NOTIFY_CALLBACK the recipient is a pointer to
        // these parameters. All pointers outlive the call, and the context is
        // only a number.
        let code = unsafe {
            PowerSettingRegisterNotification(
                setting,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((&raw const parameters).cast_mut().cast()),
                &mut handle,
            )
        };
        if code.0 != 0 {
            return Err(Error::Os {
                call: "PowerSettingRegisterNotification",
                code: code.0 as i32,
            });
        }
        Ok(Self(HPOWERNOTIFY(handle as isize)))
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: the handle came from `PowerSettingRegisterNotification` and is
        // released once.
        let _ = unsafe { PowerSettingUnregisterNotification(self.0) };
    }
}

unsafe extern "system" fn power_changed(
    context: *const c_void,
    _kind: u32,
    _setting: *const c_void,
) -> u32 {
    if let Some(observer) = OBSERVERS.get(context as usize) {
        IN_CALLBACK.set(true);
        observer.refresh();
        IN_CALLBACK.set(false);
    }
    0
}
