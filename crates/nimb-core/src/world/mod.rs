//! The time in other places: zones, cities, phone codes, and the map that shows them.
//!
//! Nothing here asks the system for anything. Whoever uses it brings the bytes of the zone files
//! and the present moment, in seconds since 1970.

pub mod codes;
pub mod date;
pub mod map;
pub mod places;
pub mod search;
pub mod typed;
pub mod zone;

use date::{MINUTES, Wall};
use zone::Zone;

/// Seconds by which the clock in `there` is ahead of the one in `here`, less than zero if it is
/// behind.
pub fn ahead(here: &Zone, there: &Zone, at: i64) -> i32 {
    there.offset(at) - here.offset(at)
}

/// A difference in whole hours and minutes, both without a sign, such as 5 and 45.
pub fn hours_and_minutes(seconds: i32) -> (u32, u32) {
    let minutes = seconds.unsigned_abs() / 60;
    (minutes / 60, minutes % 60)
}

/// The moment at which a clock of this zone shows another minute of the day that it shows now.
pub fn at_minute(zone: &Zone, at: i64, minute: u32) -> i64 {
    let wall = Wall { date: zone.wall(at).date, minute: minute.min(MINUTES - 1) };
    zone.meaning(wall).moment()
}

/// The moment at which the clock shows the same time on another date.
pub fn at_date(zone: &Zone, at: i64, date: date::Date) -> i64 {
    zone.meaning(Wall { date, ..zone.wall(at) }).moment()
}

#[cfg(test)]
mod tests {
    use super::zone::tests::{
        BANGKOK, CHATHAM, DELHI, KATHMANDU, LISBON, NEW_YORK, SYDNEY, by_rule, wall,
    };
    use super::*;

    /// The time and date at one place when a clock at the other shows this.
    fn there(from: &str, time: &str, to: &str) -> Wall {
        by_rule(to).wall(by_rule(from).meaning(wall(time)).moment())
    }

    #[test]
    fn a_time_of_one_place_is_another_one_elsewhere() {
        for (from, time, to, expected) in [
            // In winter and in summer Bangkok is 7 and 6 hours ahead of Lisbon.
            (BANGKOK, "2026-12-28 15:00", LISBON, "2026-12-28 08:00"),
            (BANGKOK, "2026-07-01 15:00", LISBON, "2026-07-01 09:00"),
            (LISBON, "2026-12-28 08:00", BANGKOK, "2026-12-28 15:00"),
            // Over midnight, over the end of a month and over the end of a year.
            (BANGKOK, "2026-12-28 05:30", LISBON, "2026-12-27 22:30"),
            (LISBON, "2026-12-28 18:00", BANGKOK, "2026-12-29 01:00"),
            (LISBON, "2028-02-28 20:00", BANGKOK, "2028-02-29 03:00"),
            (NEW_YORK, "2026-12-31 12:00", SYDNEY, "2027-01-01 04:00"),
            (SYDNEY, "2027-01-01 04:00", NEW_YORK, "2026-12-31 12:00"),
            // Three weeks in spring in which America has summer time and Europe has not.
            (NEW_YORK, "2026-03-01 09:00", LISBON, "2026-03-01 14:00"),
            (NEW_YORK, "2026-03-15 09:00", LISBON, "2026-03-15 13:00"),
            (NEW_YORK, "2026-04-01 09:00", LISBON, "2026-04-01 14:00"),
            // Half and quarter hours.
            (DELHI, "2026-12-28 12:00", KATHMANDU, "2026-12-28 12:15"),
            (LISBON, "2026-12-28 12:00", DELHI, "2026-12-28 17:30"),
            (DELHI, "2026-12-28 23:00", CHATHAM, "2026-12-29 07:15"),
            (DELHI, "2026-06-28 23:00", CHATHAM, "2026-06-29 06:15"),
        ] {
            assert_eq!(there(from, time, to), wall(expected), "{time} in {from} for {to}");
        }
    }

    #[test]
    fn the_difference_depends_on_the_date() {
        let (lisbon, bangkok) = (by_rule(LISBON), by_rule(BANGKOK));
        let at = |time| wall(time).seconds();
        let hours = |time| hours_and_minutes(ahead(&bangkok, &lisbon, at(time)));
        assert_eq!(hours("2026-12-28 08:00"), (7, 0));
        assert_eq!(hours("2026-07-01 08:00"), (6, 0));
        assert!(ahead(&bangkok, &lisbon, at("2026-07-01 08:00")) < 0);
        let kathmandu = by_rule(KATHMANDU);
        assert_eq!(hours_and_minutes(ahead(&lisbon, &kathmandu, at("2026-12-28 08:00"))), (5, 45));
    }

    #[test]
    fn a_minute_and_a_date_change_only_what_they_name() {
        let lisbon = by_rule(LISBON);
        let at = lisbon.meaning(wall("2026-12-28 08:00")).moment();
        assert_eq!(lisbon.wall(at_minute(&lisbon, at, 9 * 60 + 30)), wall("2026-12-28 09:30"));
        assert_eq!(lisbon.wall(at_minute(&lisbon, at, 9999)), wall("2026-12-28 23:59"));
        // The clock stays at 8 although the offset is another one in July.
        let july = wall("2027-07-01 00:00").date;
        assert_eq!(lisbon.wall(at_date(&lisbon, at, july)), wall("2027-07-01 08:00"));
    }
}
