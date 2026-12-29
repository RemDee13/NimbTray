//! The presenter mode: others see what is pressed, where it is clicked, and what is pointed at.
//!
//! Nothing that is typed is kept longer than it is in sight, and it is never written anywhere.

mod marks;
mod paint;
mod strokes;

use serde::{Deserialize, Serialize};

use crate::{look::Colour, panel::Monitor, search::keys, shortcut::Shortcut};

pub use marks::{Button, Mark, Marks, Point, Shape, outline};
pub use paint::{Area, Canvas, bounds, changed, paint};
pub use strokes::{Cap, Held, Line, Named, Pressed, Stroke};

/// Ctrl and Alt together write letters on some keyboards of Windows, and K is one of them.
const FIRST_KEYS: &str = if cfg!(windows) { "ctrl+alt+shift+K" } else { "ctrl+alt+K" };

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Presenting {
    /// Turns it on and off in every application.
    #[serde(with = "keys")]
    pub shortcut: Option<Shortcut>,
    pub display: On,
    /// For [`On::Chosen`].
    pub chosen: Option<String>,
    /// Whether keys are shown that go to a window on another display.
    pub from_others: bool,
    pub keys: Keys,
    pub look: Look,
    pub colour: Colour,
    /// Percent.
    pub size: u32,
    /// Seconds after the last key.
    pub keep: u32,
    pub place: Place,
    pub clicks: Clicks,
    pub click_colour: Colour,
    /// How wide a click is drawn.
    pub click_size: u32,
    /// Something round is behind the pointer all the time.
    pub halo: bool,
    pub laser: Laser,
}

impl Default for Presenting {
    fn default() -> Self {
        Self {
            shortcut: FIRST_KEYS.parse().ok(),
            display: On::default(),
            chosen: None,
            from_others: false,
            keys: Keys::default(),
            look: Look::default(),
            colour: Self::COLOURS[0],
            size: 100,
            keep: 2,
            place: Place::default(),
            clicks: Clicks::default(),
            click_colour: Self::COLOURS[1],
            click_size: 54,
            halo: false,
            laser: Laser::default(),
        }
    }
}

impl Presenting {
    /// The ready ones: white, orange, blue, red and green.
    pub const COLOURS: [Colour; 5] = [
        Colour([0xff, 0xff, 0xff]),
        Colour([0xff, 0x94, 0x47]),
        Colour([0x00, 0xd5, 0xff]),
        Colour([0xff, 0x3b, 0x30]),
        Colour([0x34, 0xc7, 0x59]),
    ];
    pub const SMALLEST: u32 = 50;
    pub const LARGEST: u32 = 250;
    pub const LONGEST: u32 = 60;
    pub const SMALLEST_CLICK: u32 = 24;
    pub const LARGEST_CLICK: u32 = 160;

    /// How many times as large as usual the keys are.
    pub fn zoom(&self) -> f64 {
        f64::from(self.size.clamp(Self::SMALLEST, Self::LARGEST)) / 100.0
    }

    /// The displays that show the keys. One that was chosen and is not connected leaves its part to
    /// the one with the menu bar.
    pub fn displays<'a>(&self, monitors: &'a [Monitor], pointer: Option<&str>) -> Vec<&'a Monitor> {
        let find = |id: Option<&str>| monitors.iter().find(|monitor| Some(&*monitor.id) == id);
        let main = || monitors.iter().find(|monitor| monitor.primary).or(monitors.first());
        match self.display {
            On::All => monitors.iter().collect(),
            On::Pointer => find(pointer).or_else(main).into_iter().collect(),
            On::Main => main().into_iter().collect(),
            On::Chosen => find(self.chosen.as_deref()).or_else(main).into_iter().collect(),
        }
    }

    /// Whether keys stay unseen while the window that gets them is on this display.
    pub fn hides_keys(&self, monitors: &[Monitor], front: Option<&str>) -> bool {
        let one = matches!(self.display, On::Main | On::Chosen);
        let Some(front) = front.filter(|_| one && !self.from_others) else { return false };
        !self.displays(monitors, None).iter().any(|monitor| monitor.id == front)
    }

    /// Whether clicks and the pointer are drawn on this display.
    pub fn draws_on(&self, monitors: &[Monitor], pointer: Option<&str>) -> bool {
        let shown = self.displays(monitors, pointer);
        pointer.is_none_or(|pointer| shown.iter().any(|monitor| monitor.id == pointer))
    }
}

