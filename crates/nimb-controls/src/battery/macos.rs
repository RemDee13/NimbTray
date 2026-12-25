//! IOKit power sources. IOPowerSources.h documents notify(3) keys for programs
//! without a run loop, so no thread has to wait for events here.

use std::{
    ffi::{CStr, c_char, c_int},
    sync::Arc,
    time::Duration,
};

use block2::{Block, RcBlock};
use dispatch2::{DispatchQueue, DispatchQueueAttr};
use nimb_core::support::Support;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFString, CFType};
use objc2_io_kit::{
    IOPSCopyPowerSourcesInfo, IOPSCopyPowerSourcesList, IOPSGetPowerSourceDescription,
    IOPSGetProvidingPowerSourceType,
};

use super::{Battery, ChargeState, Observer, PowerSource, Status};
use crate::{Callback, Error, Result};

/// `kIOPSNotifyTimeRemaining`: a new estimate, or another power source.
const TIME_REMAINING: &CStr = c"com.apple.system.powersources.timeremaining";
/// `kIOPSNotifyAttach`: a battery or a UPS appeared or disappeared.
const ATTACH: &CStr = c"com.apple.system.powersources.attach";

// notify(3), part of libSystem.
unsafe extern "C" {
    fn notify_register_dispatch(
        name: *const c_char,
        out_token: *mut c_int,
        queue: &DispatchQueue,
        handler: &Block<dyn Fn(c_int)>,
    ) -> u32;
    fn notify_cancel(token: c_int) -> u32;
}

pub(super) fn support() -> Support {
    Support::Full
}

pub(super) fn status() -> Result<Status> {
    let info = IOPSCopyPowerSourcesInfo()
        .ok_or(Error::Os { call: "IOPSCopyPowerSourcesInfo", code: 0 })?;
    // SAFETY: `info` is the snapshot these calls expect.
    let (providing, list) = unsafe {
        (IOPSGetProvidingPowerSourceType(Some(&info)), IOPSCopyPowerSourcesList(Some(&info)))
    };
    let source = match providing.map(|name| name.to_string()).as_deref() {
        Some("AC Power") => PowerSource::Mains,
        Some("Battery Power") => PowerSource::Battery,
        Some("UPS Power") => PowerSource::Ups,
        _ => PowerSource::Unknown,
    };
    let battery = list.and_then(|list| {
        // SAFETY: the list holds Core Foundation objects and lives until the end of the closure.
        let sources = unsafe { list.cast_unchecked::<CFType>() };
        sources.iter().find_map(|item| {
            // SAFETY: `item` comes from the list made from this snapshot.
            let description = unsafe { IOPSGetPowerSourceDescription(Some(&info), Some(&item)) }?;
            RawBattery::read(&description)
        })
    });
    Ok(Status { source, battery: battery.map(RawBattery::decode) })
}

/// The dictionary entries we use, before interpretation.
#[derive(Debug, Clone, Copy, Default)]
struct RawBattery {
    current: Option<i64>,
    max: Option<i64>,
    on_mains: bool,
    charging: bool,
    charged: bool,
    /// Minutes, -1 while the estimate is not ready.
    to_empty: Option<i64>,
    to_full: Option<i64>,
}

impl RawBattery {
    /// Returns `None` for anything that is not a built-in battery, such as a UPS.
    fn read(description: &CFDictionary) -> Option<Self> {
        // SAFETY: IOKit documents string keys and Core Foundation values.
        let entries = unsafe { description.cast_unchecked::<CFString, CFType>() };
        let get = |key: &'static str| entries.get(&CFString::from_static_str(key));
        let text = |key| Some(get(key)?.downcast_ref::<CFString>()?.to_string());
        let number = |key| get(key)?.downcast_ref::<CFNumber>()?.as_i64();
        let flag =
            |key| get(key).and_then(|value| Some(value.downcast_ref::<CFBoolean>()?.as_bool()));
        if text("Type")? != "InternalBattery" || flag("Is Present") == Some(false) {
            return None;
        }
        Some(Self {
            current: number("Current Capacity"),
            max: number("Max Capacity"),
            on_mains: text("Power Source State")? == "AC Power",
            charging: flag("Is Charging").unwrap_or(false),
            charged: flag("Is Charged").unwrap_or(false),
            to_empty: number("Time to Empty"),
            to_full: number("Time to Full Charge"),
        })
    }

