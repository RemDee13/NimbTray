//! What the user can choose about it.

use serde::{Deserialize, Serialize};

use super::{Network, Past, Task};

const MEGABYTE: f64 = 1e6;
/// Megabytes per second in both directions, which few lines reach.
const FAST: f64 = 75.0;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Choices {
    pub seconds: u32,
    /// Megabytes that one test may take.
    pub most: u32,
    /// Asks before every test, and not only where the traffic costs something.
    pub always_asks: bool,
    /// Megabytes per second instead of megabits.
    pub bytes: bool,
    /// How many tests are remembered.
    pub kept: u32,
    /// What the user does not want to see a grade for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<Task>,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            seconds: 12,
            most: 1000,
            always_asks: false,
            bytes: false,
            kept: 20,
            hidden: Vec::new(),
        }
    }
}

impl Choices {
    /// In less time a fast line does not even get going.
    pub const LEAST_SECONDS: u32 = 5;
    pub const MOST_SECONDS: u32 = 60;
    pub const LEAST_MEGABYTES: u32 = 20;
    pub const MOST_MEGABYTES: u32 = 9999;
    pub const MOST_KEPT: u32 = 200;

    pub fn megabytes(&self) -> u32 {
        self.most.clamp(Self::LEAST_MEGABYTES, Self::MOST_MEGABYTES)
    }

    /// How long the next test takes, and how many megabytes it will need at most. The last test in
    /// the same network says so. Without one the line may be a fast one.
    pub fn plan(&self, past: &Past, network: Network) -> (u32, u32) {
        let seconds = self.seconds.clamp(Self::LEAST_SECONDS, Self::MOST_SECONDS);
        let most = self.megabytes();
        let known = past.pace(network).map(|bytes| bytes as f64 / MEGABYTE);
        let pace = known.unwrap_or(FAST).max(0.001);
        // A little less, because a line can be faster than the last time.
        let fits = (f64::from(most) * 0.95 / pace) as u32;
        let seconds = seconds.min(fits.max(Self::LEAST_SECONDS));
        let needs = known.map_or(most, |pace| (pace * f64::from(seconds)).ceil() as u32);
        (seconds, needs.clamp(1, most))
    }

    pub fn tasks(&self) -> impl Iterator<Item = Task> {
        Task::ALL.into_iter().filter(|task| !self.hidden.contains(task))
    }

    pub fn set_shown(&mut self, task: Task, shown: bool) {
        self.hidden.retain(|hidden| *hidden != task);
        if !shown {
            self.hidden.push(task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_is_as_long_as_the_traffic_allows() {
        let mut past = Past::default();
        let choices = Choices::default();
        assert_eq!(choices.plan(&past, Network::Wifi), (12, 1000), "nothing is known yet");
        let frugal = Choices { most: 300, ..choices.clone() };
        assert_eq!(frugal.plan(&past, Network::Wifi), (5, 300));
        past.learn(Network::Wifi, 600_000_000, 12.0);
        assert_eq!(choices.plan(&past, Network::Wifi), (12, 600));
        assert_eq!(choices.plan(&past, Network::Phone), (12, 1000), "another line");
        assert_eq!(frugal.plan(&past, Network::Wifi), (5, 250));
        past.learn(Network::Wifi, 1_800_000_000, 12.0);
        assert_eq!(choices.plan(&past, Network::Wifi), (6, 900));
        // The slowest line does not need long.
        past.learn(Network::Wifi, 5, 1.0);
        assert_eq!(choices.plan(&past, Network::Wifi), (12, 1));
    }

    #[test]
    fn grades_can_be_left_out() {
        let mut choices = Choices::default();
        choices.set_shown(Task::Games, false);
        choices.set_shown(Task::Games, false);
        assert_eq!((choices.tasks().count(), choices.hidden.len()), (7, 1));
        choices.set_shown(Task::Games, true);
        assert_eq!(choices.tasks().count(), 8);
    }
}
