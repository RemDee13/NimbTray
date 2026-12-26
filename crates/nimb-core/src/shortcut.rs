//! A combination of keys, written the same way on every system.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// A key by its place on the keyboard, so another layout does not move it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    name: &'static str,
    /// Virtual key code of macOS.
    pub mac: u16,
    /// Virtual key code of Windows.
    pub windows: u16,
    /// The name of its place in the standard for browsers, which winit uses as well.
    place: &'static str,
}

const fn key(name: &'static str, mac: u16, windows: u16, place: &'static str) -> Key {
    Key { name, mac, windows, place }
}

const KEYS: &[Key] = &[
    key("A", 0, 0x41, "KeyA"),
    key("B", 11, 0x42, "KeyB"),
    key("C", 8, 0x43, "KeyC"),
    key("D", 2, 0x44, "KeyD"),
    key("E", 14, 0x45, "KeyE"),
    key("F", 3, 0x46, "KeyF"),
    key("G", 5, 0x47, "KeyG"),
    key("H", 4, 0x48, "KeyH"),
    key("I", 34, 0x49, "KeyI"),
    key("J", 38, 0x4A, "KeyJ"),
    key("K", 40, 0x4B, "KeyK"),
    key("L", 37, 0x4C, "KeyL"),
    key("M", 46, 0x4D, "KeyM"),
    key("N", 45, 0x4E, "KeyN"),
    key("O", 31, 0x4F, "KeyO"),
    key("P", 35, 0x50, "KeyP"),
    key("Q", 12, 0x51, "KeyQ"),
    key("R", 15, 0x52, "KeyR"),
    key("S", 1, 0x53, "KeyS"),
    key("T", 17, 0x54, "KeyT"),
    key("U", 32, 0x55, "KeyU"),
    key("V", 9, 0x56, "KeyV"),
    key("W", 13, 0x57, "KeyW"),
    key("X", 7, 0x58, "KeyX"),
    key("Y", 16, 0x59, "KeyY"),
    key("Z", 6, 0x5A, "KeyZ"),
    key("0", 29, 0x30, "Digit0"),
    key("1", 18, 0x31, "Digit1"),
    key("2", 19, 0x32, "Digit2"),
    key("3", 20, 0x33, "Digit3"),
    key("4", 21, 0x34, "Digit4"),
    key("5", 23, 0x35, "Digit5"),
    key("6", 22, 0x36, "Digit6"),
    key("7", 26, 0x37, "Digit7"),
    key("8", 28, 0x38, "Digit8"),
    key("9", 25, 0x39, "Digit9"),
    key("F1", 122, 0x70, "F1"),
    key("F2", 120, 0x71, "F2"),
    key("F3", 99, 0x72, "F3"),
    key("F4", 118, 0x73, "F4"),
    key("F5", 96, 0x74, "F5"),
    key("F6", 97, 0x75, "F6"),
    key("F7", 98, 0x76, "F7"),
    key("F8", 100, 0x77, "F8"),
    key("F9", 101, 0x78, "F9"),
    key("F10", 109, 0x79, "F10"),
    key("F11", 103, 0x7A, "F11"),
    key("F12", 111, 0x7B, "F12"),
    key("Space", 49, 0x20, "Space"),
    key("Return", 36, 0x0D, "Enter"),
    key("Tab", 48, 0x09, "Tab"),
    key("Delete", 117, 0x2E, "Delete"),
    key("Home", 115, 0x24, "Home"),
    key("End", 119, 0x23, "End"),
    key("PageUp", 116, 0x21, "PageUp"),
    key("PageDown", 121, 0x22, "PageDown"),
    key("Left", 123, 0x25, "ArrowLeft"),
    key("Up", 126, 0x26, "ArrowUp"),
    key("Right", 124, 0x27, "ArrowRight"),
    key("Down", 125, 0x28, "ArrowDown"),
    key(";", 41, 0xBA, "Semicolon"),
    key("=", 24, 0xBB, "Equal"),
    key(",", 43, 0xBC, "Comma"),
    key("-", 27, 0xBD, "Minus"),
    key(".", 47, 0xBE, "Period"),
    key("/", 44, 0xBF, "Slash"),
    key("`", 50, 0xC0, "Backquote"),
    key("[", 33, 0xDB, "BracketLeft"),
    key("\\", 42, 0xDC, "Backslash"),
    key("]", 30, 0xDD, "BracketRight"),
    key("'", 39, 0xDE, "Quote"),
];

impl Key {
    pub fn from_mac(code: u16) -> Option<Self> {
        KEYS.iter().find(|key| key.mac == code).copied()
    }

