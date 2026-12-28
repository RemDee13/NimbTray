//! The cleaning mode: whatever is pressed reaches nobody else, and the displays are dark until
//! something is pressed. When it wakes, when it is dark again and what ends it.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// So many presses of the space bar in a row end it.
pub const SPACES: u8 = 5;
/// Long enough to read how it ends, before it is dark for the first time.
const HINT: Duration = Duration::from_secs(2);
/// The next press of the space bar comes this soon, or the row begins again. A cloth is slower.
const ROW: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Cleaning {
    /// Otherwise the desktop stays in sight behind the card.
    pub dark: bool,
    /// Seconds without a press until it is dark again.
    pub dark_again: u32,
    /// Minutes until it ends by itself, because the space bar may be broken. 0 means never.
    pub end_after: u32,
}

impl Default for Cleaning {
    fn default() -> Self {
        Self { dark: true, dark_again: 5, end_after: 10 }
    }
}

impl Cleaning {
    pub const LONGEST_LIGHT: u32 = 60;
    pub const LONGEST: u32 = 180;

    fn light(&self) -> Duration {
        Duration::from_secs(self.dark_again.clamp(1, Self::LONGEST_LIGHT).into())
    }

    fn length(&self) -> Option<Duration> {
        let minutes = self.end_after.min(Self::LONGEST);
        (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// It has just begun and shows how it ends.
    Hint,
    Dark,
    /// Somebody has pressed something, so the desktop is in sight.
    Awake,
    Over,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Space,
    /// Any other key or button.
    Other,
    /// Something is still down.
    Held,
}

/// One cleaning. All times are measured from its beginning.
#[derive(Debug, Clone)]
pub struct Session {
    rules: Cleaning,
    stage: Stage,
    pressed: Duration,
    spaces: u8,
}

impl Session {
    pub fn new(rules: Cleaning) -> Self {
        let stage = if rules.dark { Stage::Hint } else { Stage::Awake };
        Self { rules, stage, pressed: Duration::ZERO, spaces: 0 }
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// How many of [`SPACES`] there are.
    pub fn spaces(&self) -> u8 {
        self.spaces
    }

    pub fn press(&mut self, press: Press, now: Duration) {
        self.look(now);
        if self.stage == Stage::Over {
            return;
        }
        self.stage = Stage::Awake;
        self.pressed = now;
        match press {
            Press::Space => self.spaces += 1,
            Press::Other => self.spaces = 0,
            Press::Held => {}
        }
        if self.spaces >= SPACES {
            self.stage = Stage::Over;
        }
    }

    /// Time has passed.
    pub fn look(&mut self, now: Duration) {
        if self.spaces > 0 && self.stage != Stage::Over && now > self.pressed + ROW {
            self.spaces = 0;
        }
        if self.rules.length().is_some_and(|length| now >= length) {
            self.stage = Stage::Over;
        } else if self.darkens().is_some_and(|moment| now >= moment) {
            self.stage = Stage::Dark;
        }
    }

    fn darkens(&self) -> Option<Duration> {
        match self.stage {
            Stage::Hint => Some(HINT),
            Stage::Awake if self.rules.dark => Some(self.pressed + self.rules.light()),
            _ => None,
        }
    }

    /// When to call [`Self::look`] if nobody presses anything before.
    pub fn next(&self) -> Option<Duration> {
        if self.stage == Stage::Over {
            return None;
        }
        // One millisecond later than the last moment that still counts.
        let row = (self.spaces > 0).then(|| self.pressed + ROW + Duration::from_millis(1));
        [row, self.darkens(), self.rules.length()].into_iter().flatten().min()
    }
}

/// What is down, so that nothing stays down for a program that has seen only the press. Its release
/// goes to whoever got the press.
#[derive(Debug, Default)]
pub struct Downs {
    before: Vec<u32>,
    ours: Vec<u32>,
}

impl Downs {
    /// With the keys that are down when the mode begins.
    pub fn new(before: Vec<u32>) -> Self {
        Self { before, ours: Vec::new() }
    }

    /// What this press means. The system repeats a key that is held, and one that is held since
    /// before the mode, as those of a shortcut, means nothing.
    pub fn press(&mut self, key: u32, press: Press) -> Option<Press> {
        if self.before.contains(&key) {
            return None;
        }
        if self.ours.contains(&key) {
            return Some(Press::Held);
        }
        self.ours.push(key);
        Some(press)
    }

    pub fn is_down(&self, key: u32) -> bool {
        self.before.contains(&key) || self.ours.contains(&key)
    }

    /// Nobody else has seen the press of something that is still down.
    pub fn is_touched(&self) -> bool {
        !self.ours.is_empty()
    }

    /// Returns whether the press was taken, so the release is taken as well.
    pub fn release(&mut self, key: u32) -> bool {
        self.before.retain(|known| *known != key);
        let known = self.ours.len();
        self.ours.retain(|known| *known != key);
        self.ours.len() < known
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    fn dark() -> Session {
        let mut session = Session::new(Cleaning::default());
        session.look(at(2000));
        session
    }

    #[test]
    fn it_shows_the_way_out_before_it_is_dark() {
        let mut session = Session::new(Cleaning::default());
        assert_eq!((session.stage(), session.next()), (Stage::Hint, Some(at(2000))));
        session.look(at(1999));
        assert_eq!(session.stage(), Stage::Hint);
        session.look(at(2000));
        assert_eq!((session.stage(), session.next()), (Stage::Dark, Some(at(600_000))));
    }

    #[test]
    fn any_press_brings_the_light_and_silence_takes_it() {
        for press in [Press::Space, Press::Other, Press::Held] {
            let mut session = dark();
            session.press(press, at(9000));
            assert_eq!(session.stage(), Stage::Awake, "{press:?}");
            session.press(press, at(12_000));
            session.look(at(16_999));
            assert_eq!(session.stage(), Stage::Awake, "{press:?} was later");
            session.look(at(17_000));
            assert_eq!(session.stage(), Stage::Dark, "{press:?}");
        }
    }

    #[test]
    fn five_spaces_in_a_row_end_it_from_the_dark() {
        let mut session = dark();
        for count in 1..=5 {
            assert_ne!(session.stage(), Stage::Over);
            session.press(Press::Space, at(5000 + u64::from(count) * 900));
            assert_eq!(session.spaces(), count);
        }
        assert_eq!((session.stage(), session.next()), (Stage::Over, None));
        session.press(Press::Other, at(10_000));
        assert_eq!((session.stage(), session.spaces()), (Stage::Over, 5), "it stays over");
    }

    #[test]
    fn a_cloth_does_not_end_it() {
        let mut session = dark();
        for press in 0..40 {
            let press_of = if press % 5 == 4 { Press::Other } else { Press::Space };
            session.press(press_of, at(3000 + press * 100));
            assert_eq!(session.stage(), Stage::Awake);
        }
        // The space bar alone, but slowly.
        for press in 0..20 {
            session.press(Press::Space, at(20_000 + press * 1100));
            assert_eq!((session.stage(), session.spaces()), (Stage::Awake, 1));
        }
        // And held down.
        for press in 0..50 {
            session.press(Press::Held, at(50_000 + press * 40));
            assert_eq!((session.stage(), session.spaces()), (Stage::Awake, 0));
        }
    }

    #[test]
    fn the_marks_go_out_after_a_pause() {
        let mut session = dark();
        session.press(Press::Space, at(3000));
        assert_eq!(session.next(), Some(at(4001)));
        session.look(at(4000));
        assert_eq!(session.spaces(), 1);
        session.look(at(4001));
        assert_eq!((session.spaces(), session.stage()), (0, Stage::Awake));
        assert_eq!(session.next(), Some(at(8000)), "then it is dark");
    }

    #[test]
    fn it_ends_by_itself() {
        let mut session = dark();
        session.press(Press::Other, at(599_000));
        assert_eq!(session.next(), Some(at(600_000)));
        session.look(at(600_000));
        assert_eq!(session.stage(), Stage::Over);

        let endless = Cleaning { end_after: 0, ..Cleaning::default() };
        let mut session = Session::new(endless);
        session.look(at(100_000_000));
        assert_eq!((session.stage(), session.next()), (Stage::Dark, None));
    }

    #[test]
    fn without_the_dark_the_card_stays() {
        let mut session = Session::new(Cleaning { dark: false, ..Cleaning::default() });
        assert_eq!((session.stage(), session.next()), (Stage::Awake, Some(at(600_000))));
        session.look(at(300_000));
        assert_eq!(session.stage(), Stage::Awake);
    }

    #[test]
    fn numbers_from_a_file_stay_sensible() {
        let odd = Cleaning { dark: true, dark_again: 0, end_after: u32::MAX };
        assert_eq!(odd.light(), at(1000));
        assert_eq!(odd.length(), Some(Duration::from_secs(180 * 60)));
    }

    #[test]
    fn a_release_goes_where_the_press_went() {
        let mut downs = Downs::new(vec![59]);
        assert_eq!(downs.press(59, Press::Other), None, "it is held since before");
        assert!(downs.is_down(59));
        assert!(!downs.release(59), "the program has seen it go down");
        assert_eq!(downs.press(59, Press::Space), Some(Press::Space), "now it is ours");
        assert_eq!(downs.press(59, Press::Space), Some(Press::Held));
        assert!(downs.is_down(59) && downs.is_touched());
        assert!(downs.release(59) && !downs.is_down(59) && !downs.is_touched());
        assert!(!downs.release(59) && !downs.release(7), "nobody has seen this one");
    }
}
