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

    /// Percent. Little enough to keep text readable over any wallpaper. The system's own glass
    /// tint is too weak for that over a bright window.
    pub const TRANSPARENCY: u32 = 35;
    /// Beyond this, words cannot be read any more.
    pub const MOST_TRANSPARENCY: u32 = 80;

    pub fn is_dark(self) -> bool {
        matches!(self, Self::NightGlass | Self::Ink)
    }

    /// The same theme for the other half of the day.
    pub fn counterpart(self) -> Self {
        match self {
            Self::NightGlass => Self::DayGlass,
            Self::DayGlass => Self::NightGlass,
            Self::Ink => Self::Paper,
            Self::Paper => Self::Ink,
        }
    }

    pub fn is_glass(self) -> bool {
        matches!(self, Self::NightGlass | Self::DayGlass)
    }

    /// How opaque the theme colour is over the system glass, or `None` for opaque themes.
    pub fn glass_fill(self, transparency: u32) -> Option<f32> {
        let clear = transparency.min(Self::MOST_TRANSPARENCY) as f32 / 100.0;
        // Dark words suffer sooner from what is behind them.
        let clear = if self.is_dark() { clear } else { clear * 0.8 };
        self.is_glass().then_some(1.0 - clear)
    }

    /// The same for a notification. It has only a few words, and they are large, so it is clearer
    /// than the panel.
    pub fn banner_fill(self, transparency: u32) -> Option<f32> {
        let (fill, usual) = (self.glass_fill(transparency)?, self.glass_fill(Self::TRANSPARENCY)?);
        let banner = if self.is_dark() { 0.42 } else { 0.4 };
        Some(if fill < usual {
            banner * fill / usual
        } else {
            banner + (1.0 - banner) * (fill - usual) / (1.0 - usual)
        })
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
