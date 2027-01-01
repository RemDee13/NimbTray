//! Notifications: what the user can choose, where a banner stands and how it moves there.
//!
//! All sizes are logical pixels, relative to the top-left corner of a display.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::layout::{Display, Rect};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Size {
    #[default]
    Full,
    /// One line: a sign and a few words.
    Minimal,
    /// Only who it is from.
    Sign,
    /// None at all, except for what waits for an answer. They are in the list of the island.
    List,
    Off,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    #[default]
    UnderIsland,
    Middle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Animation {
    /// A drop leaves the island and opens into the banner. In the end the island takes it back.
    #[default]
    FromIsland,
    /// Falls a little and settles.
    Drop,
    Fade,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Notices {
    pub size: Size,
    /// The size that comes back when they are switched on again.
    pub last_size: Size,
    pub place: Place,
    pub animation: Animation,
    /// Seconds. 0 means until it is pressed.
    pub stay: u32,
    pub sound: bool,
    pub ai_finished: bool,
    pub limit_almost_used: bool,
    pub limit_reset: bool,
    pub timer: bool,
    /// Some minutes before an event of the calendar.
    pub event: bool,
    pub keep_awake_ended: bool,
    pub battery_low: bool,
    pub battery_full: bool,
    /// A Focus mode of the system goes on or off. The system shows a plate of its own for it, which
    /// nobody can take away, so this is for those who want it.
    pub focus: bool,
    /// Seconds. 0 means until it is pressed.
    pub focus_stay: u32,
    pub focus_sound: bool,
    /// A language for translations has come, or it did not.
    pub language: bool,
    /// Answers that took fewer minutes are not told, because the user is still there.
    pub ai_after: u32,
    /// Percent of the charge.
    pub low_battery: u32,
    pub full_battery: u32,
    /// Notifications wait while an application is in full screen.
    pub quiet_full_screen: bool,
    /// Those of NimbTray itself also while a Focus mode of the system is on. The system decides
    /// about the others.
    pub quiet_focus: bool,
    /// And between these two times of the day.
    pub quiet_hours: bool,
    pub quiet_from: Clock,
    pub quiet_to: Clock,
}

/// A time of the day, written as `23:00`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Clock(u16);

impl Clock {
    pub const DAY: u16 = 24 * 60;

    /// `None` if a day has fewer minutes.
    pub fn new(minutes: u16) -> Option<Self> {
        (minutes < Self::DAY).then_some(Self(minutes))
    }

    /// Since midnight.
    pub fn minutes(self) -> u16 {
        self.0
    }
}

impl From<Clock> for String {
    fn from(Clock(minutes): Clock) -> Self {
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

impl TryFrom<String> for Clock {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let parts = text.split_once(':').and_then(|(hours, minutes)| {
            Some((hours.parse::<u16>().ok()?, minutes.parse::<u16>().ok()?))
        });
        parts
            .filter(|(hours, minutes)| *hours < 24 && *minutes < 60)
            .map(|(hours, minutes)| Self(hours * 60 + minutes))
            .ok_or_else(|| format!("`{text}` is no time of the day"))
    }
}

impl Default for Notices {
    fn default() -> Self {
        Self {
            size: Size::default(),
            last_size: Size::default(),
            place: Place::default(),
            animation: Animation::default(),
            stay: 5,
            sound: true,
            ai_finished: true,
            limit_almost_used: true,
            limit_reset: true,
            timer: true,
            event: true,
            keep_awake_ended: true,
            battery_low: true,
            // Nothing has to be done about it, and it comes every day.
            battery_full: false,
            focus: false,
            focus_stay: 4,
            focus_sound: false,
            language: true,
            ai_after: 1,
            low_battery: 20,
            // Many computers stop there to spare the battery.
            full_battery: 80,
            quiet_full_screen: true,
            quiet_focus: true,
            quiet_hours: false,
            quiet_from: Clock(23 * 60),
            quiet_to: Clock(8 * 60),
        }
    }
}

impl Notices {
    pub fn resize(&mut self, size: Size) {
        if self.size != Size::Off {
            self.last_size = self.size;
        }
        self.size = size;
    }

    /// The size of a banner, also while those of NimbTray itself are off.
    pub fn shape(&self) -> Size {
        if self.size == Size::Off { self.last_size } else { self.size }
    }

    /// Another size leaves them on or off.
    pub fn reshape(&mut self, size: Size) {
        if self.size == Size::Off {
            self.last_size = size;
        } else {
            self.size = size;
        }
    }

    /// How many minutes the quiet hours still last, or `None` outside of them. `now` is the minute
    /// of the day. Two equal times leave nothing between them.
    pub fn quiet_for(&self, now: u16) -> Option<u16> {
        let (from, to) = (self.quiet_from.0, self.quiet_to.0);
        // Seen from the beginning, midnight does not matter.
        let since = |time: u16| (time + Clock::DAY - from) % Clock::DAY;
        (self.quiet_hours && since(now) < since(to)).then(|| since(to) - since(now))
    }

    /// How many minutes it is until the quiet hours begin or end the next time.
    pub fn quiet_changes_in(&self, now: u16) -> Option<u16> {
        let (from, to) = (self.quiet_from.0, self.quiet_to.0);
        let begins =
            || (self.quiet_hours && from != to).then(|| (from + Clock::DAY - now) % Clock::DAY);
        self.quiet_for(now).or_else(begins)
    }
}

/// Between the island or the menu bar and the banner.
const ROOM_ABOVE: f64 = 8.0;
/// Height, radius of the corners and smallest width. The width comes from the words.
const FULL: (f64, f64, f64) = (50.0, 20.0, 310.0);
const LINE: (f64, f64, f64) = (32.0, 16.0, 96.0);
const SIGN: (f64, f64, f64) = (38.0, 19.0, 38.0);
/// Of one more line of text.
const LINE_HEIGHT: f64 = 15.0;
/// A banner is a remark, not a window: longer words are cut, and sooner on a small display.
const MAX_WIDTH: f64 = 360.0;
const MAX_SHARE: f64 = 0.22;
/// Below this the usual words would not fit any more.
const SMALLEST_MOST: f64 = 310.0;
/// A little above the exact middle, because that is where the eye expects it.
const MIDDLE: f64 = 0.42;
/// The drop at the moment it leaves the island. It is hidden behind the island then.
const DROP: (f64, f64) = (84.0, 25.0);
/// Glass flows together when it is as close as this.
pub const NECK: f64 = 28.0;
/// How far a banner falls, and how far it goes back up when it leaves.
const FALLS: f64 = 30.0;
/// Room for the moment when a movement goes a little too far.
const SWING: f64 = 12.0;

/// What is on the display already.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    pub display: Display,
    /// The resting island, or the thin handle of the other styles.
    pub closed: Rect,
}

/// Where a banner stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub rect: Rect,
    pub radius: f64,
}

