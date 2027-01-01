//! The wheel around the pointer: what is on it, and the touch that opens it.

use std::{fmt, path::PathBuf, str::FromStr, time::Duration};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::IgnoredAny, ser::SerializeMap};

use crate::{layout::Rect, link, look::Colour, shortcut::Shortcut, tiling::Place};

/// More would be too close together to aim at.
pub const MOST_ITEMS: usize = 10;

/// The ready colours for a button. As many as fit beside each other.
pub const COLOURS: [Colour; 10] = [
    Colour([0xff, 0x5a, 0x52]),
    Colour([0xff, 0x94, 0x47]),
    Colour([0xff, 0xd2, 0x3f]),
    Colour([0x4c, 0xc8, 0x6a]),
    Colour([0x2f, 0xc6, 0xc0]),
    Colour([0x2f, 0x8b, 0xff]),
    Colour([0x8f, 0x6b, 0xff]),
    Colour([0xff, 0x6f, 0xae]),
    Colour([0xf4, 0xf5, 0xf7]),
    Colour([0x3a, 0x3d, 0x44]),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Wheel {
    /// Four fingers that touch the trackpad for a moment open it.
    pub four_fingers: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Shortcut>,
    #[serde(deserialize_with = "known_buttons")]
    pub items: Vec<Button>,
    /// Texts that the user writes often.
    pub phrases: Vec<String>,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            four_fingers: true,
            shortcut: None,
            items: [Item::Emoji, Item::Phrases, Item::Notes, Item::Timer, Item::Awake, Item::Panel]
                .map(Button::from)
                .to_vec(),
            phrases: Vec::new(),
        }
    }
}

impl Wheel {
    /// The buttons of the wheel, or those of the folder at this place on it.
    pub fn buttons(&self, folder: Option<usize>) -> &[Button] {
        let Some(folder) = folder else { return &self.items };
        self.items.get(folder).map_or(&[], Button::inside)
    }

    pub fn buttons_mut(&mut self, folder: Option<usize>) -> Option<&mut Vec<Button>> {
        let Some(folder) = folder else { return Some(&mut self.items) };
        match &mut self.items.get_mut(folder)?.item {
            Item::Folder(buttons) => Some(buttons),
            _ => None,
        }
    }

    /// The colours of the buttons that are none of the ready ones, each of them once. So a colour
    /// that the user has found is at hand for the next button.
    pub fn own_colours(&self) -> Vec<Colour> {
        let mut found = Vec::new();
        for button in
            self.items.iter().flat_map(|button| [button].into_iter().chain(button.inside()))
        {
            if let Some(colour) = button.colour
                && !COLOURS.contains(&colour)
                && !found.contains(&colour)
            {
                found.push(colour);
            }
        }
        found.truncate(COLOURS.len());
        found
    }

    /// Adds a button at the end. A folder inside a folder would be hard to find, so there is none.
    pub fn add(&mut self, folder: Option<usize>, button: Button) -> bool {
        let fits = folder.is_none() || !button.item.is_folder();
        match self.buttons_mut(folder) {
            Some(buttons) if fits && buttons.len() < MOST_ITEMS => {
                buttons.push(button);
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, folder: Option<usize>, at: usize) -> Option<Button> {
        let buttons = self.buttons_mut(folder)?;
        (at < buttons.len()).then(|| buttons.remove(at))
    }

    /// The others close up behind it and make room at its new place.
    pub fn move_to(&mut self, folder: Option<usize>, from: usize, to: usize) {
        if let Some(buttons) = self.buttons_mut(folder)
            && from.max(to) < buttons.len()
        {
            let button = buttons.remove(from);
            buttons.insert(to, button);
        }
    }

    /// Takes every button away that does this, also out of the folders.
    pub fn forget(&mut self, item: &Item) {
        self.items.retain(|button| button.item != *item);
        for button in &mut self.items {
            if let Item::Folder(buttons) = &mut button.item {
                buttons.retain(|button| button.item != *item);
            }
        }
    }

    /// Puts a button of the wheel into a folder on it. Returns where the folder is afterwards.
    pub fn move_into(&mut self, from: usize, folder: usize) -> Option<usize> {
        let button = self.items.get(from).filter(|_| from != folder)?.clone();
        if !self.add(Some(folder), button) {
            return None;
        }
        self.items.remove(from);
        Some(if from < folder { folder - 1 } else { folder })
    }

    /// Takes a button out of its folder and puts it on the wheel.
    pub fn move_out(&mut self, folder: usize, from: usize) -> bool {
        let Some(button) = self.buttons(Some(folder)).get(from).cloned() else { return false };
        self.add(None, button) && self.remove(Some(folder), from).is_some()
    }
}

/// Where a button on the way to another place would go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    /// Between the others, which make room there.
    Place(usize),
    /// Into the folder that is at this place now.
    Folder(usize),
}

/// The place of a button while the one from `from` is held over the place `to`.
pub fn place_while_moving(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        return to;
    }
    let without = index - usize::from(index > from);
    without + usize::from(without >= to)
}

