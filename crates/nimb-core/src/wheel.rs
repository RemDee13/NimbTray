//! The wheel around the pointer: what is on it, and the touch that opens it.

use std::{path::PathBuf, str::FromStr, time::Duration};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{layout::Rect, link, shortcut::Shortcut};

/// More would be too close together to aim at.
pub const MOST_ITEMS: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Wheel {
    /// Four fingers that touch the trackpad for a moment open it.
    pub four_fingers: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Shortcut>,
    #[serde(deserialize_with = "known_items")]
    pub items: Vec<Item>,
    /// Texts that the user writes often.
    pub phrases: Vec<String>,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            four_fingers: true,
            shortcut: None,
            items: vec![
                Item::Emoji,
                Item::Phrases,
                Item::Notes,
                Item::Timer,
                Item::Awake,
                Item::Panel,
            ],
            phrases: Vec::new(),
        }
    }
}

/// What one drop of the wheel does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// The window with all emoji.
    Emoji,
    /// The list of [`Wheel::phrases`].
    Phrases,
    Panel,
    Limits,
    Timer,
    Clipboard,
    Shelf,
    Notes,
    /// Keeps the computer awake, or stops that.
    Awake,
    Settings,
    /// An application, a file or a folder.
    Open(PathBuf),
    /// The address of a web page.
    Link(String),
    /// Presses these keys in the application in front.
    Keys(Shortcut),
}

impl Item {
    /// Everything that needs no further choice.
    pub const PLAIN: [Self; 10] = [
        Self::Emoji,
        Self::Phrases,
        Self::Panel,
        Self::Limits,
        Self::Timer,
        Self::Clipboard,
        Self::Shelf,
        Self::Notes,
        Self::Awake,
        Self::Settings,
    ];

    fn name(&self) -> &'static str {
        match self {
            Self::Emoji => "emoji",
            Self::Phrases => "phrases",
            Self::Panel => "panel",
            Self::Limits => "limits",
            Self::Timer => "timer",
            Self::Clipboard => "clipboard",
            Self::Shelf => "shelf",
            Self::Notes => "notes",
            Self::Awake => "awake",
            Self::Settings => "settings",
            Self::Open(_) => "open",
            Self::Link(_) => "link",
            Self::Keys(_) => "keys",
        }
    }
}

/// As it is stored: a name, and what belongs to it after a colon.
impl Serialize for Item {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let name = self.name();
        match self {
            Self::Open(path) => serializer.collect_str(&format_args!("{name}:{}", path.display())),
            Self::Link(link) => serializer.collect_str(&format_args!("{name}:{link}")),
            Self::Keys(keys) => serializer.collect_str(&format_args!("{name}:{keys}")),
            _ => serializer.serialize_str(name),
        }
    }
}

impl FromStr for Item {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let unknown = || format!("unknown item `{text}`");
        match text.split_once(':') {
            Some(("open", path)) if !path.is_empty() => Ok(Self::Open(path.into())),
            Some(("link", address)) if link::is_web(address) => Ok(Self::Link(address.to_owned())),
            Some(("keys", keys)) => keys.parse().map(Self::Keys),
            _ => Self::PLAIN.into_iter().find(|item| item.name() == text).ok_or_else(unknown),
        }
    }
}

/// An item of a later version costs only itself.
fn known_items<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Item>, D::Error> {
    let texts = Vec::<String>::deserialize(deserializer)?;
    Ok(texts.iter().filter_map(|text| text.parse().ok()).take(MOST_ITEMS).collect())
}

/// A square window with the pointer in its middle, or as near to that as the display allows.
/// `bar` is the height of the menu bar.
pub fn around(pointer: (f64, f64), side: f64, display: (f64, f64), bar: f64) -> Rect {
    centred(pointer, (side, side), display, bar)
}

/// The same for a window of any shape.
pub fn centred(
    (x, y): (f64, f64),
    (width, height): (f64, f64),
    display: (f64, f64),
    bar: f64,
) -> Rect {
    let along = |middle: f64, length: f64, from: f64, to: f64| {
        (middle - length / 2.0).min(to - length).max(from)
    };
    let (x, y) = (along(x, width, 0.0, display.0), along(y, height, bar, display.1));
    Rect { x, y, width, height }
}