impl Stage {
    /// `words` is the width that the content needs, and `lines` how much text there is in it.
    pub fn spot(&self, place: Place, size: Size, words: f64, lines: u32) -> Spot {
        let display = self.display;
        let (height, radius, least) = match size {
            Size::Minimal => LINE,
            Size::Sign => SIGN,
            Size::Full | Size::List | Size::Off => {
                (FULL.0 + f64::from(lines.saturating_sub(1)) * LINE_HEIGHT, FULL.1, FULL.2)
            }
        };
        let most = match size {
            Size::Sign => least,
            _ => MAX_WIDTH.min(display.width * MAX_SHARE).max(SMALLEST_MOST),
        };
        let width = words.ceil().clamp(least, most);
        let y = match place {
            Place::UnderIsland => display.top_inset.max(self.closed.height) + ROOM_ABOVE,
            Place::Middle => ((display.height - height) * MIDDLE).round(),
        };
        Spot { rect: centred(display, y, (width, height)), radius }
    }

    /// The banner before it comes and after it has gone.
    fn gone(&self, animation: Animation, spot: &Spot) -> Frame {
        let still = Frame::still(spot);
        match animation {
            Animation::FromIsland => {
                let y = self.closed.y + self.closed.height - DROP.1 - 2.0;
                Frame { shape: centred(self.display, y, DROP), words: 0.0, neck: NECK, ..still }
            }
            Animation::Drop => Frame {
                shape: Rect { y: (spot.rect.y - FALLS).max(0.0), ..spot.rect },
                opacity: 0.0,
                words: 0.0,
                ..still
            },
            Animation::Fade | Animation::None => Frame { opacity: 0.0, ..still },
        }
    }

