//! Which programs keep the computer busy, and which of them to hold back.
//!
//! Everything here is plain arithmetic on what `nimb-system` has read. Times are counted from any
//! fixed moment.

mod calm;
mod choices;
mod programs;
mod relief;

use std::{collections::HashMap, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};

pub use calm::{Calm, NOTICEABLE, heaviest};
pub use choices::{Always, Choices};
pub use programs::{CLAUDE_CODE, Program, Session, programs, session_tree};
pub use relief::{Relief, Rules, Strain};

/// Numbers are given out again, so only both together are one process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id {
    pub number: u32,
    /// When it started, in microseconds since 1970.
    pub started: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub id: Id,
    /// The number of the one that started it.
    pub parent: u32,
    pub path: PathBuf,
    /// The time that all its threads together have worked so far.
    pub worked: Duration,
    /// What it needs, in bytes, also the part that is compressed or on the disk.
    pub memory: u64,
    /// It runs in a terminal. A pause would take the terminal away from it.
    pub terminal: bool,
    /// Somebody else has put it into the background, or it was born there.
    pub eased: bool,
    /// It works in the background by its own choice.
    pub modest: bool,
}

/// How a program is held back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub enum Limit {
    /// After everybody else, and only on the slow cores.
    Ease,
    /// Percent of the whole processor.
    Share(u32),
}

impl Limit {
    /// Less would look like a program that hangs, and more is no limit.
    pub const LEAST: u32 = 5;
    pub const MOST: u32 = 95;
}

/// In the settings it is one number. 0 means that it is only eased.
impl From<u32> for Limit {
    fn from(percent: u32) -> Self {
        match percent {
            0 => Self::Ease,
            _ => Self::Share(percent.clamp(Self::LEAST, Self::MOST)),
        }
    }
}

impl From<Limit> for u32 {
    fn from(limit: Limit) -> Self {
        match limit {
            Limit::Ease => 0,
            Limit::Share(percent) => percent,
        }
    }
}

/// Why a program is left alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Its window is in front.
    Front,
    /// It listens to the microphone.
    Call,
    Sound,
    /// It is asked about every key or click, so a pause would delay all of them.
    Input,
    System,
    /// NimbTray itself.
    Own,
    /// The user does not want it.
    Kept,
}

impl Reason {
    /// It passes by itself, so a limit only waits for its end.
    pub fn passes(self) -> bool {
        matches!(self, Self::Front | Self::Call | Self::Sound | Self::Input)
    }
}

/// Turns the time that processes have worked into shares of the processor.
#[derive(Debug, Default)]
pub struct Meter {
    before: HashMap<Id, Duration>,
    at: Option<Duration>,
}

impl Meter {
    /// Shares of the whole processor, from 0 to 1. Empty at the first look.
    pub fn step(&mut self, at: Duration, cores: usize, processes: &[Process]) -> HashMap<Id, f32> {
        let elapsed = self.at.replace(at).map(|before| at.saturating_sub(before));
        let worked = processes.iter().map(|process| (process.id, process.worked)).collect();
        let before = std::mem::replace(&mut self.before, worked);
        let room = elapsed.unwrap_or_default().as_secs_f32() * cores.max(1) as f32;
        if room <= 0.0 {
            return HashMap::new();
        }
        let share = |process: &Process| {
            // One that has started since then has worked only since then.
            let before = before.get(&process.id).copied().unwrap_or_default();
            let worked = process.worked.saturating_sub(before).as_secs_f32();
            (process.id, (worked / room).min(1.0))
        };
        processes.iter().map(share).collect()
    }
}

/// Processes that were born while the program above them was held back have it as well, and keep
/// it when that one is let go. `held` are all that were ever held, and `wanted` those that still
/// are. Anything older than `since` belongs to somebody else.
pub fn left_behind(processes: &[Process], since: u64, held: &[Id], wanted: &[Id]) -> Vec<Id> {
    let by_number: HashMap<_, _> =
        processes.iter().map(|process| (process.id.number, process)).collect();
    let is_ours = |process: &Process| {
        let mut next = Some(process);
        // One whose parent is not held back has it from somebody else. Without the parent nobody
        // knows.
        let mut inherited = true;
        // A circle cannot happen, but it would be the end of the program.
        for _ in 0..64 {
            let Some(process) = next else { return inherited };
            if wanted.contains(&process.id) {
                return false;
            }
            if held.contains(&process.id) {
                return true;
            }
            inherited &= process.eased;
            if process.parent <= 1 {
                return inherited;
            }
            next = by_number.get(&process.parent).copied();
        }
        false
    };
    processes
        .iter()
        .filter(|process| process.eased && !wanted.contains(&process.id))
        .filter(|process| {
            held.contains(&process.id) || process.id.started >= since && is_ours(process)
        })
        .map(|process| process.id)
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn process(number: u32, parent: u32, path: &str) -> Process {
        Process {
            id: Id { number, started: u64::from(number) },
            parent,
            path: path.into(),
            worked: Duration::ZERO,
            memory: 1 << 20,
            terminal: false,
            eased: false,
            modest: false,
        }
    }

    #[test]
    fn work_becomes_a_share_of_the_whole_processor() {
        let mut meter = Meter::default();
        let mut one = process(1, 0, "/one");
        one.worked = Duration::from_secs(100);
        assert!(meter.step(Duration::from_secs(5), 8, &[one.clone()]).is_empty());
        one.worked += Duration::from_secs(4);
        let mut new = process(2, 1, "/two");
        new.worked = Duration::from_secs(1);
        let shares = meter.step(Duration::from_secs(7), 8, &[one.clone(), new.clone()]);
        assert_eq!((shares[&one.id], shares[&new.id]), (0.25, 0.0625));
        // The number was given out again.
        let other = Process { id: Id { started: 9, ..one.id }, worked: Duration::ZERO, ..one };
        let shares = meter.step(Duration::from_secs(8), 8, std::slice::from_ref(&other));
        assert_eq!(shares[&other.id], 0.0);
    }

    #[test]
    fn a_limit_is_one_number_in_the_settings() {
        let there_and_back = |percent: u32| u32::from(Limit::from(percent));
        assert_eq!([0, 3, 40, 200].map(there_and_back), [0, 5, 40, 95]);
    }

    #[test]
    fn children_are_let_go_with_the_program() {
        let eased = |number, parent| Process { eased: true, ..process(number, parent, "/x") };
        let id = |number: u32| Id { number, started: number.into() };
        let all = [
            // Eased by somebody else long before.
            eased(5, 1),
            eased(20, 2),
            // A child, its child, and one whose parent has ended.
            eased(21, 20),
            eased(22, 21),
            eased(23, 1),
            // Somebody who uses the same means by hand.
            process(24, 1, "/shell"),
            process(25, 24, "/shell"),
            eased(26, 24),
            eased(27, 26),
        ];
        let left = |held: &[Id], wanted: &[Id]| {
            let left = left_behind(&all, 10, held, wanted);
            left.iter().map(|id| id.number).collect::<Vec<_>>()
        };
        assert_eq!(left(&[id(20)], &[]), [20, 21, 22, 23]);
        assert_eq!(left(&[id(20)], &[id(20)]), [23], "they stay as long as the program does");
        assert_eq!(left(&[id(20), id(21)], &[id(20)]), [21, 22, 23]);
    }
}
