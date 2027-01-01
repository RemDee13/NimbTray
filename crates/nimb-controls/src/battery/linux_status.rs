//! What UPower says about the battery, in our words. No calls to the system, so it is tested
//! everywhere.

use std::time::Duration;

use super::{Battery, ChargeState, PowerSource, Status};

/// UPower puts all batteries of the computer together into one device.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Device {
    pub kind: u32,
    pub is_present: bool,
    pub state: u32,
    pub percentage: Option<f64>,
    /// Seconds. 0 means that it is not known.
    pub to_empty: i64,
    pub to_full: i64,
}

const BATTERY: u32 = 2;
const UPS: u32 = 3;

pub(super) fn status_of(on_battery: bool, device: Device) -> Status {
    let is_there = |kind| device.is_present && device.kind == kind;
    let source = match on_battery {
        false => PowerSource::Mains,
        true if is_there(UPS) => PowerSource::Ups,
        true => PowerSource::Battery,
    };
    let battery = is_there(BATTERY).then(|| {
        let charge = device.percentage.map(|percent| (percent / 100.0).clamp(0.0, 1.0) as f32);
        let state = match device.state {
            1 => ChargeState::Charging,
            // The third one is an empty battery.
            2 | 3 => ChargeState::Discharging,
            4 => ChargeState::Full,
            // It waits for the charger, for the load, or nobody knows.
            _ if on_battery => ChargeState::Discharging,
            _ if charge.is_some_and(|charge| charge > 0.995) => ChargeState::Full,
            _ => ChargeState::Paused,
        };
        let seconds = match state {
            ChargeState::Charging => device.to_full,
            ChargeState::Discharging => device.to_empty,
            ChargeState::Full | ChargeState::Paused => 0,
        };
        let seconds = u64::try_from(seconds).ok().filter(|seconds| *seconds > 0);
        Battery { charge, state, time_remaining: seconds.map(Duration::from_secs) }
    });
    Status { source, battery }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Device = Device {
        kind: BATTERY,
        is_present: true,
        state: 2,
        percentage: Some(41.0),
        to_empty: 5400,
        to_full: 0,
    };

    fn battery(on_battery: bool, device: Device) -> Battery {
        status_of(on_battery, device).battery.unwrap()
    }

    #[test]
    fn a_battery_gives_its_time() {
        let status = status_of(true, LAPTOP);
        assert_eq!(status.source, PowerSource::Battery);
        assert_eq!(
            status.battery.unwrap(),
            Battery {
                charge: Some(0.41),
                state: ChargeState::Discharging,
                time_remaining: Some(Duration::from_secs(5400)),
            }
        );
        let charging = Device { state: 1, to_empty: 0, to_full: 1200, ..LAPTOP };
        let charging = battery(false, charging);
        assert_eq!(charging.state, ChargeState::Charging);
        assert_eq!(charging.time_remaining, Some(Duration::from_secs(1200)));
        assert_eq!(battery(true, Device { to_empty: 0, ..LAPTOP }).time_remaining, None);
    }

    #[test]
    fn a_charge_that_is_held_is_paused() {
        let held = Device { state: 5, percentage: Some(80.0), ..LAPTOP };
        assert_eq!(battery(false, held).state, ChargeState::Paused);
        assert_eq!(battery(false, held).time_remaining, None);
        assert_eq!(battery(true, held).state, ChargeState::Discharging);
        let unknown = Device { state: 0, percentage: Some(100.0), ..LAPTOP };
        assert_eq!(battery(false, unknown).state, ChargeState::Full);
    }

    #[test]
    fn a_computer_without_a_battery_says_so() {
        let nothing = Device::default();
        let mains = Status { source: PowerSource::Mains, battery: None };
        assert_eq!(status_of(false, nothing), mains);
        // The place for it is empty.
        assert_eq!(status_of(false, Device { is_present: false, ..LAPTOP }), mains);
        let supply = Device { kind: UPS, ..LAPTOP };
        assert_eq!(status_of(false, supply), mains);
        assert_eq!(status_of(true, supply), Status { source: PowerSource::Ups, battery: None });
    }
}
