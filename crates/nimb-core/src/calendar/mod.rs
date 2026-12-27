//! The logic of the calendar: days, events and holidays, without the system.

pub mod call;
pub mod countries;
pub mod date;
pub mod draft;
pub mod event;
pub mod holidays;
pub mod ical;
pub mod month;
pub mod phrase;

use serde::{Deserialize, Serialize};

use holidays::OwnDay;
use month::FirstDay;

/// The longest time before an event that it can be reminded of, in minutes.
pub const LONGEST_REMINDER: u32 = 7 * 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Calendar {
    pub first_day: FirstDay,
    /// How many minutes before an event the notice comes. Whether it comes at all is a choice about
    /// notices, see [`crate::notice::Notices`].
    pub remind_before: u32,
    /// Also days that are remembered but worked, such as Mother's Day.
    pub observances: bool,
    /// Where new events go. Empty means where the system puts them.
    pub usual: String,
    /// Calendars of the system that are not shown.
    pub hidden: Vec<String>,
    pub countries: Vec<ChosenCountry>,
    pub days: Vec<OwnDay>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenCountry {
    /// Two letters, see [`countries::find`].
    pub code: String,
    #[serde(default = "shown")]
    pub shown: bool,
}

fn shown() -> bool {
    true
}

impl Default for Calendar {
    fn default() -> Self {
        Self {
            first_day: FirstDay::Region,
            remind_before: 5,
            observances: true,
            usual: String::new(),
            hidden: Vec::new(),
            countries: Vec::new(),
            days: Vec::new(),
        }
    }
}

impl Calendar {
    /// The countries whose holidays are shown. Those that are not known are left out.
    pub fn places(&self) -> impl Iterator<Item = &'static countries::Country> {
        self.countries
            .iter()
            .filter(|chosen| chosen.shown)
            .filter_map(|chosen| countries::find(&chosen.code))
    }

    pub fn reminder(&self) -> u32 {
        self.remind_before.min(LONGEST_REMINDER)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn choices_survive_the_file() {
        let mut calendar = Calendar::default();
        assert_eq!((calendar.places().count(), calendar.reminder()), (0, 5));
        calendar.first_day = FirstDay::Sunday;
        calendar.countries = vec![
            ChosenCountry { code: "th".to_owned(), shown: true },
            ChosenCountry { code: "ru".to_owned(), shown: false },
            ChosenCountry { code: "??".to_owned(), shown: true },
        ];
        calendar.days = vec![OwnDay {
            name: "Mum".to_owned(),
            date: date::Date::new(1960, 5, 3).unwrap(),
            yearly: true,
        }];
        let text = toml::to_string(&calendar).unwrap();
        assert_eq!(toml::from_str::<Calendar>(&text).unwrap(), calendar);
        assert_eq!(calendar.places().map(|place| place.code).collect::<Vec<_>>(), ["th"]);
        calendar.remind_before = u32::MAX;
        assert_eq!(calendar.reminder(), LONGEST_REMINDER);
    }
}
