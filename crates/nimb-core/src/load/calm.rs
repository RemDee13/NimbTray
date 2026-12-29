//! The button: whatever works in the background is held back at once, for as long as it is on.

use super::Program;

/// From here on holding a program back is worth it.
pub const NOTICEABLE: f32 = 0.02;

/// Unlike the relief it waits for nothing, and it is never on after a start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calm {
    on: bool,
    held: Vec<String>,
    /// Given back by hand. They stay free until the button is pressed again.
    freed: Vec<String>,
}

impl Calm {
    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn holds(&self, key: &str) -> bool {
        self.held.iter().any(|held| held == key)
    }

    /// `held` is what somebody else holds back already.
    pub fn begin(&mut self, held: impl IntoIterator<Item = String>) {
        *self = Self { on: true, held: held.into_iter().collect(), freed: Vec::new() };
    }

    pub fn end(&mut self) {
        *self = Self::default();
    }

    pub fn give_back(&mut self, key: &str) {
        self.held.retain(|held| held != key);
        if self.on && !self.freed.iter().any(|freed| freed == key) {
            self.freed.push(key.to_owned());
        }
    }

    /// `may` says whether a program can be held back now. One that is held stays in the list while
    /// somebody works with it, because it goes back to the background afterwards. Returns the
    /// names of the new ones.
    pub fn step(&mut self, programs: &[Program], may: impl Fn(&Program) -> bool) -> Vec<String> {
        if !self.on {
            return Vec::new();
        }
        self.held.retain(|held| programs.iter().any(|program| program.key == *held));
        let found: Vec<_> = heaviest(programs, may)
            .into_iter()
            .filter(|program| !self.holds(&program.key) && !self.freed.contains(&program.key))
            .collect();
        self.held.extend(found.iter().map(|program| program.key.clone()));
        found.into_iter().map(|program| program.name.clone()).collect()
    }
}

/// What keeps the computer busy in the background, the heaviest one first.
pub fn heaviest(programs: &[Program], may: impl Fn(&Program) -> bool) -> Vec<&Program> {
    let mut found: Vec<_> = programs
        .iter()
        .filter(|program| program.share >= NOTICEABLE && !program.is_system())
        .filter(|program| !program.modest && !program.own && may(program))
        .collect();
    found.sort_by(|one, other| {
        other.share.total_cmp(&one.share).then_with(|| one.key.cmp(&other.key))
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str, share: f32) -> Program {
        Program { key: name.into(), name: name.into(), share, ..Program::default() }
    }

    #[test]
    fn it_takes_everything_noticeable_at_once() {
        let modest = Program { modest: true, ..program("backup", 0.5) };
        let own = Program { own: true, ..program("own", 0.5) };
        let system = Program { key: String::new(), ..program("", 0.4) };
        let all = [
            program("sync", 0.03),
            program("build", 0.6),
            program("chat", 0.01),
            modest,
            own,
            system,
        ];
        let mut calm = Calm::default();
        assert!(calm.step(&all, |_| true).is_empty(), "nobody has pressed it");
        calm.begin([]);
        assert_eq!(calm.step(&all, |_| true), ["build", "sync"]);
        assert!(calm.step(&all, |_| true).is_empty(), "only the new ones");
        let more = [program("build", 0.2), program("chat", 0.3)];
        assert_eq!(calm.step(&more, |_| true), ["chat"]);
        assert!(!calm.holds("sync"), "it has ended");
        calm.end();
        assert!(!calm.is_on() && !calm.holds("build"));
    }

    #[test]
    fn who_is_in_front_is_not_forgotten() {
        let all = [program("editor", 0.3), program("build", 0.3)];
        let mut calm = Calm::default();
        calm.begin([]);
        assert_eq!(calm.step(&all, |program| program.key != "editor"), ["build"]);
        assert!(calm.step(&all, |program| program.key == "editor") == ["editor"]);
        assert!(calm.holds("build") && calm.holds("editor"));
    }

    #[test]
    fn what_was_given_back_stays_free_until_the_next_press() {
        let all = [program("build", 0.6)];
        let mut calm = Calm::default();
        calm.begin(["build".to_owned()]);
        assert!(calm.holds("build") && calm.step(&all, |_| true).is_empty());
        calm.give_back("build");
        assert!(calm.step(&all, |_| true).is_empty() && !calm.holds("build"));
        calm.begin([]);
        assert_eq!(calm.step(&all, |_| true), ["build"]);
    }
}