/// One finger, in parts of the trackpad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finger {
    /// Belongs to one finger as long as it touches, and to another one later.
    pub id: usize,
    /// It has just come down.
    pub came: bool,
    pub x: f64,
    pub y: f64,
}

/// Longer than this the fingers rest, or they are the beginning of a gesture of the system.
const LONGEST_TOUCH: Duration = Duration::from_millis(350);
/// Further than this they swipe. In parts of the trackpad.
const FURTHEST: f64 = 0.05;
/// The fourth finger comes this soon after the first one, or not at all.
const LANDING: Duration = Duration::from_millis(150);
/// Fewer fingers that go further than this move the pointer or scroll.
const FURTHEST_ALONE: f64 = 0.02;
const FINGERS: usize = 4;

/// Recognises four fingers that come and go together without moving.
#[derive(Debug, Default)]
pub struct FourFingers {
    touch: Option<Touch>,
}

#[derive(Debug)]
struct Touch {
    since: Duration,
    /// Where each finger came down.
    fingers: Vec<Finger>,
    spoiled: bool,
}

impl FourFingers {
    /// `down` are the fingers on the trackpad at the time `now`, measured from any fixed moment.
    /// Returns true when the fourth finger has come and all of them are gone again.
    pub fn follow(&mut self, now: Duration, down: &[Finger]) -> bool {
        if down.is_empty() {
            let Some(touch) = self.touch.take() else { return false };
            let short = now.saturating_sub(touch.since) <= LONGEST_TOUCH;
            return short && !touch.spoiled && touch.fingers.len() == FINGERS;
        }
        // Nobody told when the last ones went, see `is_hopeless`.
        let goes_on = |touch: &Touch| down.iter().any(|finger| !finger.came && touch.knows(finger));
        if !self.touch.as_ref().is_some_and(goes_on) {
            self.touch = None;
        }
        let touch = self.touch.get_or_insert_with(|| Touch {
            since: now,
            fingers: Vec::with_capacity(FINGERS + 1),
            spoiled: false,
        });
        let together = touch.fingers.len().max(down.len()) >= FINGERS;
        touch.spoiled |= !together && now.saturating_sub(touch.since) > LANDING;
        for finger in down {
            match touch.fingers.iter().find(|known| known.id == finger.id) {
                // A drumming hand is not a tap.
                Some(_) if finger.came => touch.spoiled = true,
                Some(start) => {
                    let moved = (finger.x - start.x).hypot(finger.y - start.y);
                    touch.spoiled |= moved > if together { FURTHEST } else { FURTHEST_ALONE };
                }
                None if touch.fingers.len() <= FINGERS => touch.fingers.push(*finger),
                None => touch.spoiled = true,
            }
        }
        false
    }

    /// The fingers on the trackpad cannot become a tap any more, so nobody has to follow them. It
    /// does not matter if the news that they are gone gets lost.
    pub fn is_hopeless(&self, now: Duration) -> bool {
        self.touch
            .as_ref()
            .is_some_and(|touch| touch.spoiled || now.saturating_sub(touch.since) > LONGEST_TOUCH)
    }
}

impl Touch {
    fn knows(&self, finger: &Finger) -> bool {
        self.fingers.iter().any(|known| known.id == finger.id)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_on_the_display() {
        let place = |x, y| {
            let rect = around((x, y), 300.0, (1440.0, 900.0), 25.0);
            (rect.x, rect.y)
        };
        assert_eq!(place(700.0, 400.0), (550.0, 250.0));
        assert_eq!(place(0.0, 0.0), (0.0, 25.0));
        assert_eq!(place(1440.0, 900.0), (1140.0, 600.0));
    }

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(5_000 + milliseconds)
    }

    fn fingers(count: usize, shift: f64) -> Vec<Finger> {
        let finger = |id| Finger { id, came: false, x: 0.2 * id as f64 + shift, y: 0.5 };
        (0..count).map(finger).collect()
    }

    /// Fingers that come one after the other, and all go at the end.
    fn tap(count: usize, length: u64, shift: f64) -> bool {
        let mut touch = FourFingers::default();
        for number in 1..=count {
            assert!(!touch.follow(at(number as u64 * 10), &fingers(number, 0.0)));
        }
        assert!(!touch.follow(at(length - 10), &fingers(count, shift)));
        assert!(!touch.follow(at(length - 5), &fingers(count.min(2), shift)));
        touch.follow(at(length + 10), &[])
    }

