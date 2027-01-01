//! Places for the windows of other applications: which there are, where each of them is on a
//! display, and what a second press does.
//!
//! All values are in the units of the system, measured from the upper left corner of the main
//! display: points on macOS, pixels on Windows. [`Screen::scale`] tells how many of them a point
//! has.

use std::{fmt, str::FromStr};

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, IgnoredAny},
    ser::SerializeMap,
};

use crate::{layout::Rect, shortcut::Shortcut};

/// More would need a page of their own.
pub const MOST_OWN: usize = 12;
pub const WIDEST_GAP: u32 = 100;
/// What the second and the third size can be, in percent.
pub const SIZES: std::ops::RangeInclusive<u32> = 10..=90;
/// So many windows are remembered with the place that they had before.
const REMEMBERED: usize = 50;
/// A window that is off by so many points is still where it was put.
const NEAR: f64 = 2.0;
/// What a window leaves free at most when its size goes in steps, as that of a terminal. More than
/// this means that the window has a size of its own.
const STEP: f64 = 40.0;
const SHORTEST: u32 = 50;
const LONGEST: u32 = 10_000;

/// Where a window can go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    /// The whole room without hiding the menu bar.
    Full,
    /// In the middle, with the size that it has.
    Middle,
    LeftThird,
    MiddleThird,
    RightThird,
    LeftTwoThirds,
    MiddleTwoThirds,
    RightTwoThirds,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// The same place on the next display.
    NextDisplay,
    /// As it was before it was moved.
    Before,
    /// One of [`Layouts::own`], by its number.
    Own(u32),
}

impl Place {
    /// Those that a picture can show, in the order of the panel.
    pub const TILES: [Self; 16] = [
        Self::LeftHalf,
        Self::RightHalf,
        Self::TopHalf,
        Self::BottomHalf,
        Self::Full,
        Self::Middle,
        Self::LeftThird,
        Self::MiddleThird,
        Self::RightThird,
        Self::LeftTwoThirds,
        Self::MiddleTwoThirds,
        Self::RightTwoThirds,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];
    pub const MORE: [Self; 2] = [Self::NextDisplay, Self::Before];
    /// What a folder of the wheel begins with. The first one is at the top, and the hand goes where
    /// the window goes.
    pub const AROUND: [Self; 8] = [
        Self::TopHalf,
        Self::TopRight,
        Self::RightHalf,
        Self::BottomRight,
        Self::BottomHalf,
        Self::BottomLeft,
        Self::LeftHalf,
        Self::TopLeft,
    ];

    /// Every one but those of the user.
    pub fn ready() -> impl Iterator<Item = Self> {
        Self::TILES.into_iter().chain(Self::MORE)
    }

    fn name(self) -> &'static str {
        match self {
            Self::LeftHalf => "left-half",
            Self::RightHalf => "right-half",
            Self::TopHalf => "top-half",
            Self::BottomHalf => "bottom-half",
            Self::Full => "full",
            Self::Middle => "middle",
            Self::LeftThird => "left-third",
            Self::MiddleThird => "middle-third",
            Self::RightThird => "right-third",
            Self::LeftTwoThirds => "left-two-thirds",
            Self::MiddleTwoThirds => "middle-two-thirds",
            Self::RightTwoThirds => "right-two-thirds",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
            Self::NextDisplay => "next-display",
            Self::Before => "before",
            Self::Own(_) => "own",
        }
    }

    /// Whether another press can make it wider or narrower.
    fn has_sizes(self) -> bool {
        matches!(
            self,
            Self::LeftHalf
                | Self::RightHalf
                | Self::TopHalf
                | Self::BottomHalf
                | Self::TopLeft
                | Self::TopRight
                | Self::BottomLeft
                | Self::BottomRight
        )
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Own(id) => write!(f, "own-{id}"),
            _ => f.write_str(self.name()),
        }
    }
}

impl FromStr for Place {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let unknown = || format!("unknown place `{text}`");
        if let Some(id) = text.strip_prefix("own-") {
            return id.parse().map(Self::Own).map_err(|_| unknown());
        }
        Self::ready().find(|place| place.name() == text).ok_or_else(unknown)
    }
}

/// How long one side of a window is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// Of the free room.
    Percent(u32),
    Points(u32),
}

impl Extent {
    /// The same with a number that makes sense.
    pub fn clamped(self) -> Self {
        match self {
            Self::Percent(part) => Self::Percent(part.clamp(5, 100)),
            Self::Points(points) => Self::Points(points.clamp(SHORTEST, LONGEST)),
        }
    }

    pub fn number(self) -> u32 {
        match self {
            Self::Percent(number) | Self::Points(number) => number,
        }
    }
}

impl fmt::Display for Extent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Percent(part) => write!(f, "{part}%"),
            Self::Points(points) => write!(f, "{points}"),
        }
    }
}

impl FromStr for Extent {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let number = |text: &str| text.parse().map_err(|_| format!("unknown length `{text}`"));
        let extent = match text.strip_suffix('%') {
            Some(part) => Self::Percent(number(part)?),
            None => Self::Points(number(text)?),
        };
        Ok(extent.clamped())
    }
}

impl Serialize for Extent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Extent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(de::Error::custom)
    }
}

/// Where a place of the user is in the free room.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Middle,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Corner {
    /// Row by row.
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Middle,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    /// Its column and its row, from 0 to 2.
    fn cell(self) -> (usize, usize) {
        let index = Self::ALL.iter().position(|corner| *corner == self).unwrap_or(4);
        (index % 3, index / 3)
    }

    /// The one that the middle of this window is nearest to.
    pub fn of(frame: Rect, room: Rect) -> Self {
        let part = |start: f64, length: f64, room: f64, whole: f64| {
            let free = whole - length;
            let part = if free > 1.0 { (start - room) / free } else { 0.5 };
            (part * 2.0).round().clamp(0.0, 2.0) as usize
        };
        let column = part(frame.x, frame.width, room.x, room.width);
        Self::ALL[part(frame.y, frame.height, room.y, room.height) * 3 + column]
    }
}

/// A place that the user has made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Own {
    /// What keys and buttons call it, see [`Place::Own`].
    pub id: u32,
    #[serde(default)]
    pub name: String,
    pub width: Extent,
    pub height: Extent,
    #[serde(default)]
    pub corner: Corner,
}

/// What the same keys do while the window is still where they have put it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Again {
    /// Half, then [`Layouts::second`], then [`Layouts::third`].
    #[default]
    Size,
    OtherDisplay,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Layouts {
    pub again: Again,
    /// In percent.
    pub second: u32,
    pub third: u32,
    /// Points between two windows.
    pub gap: u32,
    /// The same gap at the edges of the display.
    pub edges: bool,
    /// The other windows of Stage Manager stay in sight.
    pub keep_strip: bool,
    pub keys: Keys,
    #[serde(deserialize_with = "known_own")]
    pub own: Vec<Own>,
}

