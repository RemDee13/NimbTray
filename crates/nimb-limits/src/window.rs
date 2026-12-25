//! One limit of a plan and what follows from it.

use std::time::{Duration, SystemTime};

/// Before this share of a window has passed, the forecast jumps around too much to be useful.
const EARLIEST_FORECAST: f64 = 0.1;

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    /// What the limit covers when that is not the whole plan, such as one model.
    pub scope: Option<String>,
    /// From 0 to 100.
    pub used_percent: f64,
    pub length: Option<Duration>,
    pub resets_at: Option<SystemTime>,
}

/// How use compares with spending the limit evenly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// Percentage that even use would have reached by now.
    pub even_percent: f64,
    pub forecast: Forecast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forecast {
    LastsUntilReset,
    RunsOutIn(Duration),
}

impl Window {
    /// Keeps the percentage in range, whatever the service sent.
    pub fn new(used_percent: f64) -> Self {
        let used_percent = if used_percent.is_finite() { used_percent } else { 100.0 };
        Self {
            scope: None,
            used_percent: used_percent.clamp(0.0, 100.0),
            length: None,
            resets_at: None,
        }
    }

    /// False once the limit has started over, because the percentage says nothing after that.
    pub fn is_current(&self, read_at: SystemTime, now: SystemTime) -> bool {
        match (self.resets_at, self.length) {
            (Some(resets_at), _) => now < resets_at,
            // Without a reset time, only a reading older than the whole window is surely over.
            (None, Some(length)) => now.duration_since(read_at).is_ok_and(|age| age < length),
            (None, None) => true,
        }
    }

    /// `None` when the length or the reset time is unknown, or it is too early to tell.
    pub fn pace(&self, now: SystemTime) -> Option<Pace> {
        let length = self.length.filter(|length| !length.is_zero())?;
        let left = self.resets_at?.duration_since(now).ok()?;
        // A reset further away than the window is long means that the window has not started.
        let elapsed = length.checked_sub(left)?;
        let share = elapsed.as_secs_f64() / length.as_secs_f64();
        if share < EARLIEST_FORECAST {
            return None;
        }
        let forecast = if self.used_percent / share <= 100.0 {
            Forecast::LastsUntilReset
        } else {
            let rest = (100.0 - self.used_percent) / self.used_percent;
            Forecast::RunsOutIn(elapsed.mul_f64(rest))
        };
        Some(Pace { even_percent: share * 100.0, forecast })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 500_000 * HOUR
    }

    fn window(used_percent: f64, length: u32, left: u32) -> Window {
        Window {
            length: Some(length * HOUR),
            resets_at: Some(now() + left * HOUR),
            ..Window::new(used_percent)
        }
    }

    #[test]
    fn slow_use_lasts_and_fast_use_runs_out() {
        // Half of the time is gone.
        let pace = window(40.0, 10, 5).pace(now()).unwrap();
        assert!((pace.even_percent - 50.0).abs() < 1e-9);
        assert_eq!(pace.forecast, Forecast::LastsUntilReset);
        // 80% in five hours is 16% an hour, so the last 20% take an hour and a quarter.
        let pace = window(80.0, 10, 5).pace(now()).unwrap();
        let Forecast::RunsOutIn(rest) = pace.forecast else { panic!("{pace:?}") };
        assert!(rest.abs_diff(HOUR * 5 / 4) < Duration::from_millis(1), "{rest:?}");
    }

    #[test]
    fn there_is_no_forecast_without_facts() {
        assert_eq!(window(5.0, 100, 95).pace(now()), None, "too early");
        assert_eq!(window(5.0, 10, 11).pace(now()), None, "has not started");
        assert_eq!(Window::new(50.0).pace(now()), None, "no reset time");
        let no_length = Window { length: None, ..window(50.0, 10, 5) };
        assert_eq!(no_length.pace(now()), None);
        let zero = Window { length: Some(Duration::ZERO), ..window(50.0, 10, 0) };
        assert_eq!(zero.pace(now()), None);
        assert_eq!(window(0.0, 10, 5).pace(now()).unwrap().forecast, Forecast::LastsUntilReset);
    }

    #[test]
    fn values_disappear_after_a_reset() {
        let window = window(50.0, 10, 5);
        assert!(window.is_current(now(), now() + 4 * HOUR));
        assert!(!window.is_current(now(), now() + 5 * HOUR));
        // The saved file of the Claude application has no reset time.
        let unknown = Window { resets_at: None, ..window };
        assert!(unknown.is_current(now(), now() + 9 * HOUR));
        assert!(!unknown.is_current(now(), now() + 10 * HOUR));
        assert!(Window::new(1.0).is_current(now(), now() + 9000 * HOUR));
    }

    #[test]
    fn odd_percentages_stay_in_range() {
        for (sent, kept) in [(-3.0, 0.0), (104.2, 100.0), (f64::NAN, 100.0), (18.5, 18.5)] {
            assert_eq!(Window::new(sent).used_percent, kept);
        }
    }
}
