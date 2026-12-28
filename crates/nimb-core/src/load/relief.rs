//! Holds back what works in the background while the computer has too much to do.

use std::time::Duration;

use super::Program;

/// So long it has to last. Every program that starts keeps the computer busy for a moment.
const LASTING: Duration = Duration::from_secs(9);
/// And so long there has to be room again.
const CALM: Duration = Duration::from_secs(30);
/// A program that was given back by hand is left alone for this long.
const SPARED: Duration = Duration::from_secs(60 * 60);
/// The part of the processor below which holding a program back changes nothing.
const HEAVY: f32 = 0.05;
/// Below the start it is enough, and further below there is room to let the programs go.
const ENOUGH: f32 = 0.15;
const ROOM: f32 = 0.25;
/// Bytes per second between the memory and the disk, while the system says that memory is short.
/// That it is short alone means little: on a small computer it always is.
const SWAPPING: f64 = 16e6;
/// So much says it alone. While a computer with 8 GB stood still, the system called its memory
/// short only for moments, and 160 to 280 MB went to the disk and back in every second.
const JAMMED: f64 = 64e6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// The part of the processor from which on it is too much, from 0 to 1.
    pub start: f32,
}

/// What the whole computer does now.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Strain {
    /// From 0 to 1.
    pub processor: f32,
    pub memory_short: bool,
    /// Bytes per second.
    pub swapping: f64,
}

impl Strain {
    /// The computer waits for its own memory.
    pub fn swaps(&self) -> bool {
        self.swapping >= if self.memory_short { SWAPPING } else { JAMMED }
    }

