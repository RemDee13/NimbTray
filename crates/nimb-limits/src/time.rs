//! Reads the one time format that the tools use, so no date library is needed.

use std::time::{Duration, SystemTime};

/// Parses times such as `2026-12-23T12:04:28.809Z` and `2026-12-23T19:04:28+07:00`.
///
/// Returns `None` for 1970 as well. Tools send it for a limit that was never used.
pub fn parse(text: &str) -> Option<SystemTime> {
    let (date, rest) = text.split_once(['T', 't', ' '])?;
    let mut date = date.splitn(3, '-').map(number);
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    if !(1971..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let zone = rest.find(['Z', 'z', '+', '-'])?;
    let (clock, zone) = rest.split_at(zone);
    let mut clock = clock.split('.').next()?.splitn(3, ':').map(number);
    let (hour, minute) = (clock.next()??, clock.next()??);
    let second = clock.next().unwrap_or(Some(0))?;
    let offset = if zone.eq_ignore_ascii_case("z") {
        0
    } else {
        let (hours, minutes) = zone[1..].split_once(':')?;
        let minutes = number(hours)? * 60 + number(minutes)?;
        if zone.starts_with('-') { -minutes } else { minutes }
    };

    let seconds =
        days_since_1970(year, month, day) * 86_400 + (hour * 60 + minute - offset) * 60 + second;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds.try_into().ok()?))
}

/// Seconds since 1970. Zero means that the tool has no reset time.
pub fn from_seconds(seconds: i64) -> Option<SystemTime> {
    let seconds = u64::try_from(seconds).ok().filter(|seconds| *seconds > 0)?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

fn number(text: &str) -> Option<i64> {
    let digits = (1..=4).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
    if digits { text.parse().ok() } else { None }
}

/// Days of the Gregorian calendar. Years are counted from March, which puts the leap day last.
fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let year = if month > 2 { year } else { year - 1 };
    let month = (month + 9) % 12;
    let leap_days = year / 4 - year / 100 + year / 400;
    year * 365 + leap_days + (month * 306 + 5) / 10 + day - 1 - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(text: &str) -> Option<u64> {
        parse(text)?.duration_since(SystemTime::UNIX_EPOCH).ok().map(|time| time.as_secs())
    }

    #[test]
    fn known_moments() {
        assert_eq!(seconds("2001-09-09T01:46:40Z"), Some(1_000_000_000));
        assert_eq!(seconds("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(seconds("2024-03-01T00:00:00.000Z"), Some(1_709_251_200));
        assert_eq!(seconds("2026-12-31T23:59:59.999Z"), Some(1_798_761_599));
        assert_eq!(seconds("2001-09-09T08:46:40+07:00"), Some(1_000_000_000));
        assert_eq!(seconds("2001-09-08T20:16:40-05:30"), Some(1_000_000_000));
    }

    #[test]
    fn nonsense_is_refused() {
        for text in [
            "",
            "soon",
            "1970-01-01T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-12-26",
            "2026-12-26T10:00:00",
            "2026-12-26Tten:00:00Z",
            "2026-12-26T10:00:00+0700",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
        assert_eq!(from_seconds(0), None);
        assert_eq!(from_seconds(-5), None);
    }
}
