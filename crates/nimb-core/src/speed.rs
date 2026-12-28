//! What a speed test of the internet has found, and what that is enough for.
//!
//! Megabits say little. So each number is compared with what a thing that people do needs, and the
//! worst of them decides. Where the limits come from is in `docs/functional-spec.md`.

mod choices;
mod past;

use serde::{Deserialize, Serialize};

pub use choices::Choices;
pub use past::{Network, Past, Record};

/// Megabits per second, and milliseconds. What was not measured is `None` and is never guessed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Reading {
    pub down: f64,
    pub up: f64,
    /// To the nearest server of the test and back.
    pub idle: Option<f64>,
    /// The same while the line is full.
    pub loaded: Option<f64>,
    /// How much one answer differs from the next one.
    pub jitter: Option<f64>,
    /// Percent of what was sent.
    pub loss: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Number {
    Down,
    Up,
    Idle,
    Loaded,
    Jitter,
    Loss,
}

/// The first one is the worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Poor,
    Fair,
    Good,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Task {
    Mail,
    Photos,
    /// Video with 1080 lines.
    Hd,
    Uhd,
    Calls,
    Games,
    /// One gigabyte.
    Files,
    /// Documents and disks that are somewhere else.
    Cloud,
}

/// What a number has to be, so that the task goes well, or at all.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Need {
    number: Number,
    good: f64,
    /// `None` if a worse number alone does not spoil it.
    fair: Option<f64>,
}

/// One number of a grade.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Judged {
    pub number: Number,
    pub value: Option<f64>,
    /// From here on it is good.
    pub wanted: f64,
    /// `None` if it was not measured.
    pub grade: Option<Grade>,
}

impl Number {
    /// Of a speed, more is better.
    pub fn is_speed(self) -> bool {
        matches!(self, Self::Down | Self::Up)
    }
}

impl Reading {
    pub fn get(&self, number: Number) -> Option<f64> {
        match number {
            Number::Down => Some(self.down),
            Number::Up => Some(self.up),
            Number::Idle => self.idle,
            Number::Loaded => self.loaded,
            Number::Jitter => self.jitter,
            Number::Loss => self.loss,
        }
    }

    /// Seconds for one gigabyte.
    pub fn file_time(&self) -> f64 {
        8000.0 / self.down.max(0.001)
    }
}

const fn need(number: Number, good: f64, fair: f64) -> Need {
    Need { number, good, fair: Some(fair) }
}

const fn wish(number: Number, good: f64) -> Need {
    Need { number, good, fair: None }
}

impl Task {
    pub const ALL: [Self; 8] = [
        Self::Mail,
        Self::Photos,
        Self::Hd,
        Self::Uhd,
        Self::Calls,
        Self::Games,
        Self::Files,
        Self::Cloud,
    ];

    fn needs(self) -> &'static [Need] {
        use Number::{Down, Idle, Jitter, Loaded, Loss, Up};
        match self {
            Self::Mail => {
                const { &[need(Down, 1.0, 0.2), need(Up, 0.5, 0.1), wish(Loaded, 500.0)] }
            }
            Self::Photos => const { &[need(Down, 10.0, 2.0), need(Up, 5.0, 1.0)] },
            Self::Hd => const { &[need(Down, 10.0, 5.0)] },
            Self::Uhd => const { &[need(Down, 40.0, 15.0)] },
            Self::Calls => {
                const {
                    &[
                        need(Down, 3.0, 0.6),
                        need(Up, 3.8, 1.0),
                        need(Loaded, 150.0, 300.0),
                        need(Jitter, 40.0, 100.0),
                        wish(Loss, 2.0),
                    ]
                }
            }
            Self::Games => {
                const { &[need(Idle, 40.0, 80.0), need(Loaded, 100.0, 200.0), wish(Loss, 1.0)] }
            }
            Self::Files => const { &[need(Down, 67.0, 14.0)] },
            Self::Cloud => {
                const { &[need(Down, 10.0, 3.0), need(Up, 10.0, 3.0), need(Loaded, 150.0, 300.0)] }
            }
        }
    }

    /// The worst number decides. The numbers come in the order of what they spoil, and those that
    /// were not measured are the last.
    pub fn judge(self, reading: &Reading) -> (Grade, Vec<Judged>) {
        let judge = |need: &Need| {
            let value = reading.get(need.number);
            let reaches = |value: f64, limit: f64| {
                if need.number.is_speed() { value >= limit } else { value <= limit }
            };
            let grade = value.map(|value| match need.fair {
                _ if reaches(value, need.good) => Grade::Good,
                Some(fair) if !reaches(value, fair) => Grade::Poor,
                _ => Grade::Fair,
            });
            Judged { number: need.number, value, wanted: need.good, grade }
        };
        let mut judged: Vec<_> = self.needs().iter().map(judge).collect();
        judged.sort_by_key(|judged| judged.grade.map_or((1, Grade::Good), |grade| (0, grade)));
        let worst = judged.iter().filter_map(|judged| judged.grade).min();
        (worst.unwrap_or(Grade::Good), judged)
    }
}

