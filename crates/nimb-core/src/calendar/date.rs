//! Days and minutes on the clock on the wall.
//!
//! The moments of the system are turned into these once, where they come in. Everything after that
//! counts in days and minutes and needs no time zone.

use std::fmt;

/// Seconds to add to a moment, in seconds since 1970, to get what the clock on the wall shows.
pub type Offset = fn(i64) -> i64;

const DAY: i64 = 24 * 60;

/// A day of the calendar, counted from 1 January 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(i32);

impl Date {
    /// Years with four digits. Nobody plans anything for the others.
    const FIRST: i32 = -719_162;
    const LAST: i32 = 2_932_896;

    /// `None` if the month has no such day.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        let known = (1..=9999).contains(&year) && (1..=12).contains(&month);
        if !known || day == 0 || day > days_in(year, month) {
            return None;
        }
        // Years are counted from March, which puts the leap day last.
        let years = i64::from(year) - i64::from(month <= 2);
        let (era, year_of_era) = (years.div_euclid(400), years.rem_euclid(400));
        let months = (i64::from(month) + 9) % 12;
        let day_of_year = (153 * months + 2) / 5 + i64::from(day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        i32::try_from(era * 146_097 + day_of_era - 719_468).ok().map(Self)
    }

    /// Year, month and day.
    pub fn parts(self) -> (i32, u8, u8) {
        let days = i64::from(self.0) + 719_468;
        let (era, day_of_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        (year as i32, month as u8, day as u8)
    }

    pub fn year(self) -> i32 {
        self.parts().0
    }

    pub fn month(self) -> u8 {
        self.parts().1
    }

    pub fn day(self) -> u8 {
        self.parts().2
    }

    /// 0 is Monday.
    pub fn weekday(self) -> u8 {
        // The first of January 1970 was a Thursday.
        (i64::from(self.0) + 3).rem_euclid(7) as u8
    }

    /// Since 1970.
    pub fn days(self) -> i32 {
        self.0
    }

    /// The nearest day that there is, if this one is too far away.
    pub fn from_days(days: i64) -> Self {
        let days = days.clamp(Self::FIRST.into(), Self::LAST.into());
        Self(i32::try_from(days).unwrap_or(0))
    }

    pub fn plus(self, days: i64) -> Self {
        Self::from_days(i64::from(self.0).saturating_add(days))
    }

    /// The same day of another month, or its last one if it is shorter.
    pub fn plus_months(self, months: i64) -> Self {
        let (year, month, day) = self.parts();
        let count = (i64::from(year) * 12 + i64::from(month) - 1).saturating_add(months);
        let count = count.clamp(12, 9999 * 12 + 11);
        let (year, month) = (count.div_euclid(12) as i32, count.rem_euclid(12) as u8 + 1);
        Self::new(year, month, day.min(days_in(year, month))).unwrap_or(self)
    }

    pub fn first_of_month(self) -> Self {
        self.plus(1 - i64::from(self.day()))
    }

    /// As `2026-12-28`, or as `20261228`.
    pub fn parse(text: &str) -> Option<Self> {
        let digits: String = text.chars().filter(|letter| *letter != '-').collect();
        if digits.len() != 8 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let year = digits.get(..4)?.parse().ok()?;
        Self::new(year, digits.get(4..6)?.parse().ok()?, digits.get(6..)?.parse().ok()?)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let (year, month, day) = self.parts();
        write!(formatter, "{year:04}-{month:02}-{day:02}")
    }
}

pub fn days_in(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A minute of a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment {
    pub date: Date,
    pub minute: u16,
}

impl Moment {
    /// Minutes beyond the day belong to the next one.
    pub fn new(date: Date, minute: u16) -> Self {
        Self { date, minute: 0 }.plus(minute.into())
    }

    pub fn plus(self, minutes: i64) -> Self {
        let count = self.count().saturating_add(minutes);
        let date = Date::from_days(count.div_euclid(DAY));
        Self { date, minute: count.rem_euclid(DAY) as u16 }
    }

    /// How many minutes later this one is.
    pub fn since(self, earlier: Self) -> i64 {
        self.count() - earlier.count()
    }

    /// Minutes since 1970 on this clock.
    fn count(self) -> i64 {
        i64::from(self.date.0) * DAY + i64::from(self.minute)
    }

    /// What the clock shows at a moment of the system.
    pub fn at(seconds: i64, offset: impl Fn(i64) -> i64) -> Self {
        let minutes = seconds.saturating_add(offset(seconds)).div_euclid(60);
        Self { date: Date::from_days(minutes.div_euclid(DAY)), minute: 0 }
            .plus(minutes.rem_euclid(DAY))
    }

    /// Seconds since 1970. An hour that comes twice in autumn means the first one, and an hour
    /// that does not exist in spring means the one after it.
    pub fn seconds(self, offset: impl Fn(i64) -> i64) -> i64 {
        let wall = self.count() * 60;
        // The clock changes at most once in these two days.
        let (before, after) = (offset(wall - DAY * 60), offset(wall + DAY * 60));
        let fits = [before, after].into_iter().find(|zone| offset(wall - zone) == *zone);
        wall - fits.unwrap_or(before)
    }

    /// The clock on its own.
    pub fn clock(self) -> String {
        clock(self.minute)
    }
}

/// As `09:30`.
pub fn clock(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60 % 24, minute % 60)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn date(year: i32, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    #[test]
    fn days_and_their_numbers_belong_together() {
        assert_eq!(date(1970, 1, 1).days(), 0);
        assert_eq!(date(2026, 12, 28).days(), 20_815);
        assert_eq!(date(1, 1, 1).days(), Date::FIRST);
        assert_eq!(date(9999, 12, 31).days(), Date::LAST);
        for days in (-719_162..2_932_896).step_by(97) {
            let day = Date::from_days(days);
            let (year, month, number) = day.parts();
            assert_eq!(Date::new(year, month, number), Some(day));
        }
        for (year, month, day) in [(2026, 2, 29), (2026, 13, 1), (2026, 0, 1), (2026, 4, 31)] {
            assert_eq!(Date::new(year, month, day), None);
        }
        assert!(Date::new(2028, 2, 29).is_some());
        assert_eq!((Date::new(0, 1, 1), Date::new(2026, 1, 0)), (None, None));
    }

    #[test]
    fn weekdays_begin_with_monday() {
        assert_eq!(date(2026, 12, 28).weekday(), 0);
        assert_eq!(date(1970, 1, 1).weekday(), 3);
        assert_eq!(date(1969, 12, 28).weekday(), 6);
    }

    #[test]
    fn a_shorter_month_takes_its_last_day() {
        assert_eq!(date(2027, 1, 31).plus_months(1), date(2027, 2, 28));
        assert_eq!(date(2026, 12, 5).plus_months(1), date(2027, 1, 5));
        assert_eq!(date(2027, 1, 5).plus_months(-1), date(2026, 12, 5));
        assert_eq!(date(2026, 12, 28).first_of_month(), date(2026, 12, 1));
        // Far away, and still a day.
        let _ = (date(9999, 12, 31).plus_months(i64::MAX), date(1, 1, 1).plus_months(i64::MIN));
        assert_eq!(date(2026, 1, 1).plus(i64::MAX).days(), Date::LAST);
    }

    #[test]
    fn two_ways_to_write_a_day() {
        assert_eq!(Date::parse("2026-12-28"), Some(date(2026, 12, 28)));
        assert_eq!(Date::parse("20261228"), Some(date(2026, 12, 28)));
        assert_eq!(date(2026, 1, 5).to_string(), "2026-01-05");
        for wrong in ["", "2026", "2026-13-01", "20261228T1", "сегодня", "२०२६१२२८"]
        {
            assert_eq!(Date::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn minutes_go_over_midnight() {
        let evening = Moment::new(date(2026, 12, 31), 23 * 60 + 30);
        assert_eq!(evening.plus(45), Moment::new(date(2027, 1, 1), 15));
        assert_eq!(evening.plus(45).since(evening), 45);
        assert_eq!(evening.plus(-24 * 60).date, date(2026, 12, 30));
        assert_eq!(Moment::new(date(2026, 12, 31), 24 * 60), Moment::new(date(2027, 1, 1), 0));
        assert_eq!(evening.clock(), "23:30");
    }

    /// Central Europe in 2026: summer time from 29 March to 25 October, both at 01:00 UTC.
    fn europe(at: i64) -> i64 {
        let (spring, autumn) = (1_774_746_000, 1_792_890_000);
        if (spring..autumn).contains(&at) { 7200 } else { 3600 }
    }

    #[test]
    fn the_clock_and_the_system_agree() {
        for at in (1_767_000_000_i64..1_799_000_000).step_by(3600 * 7) {
            let moment = Moment::at(at, europe);
            assert_eq!(moment.seconds(europe), at - at.rem_euclid(60), "{moment:?}");
        }
        // Two o'clock to three does not exist on this night, and later it comes twice.
        let lost = Moment::new(date(2026, 3, 29), 2 * 60 + 30);
        assert_eq!(Moment::at(lost.seconds(europe), europe).minute, 3 * 60 + 30);
        let twice = Moment::new(date(2026, 10, 25), 2 * 60 + 30);
        assert_eq!(twice.seconds(europe), 1_792_888_200);
        assert_eq!(Moment::at(1_792_888_200 + 3600, europe), twice);
        assert_eq!(Moment::at(-1, |_| 0), Moment::new(date(1969, 12, 31), 23 * 60 + 59));
    }
}
