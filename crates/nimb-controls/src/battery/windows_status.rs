//! Reads the fields of `SYSTEM_POWER_STATUS`. Separate from the system call, so
//! that the tests run on every system.

use std::time::Duration;

use super::{Battery, ChargeState, PowerSource, Status};

/// Bits of `BatteryFlag`.
const CHARGING: u8 = 8;
const NO_BATTERY: u8 = 128;
/// `BatteryFlag`, `BatteryLifePercent` and `ACLineStatus` use the same value.
const UNKNOWN: u8 = 255;
const UNKNOWN_TIME: u32 = u32::MAX;

/// `life_time` is in seconds and exists only while the battery is in use.
pub(super) fn decode(line: u8, flag: u8, percent: u8, life_time: u32) -> Status {
    let source = match line {
        0 => PowerSource::Battery,
        1 => PowerSource::Mains,
        _ => PowerSource::Unknown,
    };
    let missing = if flag == UNKNOWN { percent == UNKNOWN } else { flag & NO_BATTERY != 0 };
    if missing {
        return Status { source, battery: None };
    }
    let charging = flag != UNKNOWN && flag & CHARGING != 0;
    let state = match source {
        _ if charging => ChargeState::Charging,
        PowerSource::Mains if percent == 100 => ChargeState::Full,
        PowerSource::Mains => ChargeState::Paused,
        _ => ChargeState::Discharging,
    };
    let time_remaining = (state == ChargeState::Discharging && life_time != UNKNOWN_TIME)
        .then(|| Duration::from_secs(life_time.into()));
    let charge = (percent <= 100).then(|| f32::from(percent) / 100.0);
    Status { source, battery: Some(Battery { charge, state, time_remaining }) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(line: u8, flag: u8, percent: u8, life_time: u32) -> Battery {
        decode(line, flag, percent, life_time).battery.unwrap()
    }

    #[test]
    fn a_desktop_has_no_battery() {
        let desktop = Status { source: PowerSource::Mains, battery: None };
        assert_eq!(decode(1, NO_BATTERY, UNKNOWN, UNKNOWN_TIME), desktop);
        assert_eq!(decode(1, UNKNOWN, UNKNOWN, UNKNOWN_TIME), desktop);
    }

    #[test]
    fn discharging_has_a_time() {
        let battery = battery(0, 1, 80, 7200);
        assert_eq!(battery.charge, Some(0.8));
        assert_eq!(battery.state, ChargeState::Discharging);
        assert_eq!(battery.time_remaining, Some(Duration::from_secs(7200)));
    }

    #[test]
    fn the_time_is_unknown_right_after_unplugging() {
        assert_eq!(battery(0, 0, 50, UNKNOWN_TIME).time_remaining, None);
    }

    #[test]
    fn mains_states() {
        assert_eq!(battery(1, 8, 40, UNKNOWN_TIME).state, ChargeState::Charging);
        assert_eq!(battery(1, 8 | 1, 90, UNKNOWN_TIME).state, ChargeState::Charging);
        assert_eq!(battery(1, 1, 100, UNKNOWN_TIME).state, ChargeState::Full);
        assert_eq!(battery(1, 1, 80, UNKNOWN_TIME).state, ChargeState::Paused);
    }

    #[test]
    fn unknown_values_do_not_become_numbers() {
        assert_eq!(battery(0, 0, UNKNOWN, 60).charge, None);
        let unknown_flag = battery(0, UNKNOWN, 30, 60);
        assert_eq!(unknown_flag.state, ChargeState::Discharging);
        assert_eq!(unknown_flag.charge, Some(0.3));
    }
}
