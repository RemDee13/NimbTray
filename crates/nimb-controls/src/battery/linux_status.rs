//! What UPower or the kernel says about the battery, in our words. No calls to the system, so it is
//! tested everywhere.

use std::{collections::HashMap, time::Duration};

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

/// One source of power as the kernel describes it: the names of its files with what is in them.
pub(super) struct Supply(pub HashMap<String, String>);

impl Supply {
    fn text(&self, name: &str) -> &str {
        self.0.get(name).map_or("", |text| text.trim())
    }

    /// Charge in one unit or another. Each battery keeps to its own.
    fn number(&self, names: [&str; 2]) -> Option<f64> {
        names.into_iter().find_map(|name| self.text(name).parse().ok())
    }

    fn is_battery(&self) -> bool {
        // A mouse or headphones have one as well.
        self.text("type") == "Battery"
            && self.text("scope") != "Device"
            && self.text("present") != "0"
    }

    fn gives_power(&self) -> bool {
        !matches!(self.text("type"), "" | "Battery")
            && self.text("scope") != "Device"
            && self.number(["online"; 2]).is_some_and(|online| online > 0.0)
    }
}

/// The same for a computer without UPower, which would have summed it up.
pub(super) fn status_of_supplies(supplies: &[Supply]) -> Status {
    let batteries: Vec<_> = supplies.iter().filter(|supply| supply.is_battery()).collect();
    let is = |status: &str| batteries.iter().any(|battery| battery.text("status") == status);
    let on_battery = is("Discharging") && !supplies.iter().any(Supply::gives_power);
    let sum = |names: [&str; 2]| -> Option<f64> {
        batteries.iter().map(|battery| battery.number(names)).sum()
    };
    let (now, full) = (sum(["energy_now", "charge_now"]), sum(["energy_full", "charge_full"]));
    let rate = sum(["power_now", "current_now"]).map(f64::abs).filter(|rate| *rate > 0.0);
    let percentage = match (now, full) {
        // Two batteries have one charge together. One alone knows it better.
        (Some(now), Some(full)) if batteries.len() > 1 && full > 0.0 => Some(now / full * 100.0),
        _ => sum(["capacity"; 2]).map(|percent| percent / batteries.len().max(1) as f64),
    };
    let seconds = |charge: Option<f64>| {
        charge.zip(rate).map_or(0, |(charge, rate)| (charge / rate * 3600.0) as i64)
    };
    let state = match () {
        () if is("Charging") => 1,
        () if is("Discharging") => 2,
        () if is("Full") => 4,
        () => 0,
    };
    let device = Device {
        kind: BATTERY,
        is_present: !batteries.is_empty(),
        state,
        percentage,
        to_empty: seconds(now),
        to_full: seconds(full.zip(now).map(|(full, now)| (full - now).max(0.0))),
    };
    status_of(on_battery, device)
}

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

    fn supply(files: &[(&str, &str)]) -> Supply {
        let own = |(name, text): &(&str, &str)| ((*name).to_owned(), format!("{text}\n"));
        Supply(files.iter().map(own).collect())
    }

    const HALF: [(&str, &str); 7] = [
        ("type", "Battery"),
        ("present", "1"),
        ("status", "Discharging"),
        ("capacity", "50"),
        ("energy_now", "20000000"),
        ("energy_full", "40000000"),
        ("power_now", "10000000"),
    ];

    #[test]
    fn the_kernel_says_the_same() {
        let plug = |online| supply(&[("type", "Mains"), ("online", online)]);
        let status = status_of_supplies(&[supply(&HALF), plug("0")]);
        assert_eq!(status.source, PowerSource::Battery);
        let battery = status.battery.unwrap();
        assert_eq!(battery.state, ChargeState::Discharging);
        assert_eq!(battery.charge, Some(0.5));
        assert_eq!(battery.time_remaining, Some(Duration::from_secs(2 * 3600)));

        let mut charging = HALF;
        charging[2].1 = "Charging";
        let status = status_of_supplies(&[supply(&charging), plug("1")]);
        assert_eq!(status.source, PowerSource::Mains);
        assert_eq!(status.battery.unwrap().state, ChargeState::Charging);
        // Held at a limit.
        charging[2].1 = "Not charging";
        let held = status_of_supplies(&[supply(&charging), plug("1")]);
        assert_eq!(held.battery.unwrap().state, ChargeState::Paused);
    }

    #[test]
    fn two_batteries_are_one_and_that_of_a_mouse_is_none() {
        let full = [
            ("type", "Battery"),
            ("status", "Full"),
            ("capacity", "100"),
            ("energy_now", "20000000"),
            ("energy_full", "20000000"),
            ("power_now", "0"),
        ];
        let mouse = [
            ("type", "Battery"),
            ("scope", "Device"),
            ("status", "Discharging"),
            ("capacity", "5"),
        ];
        let both = status_of_supplies(&[supply(&HALF), supply(&full), supply(&mouse)]);
        let battery = both.battery.unwrap();
        assert_eq!(battery.charge, Some(2.0 / 3.0));
        assert_eq!(battery.state, ChargeState::Discharging);
        assert_eq!(battery.time_remaining, Some(Duration::from_secs(4 * 3600)));

        let mains = Status { source: PowerSource::Mains, battery: None };
        assert_eq!(status_of_supplies(&[supply(&mouse)]), mains);
        assert_eq!(status_of_supplies(&[]), mains);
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