impl Default for Layouts {
    fn default() -> Self {
        Self {
            again: Again::default(),
            second: 67,
            third: 33,
            gap: 0,
            edges: false,
            keep_strip: true,
            keys: Keys::default(),
            own: Vec::new(),
        }
    }
}

fn known_own<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Own>, D::Error> {
    let mut known: Vec<Own> = Vec::new();
    for own in Vec::<Own>::deserialize(deserializer)? {
        if known.len() < MOST_OWN && known.iter().all(|other| other.id != own.id) {
            known.push(own);
        }
    }
    Ok(known)
}

impl Layouts {
    pub fn own(&self, id: u32) -> Option<&Own> {
        self.own.iter().find(|own| own.id == id)
    }

    /// Changes the one with this number, or adds a new one. Returns its number, or nothing when
    /// there is no room for another.
    pub fn save_own(&mut self, mut own: Own, id: Option<u32>) -> Option<u32> {
        own.width = own.width.clamped();
        own.height = own.height.clamped();
        own.name = own.name.trim().to_owned();
        if let Some(known) = self.own.iter_mut().find(|known| Some(known.id) == id) {
            own.id = known.id;
            *known = own;
            return id;
        }
        if self.own.len() >= MOST_OWN {
            return None;
        }
        own.id = self.own.iter().map(|own| own.id).max().unwrap_or(0) + 1;
        let id = own.id;
        self.own.push(own);
        Some(id)
    }

    /// Whether a window can go there. A place of the user may be gone.
    pub fn has(&self, place: Place) -> bool {
        !matches!(place, Place::Own(id) if self.own(id).is_none())
    }

    fn size(&self, step: u8) -> f64 {
        let part = match step {
            0 => 50,
            1 => self.second,
            _ => self.third,
        };
        match part.clamp(*SIZES.start(), *SIZES.end()) {
            // A third has no whole percent, and two windows would not fit beside each other.
            33 => 1.0 / 3.0,
            67 => 2.0 / 3.0,
            part => f64::from(part) / 100.0,
        }
    }

    /// The room for windows on this display.
    fn area(&self, screen: &Screen) -> Rect {
        let edge = if self.edges { self.gap_on(screen) } else { 0.0 };
        let Rect { x, y, width, height } = screen.room;
        Rect {
            x: x + edge,
            y: y + edge,
            width: (width - 2.0 * edge).max(1.0),
            height: (height - 2.0 * edge).max(1.0),
        }
    }

    fn gap_on(&self, screen: &Screen) -> f64 {
        f64::from(self.gap.min(WIDEST_GAP)) * screen.scale
    }

    /// Where a window of this size goes. Nothing for the places that are no part of a display, and
    /// for one of the user that is gone.
    fn target(
        &self,
        place: Place,
        step: u8,
        (width, height): (f64, f64),
        screen: &Screen,
    ) -> Option<Target> {
        use Length::{Kept, Part};
        let whole = (Part(1.0), Hold::Fill);
        let size = Part(self.size(step));
        let half = Part(0.5);
        let (third, two_thirds) = (Part(1.0 / 3.0), Part(2.0 / 3.0));
        let (across, down) = match place {
            Place::LeftHalf => ((size, Hold::START), whole),
            Place::RightHalf => ((size, Hold::END), whole),
            Place::TopHalf => (whole, (size, Hold::START)),
            Place::BottomHalf => (whole, (size, Hold::END)),
            Place::Full => (whole, whole),
            Place::Middle => ((Kept(width), Hold::MIDDLE), (Kept(height), Hold::MIDDLE)),
            Place::LeftThird => ((third, Hold::START), whole),
            Place::MiddleThird => ((third, Hold::MIDDLE), whole),
            Place::RightThird => ((third, Hold::END), whole),
            Place::LeftTwoThirds => ((two_thirds, Hold::START), whole),
            Place::MiddleTwoThirds => ((two_thirds, Hold::MIDDLE), whole),
            Place::RightTwoThirds => ((two_thirds, Hold::END), whole),
            Place::TopLeft => ((size, Hold::START), (half, Hold::START)),
            Place::TopRight => ((size, Hold::END), (half, Hold::START)),
            Place::BottomLeft => ((size, Hold::START), (half, Hold::END)),
            Place::BottomRight => ((size, Hold::END), (half, Hold::END)),
            Place::NextDisplay | Place::Before => return None,
            Place::Own(id) => {
                let own = self.own(id)?;
                let (column, row) = own.corner.cell();
                let hold = |cell: usize| Hold::At(cell as f64 / 2.0);
                let length = |extent: Extent| match extent.clamped() {
                    Extent::Percent(part) => Part(f64::from(part) / 100.0),
                    Extent::Points(points) => Kept(f64::from(points) * screen.scale),
                };
                ((length(own.width), hold(column)), (length(own.height), hold(row)))
            }
        };
        let (area, gap) = (self.area(screen), self.gap_on(screen));
        let (x, width) = side(area.x, area.width, gap, across);
        let (y, height) = side(area.y, area.height, gap, down);
        Some(Target {
            frame: Rect { x, y, width, height },
            hold: (across.1, down.1),
            area,
            screen: *screen,
        })
    }

    /// The place on a display that is one unit wide and high, for a small picture of it.
    pub fn picture(&self, place: Place, screen: &Screen) -> Option<Rect> {
        if place == Place::Middle {
            // Its real size says nothing, because every window has its own.
            return Some(Rect { x: 0.24, y: 0.24, width: 0.52, height: 0.52 });
        }
        let plain = Self { gap: 0, ..self.clone() };
        let Rect { x, y, width, height } = screen.room;
        let frame = plain.target(place, 0, (width, height), screen)?.frame;
        Some(Rect {
            x: (frame.x - x) / width,
            y: (frame.y - y) / height,
            width: frame.width / width,
            height: frame.height / height,
        })
    }

    /// A place of the user that is exactly where this window is now.
    pub fn own_from(&self, frame: Rect, screen: &Screen) -> Own {
        let area = self.area(screen);
        let part = |length: f64, whole: f64| {
            Extent::Percent((length / whole * 100.0).round().max(1.0) as u32).clamped()
        };
        Own {
            id: 0,
            name: String::new(),
            width: part(frame.width, area.width),
            height: part(frame.height, area.height),
            corner: Corner::of(frame, area),
        }
    }