/// Which displays show it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum On {
    #[default]
    Pointer,
    Main,
    All,
    Chosen,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Keys {
    #[default]
    All,
    /// Nobody sees what is written.
    Shortcuts,
    Nothing,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Look {
    #[default]
    Glass,
    /// Light ones, as on a keyboard.
    Caps,
    /// Only the signs.
    Plain,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    TopLeft,
    /// Below the island, wherever that is.
    #[default]
    Top,
    TopRight,
    BottomLeft,
    Bottom,
    BottomRight,
    /// Where the user has put it: its middle, in parts of [`Place::WHOLE`] of the display.
    Free {
        x: u16,
        y: u16,
    },
}

impl Place {
    pub const WHOLE: u16 = 10_000;
    /// The ready ones, row by row.
    pub const READY: [Self; 6] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];
    /// Between the keys and the edge of the display.
    const MARGIN: f64 = 28.0;
    const BELOW_ISLAND: f64 = 10.0;

    /// The upper left corner of something this large. `taken` is what the island or the menu bar
    /// has at the upper edge.
    pub fn corner(self, size: (f64, f64), display: (f64, f64), taken: f64) -> (f64, f64) {
        let (left, right) = (Self::MARGIN, display.0 - Self::MARGIN - size.0);
        let middle = (display.0 - size.0) / 2.0;
        let (top, bottom) = (taken + Self::BELOW_ISLAND, display.1 - Self::MARGIN - size.1);
        let (x, y) = match self {
            Self::TopLeft => (left, top),
            Self::Top => (middle, top),
            Self::TopRight => (right, top),
            Self::BottomLeft => (left, bottom),
            Self::Bottom => (middle, bottom),
            Self::BottomRight => (right, bottom),
            Self::Free { x, y } => {
                let part = |part: u16, whole: f64| f64::from(part) / f64::from(Self::WHOLE) * whole;
                (part(x, display.0) - size.0 / 2.0, part(y, display.1) - size.1 / 2.0)
            }
        };
        let inside = |value: f64, size: f64, whole: f64| value.min(whole - size).max(0.0);
        (inside(x, size.0, display.0), inside(y, size.1, display.1))
    }

    /// The place of something whose middle is here.
    pub fn free(middle: (f64, f64), display: (f64, f64)) -> Self {
        let part = |value: f64, whole: f64| {
            (value / whole.max(1.0) * f64::from(Self::WHOLE)).round().clamp(0.0, 10_000.0) as u16
        };
        Self::Free { x: part(middle.0, display.0), y: part(middle.1, display.1) }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Clicks {
    #[default]
    Ring,
    Wave,
    Dot,
    Nothing,
}

/// Points at something instead of clicking it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Laser {
    pub kind: LaserKind,
    /// It is there as long as this key is down.
    pub hold: HoldKey,
    /// Turns it on and off.
    #[serde(with = "keys")]
    pub shortcut: Option<Shortcut>,
    pub colour: Colour,
    /// Percent.
    pub size: u32,
    /// The key works without the presenter mode as well.
    pub always: bool,
}

impl Default for Laser {
    fn default() -> Self {
        Self {
            kind: LaserKind::default(),
            hold: HoldKey::default(),
            shortcut: None,
            colour: Presenting::COLOURS[3],
            size: 100,
            always: false,
        }
    }
}

impl Laser {
    pub fn zoom(&self) -> f64 {
        f64::from(self.size.clamp(Presenting::SMALLEST, Presenting::LARGEST)) / 100.0
    }

    /// Whether a key turns it on while it is down.
    pub fn is_held(&self) -> bool {
        self.kind != LaserKind::Nothing && self.hold != HoldKey::Nothing
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LaserKind {
    /// A dot that leaves a trail.
    #[default]
    Dot,
    /// Everything else gets dark.
    Spotlight,
    Nothing,
}

/// A key that does nothing by itself, so holding it down disturbs nobody.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HoldKey {
    Nothing,
    RightOption,
    RightCommand,
    RightControl,
    RightShift,
    LeftOption,
    LeftCommand,
    LeftControl,
    LeftShift,
    Fn,
}

impl Default for HoldKey {
    fn default() -> Self {
        // On Windows the right Alt writes letters, and either of them opens a menu.
        if cfg!(windows) { Self::RightControl } else { Self::RightOption }
    }
}

impl HoldKey {
    /// What this system offers, the usual one first. On Windows, Alt and the Windows key do
    /// something when they are let go.
    pub fn offered() -> &'static [Self] {
        const MAC: [HoldKey; 10] = [
            HoldKey::RightOption,
            HoldKey::RightCommand,
            HoldKey::RightControl,
            HoldKey::RightShift,
            HoldKey::LeftOption,
            HoldKey::LeftCommand,
            HoldKey::LeftControl,
            HoldKey::LeftShift,
            HoldKey::Fn,
            HoldKey::Nothing,
        ];
        const WINDOWS: [HoldKey; 5] = [
            HoldKey::RightControl,
            HoldKey::RightShift,
            HoldKey::LeftControl,
            HoldKey::LeftShift,
            HoldKey::Nothing,
        ];
        if cfg!(windows) { &WINDOWS } else { &MAC }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitors() -> Vec<Monitor> {
        let monitor = |id: &str, primary| Monitor {
            id: id.into(),
            name: id.into(),
            size: (1920, 1080),
            primary,
        };
        vec![monitor("built-in", true), monitor("desk", false)]
    }

    fn ids(presenting: &Presenting, pointer: &str) -> Vec<String> {
        let monitors = monitors();
        let shown = presenting.displays(&monitors, Some(pointer));
        shown.into_iter().map(|monitor| monitor.id.clone()).collect()
    }

    #[test]
    fn keys_are_on_the_displays_that_were_asked_for() {
        let on = |display, chosen: Option<&str>| Presenting {
            display,
            chosen: chosen.map(Into::into),
            ..Default::default()
        };
        assert_eq!(ids(&on(On::Pointer, None), "desk"), ["desk"]);
        assert_eq!(ids(&on(On::Main, None), "desk"), ["built-in"]);
        assert_eq!(ids(&on(On::All, None), "desk"), ["built-in", "desk"]);
        assert_eq!(ids(&on(On::Chosen, Some("desk")), "built-in"), ["desk"]);
        assert_eq!(ids(&on(On::Chosen, Some("gone")), "desk"), ["built-in"], "it was unplugged");
    }

    #[test]
    fn what_is_typed_on_another_display_stays_there() {
        let monitors = monitors();
        let mut presenting =
            Presenting { display: On::Chosen, chosen: Some("desk".into()), ..Default::default() };
        assert!(presenting.hides_keys(&monitors, Some("built-in")));
        assert!(!presenting.hides_keys(&monitors, Some("desk")));
        assert!(!presenting.draws_on(&monitors, Some("built-in")));
        assert!(presenting.draws_on(&monitors, Some("desk")));
        presenting.from_others = true;
        assert!(!presenting.hides_keys(&monitors, Some("built-in")));
        for display in [On::Pointer, On::All] {
            let everywhere = Presenting { display, ..Default::default() };
            assert!(!everywhere.hides_keys(&monitors, Some("built-in")));
            assert!(everywhere.draws_on(&monitors, Some("built-in")));
        }
    }

    #[test]
    fn every_place_is_on_the_display() {
        let (size, display) = ((200.0, 48.0), (1710.0, 1112.0));
        let free = Place::free((1700.0, 5.0), display);
        for place in Place::READY.into_iter().chain([free]) {
            let (x, y) = place.corner(size, display, 38.0);
            assert!(x >= 0.0 && x + size.0 <= display.0, "{place:?} {x}");
            assert!(y >= 0.0 && y + size.1 <= display.1, "{place:?} {y}");
        }
        assert_eq!(Place::Top.corner(size, display, 38.0), (755.0, 48.0));
        let (x, y) = Place::free((400.0, 600.0), display).corner(size, display, 38.0);
        assert!((x - 300.0).abs() < 0.2 && (y - 576.0).abs() < 0.2);
        // Larger than the display: the beginning is in sight.
        assert_eq!(Place::Bottom.corner((3000.0, 48.0), display, 0.0).0, 0.0);
    }

    #[test]
    fn the_usual_key_is_offered() {
        assert_eq!(HoldKey::offered().first(), Some(&HoldKey::default()));
        assert!(Presenting::default().shortcut.is_some());
    }
}