    /// From nothing, or from where another movement was interrupted.
    pub fn arrive(&self, animation: Animation, spot: &Spot, now: Option<Frame>) -> Motion {
        let from = now.unwrap_or_else(|| self.gone(animation, spot));
        Motion { from, to: Frame::still(spot), animation, arriving: true }
    }

    pub fn leave(&self, animation: Animation, spot: &Spot, now: Frame) -> Motion {
        Motion { from: now, to: self.gone(animation, spot), animation, arriving: false }
    }
}

fn centred(display: Display, y: f64, (width, height): (f64, f64)) -> Rect {
    Rect { x: (display.width - width) / 2.0, y, width, height }
}

/// How a banner looks at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub shape: Rect,
    /// Of the corners at rest. A shape that is lower than two of them is round.
    radius: f64,
    pub opacity: f64,
    /// How much of the words can be seen.
    pub words: f64,
    /// How far the glass still reaches for the island.
    pub neck: f64,
}

impl Frame {
    pub fn still(spot: &Spot) -> Self {
        Self { shape: spot.rect, radius: spot.radius, opacity: 1.0, words: 1.0, neck: 0.0 }
    }

    /// The same banner while its words are exchanged.
    pub fn without_words(self) -> Self {
        Self { words: 0.0, ..self }
    }

    pub fn radius(&self) -> f64 {
        self.radius.min(self.shape.height / 2.0)
    }
}

/// A way from one frame to another. It can start from any frame, so a movement that is
/// interrupted goes on without a jump.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    from: Frame,
    to: Frame,
    animation: Animation,
    arriving: bool,
}

/// How far each part of a banner has come. They do not move together, because a drop does not.
struct Progress {
    y: f64,
    width: f64,
    height: f64,
    opacity: f64,
    words: f64,
    neck: f64,
}

impl Progress {
    fn all(share: f64) -> Self {
        let [y, width, height, opacity, words, neck] = [share; 6];
        Self { y, width, height, opacity, words, neck }
    }
}

impl Motion {
    /// Hides the words of a banner that stays, so that others can take their place.
    pub fn hush(now: Frame, animation: Animation) -> Self {
        Self { from: now, to: now.without_words(), animation, arriving: false }
    }

    pub fn duration(&self) -> Duration {
        Duration::from_millis(match (self.animation, self.arriving) {
            (Animation::FromIsland, true) => 820,
            (Animation::FromIsland, false) => 440,
            (Animation::Drop, true) => 620,
            (Animation::Drop, false) => 240,
            (Animation::Fade, true) => 260,
            (Animation::Fade, false) => 160,
            (Animation::None, _) => 0,
        })
    }

