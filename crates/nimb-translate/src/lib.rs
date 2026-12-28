//! Translations on this computer, without a server and without a key.
//!
//! macOS 26 and later translates with languages of its own. A small program asks it, which starts
//! with the first text of a [`Session`] and ends with it. Every wish may wait for the system, so ask
//! on a thread of its own.

use std::sync::Arc;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod backend;
#[cfg(not(target_os = "macos"))]
#[path = "unsupported.rs"]
mod backend;

/// What became of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Done(String),
    /// The system knows both languages, but one of them has to be downloaded.
    Missing,
    /// The system cannot translate between them.
    Unknown,
    Failed,
}

/// Whether this system translates at all. It starts nothing.
pub fn is_available() -> bool {
    backend::is_available()
}

/// Everything that one window wants to know. Its copies belong together, so threads can work for a
/// window and find out here that it is gone.
#[derive(Debug, Clone, Default)]
pub struct Session(Arc<backend::Session>);

impl Session {
    pub fn translate(&self, text: &str, from: &str, to: &str) -> Answer {
        self.0.translate(text, from, to)
    }

    /// The language of a text. `likely` are those that can be translated, the most likely ones
    /// first. The `others` need a longer text to be recognised.
    pub fn detect(&self, text: &str, likely: &[&str], others: &[&str]) -> Option<String> {
        self.0.detect(text, likely, others)
    }

    /// Whether the system has a voice for a language.
    pub fn speaks(&self, language: &str) -> bool {
        self.0.speaks(language)
    }

    /// Reads a text aloud, or stops if it is reading. True if there is something to hear now.
    pub fn say(&self, text: &str, language: &str) -> bool {
        self.0.say(text, language, 1.0)
    }

    /// Ends the voice and everything else at once, for good.
    pub fn end(&self) {
        self.0.end();
    }
}

/// The name of a language such as "pt-BR" in the language `shown_in`, from the system.
pub fn name(language: &str, shown_in: &str) -> Option<String> {
    backend::name(language, shown_in)
}