    #[test]
    fn four_fingers_for_a_moment() {
        assert!(tap(4, 150, 0.01));
        assert!(!tap(3, 150, 0.0), "three fingers belong to the system");
        assert!(!tap(5, 150, 0.0), "so do five");
        assert!(!tap(4, 600, 0.0), "resting is not a tap");
        assert!(!tap(4, 150, 0.2), "a swipe is not a tap");
    }

    #[test]
    fn one_tap_opens_it_once() {
        let mut touch = FourFingers::default();
        touch.follow(at(0), &fingers(4, 0.0));
        assert!(touch.follow(at(100), &[]));
        assert!(!touch.follow(at(110), &[]));
        touch.follow(at(200), &fingers(4, 0.0));
        assert!(touch.follow(at(300), &[]), "and again after that");
    }

    #[test]
    fn a_finger_that_moves_the_pointer_is_not_followed() {
        let mut touch = FourFingers::default();
        assert!(!touch.is_hopeless(at(0)), "nobody touches it");
        touch.follow(at(0), &fingers(1, 0.0));
        touch.follow(at(20), &fingers(1, 0.01));
        assert!(!touch.is_hopeless(at(20)), "the others can still come");
        touch.follow(at(40), &fingers(1, 0.03));
        assert!(touch.is_hopeless(at(40)));
        // It went while nobody looked, and the first of the new ones has its number.
        let mut others = fingers(4, 0.0);
        others.iter_mut().for_each(|finger| finger.came = true);
        touch.follow(at(400), &others);
        assert!(!touch.is_hopeless(at(400)));
        touch.follow(at(420), &fingers(4, 0.0));
        assert!(touch.follow(at(500), &[]), "a tap right after it");
    }

    #[test]
    fn four_fingers_have_a_moment_to_come() {
        let mut touch = FourFingers::default();
        touch.follow(at(0), &fingers(2, 0.0));
        touch.follow(at(140), &fingers(4, 0.0));
        assert!(!touch.is_hopeless(at(200)));
        assert!(touch.follow(at(300), &[]));
        touch.follow(at(1000), &fingers(2, 0.0));
        touch.follow(at(1160), &fingers(3, 0.0));
        assert!(touch.is_hopeless(at(1160)), "too late");
        touch.follow(at(1200), &fingers(4, 0.0));
        assert!(!touch.follow(at(1300), &[]));
        touch.follow(at(2000), &fingers(4, 0.0));
        assert!(touch.is_hopeless(at(2400)), "they rest");
    }

    #[test]
    fn a_finger_that_comes_back_spoils_it() {
        let mut touch = FourFingers::default();
        touch.follow(at(0), &fingers(4, 0.0));
        let mut others = fingers(3, 0.0);
        others.push(Finger { id: 9, came: true, x: 0.6, y: 0.5 });
        touch.follow(at(80), &others);
        assert!(!touch.follow(at(120), &[]));
        // Numbers are used again, also at once.
        touch.follow(at(1000), &fingers(4, 0.0));
        let mut same = fingers(4, 0.0);
        same[3].came = true;
        touch.follow(at(1080), &same);
        assert!(!touch.follow(at(1120), &[]));
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct File {
        wheel: Wheel,
    }

    #[test]
    fn the_wheel_survives_the_file() {
        let wheel = Wheel {
            four_fingers: false,
            shortcut: Some("ctrl+alt+Space".parse().unwrap()),
            items: vec![
                Item::Emoji,
                Item::Open("/Applications/Some App.app".into()),
                Item::Link("https://example.com/a:b".into()),
                Item::Keys("shift+cmd+5".parse().unwrap()),
            ],
            phrases: vec!["Good morning, \"team\"!".into(), String::new()],
        };
        let file = File { wheel };
        let text = toml::to_string(&file).unwrap();
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    #[test]
    fn unknown_items_cost_only_themselves() {
        let text = "[wheel]\nitems = [\"emoji\", \"weather\", \"link:file:///etc\", \"open:\", \
                    \"keys:hyper+A\", \"notes\"]\n";
        let file: File = toml::from_str(text).unwrap();
        assert_eq!(file.wheel.items, [Item::Emoji, Item::Notes]);
        let many = format!("[wheel]\nitems = {:?}\n", ["notes"; 30]);
        assert_eq!(toml::from_str::<File>(&many).unwrap().wheel.items.len(), MOST_ITEMS);
    }
}