    /// The same length, told the other way.
    pub fn convert(&self, extent: Extent, across: bool, screen: &Screen) -> Extent {
        let area = self.area(screen);
        let whole = if across { area.width } else { area.height } / screen.scale;
        let number = f64::from(extent.number());
        match extent {
            Extent::Percent(_) => Extent::Points((number / 100.0 * whole).round() as u32),
            Extent::Points(_) => Extent::Percent((number / whole * 100.0).round() as u32),
        }
        .clamped()
    }
}

#[derive(Clone, Copy)]
enum Length {
    /// Of the room, so that the parts and the gaps between them fill it.
    Part(f64),
    Kept(f64),
}

/// What happens with the room that a window leaves free, or needs more than there is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    /// So much of the free room is before the window, from 0 to 1.
    At(f64),
    /// The window should be as long as the room.
    Fill,
}

impl Hold {
    const START: Self = Self::At(0.0);
    const MIDDLE: Self = Self::At(0.5);
    const END: Self = Self::At(1.0);
}

/// The beginning and the length of a window along one side of the room, in whole units.
fn side(start: f64, room: f64, gap: f64, (length, hold): (Length, Hold)) -> (f64, f64) {
    let length = match length {
        Length::Part(part) => part.mul_add(room + gap, -gap),
        Length::Kept(length) => length,
    };
    let length = length.clamp(1.0, room);
    let before = match hold {
        Hold::At(part) => (room - length) * part,
        Hold::Fill => 0.0,
    };
    // Both ends are rounded, so that the neighbour begins where this one ends.
    let (from, to) = ((start + before).round(), (start + before + length).round());
    (from, to - from)
}

/// A display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub frame: Rect,
    /// What the menu bar, the Dock and the taskbar leave free.
    pub room: Rect,
    /// Units of the system in a point.
    pub scale: f64,
}

/// The display that has the largest part of a window, or the nearest one.
pub fn home(screens: &[Screen], frame: Rect) -> Option<usize> {
    let shared = |screen: &Screen| shared_area(screen.frame, frame);
    let most = (0..screens.len()).max_by(|one, other| {
        // The first one of two that are equal.
        shared(&screens[*one]).total_cmp(&shared(&screens[*other])).then(other.cmp(one))
    })?;
    if shared(&screens[most]) > 0.0 {
        return Some(most);
    }
    let far = |index: &usize| {
        let (x, y) = middle(frame);
        let screen = screens[*index].frame;
        let beyond = |value: f64, from: f64, length: f64| value - value.clamp(from, from + length);
        beyond(x, screen.x, screen.width).hypot(beyond(y, screen.y, screen.height))
    };
    (0..screens.len()).min_by(|one, other| far(one).total_cmp(&far(other)))
}

fn middle(rect: Rect) -> (f64, f64) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

fn shared_area(one: Rect, other: Rect) -> f64 {
    let along = |from: f64, length: f64, other: f64, others: f64| {
        ((from + length).min(other + others) - from.max(other)).max(0.0)
    };
    along(one.x, one.width, other.x, other.width) * along(one.y, one.height, other.y, other.height)
}

/// The display after this one, from left to right and then again from the first.
fn next(screens: &[Screen], at: usize) -> usize {
    let mut order: Vec<_> = (0..screens.len()).collect();
    order.sort_by(|one, other| {
        let (one, other) = (screens[*one].frame, screens[*other].frame);
        one.x.total_cmp(&other.x).then(one.y.total_cmp(&other.y))
    });
    let place = order.iter().position(|index| *index == at).unwrap_or(0);
    order[(place + 1) % order.len()]
}

fn is_near(one: Rect, other: Rect, scale: f64) -> bool {
    let near = |one: f64, other: f64| (one - other).abs() <= NEAR * scale;
    near(one.x, other.x)
        && near(one.y, other.y)
        && near(one.width, other.width)
        && near(one.height, other.height)
}

/// Where a window should go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub frame: Rect,
    hold: (Hold, Hold),
    /// The window stays in it.
    area: Rect,
    pub screen: Screen,
}

impl Target {
    /// The corner of the window when it has not taken the size of the place: because it cannot be so
    /// small, or has a size of its own, or changes it only in steps.
    pub fn settle(&self, (width, height): (f64, f64)) -> (f64, f64) {
        let (wanted, area, room) = (self.frame, self.area, self.screen.room);
        let along = |from: f64, length: f64, real: f64, hold: Hold, rooms: [(f64, f64); 2]| {
            let rest = length - real;
            let before = match hold {
                Hold::At(part) => rest * part,
                Hold::Fill if (0.0..=STEP * self.screen.scale).contains(&rest) => 0.0,
                Hold::Fill => rest / 2.0,
            };
            // Without gaps if it does not fit otherwise. What is too large even then begins at the
            // upper left corner, where its buttons are.
            rooms
                .into_iter()
                .fold(from + before, |at, (start, length)| at.min(start + length - real).max(start))
        };
        let (held_x, held_y) = self.hold;
        let across = [(area.x, area.width), (room.x, room.width)];
        let down = [(area.y, area.height), (room.y, room.height)];
        (
            along(wanted.x, wanted.width, width, held_x, across).round(),
            along(wanted.y, wanted.height, height, held_y, down).round(),
        )
    }

    /// Whether the window is there, with the size that it has.
    pub fn is_reached(&self, frame: Rect) -> bool {
        let (x, y) = self.settle((frame.width, frame.height));
        is_near(Rect { x, y, ..frame }, frame, self.screen.scale)
    }

    /// Whether the window has not taken the size of the place, and not only for a step.
    pub fn keeps_size(&self, frame: Rect) -> bool {
        let far = |wanted: f64, real: f64| (wanted - real).abs() > STEP * self.screen.scale;
        far(self.frame.width, frame.width) || far(self.frame.height, frame.height)
    }
}

/// How a window stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stood {
    pub frame: Rect,
    /// It fills its display because the system was told so. Only Windows has that.
    pub maximized: bool,
}

/// Why nothing can be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    OneDisplay,
    /// The place of the user is gone, or no display is known.
    NoPlace,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Goal {
    Put(Target),
    /// To where it was.
    Back(Stood),
    /// It is there already.
    Stay,
}

/// What to do with a window, see [`Memory::plan`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub goal: Goal,
    /// Nothing if it is only on another display now.
    place: Option<Place>,
    step: u8,
}

impl Plan {
    const STAY: Self = Self { goal: Goal::Stay, place: None, step: 0 };
}

struct Known<W> {
    window: W,
    before: Stood,
    /// Where it was after the last move. If it is somewhere else now, the user has moved it.
    put: Rect,
    place: Option<Place>,
    step: u8,
}

/// Where windows were before they were moved. Nothing of it is ever written to the disk.
pub struct Memory<W>(Vec<Known<W>>);