    fn decode(self) -> Battery {
        let charge = match (self.current, self.max) {
            (Some(current), Some(max)) if max > 0 => {
                Some((current as f32 / max as f32).clamp(0.0, 1.0))
            }
            _ => None,
        };
        let (state, minutes) = if !self.on_mains {
            (ChargeState::Discharging, self.to_empty)
        } else if self.charged {
            (ChargeState::Full, None)
        } else if self.charging {
            (ChargeState::Charging, self.to_full)
        } else {
            (ChargeState::Paused, None)
        };
        // Zero shows up while charging starts, before the first real estimate.
        let time_remaining = minutes
            .and_then(|minutes| u64::try_from(minutes).ok())
            .filter(|minutes| *minutes > 0)
            .map(|minutes| Duration::from_secs(minutes * 60));
        Battery { charge, state, time_remaining }
    }
}

pub(super) struct Backend {
    observer: Arc<Observer>,
    _subscriptions: [Subscription; 2],
}

impl Backend {
    pub(super) fn new(on_change: Callback<Status>) -> Result<Self> {
        let observer = Arc::new(Observer::new(on_change, status()?));
        let queue = DispatchQueue::new("nimbtray.power", DispatchQueueAttr::SERIAL);
        let subscriptions = [
            Subscription::new(TIME_REMAINING, &queue, &observer)?,
            Subscription::new(ATTACH, &queue, &observer)?,
        ];
        // Catches a change between the first read and the subscription.
        let late = Arc::clone(&observer);
        queue.exec_async(move || late.refresh());
        Ok(Self { observer, _subscriptions: subscriptions })
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.observer.close();
    }
}

/// One notify(3) registration.
struct Subscription(c_int);

impl Subscription {
    fn new(name: &CStr, queue: &DispatchQueue, observer: &Arc<Observer>) -> Result<Self> {
        let observer = Arc::clone(observer);
        let handler = RcBlock::new(move |_token: c_int| observer.refresh());
        let mut token = 0;
        // SAFETY: the name and the token outlive the call. The system copies
        // the block and retains the queue until the token is cancelled.
        let status =
            unsafe { notify_register_dispatch(name.as_ptr(), &mut token, queue, &handler) };
        if status != 0 {
            return Err(Error::Os { call: "notify_register_dispatch", code: status as i32 });
        }
        Ok(Self(token))
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: the token came from `notify_register_dispatch` and is cancelled once.
        unsafe { notify_cancel(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: RawBattery = RawBattery {
        current: Some(50),
        max: Some(100),
        on_mains: true,
        charging: true,
        charged: false,
        to_empty: Some(0),
        to_full: Some(90),
    };

    #[test]
    fn charging_reports_the_time_to_full() {
        let battery = HALF.decode();
        assert_eq!(battery.charge, Some(0.5));
        assert_eq!(battery.state, ChargeState::Charging);
        assert_eq!(battery.time_remaining, Some(Duration::from_secs(90 * 60)));
    }

    #[test]
    fn discharging_reports_the_time_to_empty() {
        let raw = RawBattery { on_mains: false, charging: false, to_empty: Some(200), ..HALF };
        let battery = raw.decode();
        assert_eq!(battery.state, ChargeState::Discharging);
        assert_eq!(battery.time_remaining, Some(Duration::from_secs(200 * 60)));
    }

    #[test]
    fn missing_estimates_are_unknown() {
        for minutes in [None, Some(-1), Some(0)] {
            assert_eq!(RawBattery { to_full: minutes, ..HALF }.decode().time_remaining, None);
        }
    }

    #[test]
    fn full_and_paused_have_no_time() {
        let full = RawBattery { charging: false, charged: true, ..HALF }.decode();
        assert_eq!((full.state, full.time_remaining), (ChargeState::Full, None));
        let paused = RawBattery { charging: false, ..HALF }.decode();
        assert_eq!((paused.state, paused.time_remaining), (ChargeState::Paused, None));
    }

    #[test]
    fn broken_capacity_is_unknown() {
        assert_eq!(RawBattery { max: Some(0), ..HALF }.decode().charge, None);
        assert_eq!(RawBattery { current: None, ..HALF }.decode().charge, None);
        assert_eq!(RawBattery { current: Some(104), ..HALF }.decode().charge, Some(1.0));
    }
}
