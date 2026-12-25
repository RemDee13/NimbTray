//! Themes the user can choose from.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    #[default]
    NightGlass,
    DayGlass,
    Ink,
    Paper,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::NightGlass, Self::DayGlass, Self::Ink, Self::Paper];

    pub fn is_dark(self) -> bool {
        matches!(self, Self::NightGlass | Self::Ink)
    }

    /// How opaque the theme colour is over the system glass, or `None` for opaque themes.
    ///
    /// Strong enough to keep text readable over any wallpaper. The system's own glass tint
    /// is too weak for that over a bright window.
    pub fn glass_fill(self) -> Option<f32> {
        match self {
            Self::NightGlass => Some(0.66),
            Self::DayGlass => Some(0.72),
            Self::Ink | Self::Paper => None,
        }
    }
}

impl FromStr for Theme {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "night-glass" => Ok(Self::NightGlass),
            "day-glass" => Ok(Self::DayGlass),
            "ink" => Ok(Self::Ink),
            "paper" => Ok(Self::Paper),
            other => Err(format!(
                "unknown theme `{other}`, expected night-glass, day-glass, ink or paper"
            )),
        }
    }
}