    /// `place` is a name such as `KeyA` or `ArrowLeft`.
    pub fn from_place(place: &str) -> Option<Self> {
        KEYS.iter().find(|key| key.place == place).copied()
    }

    fn from_name(name: &str) -> Option<Self> {
        KEYS.iter().find(|key| key.name.eq_ignore_ascii_case(name)).copied()
    }

    fn is_function(self) -> bool {
        self.name.len() > 1 && self.name.starts_with('F')
    }
}

/// `command` is the Windows key on Windows, and `option` is Alt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
    pub key: Key,
}

impl Shortcut {
    /// Without one of these keys the shortcut would take a letter away from everything else.
    pub fn is_safe(&self) -> bool {
        self.control || self.option || self.command || self.key.is_function()
    }

    /// As the menus of macOS write it.
    pub fn symbols(&self) -> String {
        let mut text = String::new();
        let held =
            [(self.control, '⌃'), (self.option, '⌥'), (self.shift, '⇧'), (self.command, '⌘')];
        text.extend(held.iter().filter(|(held, _)| *held).map(|(_, sign)| *sign));
        text.push_str(match self.key.name {
            "Left" => "←",
            "Right" => "→",
            "Up" => "↑",
            "Down" => "↓",
            name => name,
        });
        text
    }

    /// As the menus of Windows write it.
    pub fn words(&self) -> String {
        self.write([
            ("Ctrl", self.control),
            ("Alt", self.option),
            ("Shift", self.shift),
            ("Win", self.command),
        ])
    }

    fn write(&self, held: [(&str, bool); 4]) -> String {
        let mut parts: Vec<_> = held.iter().filter(|(_, on)| *on).map(|(name, _)| *name).collect();
        parts.push(self.key.name);
        parts.join("+")
    }
}

/// As it is stored, such as `ctrl+alt+Space`.
impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.write([
            ("ctrl", self.control),
            ("alt", self.option),
            ("shift", self.shift),
            ("cmd", self.command),
        ]))
    }
}

impl FromStr for Shortcut {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let unknown = || format!("unknown shortcut `{text}`");
        let (held, name) = text.rsplit_once('+').map_or((None, text), |(a, b)| (Some(a), b));
        let key = Key::from_name(name).ok_or_else(unknown)?;
        let mut shortcut =
            Self { control: false, option: false, shift: false, command: false, key };
        for name in held.into_iter().flat_map(|held| held.split('+')) {
            match name.to_ascii_lowercase().as_str() {
                "ctrl" => shortcut.control = true,
                "alt" => shortcut.option = true,
                "shift" => shortcut.shift = true,
                "cmd" => shortcut.command = true,
                _ => return Err(unknown()),
            }
        }
        Ok(shortcut)
    }
}

impl Serialize for Shortcut {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Shortcut {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(de::Error::custom)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_listed_once() {
        for (index, key) in KEYS.iter().enumerate() {
            for other in &KEYS[index + 1..] {
                assert!(key.name != other.name && key.mac != other.mac, "{key:?} {other:?}");
                assert!(key.windows != other.windows && key.place != other.place, "{key:?}");
            }
            assert_eq!(Key::from_mac(key.mac), Some(*key));
            assert_eq!(Key::from_place(key.place), Some(*key));
        }
    }

    #[test]
    fn a_shortcut_survives_the_file() {
        for text in ["ctrl+alt+Space", "cmd+A", "ctrl+alt+shift+cmd+F12", "F5", "alt+="] {
            assert_eq!(text.parse::<Shortcut>().unwrap().to_string(), text);
        }
        let loose: Shortcut = "CMD+Shift+left".parse().unwrap();
        assert_eq!(loose.to_string(), "shift+cmd+Left");
        for text in ["", "ctrl+", "hyper+A", "ctrl", "ctrl+Volume"] {
            assert!(text.parse::<Shortcut>().is_err(), "{text}");
        }
    }

    #[test]
    fn it_is_written_as_the_system_does() {
        let shortcut: Shortcut = "ctrl+alt+shift+cmd+Left".parse().unwrap();
        assert_eq!(shortcut.symbols(), "⌃⌥⇧⌘←");
        assert_eq!(shortcut.words(), "Ctrl+Alt+Shift+Win+Left");
    }

    #[test]
    fn a_letter_alone_is_not_safe() {
        for (text, safe) in
            [("A", false), ("shift+A", false), ("F", false), ("F5", true), ("alt+A", true)]
        {
            assert_eq!(text.parse::<Shortcut>().unwrap().is_safe(), safe, "{text}");
        }
    }
}
