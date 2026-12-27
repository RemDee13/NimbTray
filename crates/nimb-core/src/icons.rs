//! Icons for the buttons of the wheel: the filled ones of Phosphor Icons 2.1, see THIRD-PARTY.md.
//!
//! Each line holds, separated by tabs, the name of an icon, Russian words for it, and its outline
//! on a grid of 256 by 256. Nothing is read before somebody chooses an icon.

use crate::emoji::fits;

const DATA: &str = include_str!("../data/icons.txt");

/// What people look for most often, before all the others.
const FIRST: [&str; 111] = [
    "music-notes",
    "briefcase",
    "house",
    "heart",
    "star",
    "rocket",
    "lightning",
    "game-controller",
    "coffee",
    "camera",
    "code",
    "terminal-window",
    "globe",
    "paper-plane-tilt",
    "headphones",
    "book",
    "robot",
    "palette",
    "phone",
    "envelope",
    "calendar",
    "lock",
    "car",
    "airplane",
    "pizza",
    "moon",
    "sun",
    "cat",
    "leaf",
    "lightbulb",
    "chat-text",
    "notepad",
    "timer",
    "gear",
    "folder",
    "magnifying-glass",
    "user",
    "users",
    "smiley",
    "fire",
    "gift",
    "shopping-cart",
    "credit-card",
    "wallet",
    "bell",
    "bookmark",
    "tag",
    "flag",
    "map-pin",
    "image",
    "video-camera",
    "microphone",
    "play",
    "pause",
    "skip-forward",
    "skip-back",
    "speaker-high",
    "speaker-low",
    "monitor",
    "laptop",
    "device-mobile",
    "keyboard",
    "mouse",
    "printer",
    "cloud",
    "download",
    "upload",
    "link",
    "paperclip",
    "trash",
    "pencil",
    "scissors",
    "clipboard",
    "file-text",
    "list-checks",
    "check-circle",
    "warning",
    "question",
    "info",
    "shield-check",
    "key",
    "clock",
    "alarm",
    "hourglass",
    "chart-bar",
    "trend-up",
    "currency-dollar",
    "bank",
    "graduation-cap",
    "pill",
    "first-aid",
    "barbell",
    "bicycle",
    "train",
    "paw-print",
    "dog",
    "tree",
    "flower",
    "drop",
    "snowflake",
    "umbrella",
    "beer-bottle",
    "wine",
    "fork-knife",
    "cake",
    "crown",
    "trophy",
    "medal",
    "target",
    "sparkle",
    "magic-wand",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon {
    pub name: &'static str,
    russian: &'static str,
    pub outline: &'static str,
}

impl Icon {
    fn read(line: &'static str) -> Option<Self> {
        let mut parts = line.split('\t');
        Some(Self { name: parts.next()?, russian: parts.next()?, outline: parts.next()? })
    }

    /// For people who hear the interface. Some shapes have no Russian name.
    pub fn label(&self, russian: bool) -> String {
        if russian && !self.russian.is_empty() {
            self.russian.to_owned()
        } else {
            self.name.replace('-', " ")
        }
    }
}

/// The shape of one icon.
pub fn outline(name: &str) -> Option<&'static str> {
    let line = DATA.lines().find(|line| line.split('\t').next() == Some(name))?;
    Some(Icon::read(line)?.outline)
}

/// Every icon, the usual ones first.
pub fn all() -> Vec<Icon> {
    let place = |icon: &Icon| FIRST.iter().position(|name| *name == icon.name);
    let mut icons: Vec<_> = DATA.lines().filter_map(Icon::read).collect();
    // The others keep the order of the alphabet.
    icons.sort_by_key(|icon| place(icon).unwrap_or(FIRST.len()));
    icons
}

/// Those that fit all words of the text, the best first.
pub fn search(icons: &[Icon], query: &str) -> Vec<Icon> {
    let fits = |(at, icon): (usize, &Icon)| {
        Some((fits([icon.name, icon.russian], ["", ""], query)?, at, *icon))
    };
    let mut found: Vec<_> = icons.iter().enumerate().filter_map(fits).collect();
    found.sort_unstable_by_key(|(rank, at, _)| (*rank, *at));
    found.into_iter().map(|(_, _, icon)| icon).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_an_icon() {
        let icons = all();
        assert_eq!(icons.len(), 1512);
        assert_eq!(icons.len(), DATA.lines().count());
        assert_eq!(icons[..FIRST.len()].iter().map(|icon| icon.name).collect::<Vec<_>>(), FIRST);
        for icon in &icons {
            assert!(icon.outline.starts_with('M'), "{}", icon.name);
            let known = |letter: char| letter.is_ascii_alphanumeric() || "-., ".contains(letter);
            assert!(icon.outline.chars().all(known), "{}", icon.name);
            assert_eq!(outline(icon.name), Some(icon.outline));
        }
        assert_eq!(outline("not-an-icon"), None);
    }

    #[test]
    fn they_are_found_in_both_languages() {
        let icons = all();
        let names = |query: &str| -> Vec<_> {
            search(&icons, query).iter().map(|icon| icon.name).collect()
        };
        for (query, name) in
            [("music", "music-notes"), ("музыка", "music-notes"), ("ДОМ", "house"), ("cat", "cat")]
        {
            assert!(names(query).iter().take(4).any(|found| *found == name), "{query}");
        }
        assert!(names("нет такого").is_empty());
        assert_eq!(names("").len(), icons.len());
    }
}