impl<W> Default for Memory<W> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<W: PartialEq> Memory<W> {
    fn known(&self, window: &W, now: Rect, scale: f64) -> Option<&Known<W>> {
        self.0.iter().find(|known| known.window == *window && is_near(known.put, now, scale))
    }

    /// Whether [`Place::Before`] would do anything.
    pub fn can_go_back(&self, window: &W, now: Stood, screens: &[Screen]) -> bool {
        let scale = home(screens, now.frame).map_or(1.0, |at| screens[at].scale);
        self.known(window, now.frame, scale).is_some()
    }

    /// The place where the window is, also when the user or the system has put it there.
    pub fn place(
        &self,
        window: &W,
        now: Stood,
        screens: &[Screen],
        choices: &Layouts,
    ) -> Option<Place> {
        let (place, step) = self.stands(window, now, screens, choices)?;
        // Another size is another picture, if there is one for it.
        if step == 0 {
            Some(place)
        } else {
            found(now, &screens[home(screens, now.frame)?], choices)
        }
    }

    fn stands(
        &self,
        window: &W,
        now: Stood,
        screens: &[Screen],
        choices: &Layouts,
    ) -> Option<(Place, u8)> {
        let screen = &screens[home(screens, now.frame)?];
        if let Some(known) = self.known(window, now.frame, screen.scale)
            && let Some(place) = known.place.filter(|place| choices.has(*place))
        {
            return Some((place, known.step));
        }
        Some((found(now, screen, choices)?, 0))
    }

    /// What to do so that the window goes to this place. With `keys` the second press can mean
    /// something else, see [`Again`].
    pub fn plan(
        &self,
        window: &W,
        now: Stood,
        place: Place,
        keys: bool,
        screens: &[Screen],
        choices: &Layouts,
    ) -> Result<Plan, Refusal> {
        let at = home(screens, now.frame).ok_or(Refusal::NoPlace)?;
        let screen = &screens[at];
        let known = self.known(window, now.frame, screen.scale);
        match place {
            Place::Before => {
                return Ok(known.map_or(Plan::STAY, |known| Plan {
                    goal: Goal::Back(reachable(known.before, screens)),
                    ..Plan::STAY
                }));
            }
            Place::NextDisplay if screens.len() < 2 => return Err(Refusal::OneDisplay),
            Place::NextDisplay => {
                let there = &screens[next(screens, at)];
                if let Some((place, step)) = self.stands(window, now, screens, choices) {
                    return put(place, step, now, (screen, there), choices);
                }
                let target = moved_over(now.frame, screen, there, choices);
                return Ok(Plan { goal: Goal::Put(target), ..Plan::STAY });
            }
            _ => {}
        }
        let again = known.filter(|known| keys && known.place == Some(place));
        let Some(known) = again.filter(|_| choices.again != Again::Nothing) else {
            return put(place, 0, now, (screen, screen), choices);
        };
        if place == Place::Full {
            let before = reachable(known.before, screens);
            return Ok(Plan { goal: Goal::Back(before), ..Plan::STAY });
        }
        if choices.again == Again::OtherDisplay {
            let there = &screens[next(screens, at)];
            return put(place, 0, now, (screen, there), choices);
        }
        let step = if place.has_sizes() { (known.step + 1) % 3 } else { 0 };
        put(place, step, now, (screen, screen), choices)
    }

    /// Call it after the window was moved. `before` is how it stood until then, and `real` is where
    /// it is now.
    pub fn keep(&mut self, window: W, before: Stood, plan: &Plan, real: Rect) {
        let scale = match plan.goal {
            Goal::Put(target) => target.screen.scale,
            Goal::Back(_) => {
                self.0.retain(|known| known.window != window);
                return;
            }
            Goal::Stay => return,
        };
        let at = self.0.iter().position(|known| known.window == window);
        let known = at.map(|at| self.0.remove(at));
        let before = known
            .filter(|known| is_near(known.put, before.frame, scale))
            .map_or(before, |known| known.before);
        if self.0.len() >= REMEMBERED {
            self.0.remove(0);
        }
        self.0.push(Known { window, before, put: real, place: plan.place, step: plan.step });
    }
}

fn put(
    place: Place,
    step: u8,
    now: Stood,
    (from, to): (&Screen, &Screen),
    choices: &Layouts,
) -> Result<Plan, Refusal> {
    let larger = to.scale / from.scale;
    let size = (now.frame.width * larger, now.frame.height * larger);
    let target = choices.target(place, step, size, to).ok_or(Refusal::NoPlace)?;
    Ok(Plan { goal: Goal::Put(target), place: Some(place), step })
}

/// The place that looks like this window. The middle is none, because its size is that of the
/// window.
fn found(now: Stood, screen: &Screen, choices: &Layouts) -> Option<Place> {
    let size = (now.frame.width, now.frame.height);
    let own = choices.own.iter().map(|own| Place::Own(own.id));
    let places = Place::TILES.into_iter().filter(|place| *place != Place::Middle).chain(own);
    places.into_iter().find(|place| {
        let target = choices.target(*place, 0, size, screen);
        target.is_some_and(|target| is_near(target.frame, now.frame, screen.scale))
    })
}

/// The same size and the same part of the free room on each side.
fn moved_over(frame: Rect, from: &Screen, to: &Screen, choices: &Layouts) -> Target {
    let (old, new) = (choices.area(from), choices.area(to));
    let larger = to.scale / from.scale;
    let along = |start: f64, length: f64, old: (f64, f64), new: (f64, f64)| {
        let free = old.1 - length;
        let part = if free > 1.0 { ((start - old.0) / free).clamp(0.0, 1.0) } else { 0.5 };
        let hold = Hold::At(part);
        (side(new.0, new.1, 0.0, (Length::Kept(length * larger), hold)), hold)
    };
    let ((x, width), across) = along(frame.x, frame.width, (old.x, old.width), (new.x, new.width));
    let ((y, height), down) =
        along(frame.y, frame.height, (old.y, old.height), (new.y, new.height));
    let hold = (across, down);
    Target { frame: Rect { x, y, width, height }, hold, area: new, screen: *to }
}

/// The display where the window was may be gone. Then it goes to the nearest one.
fn reachable(stood: Stood, screens: &[Screen]) -> Stood {
    let Some(screen) = home(screens, stood.frame).map(|at| &screens[at]) else { return stood };
    if shared_area(screen.frame, stood.frame) > 0.0 {
        return stood;
    }
    let (frame, room) = (stood.frame, screen.room);
    let (width, height) = (frame.width.min(room.width), frame.height.min(room.height));
    let x = frame.x.clamp(room.x, room.x + room.width - width);
    let y = frame.y.clamp(room.y, room.y + room.height - height);
    Stood { frame: Rect { x, y, width, height }, ..stood }
}