    /// `time` goes from 0 to 1.
    pub fn at(&self, time: f64) -> Frame {
        let Self { from, to, animation, arriving } = *self;
        if time >= 1.0 {
            return to;
        }
        if time <= 0.0 || animation == Animation::None {
            return from;
        }
        let progress = match (animation, arriving) {
            // First it falls, then it opens, a little too wide, and becomes calm. The words come
            // when there is room for them.
            (Animation::FromIsland, true) => Progress {
                y: spring(time, 8.0, 6.4),
                width: spring(time - 0.09, 8.0, 7.6),
                height: spring(time - 0.04, 8.0, 6.8),
                opacity: 1.0,
                words: part(time, 0.32, 0.84),
                neck: part(time, 0.18, 0.46),
            },
            // The same backwards: it closes, reaches for the island and is gone.
            (Animation::FromIsland, false) => Progress {
                y: part(time, 0.18, 1.0),
                width: part(time, 0.08, 0.85),
                height: part(time, 0.1, 0.9),
                opacity: 1.0,
                words: part(time, 0.0, 0.26),
                neck: part(time, 0.4, 0.75),
            },
            (Animation::Drop, true) => Progress {
                opacity: part(time, 0.0, 0.35),
                words: part(time, 0.08, 0.66),
                ..Progress::all(spring(time, 6.6, 7.8))
            },
            (Animation::Drop, false) => Progress { y: time * time, ..Progress::all(smooth(time)) },
            (Animation::Fade | Animation::None, _) => Progress::all(smooth(time)),
        };
        let mix = |from: f64, to: f64, share: f64| from + (to - from) * share;
        let (a, b) = (from.shape, to.shape);
        let width = mix(a.width, b.width, progress.width);
        Frame {
            shape: Rect {
                // The middle stays in the middle.
                x: b.x + (b.width - width) / 2.0,
                y: mix(a.y, b.y, progress.y),
                width,
                height: mix(a.height, b.height, progress.height),
            },
            radius: to.radius,
            opacity: mix(from.opacity, to.opacity, progress.opacity),
            words: mix(from.words, to.words, progress.words),
            neck: mix(from.neck, to.neck, progress.neck),
        }
    }

    /// The window for a frame of this movement. It keeps its size, so the picture in it does too,
    /// and it never reaches above the display, where another one may be. Above the banner there is
    /// room for the glass that still holds on to the island.
    pub fn window(&self, frame: &Frame) -> Rect {
        let (a, b) = (self.from.shape, self.to.shape);
        let above = if self.animation == Animation::FromIsland { NECK + SWING } else { 0.0 };
        let width = a.width.max(b.width) + 2.0 * SWING;
        Rect {
            x: frame.shape.x + (frame.shape.width - width) / 2.0,
            y: (frame.shape.y - above).max(0.0),
            width,
            height: a.height.max(b.height) + above + SWING,
        }
    }
}

/// From 0 to 1 while `time` goes from `start` to `end`.
fn part(time: f64, start: f64, end: f64) -> f64 {
    smooth((time - start) / (end - start))
}

fn smooth(time: f64) -> f64 {
    let time = time.clamp(0.0, 1.0);
    time * time * (3.0 - 2.0 * time)
}

