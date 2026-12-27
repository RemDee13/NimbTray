//! When the battery is worth a notification.

use std::time::Duration;

use nimb_controls::battery::{ChargeState, PowerSource, Status};

/// Percent. After the level of the user comes this one. Each is told once, until the computer is
/// connected to power again.
const LAST: u32 = 10;
/// A full battery loses a little and is filled up again. That is not news.
const LOSS: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Low {
        charge: f32,
        left: Option<Duration>,
    },
    Full {
        charge: f32,
    },
    /// A warning about a low battery is over.
    Connected,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Watch {
    /// The first reading is only where it starts from. The user has not missed anything.
    started: bool,
    warned: Option<u32>,
    full: bool,
}

impl Watch {
    /// `low` and `full` are the levels of the user in percent.
    pub fn step(&mut self, status: &Status, low: u32, full: u32) -> Option<Event> {
        let battery = status.battery?;
        let charge = battery.charge?;
        let percent = (charge * 100.0).round() as u32;
        let started = std::mem::replace(&mut self.started, true);
        if status.source == PowerSource::Battery {
            self.full = false;
            let levels = [low, LAST.min(low)];
            let level = levels.into_iter().filter(|level| percent <= *level).min()?;
            if self.warned.is_some_and(|warned| warned <= level) {
                return None;
            }
            self.warned = Some(level);
            return started.then_some(Event::Low { charge, left: battery.time_remaining });
        }
        let warned = self.warned.take().is_some();
        let whole = battery.state == ChargeState::Full || percent >= 100;
        if (whole || percent >= full) && !self.full {
            self.full = true;
            let charge = if whole { 1.0 } else { charge };
            return started.then_some(Event::Full { charge });
        }
        self.full &= percent + LOSS >= full.min(100);
        warned.then_some(Event::Connected)
    }
}

#[cfg(test)]
mod tests {
    use nimb_controls::battery::Battery;

    use super::*;

    fn status(source: PowerSource, percent: u32) -> Status {
        let state = match source {
            PowerSource::Battery => ChargeState::Discharging,
            _ if percent == 100 => ChargeState::Full,
            _ => ChargeState::Charging,
        };
        let charge = Some(percent as f32 / 100.0);
        Status { source, battery: Some(Battery { charge, state, time_remaining: None }) }
    }

    /// The percentages at which something was told.
    fn told(watch: &mut Watch, source: PowerSource, percents: &[u32]) -> Vec<(u32, Event)> {
        let step =
            |percent: &u32| Some((*percent, watch.step(&status(source, *percent), 20, 100)?));
        percents.iter().filter_map(step).collect()
    }

    const FULL: Event = Event::Full { charge: 1.0 };

    fn low(charge: f32) -> Event {
        Event::Low { charge, left: None }
    }

    #[test]
    fn a_low_battery_is_told_twice_and_not_more() {
        let mut watch = Watch::default();
        let falling: Vec<_> = (1..=30).rev().collect();
        let events = told(&mut watch, PowerSource::Battery, &falling);
        assert_eq!(events, [(20, low(0.2)), (10, low(0.1))]);
        // The estimate goes up and down a little.
        assert_eq!(told(&mut watch, PowerSource::Battery, &[11, 10, 21, 20]), []);
    }

    #[test]
    fn power_ends_the_warning_and_the_next_one_counts_again() {
        let mut watch = Watch::default();
        told(&mut watch, PowerSource::Battery, &[30, 15]);
        let events = told(&mut watch, PowerSource::Mains, &[15, 16]);
        assert_eq!(events, [(15, Event::Connected)]);
        assert_eq!(told(&mut watch, PowerSource::Battery, &[16]), [(16, low(0.16))]);
    }

    #[test]
    fn a_full_battery_is_told_once() {
        let mut watch = Watch::default();
        let events = told(&mut watch, PowerSource::Mains, &[98, 99, 100, 99, 100, 97, 100]);
        assert_eq!(events, [(100, FULL)]);
        told(&mut watch, PowerSource::Battery, &[99]);
        assert_eq!(told(&mut watch, PowerSource::Mains, &[99, 100]), [(100, FULL)]);
    }

    #[test]
    fn the_user_decides_what_is_low_and_what_is_full() {
        let told = |source, percents: &[u32], low, full| -> Vec<_> {
            let mut watch = Watch::default();
            let step = |percent: &u32| watch.step(&status(source, *percent), low, full);
            percents.iter().filter_map(step).collect()
        };
        let falling: Vec<_> = (1..=60).rev().collect();
        assert_eq!(told(PowerSource::Battery, &falling, 50, 80), [low(0.5), low(0.1)]);
        assert_eq!(told(PowerSource::Battery, &falling, 5, 80), [low(0.05)]);
        let rising: Vec<_> = (60..=100).collect();
        assert_eq!(told(PowerSource::Mains, &rising, 20, 80), [Event::Full { charge: 0.8 }]);
        let around = [79, 80, 78, 80, 76, 80, 74, 80];
        assert_eq!(told(PowerSource::Mains, &around, 20, 80).len(), 2, "a little loss is no news");
    }

    #[test]
    fn nothing_is_told_about_the_moment_it_starts() {
        for (source, percent) in [(PowerSource::Battery, 5), (PowerSource::Mains, 100)] {
            assert_eq!(told(&mut Watch::default(), source, &[percent, percent]), []);
        }
        let desktop = Status { source: PowerSource::Mains, battery: None };
        assert_eq!(Watch::default().step(&desktop, 20, 80), None);
    }
}
