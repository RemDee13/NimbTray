//! Translations on this computer, without a server and without a key.
//!
//! macOS 26 and later translates with languages of its own. A small program asks it, see `helper/`.
//! All other languages come from Firefox Translations when the user wants them, and an engine in
//! another process works with them. Both start with the first text of a [`Session`] that needs them
//! and end with it. Every wish may take a while, so ask on a thread of its own.

mod catalogue;
mod engine;

use std::{path::PathBuf, sync::Arc};

pub use catalogue::{Language, find, languages};
pub use engine::helper;
use engine::{Engine, Way};
use nimb_core::search::translate::same;
pub use nimb_extras::{Installed, Stop, Store, Trouble};

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod backend;
#[cfg(not(target_os = "macos"))]
#[path = "other.rs"]
mod backend;

/// The languages in a folder. They come from the releases of the program, or from another `server`
/// for a trial.
pub fn store(folder: PathBuf, server: Option<String>) -> Store {
    let store = Store::new(folder, catalogue::release(), find);
    match server {
        Some(server) => store.from(server),
        None => store,
    }
}

const ENGLISH: &str = "en";
/// Longer texts take too long here, in letters.
const LONGEST: usize = 2000;

/// What became of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Done(String),
    /// These languages have to be downloaded first, see [`find`].
    Missing(Vec<&'static str>),
    /// Nothing on this computer can translate it.
    Unknown,
    Failed,
}

/// What the system says to a text.
#[cfg_attr(not(target_os = "macos"), expect(dead_code, reason = "only macOS translates"))]
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reply {
    Done(String),
    /// It does not know a language, or does not have it here.
    Cannot,
    Failed,
}

/// Whether anything but the browser translates here.
pub fn is_available() -> bool {
    cfg!(any(target_os = "macos", target_os = "linux", windows))
}

/// Whether the system translates by itself. It starts nothing.
pub fn has_system() -> bool {
    backend::translates()
}

/// Everything that one window wants to know. Its copies belong together, so threads can work for a
/// window and find out here that it is gone.
#[derive(Debug, Clone)]
pub struct Session(Arc<Parts>);

#[derive(Debug)]
struct Parts {
    system: backend::Session,
    engine: Engine,
    store: Store,
}

/// A half of the way, which always begins or ends with English.
enum Half {
    System,
    Own(PathBuf, Way),
}

impl Session {
    pub fn new(store: Store) -> Self {
        let (system, engine) = (backend::Session::default(), Engine::default());
        Self(Arc::new(Parts { system, engine, store }))
    }

    pub fn translate(&self, text: &str, from: &str, to: &str) -> Answer {
        let system = &self.0.system;
        match system.translate(text, from, to) {
            Reply::Done(text) => Answer::Done(text),
            Reply::Cannot => self.go_our_way(text, from, to, true),
            // Our own languages can be there as well.
            Reply::Failed => match self.go_our_way(text, from, to, false) {
                Answer::Done(text) => Answer::Done(text),
                _ => Answer::Failed,
            },
        }
    }

    /// The system does not go the whole way, but a half of it if it `works`.
    fn go_our_way(&self, text: &str, from: &str, to: &str, works: bool) -> Answer {
        let Parts { system, engine, store } = &*self.0;
        let is_whole = same(from, ENGLISH) || same(to, ENGLISH);
        let halves = if is_whole { vec![(from, to)] } else { vec![(from, ENGLISH), (ENGLISH, to)] };
        let (mut plan, mut missing) = (Vec::new(), Vec::new());
        for (from, to) in halves {
            let (foreign, way) =
                if same(to, ENGLISH) { (from, Way::ToEnglish) } else { (to, Way::FromEnglish) };
            let half = if works && !is_whole && system.can(from, to) {
                Half::System
            } else if let Some(folder) = store.place_of(foreign) {
                Half::Own(folder, way)
            } else {
                let Some(language) = find(foreign) else { return Answer::Unknown };
                missing.push(language.code);
                continue;
            };
            plan.push((from, to, half));
        }
        let is_own = |(_, _, half): &(&str, &str, Half)| matches!(half, Half::Own(..));
        if text.chars().count() > LONGEST && (!missing.is_empty() || plan.iter().any(is_own)) {
            return Answer::Unknown;
        }
        if !missing.is_empty() {
            return Answer::Missing(missing);
        }
        let mut text = text.to_owned();
        for (from, to, half) in plan {
            let next = match half {
                Half::System => match system.translate(&text, from, to) {
                    Reply::Done(text) => Some(text),
                    Reply::Cannot | Reply::Failed => None,
                },
                Half::Own(folder, way) => engine.translate(&text, &folder, way),
            };
            // An empty translation is none.
            match next.filter(|next| !next.trim().is_empty()) {
                Some(next) => text = next,
                None => return Answer::Failed,
            }
        }
        Answer::Done(text)
    }

    /// The language of a text. `likely` are those that can be translated, the most likely ones
    /// first. The `others` need a longer text to be recognised.
    pub fn detect(&self, text: &str, likely: &[&str], others: &[&str]) -> Option<String> {
        self.0.system.detect(text, likely, others)
    }

    /// Those of the system's languages that are on this computer. English is not asked for, because
    /// every other one brings it.
    pub fn ready(&self, languages: &[&str]) -> Vec<String> {
        self.0.system.ready(languages)
    }

    /// Whether the system has a voice for a language.
    pub fn speaks(&self, language: &str) -> bool {
        self.0.system.speaks(language)
    }

    /// Reads a text aloud, or stops if it is reading this one. True if there is something to hear now.
    pub fn say(&self, text: &str, language: &str) -> bool {
        self.0.system.say(text, language, 1.0)
    }

    /// Ends the voice and everything else at once, for good.
    pub fn end(&self) {
        self.0.system.end();
        self.0.engine.end();
    }
}

/// The name of a language such as "pt-BR" in the language `shown_in`, from the system.
pub fn name(language: &str, shown_in: &str) -> Option<String> {
    backend::name(language, shown_in)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_that_is_not_here_has_to_come() {
        let folder = std::env::temp_dir().join("no such languages");
        let session = Session::new(store(folder, None));
        // The system knows neither of them.
        let of = |from, to| session.translate("text", from, to);
        assert_eq!(of("el", "is"), Answer::Missing(vec!["el", "is"]));
        assert_eq!(of("en", "el"), Answer::Missing(vec!["el"]));
        assert_eq!(of("el", "en-GB"), Answer::Missing(vec!["el"]));
        // Nobody knows Georgian.
        assert_eq!(of("el", "ka"), Answer::Unknown);
        let long = "text ".repeat(LONGEST);
        assert_eq!(session.translate(&long, "el", "en"), Answer::Unknown);
        session.end();
    }
}