/// `to` is the place that the button had a moment ago, `x` and `y` are the pointer seen from the
/// middle, and `near` is how close to the middle of a folder the pointer means the folder itself.
pub fn aim(
    folders: &[bool],
    from: usize,
    to: usize,
    (x, y): (f64, f64),
    ring: f64,
    near: f64,
) -> Aim {
    let count = folders.len();
    let distance = x.hypot(y);
    // In the middle every direction is the same.
    if from >= count || distance < ring * 0.4 {
        return Aim::Place(to);
    }
    let turn = std::f64::consts::TAU;
    let step = turn / count as f64;
    // From the top, clockwise.
    let angle = (x.atan2(-y) + turn) % turn;
    let nearest = (angle / step).round() as usize % count;
    let held = folders[from];
    let there = (0..count).find(|index| place_while_moving(*index, from, to) == nearest);
    let is_folder = there.is_some_and(|index| index != from && folders[index]);
    if held || !is_folder {
        return Aim::Place(nearest);
    }
    let own = nearest as f64 * step;
    let (own_x, own_y) = (ring * own.sin(), -ring * own.cos());
    if (x - own_x).hypot(y - own_y) <= near {
        return Aim::Folder(nearest);
    }
    // A folder waits until the pointer has passed it. Otherwise it would run away every time.
    let mut beyond = angle - own;
    if beyond > turn / 2.0 {
        beyond -= turn;
    }
    let forward = (nearest + count - to) % count <= count / 2;
    Aim::Place(if (beyond > 0.0) == forward { nearest } else { to })
}

/// One drop of the wheel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    pub item: Item,
    /// Instead of the name that the item has by itself.
    pub name: Option<String>,
    /// Instead of the sign that the item has by itself.
    pub sign: Option<Sign>,
    /// Instead of the colour of the theme.
    pub colour: Option<Colour>,
}

impl Button {
    /// The buttons of a folder. For everything else there are none.
    pub fn inside(&self) -> &[Self] {
        match &self.item {
            Item::Folder(buttons) => buttons,
            _ => &[],
        }
    }
}

impl From<Item> for Button {
    fn from(item: Item) -> Self {
        Self { item, name: None, sign: None, colour: None }
    }
}

/// A sign that the user has chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sign {
    /// The name of an icon that comes with the program.
    Icon(String),
    Emoji(String),
    /// The name of a picture in the folder of the program.
    File(String),
}

impl fmt::Display for Sign {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Icon(name) => write!(f, "icon:{name}"),
            Self::Emoji(text) => write!(f, "emoji:{text}"),
            Self::File(name) => write!(f, "file:{name}"),
        }
    }
}