/// The shortcuts of the places, each place once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keys(Vec<(Place, Shortcut)>);

impl Keys {
    pub fn get(&self, place: Place) -> Option<Shortcut> {
        self.0.iter().find(|(known, _)| *known == place).map(|(_, keys)| *keys)
    }

    pub fn set(&mut self, place: Place, keys: Option<Shortcut>) {
        self.0.retain(|(known, _)| *known != place);
        self.0.extend(keys.map(|keys| (place, keys)));
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }

    /// What "Ready set" gives. With Control and Alt alone many keyboards of Windows write letters.
    pub fn ready(windows: bool) -> impl Iterator<Item = (Place, Shortcut)> {
        let held = if windows { "ctrl+alt+shift+" } else { "ctrl+alt+" };
        let keys = [
            (Place::LeftHalf, "Left"),
            (Place::RightHalf, "Right"),
            (Place::TopHalf, "Up"),
            (Place::BottomHalf, "Down"),
            (Place::Full, "Return"),
            (Place::Middle, "C"),
            (Place::TopLeft, "1"),
            (Place::TopRight, "2"),
            (Place::BottomLeft, "3"),
            (Place::BottomRight, "4"),
            (Place::NextDisplay, "N"),
            (Place::Before, "Z"),
        ];
        keys.into_iter()
            .filter_map(move |(place, key)| Some((place, format!("{held}{key}").parse().ok()?)))
    }
}

impl Serialize for Keys {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (place, keys) in &self.0 {
            map.serialize_entry(&place.to_string(), keys)?;
        }
        map.end()
    }
}

