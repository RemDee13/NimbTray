//! What the user can choose about colours, sizes and movements.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Look {
    /// The theme goes with the light and dark appearance of the system.
    pub follow_system: bool,
    /// The two themes for that.
    pub day: Theme,
    pub evening: Theme,
    /// The one colour in the interface. Without a choice it is orange.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<Colour>,
    /// Percent of the usual size of the open panel.
    pub size: u32,
    /// Percent. How much of the window behind can be seen through the glass.
    pub transparency: u32,
    pub motion: Motion,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            follow_system: false,
            day: Theme::DayGlass,
            evening: Theme::NightGlass,
            accent: None,
            size: 100,
            transparency: Theme::TRANSPARENCY,
            motion: Motion::default(),
        }
    }
}

impl Look {
    /// Smaller words cannot be read, and a larger panel does not fit on small displays.
    pub const SIZES: std::ops::RangeInclusive<u32> = 70..=150;

    pub fn zoom(&self) -> f64 {
        f64::from(self.size.clamp(*Self::SIZES.start(), *Self::SIZES.end())) / 100.0
    }

    /// The accent on dark and on light.
    pub fn accents(&self) -> (Colour, Colour) {
        self.accent.map_or((Colour::ALL[0], ORANGE_ON_LIGHT), |accent| {
            (accent.shade(true), accent.shade(false))
        })
    }

    /// The usual colour is no choice, so it stays right if it ever changes.
    pub fn pick_accent(&mut self, colour: Colour) {
        self.accent = (colour != Colour::ALL[0]).then_some(colour);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    #[default]
    System,
    Fast,
    None,
}

impl Motion {
    /// What every duration is multiplied by. `reduced` is the wish of the system.
    pub fn pace(self, reduced: bool) -> f32 {
        match self {
            Self::System if reduced => 0.0,
            Self::System => 1.0,
            Self::Fast => 0.5,
            Self::None => 0.0,
        }
    }
}

/// Red, green and blue, written as `#ff9447`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Colour(pub [u8; 3]);

/// Enough for small words, as the guidelines for accessibility ask for.
const CONTRAST: f64 = 4.5;
/// The usual accent, chosen by eye.
const ORANGE_ON_LIGHT: Colour = Colour([0xb5, 0x48, 0x00]);
const BLACK: Colour = Colour([0; 3]);
const WHITE: Colour = Colour([255; 3]);

impl Colour {
    /// The ready ones. The first one is the usual one.
    pub const ALL: [Self; 5] = [
        Self([0xff, 0x94, 0x47]),
        Self([0x4a, 0xa8, 0xff]),
        Self([0x5f, 0xd3, 0x8a]),
        Self([0xb9, 0x8c, 0xff]),
        Self([0xf4, 0xf5, 0xf7]),
    ];

    /// The same colour as light as it has to be on a dark theme, or as dark as on a light one.
    pub fn shade(self, dark: bool) -> Self {
        let (ground, towards) = if dark {
            (Self([0x0e, 0x0f, 0x11]), WHITE)
        } else {
            (Self([0xf3, 0xf4, 0xf6]), BLACK)
        };
        (0..=100)
            .map(|percent| self.mixed(towards, f64::from(percent) / 100.0))
            .find(|shade| shade.contrast(ground) >= CONTRAST)
            .unwrap_or(towards)
    }

    /// Full light. `hue` is in degrees, and without `saturation` it is white.
    fn of_hue(hue: f64, saturation: f64) -> [f64; 3] {
        [5.0, 3.0, 1.0].map(|part| {
            let place = (part + hue / 60.0) % 6.0;
            1.0 - saturation * place.min(4.0 - place).clamp(0.0, 1.0)
        })
    }

    fn mixed(self, other: Self, share: f64) -> Self {
        let mix = |index: usize| {
            let (from, to) = (f64::from(self.0[index]), f64::from(other.0[index]));
            (from + (to - from) * share).round() as u8
        };
        Self([mix(0), mix(1), mix(2)])
    }

    fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.brightness(), other.brightness());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn brightness(self) -> f64 {
        let part = |value: u8| {
            let value = f64::from(value) / 255.0;
            if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        let [red, green, blue] = self.0.map(part);
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }
}

/// A round picture of all colours in full light: red on the right, the others clockwise, and white
/// in the middle. Four premultiplied bytes for each of `side` times `side` pixels.
pub fn colour_wheel(side: usize) -> Vec<u8> {
    let radius = side as f64 / 2.0;
    let mut bytes = Vec::with_capacity(side * side * 4);
    for row in 0..side {
        for column in 0..side {
            let (x, y) = (column as f64 + 0.5 - radius, row as f64 + 0.5 - radius);
            let distance = x.hypot(y);
            let seen = (radius - distance + 0.5).clamp(0.0, 1.0);
            let hue = y.atan2(x).to_degrees().rem_euclid(360.0);
            let parts = Colour::of_hue(hue, (distance / radius).min(1.0));
            bytes.extend(parts.map(|part| (part * seen * 255.0).round() as u8));
            bytes.push((seen * 255.0).round() as u8);
        }
    }
    bytes
}

impl fmt::Display for Colour {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [red, green, blue] = self.0;
        write!(f, "#{red:02x}{green:02x}{blue:02x}")
    }
}

