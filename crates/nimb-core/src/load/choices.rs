//! What the user can choose about it.

use serde::{Deserialize, Serialize};

use super::{Limit, Program, Rules};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Choices {
    /// Programs in the background are held back while the computer has too much to do.
    pub relief: bool,
    /// Percent of the whole processor from which on it has.
    pub start: u32,
    /// The button that does the same at once is on the page about the system.
    pub button: bool,
    pub slow: Limit,
    pub notify: bool,
    /// A small sign on the island while a program is held back.
    pub sign: bool,
    /// Never held back by itself. The key of a program, or a name that was typed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spared: Vec<String>,
    /// Held back whenever they run.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub always: Vec<Always>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Always {
    pub program: String,
    pub limit: Limit,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            relief: false,
            start: 85,
            button: true,
            slow: Limit::Ease,
            notify: true,
            sign: true,
            spared: Vec::new(),
            always: Vec::new(),
        }
    }
}

impl Choices {
    pub const LEAST_START: u32 = 40;
    /// A processor is never busier than this for long.
    pub const MOST_START: u32 = 98;

    pub fn rules(&self) -> Rules {
        let start = self.start.clamp(Self::LEAST_START, Self::MOST_START);
        Rules { start: start as f32 / 100.0 }
    }

    pub fn spares(&self, program: &Program) -> bool {
        self.spared.iter().any(|name| program.is_called(name))
    }

    pub fn limit_of(&self, program: &Program) -> Option<Limit> {
        let always = self.always.iter().find(|always| program.is_called(&always.program));
        always.map(|always| always.limit)
    }

    /// Without a limit the program is forgotten.
    pub fn set_limit(&mut self, key: &str, limit: Option<Limit>) {
        let place = self.always.iter().position(|always| always.program == key);
        match (place, limit) {
            (Some(place), Some(limit)) => self.always[place].limit = limit,
            (Some(place), None) => {
                self.always.remove(place);
            }
            (None, Some(limit)) => self.always.push(Always { program: key.into(), limit }),
            (None, None) => {}
        }
    }

    pub fn spare(&mut self, name: &str) {
        let name = name.trim();
        if !name.is_empty() && !self.spared.iter().any(|known| known.eq_ignore_ascii_case(name)) {
            self.spared.push(name.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lasting_limit_is_found_by_key_and_by_name() {
        let mut choices = Choices::default();
        let program = Program {
            key: "/Applications/Browser.app".into(),
            name: "Browser".into(),
            ..Program::default()
        };
        assert_eq!(choices.limit_of(&program), None);
        choices.set_limit(&program.key, Some(Limit::Share(25)));
        choices.set_limit(&program.key, Some(Limit::Share(50)));
        assert_eq!((choices.limit_of(&program), choices.always.len()), (Some(Limit::Share(50)), 1));
        choices.set_limit(&program.key, None);
        assert!(choices.always.is_empty());
        choices.spare(" browser ");
        choices.spare("Browser");
        assert!(choices.spares(&program) && choices.spared.len() == 1);
    }

    #[test]
    fn a_strange_start_is_brought_back() {
        let start = |start| Choices { start, ..Choices::default() }.rules().start;
        assert_eq!((start(0), start(85), start(500)), (0.4, 0.85, 0.98));
    }
}