impl FromStr for Sign {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.split_once(':') {
            Some(("icon", name)) if !name.is_empty() => Ok(Self::Icon(name.to_owned())),
            Some(("emoji", emoji)) if !emoji.is_empty() => Ok(Self::Emoji(emoji.to_owned())),
            // A name and not a path, so that nothing outside the folder is ever read or removed.
            Some(("file", name)) if is_plain_name(name) => Ok(Self::File(name.to_owned())),
            _ => Err(format!("unknown sign `{text}`")),
        }
    }
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':'])
}

/// What one drop of the wheel does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// The window with all emoji.
    Emoji,
    /// The same window with moving pictures.
    Gifs,
    /// With photos.
    Photos,
    Stickers,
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
    PlayPause,
    PreviousTrack,
    NextTrack,
    Quieter,
    Louder,
    /// Turns all microphones off, or on again.
    Microphone,
    /// Where the sound comes out.
    SoundOutput,
    /// The display goes dark, and the computer works on.
    ScreenOff,
    /// The light under the keys.
    KeysLight,
    /// "Do not disturb" and the like.
    Focus,
    /// The dark look of the system.
    Dark,
    Screenshot,
    /// The text of a part of the screen, on the clipboard.
    ScreenText,
    Lock,
    /// Keys and trackpad do nothing, and the displays are dark.
    Cleaning,
    /// What works in the background is held back until the next press.
    Relief,
    /// Others see the keys and the clicks.
    Presenting,
    /// Warmer colours in the evening.
    NightShift,
    /// More buttons, in the place of the wheel.
    Folder(Vec<Button>),
    /// An application, a file or a folder.
    Open(PathBuf),
    /// The address of a web page.
    Link(String),
    /// Presses these keys in the application in front.
    Keys(Shortcut),
    /// Moves the window in front there.
    Window(Place),
}

impl Item {
    /// Everything that needs no further choice.
    pub const PLAIN: [Self; 31] = [
        Self::Emoji,
        Self::Gifs,
        Self::Photos,
        Self::Stickers,
        Self::Phrases,
        Self::Panel,
        Self::Limits,
        Self::Timer,
        Self::Clipboard,
        Self::Shelf,
        Self::Notes,
        Self::Awake,
        Self::Settings,
        Self::PlayPause,
        Self::PreviousTrack,
        Self::NextTrack,
        Self::Quieter,
        Self::Louder,
        Self::Microphone,
        Self::SoundOutput,
        Self::ScreenOff,
        Self::KeysLight,
        Self::Focus,
        Self::Dark,
        Self::Screenshot,
        Self::ScreenText,
        Self::Lock,
        Self::Cleaning,
        Self::Relief,
        Self::Presenting,
        Self::NightShift,
    ];
    /// What a folder for music begins with. The first one is at the top.
    pub const MUSIC: [Self; 5] =
        [Self::PlayPause, Self::NextTrack, Self::Louder, Self::Quieter, Self::PreviousTrack];

    pub fn is_folder(&self) -> bool {
        matches!(self, Self::Folder(_))
    }

    /// Belongs to the music that plays now. The wheel stays open, because one press is often
    /// followed by another.
    pub fn is_music(&self) -> bool {
        Self::MUSIC.contains(self)
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Emoji => "emoji",
            Self::Gifs => "gifs",
            Self::Photos => "photos",
            Self::Stickers => "stickers",
            Self::Phrases => "phrases",
            Self::Panel => "panel",
            Self::Limits => "limits",
            Self::Timer => "timer",
            Self::Clipboard => "clipboard",
            Self::Shelf => "shelf",
            Self::Notes => "notes",
            Self::Awake => "awake",
            Self::Settings => "settings",
            Self::PlayPause => "play-pause",
            Self::PreviousTrack => "previous-track",
            Self::NextTrack => "next-track",
            Self::Quieter => "quieter",
            Self::Louder => "louder",
            Self::Microphone => "microphone",
            Self::SoundOutput => "sound-output",
            Self::ScreenOff => "screen-off",
            Self::KeysLight => "keys-light",
            Self::Focus => "focus",
            Self::Dark => "dark",
            Self::Screenshot => "screenshot",
            Self::ScreenText => "screen-text",
            Self::Lock => "lock",
            Self::Cleaning => "cleaning",
            Self::Relief => "relief",
            Self::Presenting => "presenting",
            Self::NightShift => "night-shift",
            Self::Folder(_) => "folder",
            Self::Open(_) => "open",
            Self::Link(_) => "link",
            Self::Keys(_) => "keys",
            Self::Window(_) => "window",
        }
    }
}

