//! Looking at pictures and videos: when it may go on, what counts as the same picture, and what is
//! never written down.

use std::time::Duration;

use super::When;

/// What the computer and its user do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    /// Since the last key or movement. `None` where nobody can tell.
    pub untouched: Option<Duration>,
    pub display_off: bool,
    pub charges: bool,
    pub hot: bool,
}

impl When {
    /// Whether it may begin. `pressed` when the user has asked for it now.
    pub fn may_begin(self, now: Now, away: Duration, pressed: bool) -> bool {
        self.waits_for(now, away, pressed).is_some_and(|wait| wait.is_zero())
    }

    /// How long it takes until it may begin, if nothing changes. `None` when something has to
    /// change first.
    pub fn waits_for(self, now: Now, away: Duration, pressed: bool) -> Option<Duration> {
        if now.hot {
            return None;
        }
        if pressed || self == Self::AtOnce {
            return Some(Duration::ZERO);
        }
        if self == Self::AwayOnCharger && !now.charges {
            return None;
        }
        if now.display_off {
            return Some(Duration::ZERO);
        }
        Some(away.saturating_sub(now.untouched.unwrap_or(Duration::ZERO)))
    }

    /// Whether it may go on after it has begun `ago`.
    pub fn may_go_on(self, now: Now, ago: Duration, pressed: bool) -> bool {
        if now.hot {
            return false;
        }
        if pressed || self == Self::AtOnce {
            return true;
        }
        // Somebody is back, if there was a key after the beginning.
        let is_back = !now.display_off && now.untouched.is_some_and(|untouched| untouched < ago);
        !is_back && (self == Self::Away || now.charges)
    }
}

/// So many points of light stand for a picture of a video.
pub const SIDE: usize = 16;
/// The mean difference of two of them, of 255. Noise and a clock in a corner stay below it.
const SAME: u32 = 3;
/// One of so many parts may be quite another one, such as a new line under a film.
const PARTS: usize = 4;
const SAME_PART: u32 = 10;

/// Whether two pictures of a video show the same. Both have [`SIDE`] times [`SIDE`] points.
pub fn is_same(one: &[u8], other: &[u8]) -> bool {
    if one.len() != SIDE * SIDE || other.len() != one.len() {
        return false;
    }
    let mut parts = [0_u32; PARTS * PARTS];
    for (index, (one, other)) in one.iter().zip(other).enumerate() {
        let (x, y) = (index % SIDE, index / SIDE);
        parts[y * PARTS / SIDE * PARTS + x * PARTS / SIDE] += u32::from(one.abs_diff(*other));
    }
    let points = (SIDE * SIDE) as u32;
    let in_part = points / parts.len() as u32;
    parts.iter().sum::<u32>() <= SAME * points
        && parts.iter().all(|part| *part <= SAME_PART * in_part)
}

/// A moment of a video as a clock shows it, such as `12:34` or `1:02:03`.
pub fn clock(seconds: u32) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// The lines of a picture that may be written down. Cards and keys may not.
pub fn without_secrets<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let lines = lines.into_iter().map(str::trim).filter(|line| !line.is_empty());
    lines.filter(|line| !is_secret(line)).collect::<Vec<_>>().join("\n")
}

fn is_secret(line: &str) -> bool {
    line.contains("PRIVATE KEY") || has_card(line) || line.split_whitespace().any(is_key)
}

/// The number of a bank card has a digit that checks the others.
fn has_card(line: &str) -> bool {
    let mut digits = Vec::new();
    let mut runs = Vec::new();
    for letter in line.chars().chain(['x']) {
        match letter.to_digit(10) {
            Some(digit) => digits.push(digit),
            None if matches!(letter, ' ' | '-' | '\u{a0}') => {}
            None => runs.push(std::mem::take(&mut digits)),
        }
    }
    let is_card = |digits: &[u32]| {
        let sum: u32 = digits
            .iter()
            .rev()
            .enumerate()
            .map(|(place, digit)| match (place % 2, digit * 2) {
                (0, _) => *digit,
                (_, double) if double > 9 => double - 9,
                (_, double) => double,
            })
            .sum();
        sum % 10 == 0 && digits.iter().any(|digit| *digit != digits[0])
    };
    // A date or a price can stand in front of it.
    runs.iter().any(|run| run.windows(16).any(is_card) || (run.len() == 15 && is_card(run)))
}

