//! A time and a date as people type them.

use super::date::{Date, days_in_month};

/// So many days back a day without a year still means the one that has passed.
const LATELY: i64 = 30;

/// Minutes of the day in "15", "1530", "15:30", "15.30", "3 pm" or "3:30pm".
pub fn time(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    let (text, noon) = match text.strip_suffix("pm").or_else(|| text.strip_suffix("p.m.")) {
        Some(rest) => (rest.trim_end(), Some(12)),
        None => match text.strip_suffix("am").or_else(|| text.strip_suffix("a.m.")) {
            Some(rest) => (rest.trim_end(), Some(0)),
            None => (text.as_str(), None),
        },
    };
    let (hour, minute) = match text.split_once([':', '.', ',', '-', ' ']) {
        Some((hour, minute)) if minute.len() == 2 => (hour, minute),
        Some(_) => return None,
        None if text.len() > 2 && text.is_ascii() => text.split_at(text.len() - 2),
        None => (text, "0"),
    };
    let (hour, minute) = (number(hour, 2)?, number(minute, 2)?);
    let hour = match noon {
        Some(noon) if (1..=12).contains(&hour) => hour % 12 + noon,
        Some(_) => return None,
        None => hour,
    };
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn number(text: &str, longest: usize) -> Option<u32> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    (digits && text.len() <= longest).then(|| text.parse().ok())?
}

/// A date in "28", "28.12", "28.12.2026", "2026-12-28", "28 дек", "Dec 28", "tomorrow", "mon" or
/// "+3". What has no month or year is the next such day.
pub fn date(text: &str, today: Date) -> Option<Date> {
    let text = text.trim().to_lowercase();
    if let Some(days) = text.strip_prefix('+') {
        return number(days.trim(), 3).map(|days| today.plus(days.into()));
    }
    match text.as_str() {
        "сегодня" | "today" => return Some(today),
        "завтра" | "tomorrow" => return Some(today.plus(1)),
        "послезавтра" => return Some(today.plus(2)),
        "вчера" | "yesterday" => return Some(today.plus(-1)),
        _ => {}
    }
    if let Some(weekday) = weekday(&text) {
        let ahead = (weekday + 6 - today.weekday()) % 7 + 1;
        return Some(today.plus(ahead.into()));
    }
    let mut words: Vec<&str> =
        text.split([' ', '.', ',', '/', '-']).filter(|word| !word.is_empty()).collect();
    // The page writes "mon, 28 dec", and somebody changes only the day.
    if words.len() > 1 && words.first().is_some_and(|word| self::weekday(word).is_some()) {
        words.remove(0);
    }
    match words[..] {
        [day] => next(number(day, 2)?, today),
        [year, month, day] if year.len() == 4 => {
            Date::new(number(year, 4)? as i32, number(month, 2)?, number(day, 2)?)
        }
        [day, month] => {
            let (day, month) = day_and_month(day, month)?;
            // The 29th of February waits for the next year that has one.
            let near = |year| {
                Date::new(year, month, day).filter(|date| date.days() >= today.days() - LATELY)
            };
            (today.year - 1..today.year + 9).find_map(near)
        }
        [day, month, year] => {
            let (day, month) = day_and_month(day, month)?;
            let year = match year.trim_end_matches('г') {
                short if short.len() == 2 => 2000 + number(short, 2)?,
                year if year.len() == 4 => number(year, 4)?,
                _ => return None,
            };
            Date::new(year as i32, month, day)
        }
        _ => None,
    }
}

