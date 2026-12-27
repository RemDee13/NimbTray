//! Days of the calendar and moments of a clock on the wall, without any time zone.

pub const DAY: i64 = 24 * 60 * 60;
/// Minutes of a day.
pub const MINUTES: u32 = 24 * 60;

/// A day of the Gregorian calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    /// From 1 to 12.
    pub month: u32,
    /// From 1.
    pub day: u32,
}

impl Date {
    /// `None` if there is no such day.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        let known = (1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day);
        known.then_some(Self { year, month, day })
    }

    /// Days since 1 January 1970. The year begins in March here, so that a leap day is its end.
    pub fn days(self) -> i64 {
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let year = year.rem_euclid(400);
        let month = (i64::from(self.month) + 9) % 12;
        let day = (153 * month + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468
    }

    pub fn from_days(days: i64) -> Self {
        let days = days + 719_468;
        let era = days.div_euclid(146_097);
        let rest = days.rem_euclid(146_097);
        let year = (rest - rest / 1_460 + rest / 36_524 - rest / 146_096) / 365;
        let rest = rest - (365 * year + year / 4 - year / 100);
        let month = (5 * rest + 2) / 153;
        let day = rest - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        let year = year + era * 400 + i64::from(month <= 2);
        // Far beyond every year that a clock can show.
        Self { year: year.clamp(-9_999, 9_999) as i32, month: month as u32, day: day as u32 }
    }

    /// 0 is Sunday, as in the rules of the time zones.
    pub fn weekday(self) -> u32 {
        (self.days() + 4).rem_euclid(7) as u32
    }

    #[must_use]
    pub fn plus(self, days: i64) -> Self {
        Self::from_days(self.days() + days)
    }
}

pub fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// What a clock and a calendar on the wall show, to the minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Wall {
    pub date: Date,
    /// Of the day, less than [`MINUTES`].
    pub minute: u32,
}

impl Wall {
    /// Seconds since 1970, as if the wall were in Greenwich.
    pub fn seconds(self) -> i64 {
        self.date.days() * DAY + i64::from(self.minute) * 60
    }

    pub fn from_seconds(seconds: i64) -> Self {
        let minute = seconds.rem_euclid(DAY) / 60;
        Self { date: Date::from_days(seconds.div_euclid(DAY)), minute: minute as u32 }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn days_come_back_as_the_same_date() {
        for (year, month, day, days, weekday) in [
            (1970, 1, 1, 0, 4),
            (1969, 12, 31, -1, 3),
            (2000, 2, 29, 11_016, 2),
            (2024, 2, 29, 19_782, 4),
            (2026, 12, 28, 20_815, 1),
            (2100, 3, 1, 47_541, 1),
        ] {
            let date = Date::new(year, month, day).unwrap();
            assert_eq!((date.days(), date.weekday()), (days, weekday), "{date:?}");
            assert_eq!(Date::from_days(days), date);
        }
        for days in (-200_000..200_000).step_by(17) {
            assert_eq!(Date::from_days(days).days(), days);
        }
    }

    #[test]
    fn a_day_that_does_not_exist_is_refused() {
        for (year, month, day) in
            [(2026, 2, 29), (2100, 2, 29), (2026, 4, 31), (2026, 13, 1), (2026, 0, 1), (2026, 1, 0)]
        {
            assert_eq!(Date::new(year, month, day), None, "{year}-{month}-{day}");
        }
        assert!(Date::new(2028, 2, 29).is_some());
    }

    #[test]
    fn a_wall_keeps_the_minute() {
        let wall = Wall { date: Date::new(1969, 12, 31).unwrap(), minute: 23 * 60 + 59 };
        assert_eq!(wall.seconds(), -60);
        assert_eq!(Wall::from_seconds(-60), wall);
        assert_eq!(Wall::from_seconds(-1), wall, "the seconds are cut");
    }
}
