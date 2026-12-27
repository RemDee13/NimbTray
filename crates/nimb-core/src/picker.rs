//! The window for emoji, moving pictures, photos and stickers.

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
    /// Asks Giphy. Nothing goes out before the user has turned it on.
    pub gifs: bool,
    /// Asks Pexels.
    pub photos: bool,
    /// Only what everybody may see.
    pub family: bool,
}

impl Default for Picker {
    fn default() -> Self {
        Self {
            shortcut: None,
            close_after: true,
            tone: Tone::None,
            gifs: false,
            photos: false,
            family: true,
        }
    }
}