    pub fn is_too_much(&self, rules: Rules) -> bool {
        self.processor >= rules.start || self.swaps()
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Held {
    key: String,
    /// What it wanted before it was held back.
    wanted: f32,
}

/// Looks at the computer every few seconds, and says which programs to hold back.
#[derive(Debug, Clone, Default)]
pub struct Relief {
    busy_since: Option<Duration>,
    calm_since: Option<Duration>,
    held: Vec<Held>,
    spared: Vec<(String, Duration)>,
}

impl Relief {
    /// The keys of the programs, the first one first.
    pub fn held(&self) -> impl Iterator<Item = &str> {
        self.held.iter().map(|held| &*held.key)
    }

    pub fn holds(&self, key: &str) -> bool {
        self.held().any(|held| held == key)
    }

    /// The list of programs is needed for the next step. Without a reason it costs too much.
    pub fn needs_programs(&self, strain: Strain, rules: Rules) -> bool {
        !self.held.is_empty() || strain.is_too_much(rules)
    }

    /// `may` says whether a program can be held back at all. Returns true if something changed.
    pub fn step(
        &mut self,
        at: Duration,
        strain: Strain,
        rules: Rules,
        programs: &[Program],
        may: impl Fn(&Program) -> bool,
    ) -> bool {
        self.spared.retain(|(_, until)| *until > at);
        let before = self.held.len();
        let find = |key: &str| programs.iter().find(|program| program.key == key);
        // It has ended, or somebody works with it now.
        self.held.retain(|held| find(&held.key).is_some_and(&may));
        let gone = before != self.held.len();

        // What it would be without us: a program that still works would work as much as before.
        let would_be = self.held.iter().fold(strain.processor, |load, held| {
            let now = find(&held.key).map_or(0.0, |program| program.share);
            let wants = if now >= HEAVY { held.wanted.max(now) } else { now };
            load - now + wants
        });
        let calm = would_be < rules.start - ROOM && !strain.swaps();
        self.calm_since = calm.then(|| self.calm_since.unwrap_or(at));
        if let Some(since) = self.calm_since
            && at.saturating_sub(since) >= CALM
            && !self.held.is_empty()
        {
            self.held.clear();
            self.busy_since = None;
            return true;
        }

        let enough = if self.held.is_empty() { rules.start } else { rules.start - ENOUGH };
        let busy = strain.processor >= enough || strain.swaps();
        self.busy_since = busy.then(|| self.busy_since.unwrap_or(at));
        let lasts = self.busy_since.is_some_and(|since| at.saturating_sub(since) >= LASTING);
        if !lasts {
            return gone;
        }
        let candidate = programs
            .iter()
            .filter(|program| program.share >= HEAVY && !program.is_system() && !program.modest)
            .filter(|program| !self.holds(&program.key) && !self.is_spared(&program.key))
            .filter(|program| may(program))
            .max_by(|one, other| one.share.total_cmp(&other.share));
        let Some(program) = candidate else { return gone };
        self.held.push(Held { key: program.key.clone(), wanted: program.share });
        // The next one only if this one was not enough.
        self.busy_since = Some(at);
        true
    }

    fn is_spared(&self, key: &str) -> bool {
        self.spared.iter().any(|(spared, _)| spared == key)
    }

    /// The user wants it back, and does not want to say so again in a minute.
    pub fn give_back(&mut self, key: &str, at: Duration) {
        self.held.retain(|held| held.key != key);
        self.spared.retain(|(spared, _)| spared != key);
        self.spared.push((key.to_owned(), at + SPARED));
    }

    pub fn give_all_back(&mut self, at: Duration) {
        for key in self.held().map(str::to_owned).collect::<Vec<_>>() {
            self.give_back(&key, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules { start: 0.85 };

    fn program(name: &str, share: f32) -> Program {
        Program { key: name.into(), name: name.into(), share, ..Program::default() }
    }

    fn strain(processor: f32) -> Strain {
        Strain { processor, ..Strain::default() }
    }

    /// Looks every five seconds and returns what is held after each look.
    fn run(relief: &mut Relief, from: u64, programs: &[Program], loads: &[f32]) -> Vec<String> {
        let mut seen = Vec::new();
        for (index, processor) in loads.iter().enumerate() {
            let at = Duration::from_secs(from + 5 * index as u64);
            relief.step(at, strain(*processor), RULES, programs, |_| true);
            seen.push(relief.held().collect::<Vec<_>>().join("+"));
        }
        seen
    }

    #[test]
    fn it_begins_when_it_lasts_and_takes_the_heaviest() {
        let all = [program("player", 0.1), program("build", 0.6), program("sync", 0.2)];
        let mut relief = Relief::default();
        let seen = run(&mut relief, 0, &all, &[0.9, 0.5, 0.9, 0.9]);
        assert_eq!(seen, ["", "", "", ""], "only for a moment");
        let seen = run(&mut relief, 20, &all, &[0.95, 0.95, 0.95, 0.6]);
        assert_eq!(seen, ["build", "build", "build+sync", "build+sync"]);
    }

    #[test]
    fn a_program_that_still_works_is_not_let_go() {
        let mut relief = Relief::default();
        let (busy, held) = ([program("build", 0.8)], [program("build", 0.3)]);
        run(&mut relief, 0, &busy, &[0.95; 3]);
        // The computer has room only because the build is held back.
        assert!(run(&mut relief, 15, &held, &[0.4; 30]).iter().all(|held| held == "build"));
        let done = [program("build", 0.01)];
        let seen = run(&mut relief, 200, &done, &[0.1; 8]);
        assert_eq!(seen.iter().filter(|held| held.is_empty()).count(), 2, "after half a minute");
    }

    #[test]
    fn whoever_comes_to_the_front_is_free_at_once() {
        let mut relief = Relief::default();
        let all = [program("build", 0.8)];
        run(&mut relief, 0, &all, &[0.95; 3]);
        assert!(relief.holds("build"));
        let at = Duration::from_secs(15);
        assert!(relief.step(at, strain(0.95), RULES, &all, |_| false));
        assert_eq!(relief.held().count(), 0);
        // And whoever has ended is forgotten.
        run(&mut relief, 30, &all, &[0.95; 3]);
        assert!(relief.step(Duration::from_secs(60), strain(0.95), RULES, &[], |_| true));
    }

    #[test]
    fn what_was_given_back_stays_free_for_an_hour() {
        let mut relief = Relief::default();
        let all = [program("build", 0.8)];
        run(&mut relief, 0, &all, &[0.95; 3]);
        relief.give_all_back(Duration::from_secs(15));
        assert!(run(&mut relief, 20, &all, &[0.95; 10]).iter().all(String::is_empty));
        assert_eq!(run(&mut relief, 3700, &all, &[0.95; 3])[2], "build");
    }

    #[test]
    fn short_memory_counts_only_while_it_is_moved() {
        let quiet = Strain { memory_short: true, swapping: 2e6, processor: 0.3 };
        assert!(!quiet.is_too_much(RULES), "on a small computer it is always short");
        let moved = Strain { swapping: 30e6, ..quiet };
        // As it was measured, five seconds apart.
        let jam = [(true, 281e6), (false, 162e6)];
        assert!(jam.iter().all(|(memory_short, swapping)| {
            Strain { memory_short: *memory_short, swapping: *swapping, processor: 0.4 }.swaps()
        }));
        assert!(!Strain { memory_short: false, ..moved }.swaps(), "a build does that too");
        assert!(moved.is_too_much(RULES));
        assert!(!Strain { memory_short: false, ..moved }.is_too_much(RULES));

        let mut relief = Relief::default();
        let all = [program("build", 0.2), program("chat", 0.01)];
        for at in [0, 5, 10] {
            relief.step(Duration::from_secs(at), moved, RULES, &all, |_| true);
        }
        assert_eq!(relief.held().collect::<Vec<_>>(), ["build"]);
        for at in [15, 20, 25] {
            relief.step(Duration::from_secs(at), moved, RULES, &all, |_| true);
        }
        assert_eq!(relief.held().count(), 1, "the other one does nothing");
    }

    #[test]
    fn the_modest_and_the_system_are_left_alone() {
        let modest = Program { modest: true, ..program("backup", 0.5) };
        let system = Program { key: String::new(), ..program("", 0.4) };
        let mut relief = Relief::default();
        let all = [modest, system];
        assert!(run(&mut relief, 0, &all, &[0.99; 5]).iter().all(String::is_empty));
    }
}
