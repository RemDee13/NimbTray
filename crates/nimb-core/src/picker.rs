//! The window for emoji.

use serde::{Deserialize, Serialize};

use crate::{emoji::Tone, shortcut::Shortcut};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Picker {
    /// Opens it without the wheel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Shortcut>,
    /// It goes as soon as something was put into the text.
    pub close_after: bool,
    /// The one that was used last.
    pub tone: Tone,
}

impl Default for Picker {
    fn default() -> Self {
        Self { shortcut: None, close_after: true, tone: Tone::None }
    }
}