/// Keys of a later version cost only themselves.
impl<'de> Deserialize<'de> for Keys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Keys(Shortcut),
            Unknown(IgnoredAny),
        }

        let mut keys = Self::default();
        for (place, stored) in
            std::collections::BTreeMap::<String, Stored>::deserialize(deserializer)?
        {
            if let (Ok(place), Stored::Keys(shortcut)) = (place.parse(), stored) {
                keys.set(place, Some(shortcut));
            }
        }
        Ok(keys)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { x, y, width, height }
    }

    /// A laptop with a menu bar and a Dock.
    const LAPTOP: Screen = Screen {
        frame: rect(0.0, 0.0, 1710.0, 1112.0),
        room: rect(0.0, 38.0, 1710.0, 1012.0),
        scale: 1.0,
    };
    /// To the left of it, and with larger pixels.
    const LARGE: Screen = Screen {
        frame: rect(-2560.0, -200.0, 2560.0, 1440.0),
        room: rect(-2560.0, -200.0, 2560.0, 1400.0),
        scale: 2.0,
    };
    const WINDOW: Stood = Stood { frame: rect(300.0, 200.0, 800.0, 600.0), maximized: false };

    /// A window that takes every size, and the program around it.
    struct Desk {
        screens: Vec<Screen>,
        choices: Layouts,
        memory: Memory<u32>,
        now: Stood,
        /// The size that the window does not go below.
        least: (f64, f64),
        /// It has this size and no other.
        fixed: Option<(f64, f64)>,
    }

    impl Desk {
        fn new(screens: &[Screen]) -> Self {
            Self {
                screens: screens.to_vec(),
                choices: Layouts::default(),
                memory: Memory::default(),
                now: WINDOW,
                least: (0.0, 0.0),
                fixed: None,
            }
        }

        fn ask(&mut self, place: Place, keys: bool) -> Result<Rect, Refusal> {
            let plan = self.memory.plan(&1, self.now, place, keys, &self.screens, &self.choices)?;
            let before = self.now;
            self.now = match plan.goal {
                Goal::Put(target) => {
                    let Rect { width, height, .. } = target.frame;
                    let size = (width.max(self.least.0), height.max(self.least.1));
                    let (width, height) = self.fixed.unwrap_or(size);
                    let (x, y) = target.settle((width, height));
                    let frame = rect(x, y, width, height);
                    assert!(target.is_reached(frame));
                    Stood { frame, maximized: false }
                }
                Goal::Back(before) => before,
                Goal::Stay => self.now,
            };
            self.memory.keep(1, before, &plan, self.now.frame);
            Ok(self.now.frame)
        }

        fn press(&mut self, place: Place) -> Rect {
            self.ask(place, true).unwrap()
        }

        fn choose(&mut self, place: Place) -> Rect {
            self.ask(place, false).unwrap()
        }

        fn lit(&self) -> Option<Place> {
            self.memory.place(&1, self.now, &self.screens, &self.choices)
        }
    }

    #[test]
    fn the_places_fill_the_free_room() {
        let mut desk = Desk::new(&[LAPTOP]);
        let expected = [
            (Place::LeftHalf, rect(0.0, 38.0, 855.0, 1012.0)),
            (Place::RightHalf, rect(855.0, 38.0, 855.0, 1012.0)),
            (Place::TopHalf, rect(0.0, 38.0, 1710.0, 506.0)),
            (Place::BottomHalf, rect(0.0, 544.0, 1710.0, 506.0)),
            (Place::Full, rect(0.0, 38.0, 1710.0, 1012.0)),
            (Place::LeftThird, rect(0.0, 38.0, 570.0, 1012.0)),
            (Place::MiddleThird, rect(570.0, 38.0, 570.0, 1012.0)),
            (Place::RightThird, rect(1140.0, 38.0, 570.0, 1012.0)),
            (Place::LeftTwoThirds, rect(0.0, 38.0, 1140.0, 1012.0)),
            (Place::MiddleTwoThirds, rect(285.0, 38.0, 1140.0, 1012.0)),
            (Place::RightTwoThirds, rect(570.0, 38.0, 1140.0, 1012.0)),
            (Place::TopLeft, rect(0.0, 38.0, 855.0, 506.0)),
            (Place::TopRight, rect(855.0, 38.0, 855.0, 506.0)),
            (Place::BottomLeft, rect(0.0, 544.0, 855.0, 506.0)),
            (Place::BottomRight, rect(855.0, 544.0, 855.0, 506.0)),
        ];
        for (place, frame) in expected {
            assert_eq!(desk.choose(place), frame, "{place}");
            assert_eq!(desk.lit(), Some(place), "{place}");
        }
        assert_eq!(expected.len() + 1, Place::TILES.len(), "all but the middle");
    }

    #[test]
    fn the_middle_keeps_the_size() {
        let mut desk = Desk::new(&[LAPTOP]);
        assert_eq!(desk.press(Place::Middle), rect(455.0, 244.0, 800.0, 600.0));
        assert_eq!(desk.lit(), Some(Place::Middle));
        desk.now.frame = rect(0.0, 0.0, 3000.0, 2000.0);
        assert_eq!(desk.press(Place::Middle), LAPTOP.room, "larger than the display");
    }

    #[test]
    fn neighbours_have_one_gap_between_them() {
        let mut desk = Desk::new(&[LAPTOP]);
        desk.choices.gap = 8;
        let (left, right) = (desk.choose(Place::LeftHalf), desk.choose(Place::RightHalf));
        assert_eq!((left.x, left.width), (0.0, 851.0));
        assert_eq!((right.x, right.x + right.width), (859.0, 1710.0));
        desk.choices.edges = true;
        let thirds = [Place::LeftThird, Place::MiddleThird, Place::RightThird];
        let thirds = thirds.map(|place| desk.choose(place));
        assert_eq!((thirds[0].x, thirds[0].y, thirds[0].height), (8.0, 46.0, 996.0));
        for pair in thirds.windows(2) {
            assert_eq!(pair[1].x - (pair[0].x + pair[0].width), 8.0, "{thirds:?}");
        }
        assert_eq!(thirds[2].x + thirds[2].width, 1702.0);
        // A third and two thirds stand beside each other as well.
        let rest = desk.choose(Place::RightTwoThirds);
        assert_eq!(rest.x - (thirds[0].x + thirds[0].width), 8.0);
        desk.choices.gap = 5000;
        assert_eq!(desk.choose(Place::Full).x, 100.0, "a typed number has an end");
    }

    #[test]
    fn gaps_are_points_on_every_display() {
        let mut desk = Desk::new(&[LARGE]);
        desk.choices = Layouts { gap: 10, edges: true, ..Layouts::default() };
        assert_eq!(desk.choose(Place::Full), rect(-2540.0, -180.0, 2520.0, 1360.0));
    }

    #[test]
    fn the_same_keys_go_through_the_sizes() {
        let mut desk = Desk::new(&[LAPTOP]);
        let widths = [855.0, 1140.0, 570.0, 855.0];
        assert_eq!(widths.map(|_| desk.press(Place::RightHalf).width), widths);
        assert_eq!(widths.map(|_| desk.press(Place::TopLeft).width), widths);
        assert_eq!(desk.now.frame.height, 506.0, "a quarter keeps its height");
        let heights = [506.0, 675.0, 337.0];
        assert_eq!(heights.map(|_| desk.press(Place::BottomHalf).height), heights);
        assert_eq!(desk.now.frame.y + 337.0, 1050.0, "it stays at the lower edge");
        for place in [Place::LeftThird, Place::MiddleTwoThirds, Place::Middle] {
            let first = desk.press(place);
            assert_eq!(desk.press(place), first, "{place}");
        }
        desk.choices.second = 80;
        desk.press(Place::LeftHalf);
        assert_eq!(desk.press(Place::LeftHalf).width, 1368.0);
        assert_eq!(desk.lit(), None, "no picture has this size");
        desk.choices.third = 2;
        assert_eq!(desk.press(Place::LeftHalf).width, 171.0, "a tenth at least");
    }

    #[test]
    fn two_thirds_by_keys_light_their_own_picture() {
        let mut desk = Desk::new(&[LAPTOP]);
        desk.press(Place::LeftHalf);
        desk.press(Place::LeftHalf);
        assert_eq!(desk.lit(), Some(Place::LeftTwoThirds));
        desk.press(Place::LeftHalf);
        assert_eq!(desk.lit(), Some(Place::LeftThird));
    }

    #[test]
    fn a_picture_always_means_what_it_shows() {
        let mut desk = Desk::new(&[LAPTOP]);
        let half = desk.choose(Place::LeftHalf);
        assert_eq!(desk.choose(Place::LeftHalf), half);
        assert!(desk.press(Place::LeftHalf).width > half.width, "keys go on from there");
        assert_eq!(desk.choose(Place::LeftHalf), half);
        let full = desk.choose(Place::Full);
        assert_eq!(desk.choose(Place::Full), full);
    }

    #[test]
    fn a_window_that_was_moved_by_hand_begins_again() {
        let mut desk = Desk::new(&[LAPTOP]);
        desk.press(Place::LeftHalf);
        desk.now.frame.x += 1.0;
        assert_eq!(desk.press(Place::LeftHalf).width, 1140.0, "a rounding is no movement");
        desk.now.frame.x += 40.0;
        let moved = desk.now.frame;
        assert_eq!(desk.press(Place::LeftHalf).width, 855.0);
        assert_eq!(desk.press(Place::Before), moved, "that is the new place from before");
    }

    #[test]
    fn the_way_back_leads_over_all_moves() {
        let mut desk = Desk::new(&[LAPTOP, LARGE]);
        assert_eq!(desk.press(Place::Before), WINDOW.frame, "nothing has happened yet");
        for place in [Place::LeftHalf, Place::NextDisplay, Place::TopRight, Place::Middle] {
            desk.press(place);
            assert!(desk.memory.can_go_back(&1, desk.now, &desk.screens));
            assert!(!desk.memory.can_go_back(&2, desk.now, &desk.screens), "another window");
        }
        assert_eq!(desk.press(Place::Before), WINDOW.frame);
        assert!(!desk.memory.can_go_back(&1, desk.now, &desk.screens));
    }

    #[test]
    fn the_whole_screen_again_goes_back() {
        for again in [Again::Size, Again::OtherDisplay] {
            let mut desk = Desk::new(&[LAPTOP, LARGE]);
            desk.choices.again = again;
            assert_eq!(desk.press(Place::Full), LAPTOP.room);
            assert_eq!(desk.press(Place::Full), WINDOW.frame);
            assert_eq!(desk.press(Place::Full), LAPTOP.room);
        }
        let mut desk = Desk::new(&[LAPTOP]);
        desk.choices.again = Again::Nothing;
        for place in [Place::Full, Place::LeftHalf] {
            let first = desk.press(place);
            assert_eq!(desk.press(place), first);
        }
    }

    #[test]
    fn a_maximized_window_gets_maximized_again() {
        let mut desk = Desk::new(&[LAPTOP]);
        desk.now = Stood { frame: LAPTOP.room, maximized: true };
        desk.press(Place::LeftHalf);
        desk.press(Place::Before);
        assert!(desk.now.maximized);
    }

    #[test]
    fn the_other_display_has_the_same_place() {
        let mut desk = Desk::new(&[LAPTOP, LARGE]);
        desk.press(Place::RightTwoThirds);
        let there = desk.press(Place::NextDisplay);
        assert_eq!(there, rect(-1707.0, -200.0, 1707.0, 1400.0));
        assert_eq!(desk.lit(), Some(Place::RightTwoThirds));
        assert_eq!(desk.press(Place::NextDisplay), rect(570.0, 38.0, 1140.0, 1012.0));
        // Also when the system has put it there.
        desk = Desk::new(&[LAPTOP, LARGE]);
        desk.now.frame = rect(0.0, 38.0, 855.0, 1012.0);
        assert_eq!(desk.press(Place::NextDisplay), rect(-2560.0, -200.0, 1280.0, 1400.0));
        // It is in the left half already, so these keys choose the second and the third size. The
        // other display gets that size as well.
        desk.press(Place::LeftHalf);
        desk.press(Place::LeftHalf);
        assert_eq!(desk.press(Place::NextDisplay).width, 570.0);
    }

    #[test]
    fn a_free_window_keeps_its_size_and_its_part_of_the_room() {
        let mut desk = Desk::new(&[LAPTOP, LARGE]);
        desk.now.frame = rect(455.0, 244.0, 800.0, 600.0);
        assert_eq!(desk.press(Place::NextDisplay), rect(-2080.0, -100.0, 1600.0, 1200.0));
        assert_eq!(desk.press(Place::NextDisplay), rect(455.0, 244.0, 800.0, 600.0));
        desk.now.frame = rect(-2560.0, -200.0, 2500.0, 1390.0);
        let small = desk.press(Place::NextDisplay);
        assert_eq!((small.width, small.height), (1250.0, 695.0), "as many points as before");
        let wide = Screen { scale: 1.0, ..LARGE };
        desk = Desk::new(&[LAPTOP, wide]);
        desk.now.frame = rect(-2500.0, -200.0, 2400.0, 1390.0);
        assert_eq!(desk.press(Place::NextDisplay), LAPTOP.room, "smaller only if it must be");
    }

    #[test]
    fn displays_follow_each_other_from_left_to_right() {
        let right = Screen { frame: rect(1710.0, 0.0, 1920.0, 1080.0), ..LAPTOP };
        let right = Screen { room: right.frame, ..right };
        let mut desk = Desk::new(&[LAPTOP, right, LARGE]);
        let mut at = || home(&[LAPTOP, right, LARGE], desk.press(Place::NextDisplay)).unwrap();
        assert_eq!([at(), at(), at(), at()], [1, 2, 0, 1]);
        let mut alone = Desk::new(&[LAPTOP]);
        assert_eq!(alone.ask(Place::NextDisplay, true), Err(Refusal::OneDisplay));
        assert_eq!(alone.now, WINDOW);
        alone.screens.clear();
        assert_eq!(alone.ask(Place::LeftHalf, true), Err(Refusal::NoPlace));
    }

    #[test]
    fn the_same_keys_can_mean_the_other_display() {
        let mut desk = Desk::new(&[LAPTOP, LARGE]);
        desk.choices.again = Again::OtherDisplay;
        for place in [Place::Middle, Place::LeftHalf, Place::LeftThird] {
            let first = desk.press(place);
            let second = desk.press(place);
            assert!(first.x >= 0.0 && second.x < 0.0, "{place}: {first:?} {second:?}");
            assert_eq!(desk.press(place), first);
        }
        desk.screens.truncate(1);
        let first = desk.press(Place::LeftHalf);
        assert_eq!(desk.press(Place::LeftHalf), first, "there is no other one");
    }

    #[test]
    fn a_window_belongs_to_the_display_with_most_of_it() {
        let screens = [LAPTOP, LARGE];
        assert_eq!(home(&screens, rect(-300.0, 100.0, 800.0, 500.0)), Some(0));
        assert_eq!(home(&screens, rect(-500.0, 100.0, 800.0, 500.0)), Some(1));
        assert_eq!(home(&screens, rect(4000.0, 100.0, 300.0, 300.0)), Some(0), "the nearest");
        assert_eq!(home(&[], WINDOW.frame), None);
    }

    #[test]
    fn a_window_that_cannot_be_so_small_stays_at_its_edge() {
        let mut desk = Desk::new(&[LAPTOP]);
        desk.least = (1000.0, 700.0);
        assert_eq!(desk.choose(Place::LeftHalf), rect(0.0, 38.0, 1000.0, 1012.0));
        assert_eq!(desk.choose(Place::RightHalf), rect(710.0, 38.0, 1000.0, 1012.0));
        assert_eq!(desk.choose(Place::BottomRight), rect(710.0, 350.0, 1000.0, 700.0));
        assert_eq!(desk.choose(Place::MiddleThird).x, 355.0);
        assert_eq!(desk.lit(), Some(Place::MiddleThird), "it is there all the same");
        desk.least = (2000.0, 1500.0);
        let huge = desk.choose(Place::BottomRight);
        assert_eq!((huge.x, huge.y), (0.0, 38.0), "its buttons can be reached");
        desk.least = (1705.0, 0.0);
        desk.choices = Layouts { gap: 8, edges: true, ..Layouts::default() };
        assert_eq!(desk.choose(Place::RightHalf).x, 5.0, "rather without a gap than outside");
    }

    #[test]
    fn a_window_with_a_size_of_its_own_goes_to_the_edge_of_the_place() {
        let mut desk = Desk::new(&[LAPTOP]);
        desk.fixed = Some((400.0, 300.0));
        let corners = [
            (Place::RightHalf, (1310.0, 394.0)),
            (Place::TopHalf, (655.0, 38.0)),
            (Place::BottomLeft, (0.0, 750.0)),
            (Place::Full, (655.0, 394.0)),
        ];
        for (place, corner) in corners {
            let frame = desk.choose(place);
            assert_eq!((frame.x, frame.y), corner, "{place}");
        }
    }

    #[test]
    fn steps_of_a_terminal_leave_the_rest_inside() {
        let mut desk = Desk::new(&[LAPTOP]);
        desk.fixed = Some((850.0, 1000.0));
        assert_eq!(desk.choose(Place::LeftHalf), rect(0.0, 38.0, 850.0, 1000.0));
        assert_eq!(desk.choose(Place::RightHalf), rect(860.0, 38.0, 850.0, 1000.0));
        let plan = desk.memory.plan(&1, desk.now, Place::Full, false, &desk.screens, &desk.choices);
        let Goal::Put(target) = plan.unwrap().goal else { panic!("it goes somewhere") };
        assert!(target.keeps_size(desk.now.frame));
        assert!(!target.keeps_size(rect(0.0, 38.0, 1700.0, 1000.0)), "only a step");
        assert!(!target.is_reached(desk.now.frame), "the full place is not there");
    }

    #[test]
    fn own_places_are_parts_or_points() {
        let mut choices = Layouts::default();
        let mail = Own {
            id: 9,
            name: " Mail ".into(),
            width: Extent::Percent(60),
            height: Extent::Percent(80),
            corner: Corner::Right,
        };
        let id = choices.save_own(mail.clone(), None).unwrap();
        assert_eq!((id, choices.own[0].name.as_str()), (1, "Mail"));
        let video = Own {
            width: Extent::Points(1280),
            height: Extent::Points(72_000),
            corner: Corner::Middle,
            ..mail.clone()
        };
        let video = choices.save_own(video, None).unwrap();
        let mut desk = Desk::new(&[LAPTOP, LARGE]);
        desk.choices = choices;
        assert_eq!(desk.choose(Place::Own(id)), rect(684.0, 139.0, 1026.0, 810.0));
        assert_eq!(desk.lit(), Some(Place::Own(id)));
        assert_eq!(desk.press(Place::Own(id)), desk.now.frame, "keys do not change it");
        assert_eq!(desk.choose(Place::Own(video)), rect(215.0, 38.0, 1280.0, 1012.0));
        assert_eq!(desk.press(Place::NextDisplay).width, 2560.0, "points of that display");
        desk.choices.save_own(Own { corner: Corner::TopLeft, ..mail.clone() }, Some(id)).unwrap();
        assert_eq!((desk.choices.own.len(), desk.choices.own[0].id), (2, id));
        desk.now = WINDOW;
        assert_eq!(desk.choose(Place::Own(id)).x, 0.0);
        assert_eq!(desk.ask(Place::Own(77), true), Err(Refusal::NoPlace));
        while desk.choices.save_own(mail.clone(), None).is_some() {}
        assert_eq!(desk.choices.own.len(), MOST_OWN);
    }

    #[test]
    fn an_own_place_begins_with_the_window() {
        let choices = Layouts::default();
        let own = choices.own_from(rect(1010.0, 100.0, 700.0, 506.0), &LAPTOP);
        assert_eq!((own.width, own.height), (Extent::Percent(41), Extent::Percent(50)));
        assert_eq!(own.corner, Corner::TopRight);
        assert_eq!(choices.own_from(LAPTOP.room, &LAPTOP).corner, Corner::Middle);
        let points = choices.convert(Extent::Percent(50), true, &LAPTOP);
        assert_eq!(points, Extent::Points(855));
        assert_eq!(choices.convert(points, true, &LAPTOP), Extent::Percent(50));
        assert_eq!(choices.convert(Extent::Percent(50), false, &LARGE), Extent::Points(350));
    }

    #[test]
    fn pictures_show_the_shape() {
        let mut choices = Layouts { gap: 50, edges: true, ..Layouts::default() };
        assert_eq!(choices.picture(Place::RightHalf, &LARGE), Some(rect(0.5, 0.0, 0.5, 1.0)));
        for place in Place::TILES {
            let picture = choices.picture(place, &LAPTOP).unwrap();
            assert!(picture.x >= 0.0 && picture.x + picture.width <= 1.0, "{place}");
        }
        assert_eq!(choices.picture(Place::Before, &LAPTOP), None);
        assert_eq!(choices.picture(Place::Own(1), &LAPTOP), None);
        choices.save_own(choices.own_from(LAPTOP.room, &LAPTOP), None);
        assert!(choices.picture(Place::Own(1), &LAPTOP).is_some());
    }

    #[test]
    fn a_display_that_is_gone_does_not_keep_the_window() {
        let mut desk = Desk::new(&[LAPTOP, LARGE]);
        desk.now.frame = rect(-2400.0, 0.0, 2000.0, 900.0);
        desk.press(Place::NextDisplay);
        desk.screens.pop();
        assert_eq!(desk.press(Place::Before), rect(0.0, 38.0, 1710.0, 900.0));
    }

    #[test]
    fn only_the_last_windows_are_remembered() {
        let mut memory = Memory::default();
        let choices = Layouts::default();
        for window in 0..60 {
            let plan = memory.plan(&window, WINDOW, Place::Full, true, &[LAPTOP], &choices);
            memory.keep(window, WINDOW, &plan.unwrap(), LAPTOP.room);
        }
        let now = Stood { frame: LAPTOP.room, maximized: false };
        let known = |window: &u32| memory.can_go_back(window, now, &[LAPTOP]);
        assert_eq!((0..60).filter(known).count(), REMEMBERED);
        assert!(known(&59) && !known(&9));
    }

    #[test]
    fn a_file_keeps_everything_and_loses_what_nobody_knows() {
        let mut choices = Layouts { gap: 12, again: Again::Nothing, ..Layouts::default() };
        choices.save_own(choices.own_from(WINDOW.frame, &LAPTOP), None);
        for (place, keys) in Keys::ready(false) {
            choices.keys.set(place, Some(keys));
        }
        choices.keys.set(Place::Own(1), "ctrl+alt+5".parse().ok());
        choices.keys.set(Place::Before, None);
        let text = toml::to_string(&choices).unwrap();
        assert_eq!(toml::from_str::<Layouts>(&text).unwrap().count_and_own(), (12, 1));
        let again: Layouts = toml::from_str(&text).unwrap();
        for place in Place::ready().chain([Place::Own(1)]) {
            assert_eq!(again.keys.get(place), choices.keys.get(place), "{place}");
        }
        let later = "gap = 4\n[keys]\nleft-half = \"ctrl+alt+Left\"\ncircle = \"F5\"\n\
                     full = 7\nown-x = \"F6\"\n\
                     [[own]]\nid = 1\nwidth = \"60%\"\nheight = \"3\"\n\
                     [[own]]\nid = 1\nwidth = \"10%\"\nheight = \"10%\"\n";
        let choices: Layouts = toml::from_str(later).unwrap();
        assert_eq!(choices.count_and_own(), (1, 1));
        assert_eq!(choices.own[0].height, Extent::Points(50));
        assert!(toml::from_str::<Layouts>("own = [{ id = 1, width = \"x\" }]").is_err());
    }

    impl Layouts {
        fn count_and_own(&self) -> (usize, usize) {
            (self.keys.count(), self.own.len())
        }
    }

    #[test]
    fn names_come_back() {
        for place in Place::ready().chain([Place::Own(3)]) {
            assert_eq!(place.to_string().parse(), Ok(place));
        }
        for text in ["", "own", "own-", "own--1", "left"] {
            assert!(text.parse::<Place>().is_err(), "{text}");
        }
    }

    #[test]
    fn the_ready_set_has_no_key_twice() {
        for windows in [false, true] {
            let set: Vec<_> = Keys::ready(windows).collect();
            assert_eq!(set.len(), 12);
            for (index, (place, keys)) in set.iter().enumerate() {
                assert!(
                    set[index + 1..].iter().all(|(other, more)| other != place && more != keys)
                );
                assert_eq!(keys.shift, windows, "with Alt and Control alone letters are written");
            }
        }
    }
}