/// The two numbers that say most about a grade, and one that was not measured.
pub fn telling(judged: &[Judged]) -> impl Iterator<Item = &Judged> {
    let measured = judged.iter().filter(|judged| judged.value.is_some()).take(2);
    measured.chain(judged.iter().find(|judged| judged.value.is_none()))
}

/// How much each answer differs from the one before, on average. One answer says nothing about it.
pub fn jitter(answers: &[f64]) -> Option<f64> {
    let steps: Vec<_> = answers.windows(2).map(|pair| (pair[1] - pair[0]).abs()).collect();
    (!steps.is_empty()).then(|| steps.iter().sum::<f64>() / steps.len() as f64)
}

/// The value in the middle, which one slow answer does not move.
pub fn middle(answers: &[f64]) -> Option<f64> {
    let mut answers: Vec<_> = answers.iter().copied().filter(|answer| answer.is_finite()).collect();
    answers.sort_by(f64::total_cmp);
    let half = answers.len() / 2;
    match answers.len() {
        0 => None,
        length if length % 2 == 1 => Some(answers[half]),
        _ => Some(f64::midpoint(answers[half - 1], answers[half])),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn grade(task: Task, reading: &Reading) -> Grade {
        task.judge(reading).0
    }

    /// What was measured on the computer that this was made on.
    fn fast() -> Reading {
        Reading {
            down: 450.0,
            up: 101.0,
            idle: Some(54.0),
            loaded: Some(89.0),
            jitter: Some(6.0),
            loss: None,
        }
    }

    fn slow() -> Reading {
        Reading { down: 24.0, up: 3.0, idle: Some(96.0), loaded: Some(410.0), ..Reading::default() }
    }

    #[test]
    fn a_fast_line_is_good_for_all_but_games() {
        let grades = Task::ALL.map(|task| grade(task, &fast()));
        let mut wanted = [Grade::Good; 8];
        wanted[5] = Grade::Fair;
        assert_eq!(grades, wanted);
        assert_eq!(fast().file_time().round(), 18.0);
    }

    #[test]
    fn a_slow_line_is_told_apart() {
        use Grade::{Fair, Good, Poor};
        let grades = Task::ALL.map(|task| grade(task, &slow()));
        assert_eq!(grades, [Good, Fair, Good, Fair, Poor, Poor, Fair, Poor]);
        assert_eq!((slow().file_time() / 60.0).round(), 6.0);
    }

    #[test]
    fn the_worst_number_comes_first() {
        let (_, judged) = Task::Calls.judge(&slow());
        let numbers: Vec<_> = judged.iter().map(|judged| judged.number).collect();
        use Number::{Down, Jitter, Loaded, Loss, Up};
        assert_eq!(numbers, [Loaded, Up, Down, Jitter, Loss]);
        assert_eq!(judged[0].wanted, 150.0);
        assert_eq!((judged[4].value, judged[4].grade), (None, None), "it is not made up");
        let told: Vec<_> = telling(&judged).map(|judged| judged.number).collect();
        assert_eq!(told, [Loaded, Up, Jitter]);
        let (_, judged) = Task::Hd.judge(&slow());
        assert_eq!(telling(&judged).count(), 1);
    }

    #[test]
    fn a_number_at_the_limit_still_counts() {
        let reading = Reading { down: 5.0, ..Reading::default() };
        assert_eq!(grade(Task::Hd, &reading), Grade::Fair);
        assert_eq!(grade(Task::Hd, &Reading { down: 4.9, ..reading }), Grade::Poor);
        assert_eq!(grade(Task::Hd, &Reading { down: 10.0, ..reading }), Grade::Good);
        // Slow answers alone do not keep a letter from arriving.
        let late = Reading { loaded: Some(2000.0), ..fast() };
        assert_eq!(grade(Task::Mail, &late), Grade::Fair);
    }

    #[test]
    fn answers_become_one_number() {
        assert_eq!(jitter(&[10.0]), None);
        assert_eq!(jitter(&[10.0, 14.0, 12.0]), Some(3.0));
        assert_eq!(middle(&[]), None);
        assert_eq!(middle(&[50.0, 900.0, 54.0]), Some(54.0));
        assert_eq!(middle(&[50.0, 54.0]), Some(52.0));
    }
}
