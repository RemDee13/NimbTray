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
    /// Code of the kernel of Linux. X11 and the compositors of Wayland add 8 to it.
    pub linux: u16,
    /// The name of its place in the standard for browsers, which winit uses as well.
    place: &'static str,
}

const fn key(name: &'static str, mac: u16, windows: u16, linux: u16, place: &'static str) -> Key {
    Key { name, mac, windows, linux, place }
}

const KEYS: &[Key] = &[
    key("A", 0, 0x41, 30, "KeyA"),
    key("B", 11, 0x42, 48, "KeyB"),
    key("C", 8, 0x43, 46, "KeyC"),
    key("D", 2, 0x44, 32, "KeyD"),
    key("E", 14, 0x45, 18, "KeyE"),
    key("F", 3, 0x46, 33, "KeyF"),
    key("G", 5, 0x47, 34, "KeyG"),
    key("H", 4, 0x48, 35, "KeyH"),
    key("I", 34, 0x49, 23, "KeyI"),
    key("J", 38, 0x4A, 36, "KeyJ"),
    key("K", 40, 0x4B, 37, "KeyK"),
    key("L", 37, 0x4C, 38, "KeyL"),
    key("M", 46, 0x4D, 50, "KeyM"),
    key("N", 45, 0x4E, 49, "KeyN"),
    key("O", 31, 0x4F, 24, "KeyO"),
    key("P", 35, 0x50, 25, "KeyP"),
    key("Q", 12, 0x51, 16, "KeyQ"),
    key("R", 15, 0x52, 19, "KeyR"),
    key("S", 1, 0x53, 31, "KeyS"),
    key("T", 17, 0x54, 20, "KeyT"),
    key("U", 32, 0x55, 22, "KeyU"),
    key("V", 9, 0x56, 47, "KeyV"),
    key("W", 13, 0x57, 17, "KeyW"),
    key("X", 7, 0x58, 45, "KeyX"),
    key("Y", 16, 0x59, 21, "KeyY"),
    key("Z", 6, 0x5A, 44, "KeyZ"),
    key("0", 29, 0x30, 11, "Digit0"),
    key("1", 18, 0x31, 2, "Digit1"),
    key("2", 19, 0x32, 3, "Digit2"),
    key("3", 20, 0x33, 4, "Digit3"),
    key("4", 21, 0x34, 5, "Digit4"),
    key("5", 23, 0x35, 6, "Digit5"),
    key("6", 22, 0x36, 7, "Digit6"),
    key("7", 26, 0x37, 8, "Digit7"),
    key("8", 28, 0x38, 9, "Digit8"),
    key("9", 25, 0x39, 10, "Digit9"),
    key("F1", 122, 0x70, 59, "F1"),
    key("F2", 120, 0x71, 60, "F2"),
    key("F3", 99, 0x72, 61, "F3"),
    key("F4", 118, 0x73, 62, "F4"),
    key("F5", 96, 0x74, 63, "F5"),
    key("F6", 97, 0x75, 64, "F6"),
    key("F7", 98, 0x76, 65, "F7"),
    key("F8", 100, 0x77, 66, "F8"),
    key("F9", 101, 0x78, 67, "F9"),
    key("F10", 109, 0x79, 68, "F10"),
    key("F11", 103, 0x7A, 87, "F11"),
    key("F12", 111, 0x7B, 88, "F12"),
    key("Space", 49, 0x20, 57, "Space"),
    key("Return", 36, 0x0D, 28, "Enter"),
    key("Tab", 48, 0x09, 15, "Tab"),
    key("Delete", 117, 0x2E, 111, "Delete"),
    key("Home", 115, 0x24, 102, "Home"),
    key("End", 119, 0x23, 107, "End"),
    key("PageUp", 116, 0x21, 104, "PageUp"),
    key("PageDown", 121, 0x22, 109, "PageDown"),
    key("Left", 123, 0x25, 105, "ArrowLeft"),
    key("Up", 126, 0x26, 103, "ArrowUp"),
    key("Right", 124, 0x27, 106, "ArrowRight"),
    key("Down", 125, 0x28, 108, "ArrowDown"),
    key(";", 41, 0xBA, 39, "Semicolon"),
    key("=", 24, 0xBB, 13, "Equal"),
    key(",", 43, 0xBC, 51, "Comma"),
    key("-", 27, 0xBD, 12, "Minus"),
    key(".", 47, 0xBE, 52, "Period"),
    key("/", 44, 0xBF, 53, "Slash"),
    key("`", 50, 0xC0, 41, "Backquote"),
    key("[", 33, 0xDB, 26, "BracketLeft"),
    key("\\", 42, 0xDC, 43, "Backslash"),
    key("]", 30, 0xDD, 27, "BracketRight"),
    key("'", 39, 0xDE, 40, "Quote"),
];

impl Key {
    pub fn from_mac(code: u16) -> Option<Self> {
        KEYS.iter().find(|key| key.mac == code).copied()
    }

    /// `place` is a name such as `KeyA` or `ArrowLeft`.
    pub fn from_place(place: &str) -> Option<Self> {
        KEYS.iter().find(|key| key.place == place).copied()
    }

    /// What it types on an English keyboard, in the words of X11.
    pub fn symbol(self) -> String {
        match self.name {
            "Space" => "space",
            "PageUp" => "Page_Up",
            "PageDown" => "Page_Down",
            ";" => "semicolon",
            "=" => "equal",
            "," => "comma",
            "-" => "minus",
            "." => "period",
            "/" => "slash",
            "`" => "grave",
            "[" => "bracketleft",
            "\\" => "backslash",
            "]" => "bracketright",
            "'" => "apostrophe",
            name if name.len() == 1 => return name.to_lowercase(),
            name => name,
        }
        .to_owned()
    }

    /// The letter or the sign on the key, if there is one.
    pub fn letter(self) -> Option<char> {
        let mut letters = self.name.chars();
        letters.next().filter(|_| letters.next().is_none())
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

    /// As the menus of Windows and Linux write it.
    pub fn words(&self) -> String {
        self.write([
            ("Ctrl", self.control),
            ("Alt", self.option),
            ("Shift", self.shift),
            (if cfg!(target_os = "linux") { "Super" } else { "Win" }, self.command),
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
                assert!(key.linux != other.linux && key.symbol() != other.symbol(), "{key:?}");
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
        let command = if cfg!(target_os = "linux") { "Super" } else { "Win" };
        assert_eq!(shortcut.words(), format!("Ctrl+Alt+Shift+{command}+Left"));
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