/// As it is stored: a name, and what belongs to it after a colon. What is in a folder is stored
/// beside it.
impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.name();
        match self {
            Self::Open(path) => write!(f, "{name}:{}", path.display()),
            Self::Link(link) => write!(f, "{name}:{link}"),
            Self::Keys(keys) => write!(f, "{name}:{keys}"),
            Self::Window(place) => write!(f, "{name}:{place}"),
            _ => f.write_str(name),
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
            Some(("window", place)) => place.parse().map(Self::Window),
            None if text == "folder" => Ok(Self::Folder(Vec::new())),
            _ => Self::PLAIN.into_iter().find(|item| item.name() == text).ok_or_else(unknown),
        }
    }
}

/// A text if the user has changed nothing about it, as in the files of the first versions.
impl Serialize for Button {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let inside = match &self.item {
            Item::Folder(buttons) => Some(buttons),
            _ if self.name.is_none() && self.sign.is_none() && self.colour.is_none() => {
                return serializer.collect_str(&self.item);
            }
            _ => None,
        };
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("does", &self.item.to_string())?;
        if let Some(name) = &self.name {
            map.serialize_entry("name", name)?;
        }
        if let Some(sign) = &self.sign {
            map.serialize_entry("sign", &sign.to_string())?;
        }
        if let Some(colour) = &self.colour {
            map.serialize_entry("colour", colour)?;
        }
        if let Some(buttons) = inside {
            map.serialize_entry("items", buttons)?;
        }
        map.end()
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Plain(String),
    Changed {
        does: String,
        name: Option<String>,
        sign: Option<String>,
        colour: Option<String>,
        #[serde(default)]
        items: Vec<Stored>,
    },
    /// From a later version.
    Unknown(IgnoredAny),
}

impl Stored {
    fn read(self, inside: bool) -> Option<Button> {
        let (does, name, sign, colour, items) = match self {
            Self::Plain(does) => (does, None, None, None, Vec::new()),
            Self::Changed { does, name, sign, colour, items } => (does, name, sign, colour, items),
            Self::Unknown(_) => return None,
        };
        let item = match does.parse().ok()? {
            Item::Folder(_) if inside => return None,
            Item::Folder(_) => Item::Folder(read_all(items, true, MOST_ITEMS)),
            item => item,
        };
        let name = name.filter(|name| !name.trim().is_empty());
        let sign = sign.and_then(|sign| sign.parse().ok());
        Some(Button { item, name, sign, colour: colour.and_then(|colour| colour.parse().ok()) })
    }
}

fn read_all(stored: Vec<Stored>, inside: bool, most: usize) -> Vec<Button> {
    stored.into_iter().filter_map(|button| button.read(inside)).take(most).collect()
}

/// A button of a later version costs only itself.
fn known_buttons<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Button>, D::Error> {
    Ok(read_all(Vec::deserialize(deserializer)?, false, MOST_ITEMS))
}

