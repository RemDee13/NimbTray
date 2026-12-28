//! How much of an AI plan is left, asked from the tool the user is already signed in to.
//!
//! Nothing here opens a file with credentials or talks to a service itself. A tool is started
//! only on request, answers once and is stopped. What was used on this computer is counted from
//! the tools' own logs, in [`usage`]. That a tool is at work, and
//! for how long, is seen by [`Activity`]. The rules are in `docs/ai-limits.md`.

mod activity;
mod chatgpt;
mod claude;
mod find;
mod gemini;
mod helper;
mod job;
mod limits;
mod time;
pub mod usage;
mod version;
mod window;

use std::{path::PathBuf, time::SystemTime};

pub use activity::{Activity, Finished, Task};
pub use limits::{Ask, Limits, Options, Status};
pub use window::{Forecast, Pace, Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    Claude,
    ChatGpt,
    Gemini,
}

impl Service {
    pub const ALL: [Self; 3] = [Self::Claude, Self::ChatGpt, Self::Gemini];
}

/// What a service said about the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub plan: Option<String>,
    /// As many as the service has, in its own order.
    pub windows: Vec<Window>,
    pub read_at: SystemTime,
    pub source: Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The service's own tool answered.
    Tool,
    /// A file that the service's application saved earlier.
    SavedFile,
}

/// Why there is no fresh reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    NotInstalled,
    SignedOut { program: PathBuf },
    TooOld { program: PathBuf, found: Option<String>, needed: Option<&'static str> },
    Failed(Failure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The tool did not start or ended without an answer.
    Stopped,
    TimedOut,
    /// The tool answered in a form this version does not know.
    Unreadable,
    /// The tool works, but its service gave no limits. Often there is no network.
    NoLimits,
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

/// Short names from a service, such as a plan or a model. Anything that could be an address or
/// a sentence is dropped, so personal details never get further than this.
fn short_name(text: &str) -> Option<String> {
    let text = text.trim();
    let fits = (1..=40).contains(&text.chars().count());
    let plain = !text.contains(['@', '/', '\\']) && !text.chars().any(char::is_control);
    (fits && plain).then(|| text.to_owned())
}

/// `max_5x` becomes `Max 5x`.
fn plan_name(name: &str) -> Option<String> {
    let name = short_name(name).filter(|name| name != "unknown")?;
    let mut letters = name.chars();
    let first = letters.next()?.to_uppercase();
    Some(first.chain(letters).map(|letter| if letter == '_' { ' ' } else { letter }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_read_like_names() {
        assert_eq!(plan_name("plus").as_deref(), Some("Plus"));
        assert_eq!(plan_name("max_5x").as_deref(), Some("Max 5x"));
        assert_eq!(plan_name("unknown"), None);
        assert_eq!(plan_name("someone@example.com"), None);
    }

    #[test]
    fn personal_details_are_not_names() {
        assert_eq!(short_name(" Plus "), Some("Plus".to_owned()));
        assert_eq!(short_name("someone@example.com"), None);
        assert_eq!(short_name("/Users/someone"), None);
        assert_eq!(short_name(""), None);
        assert_eq!(short_name(&"long ".repeat(20)), None);
    }
}