/// The next day with this number, today included.
fn next(day: u32, today: Date) -> Option<Date> {
    if day == 0 || day > 31 {
        return None;
    }
    let (mut year, mut month) = (today.year, today.month);
    let mut first = today.day;
    while day < first || day > days_in_month(year, month) {
        (year, month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
        first = 1;
    }
    Date::new(year, month, day)
}

fn day_and_month(first: &str, second: &str) -> Option<(u32, u32)> {
    if let Some(month) = month(second) {
        return Some((number(first, 2)?, month));
    }
    if let Some(month) = month(first) {
        return Some((number(second, 2)?, month));
    }
    match (number(first, 2)?, number(second, 2)?) {
        // Americans write the month first, which is clear as long as the day is past the 12th.
        (month, day) if day > 12 => Some((day, month)),
        (day, month) => Some((day, month)),
    }
}

fn month(word: &str) -> Option<u32> {
    const BEGIN: [[&str; 2]; 12] = [
        ["янв", "jan"],
        ["фев", "feb"],
        ["мар", "mar"],
        ["апр", "apr"],
        ["ма", "may"],
        ["июн", "jun"],
        ["июл", "jul"],
        ["авг", "aug"],
        ["сен", "sep"],
        ["окт", "oct"],
        ["ноя", "nov"],
        ["дек", "dec"],
    ];
    let place = BEGIN.iter().position(|names| names.iter().any(|name| word.starts_with(name)))?;
    Some(place as u32 + 1)
}

/// 0 is Sunday.
fn weekday(word: &str) -> Option<u32> {
    const NAMES: [[&str; 3]; 7] = [
        ["вс", "воскресенье", "sunday"],
        ["пн", "понедельник", "monday"],
        ["вт", "вторник", "tuesday"],
        ["ср", "среда", "wednesday"],
        ["чт", "четверг", "thursday"],
        ["пт", "пятница", "friday"],
        ["сб", "суббота", "saturday"],
    ];
    let place = NAMES.iter().position(|[short, russian, english]| {
        let begins = word.len() >= 3 && word.is_ascii() && english.starts_with(word);
        word == *short || word == *russian || begins
    })?;
    Some(place as u32)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_understood_in_all_usual_forms() {
        for (text, hour, minute) in [
            ("15", 15, 0),
            ("0", 0, 0),
            ("9", 9, 0),
            ("1530", 15, 30),
            ("930", 9, 30),
            ("15:30", 15, 30),
            (" 9:05 ", 9, 5),
            ("15.30", 15, 30),
            ("15 30", 15, 30),
            ("3 pm", 15, 0),
            ("3:30pm", 15, 30),
            ("12 am", 0, 0),
            ("12pm", 12, 0),
            ("23:59", 23, 59),
        ] {
            assert_eq!(time(text), Some(hour * 60 + minute), "{text}");
        }
        let wrong =
            ["", ":", "24", "25:00", "12:60", "12:5", "13 pm", "0am", "1:2:3", "часы", "-1"];
        for text in wrong {
            assert_eq!(time(text), None, "{text}");
        }
    }

    #[test]
    fn a_date_is_understood_in_all_usual_forms() {
        let day = |year, month, day| Date::new(year, month, day).unwrap();
        // A Monday.
        let today = day(2026, 12, 28);
        for (text, expected) in [
            ("28", day(2026, 12, 28)),
            ("31", day(2026, 12, 31)),
            ("5", day(2027, 1, 5)),
            ("28.12", day(2026, 12, 28)),
            ("20.12", day(2026, 12, 20)),
            ("12/28", day(2026, 12, 28)),
            ("1.13.2027", day(2027, 1, 13)),
            ("15.03", day(2027, 3, 15)),
            ("29.02", day(2028, 2, 29)),
            ("28.12.2026", day(2026, 12, 28)),
            ("1.2.27", day(2027, 2, 1)),
            ("2027-03-15", day(2027, 3, 15)),
            ("28 дек", day(2026, 12, 28)),
            ("вт, 29 дек", day(2026, 12, 29)),
            ("Mon, Dec 30", day(2026, 12, 30)),
            ("9 мая", day(2027, 5, 9)),
            ("9 марта", day(2027, 3, 9)),
            ("9 май 2028", day(2028, 5, 9)),
            ("Dec 30", day(2026, 12, 30)),
            ("1 January 2027", day(2027, 1, 1)),
            ("завтра", day(2026, 12, 29)),
            ("Tomorrow", day(2026, 12, 29)),
            ("вчера", day(2026, 12, 27)),
            ("+3", day(2026, 12, 31)),
            ("вт", day(2026, 12, 29)),
            ("пн", day(2027, 1, 4)),
            ("воскресенье", day(2027, 1, 3)),
            ("fri", day(2027, 1, 1)),
        ] {
            assert_eq!(date(text, today), Some(expected), "{text}");
        }
        for text in ["", "0", "32", "30.02", "31.04.2027", "13.13.2027", "мир", "28 мир", "1.2.3"]
        {
            assert_eq!(date(text, today), None, "{text}");
        }
    }

    #[test]
    fn a_day_that_has_just_passed_is_that_one() {
        let new_year = |day| Date::new(2027, 1, day).unwrap();
        let december = |day| Date::new(2026, 12, day);
        assert_eq!(date("28.12", new_year(5)), december(28));
        assert_eq!(date("28 дек", new_year(27)), december(28));
        assert_eq!(date("5.12", new_year(5)), Date::new(2027, 12, 5));
    }

    #[test]
    fn a_day_that_a_month_has_not_is_in_the_next_one() {
        let from = |month, day| Date::new(2027, month, day).unwrap();
        assert_eq!(date("31", from(4, 10)), Some(from(5, 31)));
        assert_eq!(date("30", from(2, 1)), Some(from(3, 30)));
    }
}