impl From<Colour> for String {
    fn from(colour: Colour) -> Self {
        colour.to_string()
    }
}

impl TryFrom<String> for Colour {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

/// With or without the sign in front, and also the short form `#f94`.
impl FromStr for Colour {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let digits = text.strip_prefix('#').unwrap_or(text);
        let wrong = || format!("`{text}` is no colour, expected something like #ff9447");
        let digits: Option<Vec<u8>> =
            digits.chars().map(|digit| digit.to_digit(16).map(|digit| digit as u8)).collect();
        match digits.as_deref() {
            Some([r, g, b]) => Ok(Self([r * 17, g * 17, b * 17])),
            Some([r, s, g, h, b, c]) => Ok(Self([r * 16 + s, g * 16 + h, b * 16 + c])),
            _ => Err(wrong()),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_can_be_written_in_the_usual_ways() {
        let orange = Colour::ALL[0];
        for text in ["#ff9447", "ff9447", " #FF9447 "] {
            assert_eq!(text.parse(), Ok(orange), "{text}");
        }
        assert_eq!("#f94".parse(), Ok(Colour([0xff, 0x99, 0x44])));
        assert_eq!(orange.to_string(), "#ff9447");
        for wrong in ["", "#", "orange", "#ff94", "#ff94477", "#ff944g", "#ффф"] {
            assert!(wrong.parse::<Colour>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn every_colour_can_be_read_on_every_theme() {
        let odd = ["#000000", "#ffffff", "#ffff00", "#0000ff", "#7f7f7f"];
        let odd = odd.map(|text| text.parse().unwrap());
        for colour in Colour::ALL.into_iter().chain(odd) {
            for (dark, grounds) in [(true, ["#0a0b0d", "#0e0f11"]), (false, ["#f3f4f6", "#fbfbfb"])]
            {
                let shade = colour.shade(dark);
                for ground in grounds {
                    let contrast = shade.contrast(ground.parse().unwrap());
                    assert!(contrast >= CONTRAST, "{colour} as {shade} on {ground}: {contrast}");
                }
            }
        }
        assert_eq!(Colour::ALL.map(|colour| colour.shade(true)), Colour::ALL, "as they are");
    }

    #[test]
    fn the_wheel_has_every_colour() {
        let side = 101;
        let wheel = colour_wheel(side);
        assert_eq!(wheel.len(), side * side * 4);
        let pixel = |x: usize, y: usize| &wheel[(y * side + x) * 4..][..4];
        assert_eq!(pixel(0, 0), [0; 4], "nothing outside of the circle");
        assert_eq!(pixel(50, 50), [255; 4], "white in the middle");
        let near = |x, y, wanted: [u8; 3]| {
            let found = pixel(x, y);
            assert!(found[3] == 255, "{x} {y}");
            for (found, wanted) in found.iter().zip(wanted) {
                assert!(found.abs_diff(wanted) < 12, "{x} {y}: {found} instead of {wanted}");
            }
        };
        near(99, 50, [255, 0, 0]);
        near(50, 99, [128, 255, 0]);
        near(1, 50, [0, 255, 255]);
        near(50, 1, [128, 0, 255]);
        near(75, 50, [255, 128, 128]);
        for pixel in wheel.chunks(4) {
            assert!(pixel[..3].iter().all(|part| *part <= pixel[3]), "premultiplied: {pixel:?}");
        }
    }

    #[test]
    fn a_wish_of_the_user_comes_before_the_one_of_the_system() {
        let paces = |reduced| [Motion::System, Motion::Fast, Motion::None].map(|m| m.pace(reduced));
        assert_eq!(paces(false), [1.0, 0.5, 0.0]);
        assert_eq!(paces(true), [0.0, 0.5, 0.0]);
    }

    #[test]
    fn the_size_has_limits() {
        let zoom = |size| Look { size, ..Look::default() }.zoom();
        assert_eq!([zoom(0), zoom(90), zoom(115), zoom(900)], [0.7, 0.9, 1.15, 1.5]);
    }
}