/// Goes a little too far and settles. Less `damping` for the same `speed` swings more.
fn spring(time: f64, damping: f64, speed: f64) -> f64 {
    let time = time.max(0.0);
    let swing = (speed * time).cos() + damping / speed * (speed * time).sin();
    1.0 - (-damping * time).exp() * swing
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Cutout, ShellStyle, place};

    const PLACES: [Place; 2] = [Place::UnderIsland, Place::Middle];
    const ANIMATIONS: [Animation; 4] =
        [Animation::FromIsland, Animation::Drop, Animation::Fade, Animation::None];

    fn stages() -> Vec<Stage> {
        let mut stages = Vec::new();
        let camera = Cutout { width: 180.0, height: 38.0 };
        for (width, height) in [(341.0, 256.0), (1024.0, 768.0), (1470.0, 956.0), (3440.0, 1440.0)]
        {
            for (cutout, top_inset) in [(None, 0.0), (None, 24.0), (Some(camera), 38.0)] {
                for style in ShellStyle::ALL {
                    let display = Display { width, height, cutout, top_inset };
                    stages.push(Stage { display, closed: place(style, display, 0.0).closed });
                }
            }
        }
        stages
    }

    fn spots() -> impl Iterator<Item = (Stage, Place, Spot)> {
        stages().into_iter().flat_map(|stage| {
            PLACES.into_iter().flat_map(move |place| {
                [
                    (Size::Full, 280.0, 1),
                    (Size::Full, 9000.0, 4),
                    (Size::Minimal, 90.0, 1),
                    (Size::Sign, 90.0, 1),
                ]
                .map(|(size, line, lines)| (stage, place, stage.spot(place, size, line, lines)))
            })
        })
    }

    #[test]
    fn quiet_hours_go_over_midnight() {
        let hours = |from: u16, to: u16| Notices {
            quiet_hours: true,
            quiet_from: Clock(from * 60),
            quiet_to: Clock(to * 60),
            ..Notices::default()
        };
        let night = hours(23, 8);
        let left = [22 * 60 + 59, 23 * 60, 0, 7 * 60 + 59, 8 * 60].map(|now| night.quiet_for(now));
        assert_eq!(left, [None, Some(540), Some(480), Some(1), None]);
        let noon = hours(12, 14);
        assert_eq!(
            [11, 12, 13, 14].map(|hour| noon.quiet_for(hour * 60)),
            [None, Some(120), Some(60), None]
        );
        assert_eq!(hours(8, 8).quiet_for(8 * 60), None);
        assert_eq!(Notices { quiet_hours: false, ..night }.quiet_for(0), None);
        // The next moment to look again: the begin of the hours or their end.
        let next = [22 * 60 + 59, 23 * 60, 0, 8 * 60].map(|now| night.quiet_changes_in(now));
        assert_eq!(next, [Some(1), Some(540), Some(480), Some(15 * 60)]);
        assert_eq!(hours(8, 8).quiet_changes_in(8 * 60), None);
        assert_eq!(Notices { quiet_hours: false, ..night }.quiet_changes_in(0), None);
    }

    #[test]
    fn a_time_of_the_day_is_written_like_one() {
        let clock = |text: &str| Clock::try_from(text.to_owned());
        assert_eq!(clock("23:05"), Ok(Clock(23 * 60 + 5)));
        assert_eq!(String::from(Clock(8 * 60 + 5)), "08:05");
        for wrong in ["24:00", "8", "12:60", "", "-1:00"] {
            assert!(clock(wrong).is_err(), "{wrong}");
        }
        assert_eq!((Clock::new(1439), Clock::new(1440)), (Some(Clock(1439)), None));
    }

    #[test]
    fn a_banner_is_centred_and_on_the_display() {
        for (Stage { display, .. }, _, Spot { rect, radius }) in spots() {
            assert!((rect.x + rect.width / 2.0 - display.width / 2.0).abs() < 0.001, "{rect:?}");
            assert!(rect.x >= 0.0 && rect.y >= 0.0, "{display:?} {rect:?}");
            assert!(rect.y + rect.height <= display.height, "{display:?} {rect:?}");
            assert!(radius <= rect.height / 2.0);
        }
    }

    #[test]
    fn a_banner_is_small() {
        for (Stage { display, .. }, _, Spot { rect, .. }) in spots() {
            // Fifty and three more lines of text.
            assert!(rect.width <= 360.0 && rect.height <= 95.0, "{rect:?}");
            let share = rect.width / display.width;
            assert!(share <= 0.22 || rect.width <= 310.0, "{display:?} {rect:?}");
        }
    }

    #[test]
    fn a_banner_covers_neither_the_menu_bar_nor_the_island() {
        for (stage, _, spot) in spots() {
            assert!(spot.rect.y > stage.display.top_inset, "{stage:?} {spot:?}");
            assert!(spot.rect.y > stage.closed.height, "{stage:?} {spot:?}");
        }
    }

    #[test]
    fn every_movement_ends_exactly_where_it_should() {
        for (stage, _, spot) in spots() {
            for animation in ANIMATIONS {
                let arrive = stage.arrive(animation, &spot, None);
                assert_eq!(arrive.at(1.0), Frame::still(&spot));
                let leave = stage.leave(animation, &spot, arrive.at(1.0));
                assert_eq!(leave.at(0.0), Frame::still(&spot));
                assert_eq!(leave.at(1.0), arrive.at(0.0), "it goes back to where it came from");
                // Close to the end nothing jumps any more.
                if animation != Animation::None {
                    let (almost, end) = (arrive.at(0.999).shape, spot.rect);
                    assert!((almost.width - end.width).abs() < 0.6, "{animation:?} {almost:?}");
                    assert!((almost.y - end.y).abs() < 0.6, "{animation:?} {almost:?}");
                }
            }
        }
    }

    #[test]
    fn the_drop_begins_behind_the_island() {
        for (stage, _, spot) in spots() {
            let first = stage.arrive(Animation::FromIsland, &spot, None).at(0.0);
            let bottom = first.shape.y + first.shape.height;
            assert!(bottom <= stage.closed.height, "{stage:?} {first:?}");
            assert_eq!((first.words, first.radius()), (0.0, DROP.1 / 2.0));
        }
    }

    #[test]
    fn the_glass_lets_go_of_the_island_before_the_words_can_be_read() {
        let stage = stages()[20];
        let spot = stage.spot(Place::UnderIsland, Size::Full, 280.0, 1);
        let arrive = stage.arrive(Animation::FromIsland, &spot, None);
        for step in 0..=100 {
            let frame = arrive.at(f64::from(step) / 100.0);
            assert!(frame.neck == 0.0 || frame.words < 0.3, "{frame:?}");
        }
    }

    #[test]
    fn the_window_holds_every_frame_and_stays_on_the_display() {
        for (stage, _, spot) in spots() {
            for animation in ANIMATIONS {
                let arrive = stage.arrive(animation, &spot, None);
                let leave = stage.leave(animation, &spot, Frame::still(&spot));
                for motion in [arrive, leave] {
                    let size = motion.window(&motion.at(0.0));
                    for step in 0..=60 {
                        let frame = motion.at(f64::from(step) / 60.0);
                        let (shape, window) = (frame.shape, motion.window(&frame));
                        assert_eq!((window.width, window.height), (size.width, size.height));
                        assert!(window.y >= 0.0, "it would be seen on the display above");
                        assert!(shape.x >= window.x - 0.001, "{animation:?} {frame:?}");
                        let bottom = window.y + window.height;
                        assert!(shape.y + shape.height <= bottom + 0.001, "{animation:?}");
                        assert!((0.0..=1.0).contains(&frame.words), "{frame:?}");
                        assert!((0.0..=1.0).contains(&frame.opacity), "{frame:?}");
                        assert!((0.0..=NECK).contains(&frame.neck), "{frame:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn an_interrupted_movement_goes_on_without_a_jump() {
        let stage = stages()[20];
        let spot = stage.spot(Place::UnderIsland, Size::Full, 280.0, 1);
        for animation in ANIMATIONS {
            let half = stage.arrive(animation, &spot, None).at(0.4);
            assert_eq!(stage.leave(animation, &spot, half).at(0.0), half);
            assert_eq!(stage.arrive(animation, &spot, Some(half)).at(0.0), half);
        }
    }

    #[test]
    fn it_settles_softly() {
        let highest = |damping, speed| {
            (0..=100)
                .map(|step| spring(f64::from(step) / 100.0, damping, speed))
                .fold(0.0, f64::max)
        };
        assert!((1.02..1.05).contains(&highest(8.0, 7.6)), "the width: {}", highest(8.0, 7.6));
        assert!((1.05..1.1).contains(&highest(6.6, 7.8)), "the fall: {}", highest(6.6, 7.8));
    }

    #[test]
    fn other_words_come_without_moving_the_banner() {
        let stage = stages()[0];
        let still = Frame::still(&stage.spot(Place::Middle, Size::Full, 280.0, 1));
        let hush = Motion::hush(still, Animation::Fade);
        assert_eq!(hush.at(0.5).shape, still.shape);
        assert_eq!((hush.at(1.0).words, hush.at(1.0).opacity), (0.0, 1.0));
    }
}
