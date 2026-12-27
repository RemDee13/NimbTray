//! The days of a month in rows of a week.

use serde::{Deserialize, Serialize};

use super::date::Date;

/// The day that a week begins with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FirstDay {
    /// As the region of the user does it.
    #[default]
    Region,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl FirstDay {
    pub const ALL: [Self; 8] = [
        Self::Region,
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    /// 0 is Monday. `language` is written as `en-US`, and only a region can say something else than
    /// Monday. Without one it is the region where most people speak the language.
    pub fn number(self, language: &str) -> u8 {
        match self {
            Self::Region => of_region(language),
            Self::Monday => 0,
            Self::Tuesday => 1,
            Self::Wednesday => 2,
            Self::Thursday => 3,
            Self::Friday => 4,
            Self::Saturday => 5,
            Self::Sunday => 6,
        }
    }
}

/// What the Unicode CLDR says about the regions of the world.
fn of_region(language: &str) -> u8 {
    const SUNDAY: &str = "AG AS AU BD BR BS BT BW BZ CA CO DM DO ET GT GU HK HN ID IL IN JM JP KE \
        KH KR LA MH MM MO MT MX MZ NI NP PA PE PH PK PR PY SA SG SV TH TT TW UM US VE VI WS YE ZA \
        ZW";
    const SATURDAY: &str = "AF BH DJ DZ EG IQ IR JO KW LY OM QA SD SY";
    let mut parts = language.split(['-', '_']);
    let spoken = parts.next().unwrap_or_default();
    let region = parts.rfind(|part| part.len() == 2).map(str::to_ascii_uppercase);
    let is_in = |list: &str| {
        region.as_deref().is_some_and(|region| list.split_whitespace().any(|one| one == region))
    };
    match region {
        _ if is_in(SUNDAY) => 6,
        _ if is_in(SATURDAY) => 5,
        Some(ref region) if region == "MV" => 4,
        None if ["en", "ja", "ko", "th"].contains(&spoken.to_ascii_lowercase().as_str()) => 6,
        _ => 0,
    }
}

/// The weeks that a month is shown in, each with seven days. The days beside the month belong to
/// its neighbours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    /// Any day of the month.
    pub month: Date,
    pub first: Date,
    pub weeks: u8,
}

impl Grid {
    /// `first_day`: 0 is Monday.
    pub fn new(day: Date, first_day: u8) -> Self {
        let month = day.first_of_month();
        let before = (7 + month.weekday() - first_day % 7) % 7;
        let (year, number, _) = month.parts();
        let days = u32::from(before) + u32::from(super::date::days_in(year, number));
        Self { month, first: month.plus(-i64::from(before)), weeks: days.div_ceil(7) as u8 }
    }

    pub fn days(&self) -> impl Iterator<Item = Date> + use<> {
        let first = self.first;
        (0..i64::from(self.weeks) * 7).map(move |index| first.plus(index))
    }

    /// The last one that is shown.
    pub fn last(&self) -> Date {
        self.first.plus(i64::from(self.weeks) * 7 - 1)
    }

    pub fn holds(&self, day: Date) -> bool {
        (self.month.year(), self.month.month()) == (day.year(), day.month())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn date(year: i32, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    #[test]
    fn a_month_has_whole_weeks() {
        // Month, first day of the week, first day that is shown, weeks.
        let cases = [
            ((2026, 12), 0, (2026, 11, 30), 5),
            ((2026, 12), 6, (2026, 11, 29), 5),
            ((2027, 2), 0, (2027, 2, 1), 4),
            ((2027, 2), 6, (2027, 1, 31), 5),
            ((2027, 5), 0, (2027, 4, 26), 6),
            ((2026, 8), 0, (2026, 7, 27), 6),
        ];
        for ((year, month), first_day, first, weeks) in cases {
            let grid = Grid::new(date(year, month, 17), first_day);
            assert_eq!(grid.first, date(first.0, first.1, first.2), "{year}-{month}");
            assert_eq!(grid.weeks, weeks, "{year}-{month}");
        }
        for month in 0..1200 {
            for first_day in 0..7 {
                let grid = Grid::new(date(1970, 1, 1).plus_months(month), first_day);
                let days: Vec<_> = grid.days().collect();
                assert_eq!(days.len() % 7, 0);
                assert!((4..=6).contains(&grid.weeks));
                assert_eq!((days[0].weekday(), days.last()), (first_day, Some(&grid.last())));
                assert!(days[..7].contains(&grid.month));
                let of_month = days.iter().filter(|day| grid.holds(**day)).count();
                let (year, number, _) = grid.month.parts();
                assert_eq!(of_month, usize::from(super::super::date::days_in(year, number)));
            }
        }
    }

    #[test]
    fn the_week_begins_as_at_home() {
        for (language, first) in [
            ("ru", 0),
            ("ru-RU", 0),
            ("en-US", 6),
            ("en", 6),
            ("en-GB", 0),
            ("en_TH", 6),
            ("ru-TH", 6),
            ("zh-Hans-CN", 0),
            ("ar-EG", 5),
            ("dv-MV", 4),
            ("ja", 6),
            ("pt-BR", 6),
            ("zh-Hans", 0),
            ("de", 0),
            ("", 0),
            ("---", 0),
        ] {
            assert_eq!(FirstDay::Region.number(language), first, "{language}");
        }
        assert_eq!(FirstDay::Sunday.number("ru"), 6);
        assert_eq!(FirstDay::Monday.number("en-US"), 0);
    }
}