/// The same for a place that has no folders.
pub(crate) fn plain_buttons<'de, D: Deserializer<'de>>(
    deserializer: D,
    most: usize,
) -> Result<Vec<Button>, D::Error> {
    Ok(read_all(Vec::deserialize(deserializer)?, true, most))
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

    #[test]
    fn the_others_make_room() {
        let order = |from, to| -> Vec<usize> {
            let mut order: Vec<_> = (0..5).collect();
            order.sort_by_key(|index| place_while_moving(*index, from, to));
            order
        };
        assert_eq!(order(1, 1), [0, 1, 2, 3, 4]);
        assert_eq!(order(1, 3), [0, 2, 3, 1, 4]);
        assert_eq!(order(3, 0), [3, 0, 1, 2, 4]);
        assert_eq!(order(0, 4), [1, 2, 3, 4, 0]);
    }

    #[test]
    fn a_held_button_finds_its_place() {
        // Four of them: at the top, right, below and left.
        let plain = [false; 4];
        let folder = [false, true, false, false];
        let aim = |folders: &[bool], from, to, place| aim(folders, from, to, place, 100.0, 26.0);
        assert_eq!(aim(&plain, 0, 0, (0.0, -100.0)), Aim::Place(0));
        assert_eq!(aim(&plain, 0, 0, (90.0, 20.0)), Aim::Place(1));
        assert_eq!(aim(&plain, 0, 1, (-300.0, 5.0)), Aim::Place(3), "also far outside");
        assert_eq!(aim(&plain, 0, 2, (10.0, 10.0)), Aim::Place(2), "nothing changes in the middle");

        // On the way to the folder at the right, over it, and behind it.
        assert_eq!(aim(&folder, 0, 0, (80.0, -60.0)), Aim::Place(0), "it waits");
        assert_eq!(aim(&folder, 0, 0, (95.0, -10.0)), Aim::Folder(1));
        assert_eq!(aim(&folder, 0, 0, (90.0, 40.0)), Aim::Place(1), "now it makes room");
        // It has gone up then, and the way back leads over it again.
        assert_eq!(aim(&folder, 0, 1, (5.0, -100.0)), Aim::Folder(0));
        assert_eq!(aim(&folder, 0, 1, (45.0, -80.0)), Aim::Place(1));
        assert_eq!(aim(&folder, 0, 1, (-40.0, -80.0)), Aim::Place(0));
        // A folder does not go into a folder, and nothing goes into itself.
        assert_eq!(aim(&[true, true, false], 0, 0, (87.0, 50.0)), Aim::Place(1));
        assert_eq!(aim(&folder, 1, 1, (100.0, 0.0)), Aim::Place(1));
        assert_eq!(aim(&[], 0, 0, (100.0, 0.0)), Aim::Place(0));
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
                Item::Emoji.into(),
                Item::Open("/Applications/Some App.app".into()).into(),
                Item::Link("https://example.com/a:b".into()).into(),
                Button {
                    item: Item::Keys("shift+cmd+5".parse().unwrap()),
                    name: Some("Part of the \"screen\"".into()),
                    sign: Some(Sign::Emoji("📸".into())),
                    colour: Some(COLOURS[3]),
                },
                Button {
                    item: Item::Folder(vec![
                        Item::PlayPause.into(),
                        Button {
                            item: Item::Louder,
                            name: None,
                            sign: Some(Sign::Icon("speaker-high".into())),
                            colour: None,
                        },
                        Button { colour: Some(Colour([1, 171, 255])), ..Item::Quieter.into() },
                    ]),
                    name: Some("Music".into()),
                    sign: Some(Sign::File("note.png".into())),
                    colour: Some(Colour([0; 3])),
                },
                Item::Folder(Vec::new()).into(),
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
        assert_eq!(file.wheel.items, [Item::Emoji, Item::Notes].map(Button::from));
        let many = format!("[wheel]\nitems = {:?}\n", ["notes"; 30]);
        assert_eq!(toml::from_str::<File>(&many).unwrap().wheel.items.len(), MOST_ITEMS);
    }

    #[test]
    fn a_later_version_costs_only_what_is_new() {
        let text = r#"[wheel]
items = [
  "emoji",
  7,
  { does = "weather", name = "Rain" },
  { does = "notes", name = "  ", sign = "file:../../secret" },
  { does = "timer", sign = "icon:clock", colour = "red" },
  { does = "folder", name = "Work", items = [
    "limits", { does = "folder", items = ["notes"] }, "folder", { place = 1 }, "panel",
  ] },
]
"#;
        let wheel = toml::from_str::<File>(text).unwrap().wheel;
        let clock = Some(Sign::Icon("clock".into()));
        let inside = vec![Item::Limits.into(), Item::Panel.into()];
        let work = Button { name: Some("Work".into()), ..Item::Folder(inside).into() };
        let timer = Button { sign: clock, ..Item::Timer.into() };
        assert_eq!(wheel.items, [Item::Emoji.into(), Item::Notes.into(), timer, work]);
    }

    #[test]
    fn a_colour_of_the_user_is_offered_again() {
        let coloured = |colour| Button { colour: Some(colour), ..Item::Notes.into() };
        let (own, other) = (Colour([1, 2, 3]), Colour([4, 5, 6]));
        let folder = Item::Folder(vec![coloured(other), coloured(own), coloured(COLOURS[1])]);
        let items = vec![coloured(COLOURS[0]), coloured(own), Item::Timer.into(), folder.into()];
        let mut wheel = Wheel { items, ..Wheel::default() };
        assert_eq!(wheel.own_colours(), [own, other]);
        wheel.items = (0..10).map(|number| coloured(Colour([number; 3]))).collect();
        wheel.items[0] =
            Item::Folder((0..10).map(|number| coloured(Colour([9, 9, number]))).collect()).into();
        assert_eq!(wheel.own_colours().len(), COLOURS.len(), "one row");
    }

    fn names(buttons: &[Button]) -> Vec<String> {
        buttons.iter().map(|button| button.item.to_string()).collect()
    }

    #[test]
    fn buttons_move() {
        let mut wheel = Wheel::default();
        assert!(wheel.add(None, Item::Folder(vec![Item::Louder.into()]).into()));
        assert_eq!(
            names(wheel.buttons(None)),
            ["emoji", "phrases", "notes", "timer", "awake", "panel", "folder"]
        );
        wheel.move_to(None, 0, 2);
        wheel.move_to(None, 6, 0);
        wheel.move_to(None, 9, 0);
        assert_eq!(
            names(wheel.buttons(None)),
            ["folder", "phrases", "notes", "emoji", "timer", "awake", "panel"]
        );
        assert_eq!(wheel.move_into(3, 0), Some(0));
        wheel.move_to(None, 0, 5);
        assert_eq!(wheel.move_into(1, 5), Some(4), "the folder closes up");
        assert_eq!(names(wheel.buttons(None)), ["phrases", "timer", "awake", "panel", "folder"]);
        assert_eq!(names(wheel.buttons(Some(4))), ["louder", "emoji", "notes"]);
        assert_eq!(wheel.move_into(4, 4), None, "not into itself");
        assert_eq!(wheel.move_into(0, 1), None, "the timer is no folder");
        assert!(wheel.move_out(4, 1));
        assert_eq!(names(wheel.buttons(None)).last().unwrap(), "emoji");
        assert_eq!(names(wheel.buttons(Some(4))), ["louder", "notes"]);
        assert!(!wheel.add(Some(4), Item::Folder(Vec::new()).into()), "no folder in a folder");
        assert!(wheel.remove(Some(4), 7).is_none());
        assert!(wheel.buttons(Some(0)).is_empty());
    }

    #[test]
    fn a_full_circle_takes_no_more() {
        let mut wheel = Wheel::default();
        while wheel.add(None, Item::Limits.into()) {}
        assert_eq!(wheel.items.len(), MOST_ITEMS);
        wheel.items[0] = Item::Folder(vec![Item::Notes.into(); MOST_ITEMS]).into();
        assert_eq!(wheel.move_into(1, 0), None);
        assert!(!wheel.move_out(0, 0));
        assert_eq!(wheel.items.len(), MOST_ITEMS, "nothing got lost");
    }
}