/// Long, without a space, and with small letters, capital ones and digits all mixed.
fn is_key(word: &str) -> bool {
    const LEAST: usize = 20;
    if word.len() < LEAST || word.contains("://") || word.contains('@') {
        return false;
    }
    // The names of files and paths have words in them.
    let parts = word.split(['/', '\\', '.', '_', '-']);
    let longest = parts.max_by_key(|part| part.len()).unwrap_or_default();
    let has = |kind: fn(&char) -> bool| longest.chars().any(|letter| kind(&letter));
    longest.len() >= LEAST
        && longest.is_ascii()
        && has(char::is_ascii_digit)
        && has(char::is_ascii_alphabetic)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AWAY: Duration = Duration::from_secs(300);

    fn now(untouched: u64, charges: bool) -> Now {
        let untouched = Some(Duration::from_secs(untouched));
        Now { untouched, display_off: false, charges, hot: false }
    }

    #[test]
    fn a_moment_is_shown_as_a_clock_does_it() {
        assert_eq!([68, 754, 3723].map(clock), ["01:08", "12:34", "1:02:03"]);
    }

    #[test]
    fn it_begins_when_nobody_is_there() {
        let when = When::AwayOnCharger;
        assert_eq!(when.waits_for(now(100, true), AWAY, false), Some(Duration::from_secs(200)));
        assert!(when.may_begin(now(300, true), AWAY, false));
        assert_eq!(when.waits_for(now(900, false), AWAY, false), None, "it waits for a charger");
        assert!(When::Away.may_begin(now(300, false), AWAY, false));
        let dark = Now { display_off: true, ..now(0, true) };
        assert!(when.may_begin(dark, AWAY, false));
        assert!(When::AtOnce.may_begin(now(0, false), AWAY, false));
        // The user has asked for it, but nobody cooks the computer.
        assert!(when.may_begin(now(0, false), AWAY, true));
        assert!(!when.may_begin(Now { hot: true, ..now(900, true) }, AWAY, true));
    }

    #[test]
    fn it_ends_when_somebody_is_back() {
        let when = When::AwayOnCharger;
        let begun = Duration::from_secs(60);
        assert!(when.may_go_on(now(400, true), begun, false));
        assert!(!when.may_go_on(now(2, true), begun, false), "a key");
        assert!(!when.may_go_on(now(400, false), begun, false), "the charger is gone");
        assert!(when.may_go_on(now(2, false), begun, true), "the user wants it now");
        assert!(When::AtOnce.may_go_on(now(2, false), begun, false));
        assert!(!When::AtOnce.may_go_on(Now { hot: true, ..now(2, true) }, begun, true));
    }

    #[test]
    fn the_same_picture_is_known() {
        let still = [120_u8; SIDE * SIDE];
        let mut noise = still;
        noise.iter_mut().step_by(3).for_each(|point| *point += 4);
        assert!(is_same(&still, &noise));
        assert!(!is_same(&still, &[160; SIDE * SIDE]));
        // A line of text at the lower edge.
        let mut line = still;
        line[SIDE * 13 + 1..SIDE * 13 + 8].fill(255);
        assert!(!is_same(&still, &line));
        assert!(!is_same(&still, &[]));
    }

    #[test]
    fn cards_and_keys_are_not_written_down() {
        let kept = |line: &str| !without_secrets([line]).is_empty();
        // Made up, with a digit that fits.
        for secret in [
            "4111 1111 1111 1111",
            "Карта: 5500-0000-0000-0004 до 12/29",
            "3782 822463 10005",
            "sk1A9f8Qe7Rt6Yu5Io4Pa3Sd",
            "-----BEGIN PRIVATE KEY-----",
        ] {
            assert!(!kept(secret), "{secret}");
        }
        for line in [
            "Договор аренды от 14 марта 2026",
            "+7 916 123-45-67",
            "Заказ 1234 5678 9012 3456",
            "https://example.com/a1b2c3d4e5f6a7b8c9d0e1f2",
            "Donaudampfschifffahrtsgesellschaft",
            "0000 0000 0000 0000",
        ] {
            assert!(kept(line), "{line}");
        }
        assert_eq!(without_secrets(["Меню", " ", "4111111111111111", "Чай"]), "Меню\nЧай");
    }
}
