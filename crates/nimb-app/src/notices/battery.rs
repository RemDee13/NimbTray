//! When the battery is worth a notification.

use std::time::Duration;

use nimb_controls::battery::{ChargeState, PowerSource, Status};

/// Percent. Each is told once, until the computer is connected to power again.
const LEVELS: [u32; 2] = [20, 10];
/// A full battery loses a little and is filled up again. That is not news.
const NOT_FULL: u32 = 95;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Low {
        charge: f32,
        left: Option<Duration>,
    },
    Full,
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
    pub fn step(&mut self, status: &Status) -> Option<Event> {
        let battery = status.battery?;
        let charge = battery.charge?;
        let percent = (charge * 100.0).round() as u32;
        let started = std::mem::replace(&mut self.started, true);
        if status.source == PowerSource::Battery {
            self.full = false;
            let level = LEVELS.into_iter().filter(|level| percent <= *level).min()?;
            if self.warned.is_some_and(|warned| warned <= level) {
                return None;
            }
            self.warned = Some(level);
            return started.then_some(Event::Low { charge, left: battery.time_remaining });
        }
        let warned = self.warned.take().is_some();
        let full = battery.state == ChargeState::Full || percent >= 100;
        if full && !self.full {
            self.full = true;
            return started.then_some(Event::Full);
        }
        self.full &= percent >= NOT_FULL;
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
        let step = |percent: &u32| Some((*percent, watch.step(&status(source, *percent))?));
        percents.iter().filter_map(step).collect()
    }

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
        assert_eq!(events, [(100, Event::Full)]);
        told(&mut watch, PowerSource::Battery, &[99]);
        assert_eq!(told(&mut watch, PowerSource::Mains, &[99, 100]), [(100, Event::Full)]);
    }

    #[test]
    fn nothing_is_told_about_the_moment_it_starts() {
        for (source, percent) in [(PowerSource::Battery, 5), (PowerSource::Mains, 100)] {
            assert_eq!(told(&mut Watch::default(), source, &[percent, percent]), []);
        }
        let desktop = Status { source: PowerSource::Mains, battery: None };
        assert_eq!(Watch::default().step(&desktop), None);
    }
}
