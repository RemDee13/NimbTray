//! Reads iCalendar data (RFC 5545), as far as holidays and simple events need it.
//!
//! Lines that make no sense are left out, and so is an event without a day. A rule that is not
//! understood leaves the first time of the event.

use super::{
    date::{Date, Moment, days_in},
    event::Event,
};

/// More days than this are never made from one rule.
const MOST: usize = 5000;
/// Steps in search of the next day, for rules that nearly never fit.
const STEPS: i64 = 40_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub notes: String,
    pub place: String,
    pub address: String,
    pub start: Moment,
    /// The first minute after it, as in [`Event::end`].
    pub end: Moment,
    pub all_day: bool,
    rule: Option<Rule>,
    /// Days that were taken out of the rule.
    without: Vec<Date>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    step: Step,
    every: i64,
    count: Option<usize>,
    until: Option<Date>,
    /// The number of the week in the month, or 0 for all of them, and the day. 0 is Monday.
    weekdays: Vec<(i8, u8)>,
    days: Vec<i8>,
    months: Vec<u8>,
}

/// `offset` turns a moment in UTC into what the clock here shows. A time in another zone is taken
/// as it is written, because the names of zones mean nothing without the system.
pub fn read(text: &str, offset: impl Fn(i64) -> i64) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut open: Option<Raw> = None;
    // Alarms and other parts inside an event have fields with the same names.
    let mut inside = 0_u32;
    for line in unfolded(text) {
        let Some((name, params, value)) = field(&line) else { continue };
        match (name.as_str(), value) {
            ("BEGIN", kind) if kind.eq_ignore_ascii_case("VEVENT") => {
                (open, inside) = (Some(Raw::default()), 0);
            }
            ("BEGIN", _) if open.is_some() => inside += 1,
            ("END", kind) if kind.eq_ignore_ascii_case("VEVENT") => {
                entries.extend(open.take().and_then(Raw::finish));
            }
            ("END", _) => inside = inside.saturating_sub(1),
            _ if inside > 0 => {}
            _ => {
                if let Some(raw) = &mut open {
                    raw.take(&name, params, value, &offset);
                }
            }
        }
    }
    entries
}

#[derive(Default)]
struct Raw {
    title: String,
    notes: String,
    place: String,
    address: String,
    start: Option<(Moment, bool)>,
    end: Option<Moment>,
    minutes: Option<i64>,
    rule: Option<Rule>,
    without: Vec<Date>,
    cancelled: bool,
}

impl Raw {
    fn take(&mut self, name: &str, params: &str, value: &str, offset: &impl Fn(i64) -> i64) {
        match name {
            "SUMMARY" => self.title = plain(value),
            "DESCRIPTION" => self.notes = plain(value),
            "LOCATION" => self.place = plain(value),
            "URL" => self.address = value.trim().to_owned(),
            "DTSTART" => self.start = time(params, value, offset),
            "DTEND" => self.end = time(params, value, offset).map(|(end, _)| end),
            "DURATION" => self.minutes = duration(value),
            "RRULE" => self.rule = rule(value),
            "EXDATE" => {
                let days = value.split(',').filter_map(|day| time(params, day, offset));
                self.without.extend(days.map(|(moment, _)| moment.date));
            }
            "STATUS" => self.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }

    fn finish(self) -> Option<Entry> {
        let (start, all_day) = self.start.filter(|_| !self.cancelled)?;
        let usual = if all_day { 24 * 60 } else { 0 };
        let end = self.end.or_else(|| Some(start.plus(self.minutes?)));
        // An event for whole days lasts at least one.
        let end = end.filter(|end| *end >= start.plus(usual)).unwrap_or(start.plus(usual));
        Some(Entry {
            title: self.title,
            notes: self.notes,
            place: self.place,
            address: self.address,
            start,
            end,
            all_day,
            rule: self.rule,
            without: self.without,
        })
    }
}

/// A long line is broken, and the next one begins with a space.
fn unfolded(text: &str) -> impl Iterator<Item = String> {
    let mut lines = text.lines().map(|line| line.strip_suffix('\r').unwrap_or(line)).peekable();
    std::iter::from_fn(move || {
        let mut line = lines.next()?.to_owned();
        while let Some(more) = lines.next_if(|more| more.starts_with([' ', '\t'])) {
            line.push_str(&more[1..]);
        }
        Some(line)
    })
}

/// `NAME;PARAMETERS:VALUE`. A parameter in quotes can contain a colon.
fn field(line: &str) -> Option<(String, &str, &str)> {
    let mut quoted = false;
    let colon = line.find(|letter| {
        quoted ^= letter == '"';
        letter == ':' && !quoted
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Some((name.trim().to_ascii_uppercase(), params, value))
}

fn plain(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        match (letter, letter == '\\') {
            (_, false) => text.push(letter),
            _ => match letters.next() {
                Some('n' | 'N') => text.push('\n'),
                Some(other) => text.push(other),
                None => {}
            },
        }
    }
    text.trim().to_owned()
}

/// A day or a moment, and whether it is only a day.
fn time(params: &str, value: &str, offset: &impl Fn(i64) -> i64) -> Option<(Moment, bool)> {
    let value = value.trim();
    let only_day = params.split(';').any(|param| param.eq_ignore_ascii_case("VALUE=DATE"));
    let Some((day, clock)) = value.split_once(['T', 't']).filter(|_| !only_day) else {
        let day = Date::parse(value.get(..8)?)?;
        return Some((Moment::new(day, 0), true));
    };
    let day = Date::parse(day)?;
    let (clock, utc) = match clock.strip_suffix(['Z', 'z']) {
        Some(clock) => (clock, true),
        None => (clock, false),
    };
    if clock.len() < 4 || !clock.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (hour, minute): (u16, u16) = (clock[..2].parse().ok()?, clock[2..4].parse().ok()?);
    if hour > 23 || minute > 59 {
        return None;
    }
    let moment = Moment::new(day, hour * 60 + minute);
    Some((if utc { Moment::at(moment.seconds(|_| 0), offset) } else { moment }, false))
}

/// Minutes of `P1DT2H30M`.
fn duration(value: &str) -> Option<i64> {
    let rest = value.trim().trim_start_matches('+').strip_prefix('P')?;
    let (mut minutes, mut number) = (0_i64, 0_i64);
    for letter in rest.chars() {
        let unit = match letter {
            '0'..='9' => {
                number = number.saturating_mul(10).saturating_add(letter as i64 - '0' as i64);
                continue;
            }
            'T' => 0,
            'W' => 7 * 24 * 60,
            'D' => 24 * 60,
            'H' => 60,
            'M' => 1,
            'S' => 0,
            _ => return None,
        };
        minutes = minutes.saturating_add(number.saturating_mul(unit));
        number = 0;
    }
    Some(minutes)
}

fn rule(value: &str) -> Option<Rule> {
    let mut rule = Rule {
        step: Step::Year,
        every: 1,
        count: None,
        until: None,
        weekdays: Vec::new(),
        days: Vec::new(),
        months: Vec::new(),
    };
    let mut known = false;
    for part in value.trim().split(';') {
        let (name, value) = part.split_once('=')?;
        match name.to_ascii_uppercase().as_str() {
            "FREQ" => {
                known = true;
                rule.step = match value.to_ascii_uppercase().as_str() {
                    "DAILY" => Step::Day,
                    "WEEKLY" => Step::Week,
                    "MONTHLY" => Step::Month,
                    "YEARLY" => Step::Year,
                    _ => return None,
                };
            }
            "INTERVAL" => {
                rule.every = value.parse().ok().filter(|every| (1..=999).contains(every))?
            }
            "COUNT" => rule.count = Some(value.parse().ok()?),
            "UNTIL" => rule.until = Some(Date::parse(value.get(..8)?)?),
            "BYDAY" => {
                for day in value.split(',') {
                    let split = day.len().checked_sub(2).filter(|at| day.is_char_boundary(*at))?;
                    let (week, name) = day.split_at(split);
                    let names = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
                    let day = names.iter().position(|known| known.eq_ignore_ascii_case(name))?;
                    let week = if week.is_empty() { 0 } else { week.parse().ok()? };
                    if !(-5..=5).contains(&week) {
                        return None;
                    }
                    rule.weekdays.push((week, day as u8));
                }
            }
            "BYMONTHDAY" => {
                for day in value.split(',') {
                    let day = day.parse().ok().filter(|day: &i8| *day != 0 && day.abs() <= 31)?;
                    rule.days.push(day);
                }
            }
            "BYMONTH" => {
                for month in value.split(',') {
                    rule.months.push(month.parse().ok().filter(|month| (1..=12).contains(month))?);
                }
            }
            "WKST" => {}
            // Hours, weeks of the year and places in the set.
            _ => return None,
        }
    }
    known.then_some(rule)
}

impl Entry {
    /// The starts of this event in a range of days, both ends included. An event that began before
    /// the range and reaches into it counts too.
    pub fn starts(&self, from: Date, to: Date) -> Vec<Moment> {
        let length = i64::from(self.end.plus(-1).date.days() - self.start.date.days()).max(0);
        let from = from.plus(-length);
        let fits = |day: &Date| (from..=to).contains(day) && !self.without.contains(day);
        let days = match &self.rule {
            Some(rule) => rule.days_from(self.start.date, from, to),
            None => vec![self.start.date],
        };
        let at = |date| Moment { date, ..self.start };
        days.into_iter().filter(fits).map(at).collect()
    }

    /// The same as events for one calendar, which cannot be changed.
    pub fn events(&self, calendar: &str, from: Date, to: Date) -> Vec<Event> {
        let length = self.end.since(self.start);
        let event = |start: Moment| Event {
            key: String::new(),
            title: self.title.clone(),
            place: self.place.clone(),
            notes: self.notes.clone(),
            address: self.address.clone(),
            calendar: calendar.to_owned(),
            start,
            end: start.plus(length),
            all_day: self.all_day,
            repeat: super::event::Repeat::Never,
            alarm: None,
            editable: false,
        };
        self.starts(from, to).into_iter().map(event).collect()
    }
}

impl Rule {
    fn days_from(&self, start: Date, from: Date, to: Date) -> Vec<Date> {
        let last = self.until.map_or(to, |until| until.min(to));
        // Without a number of times there is no need to go through all the years before.
        let skipped = if self.count.is_some() { 0 } else { self.steps(start, from) };
        let mut days = Vec::new();
        let mut left = self.count.unwrap_or(usize::MAX);
        for step in skipped..skipped.saturating_add(STEPS) {
            let (period, mut found) = self.of_step(start, step);
            if period > last || left == 0 {
                break;
            }
            found.sort_unstable();
            found.dedup();
            for day in found.into_iter().filter(|day| *day >= start) {
                if left == 0 || day > last || days.len() >= MOST {
                    return days;
                }
                left -= 1;
                if day >= from {
                    days.push(day);
                }
            }
        }
        days
    }

    /// How many steps lie safely before a day.
    fn steps(&self, start: Date, from: Date) -> i64 {
        let days = i64::from(from.days() - start.days()).max(0);
        let longest = match self.step {
            Step::Day => 1,
            Step::Week => 7,
            Step::Month => 31,
            Step::Year => 366,
        };
        (days / longest / self.every - 1).max(0)
    }

    /// The first day of a step, and the days that the rule names in it.
    fn of_step(&self, start: Date, step: i64) -> (Date, Vec<Date>) {
        let steps = step.saturating_mul(self.every);
        let in_month = |day: Date| self.months.is_empty() || self.months.contains(&day.month());
        match self.step {
            Step::Day => {
                let day = start.plus(steps);
                let named = self.weekdays.is_empty()
                    || self.weekdays.iter().any(|(_, weekday)| *weekday == day.weekday());
                (day, if named && in_month(day) { vec![day] } else { Vec::new() })
            }
            Step::Week => {
                let monday = start.plus(steps * 7 - i64::from(start.weekday()));
                let days: Vec<_> = if self.weekdays.is_empty() {
                    vec![monday.plus(start.weekday().into())]
                } else {
                    self.weekdays.iter().map(|(_, day)| monday.plus((*day).into())).collect()
                };
                (monday, days.into_iter().filter(|day| in_month(*day)).collect())
            }
            Step::Month => {
                let first = start.first_of_month().plus_months(steps);
                (first, if in_month(first) { self.of_month(start, first) } else { Vec::new() })
            }
            Step::Year => {
                let first = Date::new(start.year(), 1, 1).unwrap_or(start).plus_months(steps * 12);
                let own = [start.month()];
                let months = if self.months.is_empty() { &own[..] } else { &self.months };
                let of = |month: &u8| self.of_month(start, first.plus_months((*month - 1).into()));
                (first, months.iter().flat_map(of).collect())
            }
        }
    }

    fn of_month(&self, start: Date, first: Date) -> Vec<Date> {
        let (year, month, _) = first.parts();
        let length = days_in(year, month);
        if !self.weekdays.is_empty() {
            let mut days = Vec::new();
            for (week, weekday) in &self.weekdays {
                let ahead = (7 + *weekday - first.weekday()) % 7;
                let all: Vec<_> = (ahead..length).step_by(7).collect();
                let day = |index: usize| all.get(index).copied();
                match *week {
                    0 => days.extend(&all),
                    1.. => days.extend(day(usize::from(week.unsigned_abs()) - 1)),
                    _ => {
                        days.extend(all.len().checked_sub(week.unsigned_abs().into()).and_then(day))
                    }
                }
            }
            return days.into_iter().map(|day| first.plus(day.into())).collect();
        }
        let of_start = [start.day() as i8];
        let named = if self.days.is_empty() { &of_start[..] } else { &self.days };
        let day = |day: &i8| {
            let day = if *day > 0 { *day } else { length as i8 + 1 + *day };
            Date::new(year, month, u8::try_from(day).ok()?)
        };
        // A month without this day is left out.
        named.iter().filter_map(day).collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn date(year: i32, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    fn event(lines: &str) -> Vec<Entry> {
        read(&format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n{lines}\r\nEND:VEVENT\r\n"), |_| 7200)
    }

    #[test]
    fn a_holiday_as_it_comes() {
        let text = "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Holidays\r\nBEGIN:VEVENT\r\n\
            DTSTART;VALUE=DATE:20261231\r\nDTEND;VALUE=DATE:20270101\r\n\
            DTSTAMP:20261227T192101Z\r\nUID:20261231_a@example.com\r\n\
            DESCRIPTION:Observance\\nTo hide observances\\, go to Setting\r\n s > Holidays\r\n\
            STATUS:CONFIRMED\r\nSUMMARY:New Year's Eve\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let entries = read(text, |_| 0);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "New Year's Eve");
        assert_eq!(entries[0].notes, "Observance\nTo hide observances, go to Settings > Holidays");
        assert!(entries[0].all_day);
        assert_eq!(entries[0].start.date, date(2026, 12, 31));
        assert_eq!(entries[0].end, Moment::new(date(2027, 1, 1), 0));
    }

    #[test]
    fn times_and_texts() {
        let one = &event(
            "DTSTART;TZID=\"Europe/A:B\":20261228T100000\nDTEND:20261228T093000Z\n\
             SUMMARY:A\\;B\\\\C\nLOCATION:Room\n BEGIN:VALARM",
        )[0];
        assert_eq!(one.start, Moment::new(date(2026, 12, 28), 600));
        // In UTC, two hours behind.
        assert_eq!(one.end, Moment::new(date(2026, 12, 28), 11 * 60 + 30));
        assert_eq!((&*one.title, &*one.place), ("A;B\\C", "RoomBEGIN:VALARM"));

        let long = &event("DTSTART:20261228T100000\nDURATION:P1DT2H30M\nSUMMARY:x")[0];
        assert_eq!(long.end.since(long.start), 24 * 60 + 150);
        let nested = event(
            "DTSTART:20261228\nSUMMARY:Outer\nBEGIN:VALARM\nSUMMARY:Inner\nEND:VALARM\nLOCATION:P",
        );
        assert_eq!((&*nested[0].title, &*nested[0].place), ("Outer", "P"));
        assert_eq!(nested[0].end.since(nested[0].start), 24 * 60);
        assert!(event("DTSTART:20261228\nSTATUS:CANCELLED").is_empty());
        assert!(event("SUMMARY:No day").is_empty());
    }

    #[test]
    fn rules_give_their_days() {
        // Start, rule, range, days.
        for (start, rule, from, to, expected) in [
            ("20261228", "FREQ=DAILY;COUNT=3", 1, 60, "28 29 30"),
            ("20261228", "FREQ=DAILY;INTERVAL=2;UNTIL=20270102T000000Z", 1, 60, "28 30 1"),
            ("20261228", "FREQ=WEEKLY;BYDAY=MO,TH;UNTIL=20270110", 1, 60, "28 31 4 7"),
            ("20261230", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=3", 1, 60, "30 11 13"),
            ("20261231", "FREQ=MONTHLY", 1, 130, "31 31 31"),
            ("20261127", "FREQ=MONTHLY;BYDAY=-1FR", 1, 90, "25 29 26"),
            ("20261126", "FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", 1, 400, "25"),
            ("19700101", "FREQ=YEARLY", 1, 400, "1 1"),
            ("20240229", "FREQ=YEARLY", 1, 900, "29"),
            ("20261215", "FREQ=MONTHLY;BYMONTHDAY=15,-1", 1, 60, "15 31 15"),
            // One that is not understood keeps its first day.
            ("20261215", "FREQ=HOURLY", 1, 60, "15"),
            ("20261215", "FREQ=YEARLY;BYSETPOS=1", 1, 60, "15"),
            ("20261215", "nonsense", 1, 60, "15"),
        ] {
            let entry = &event(&format!("DTSTART;VALUE=DATE:{start}\nRRULE:{rule}"))[0];
            let first = date(2026, 12, 1);
            let starts = entry.starts(first.plus(from - 1), first.plus(to - 1));
            let days: Vec<_> = starts.iter().map(|start| start.date.day().to_string()).collect();
            assert_eq!(days.join(" "), expected, "{start} {rule}");
        }
    }

    #[test]
    fn exceptions_and_events_that_reach_into_the_range() {
        let entry =
            &event("DTSTART;VALUE=DATE:20261228\nRRULE:FREQ=DAILY\nEXDATE:20261230,20261231")[0];
        let days = entry.starts(date(2026, 12, 29), date(2027, 1, 2));
        assert_eq!(days.iter().map(|day| day.date.day()).collect::<Vec<_>>(), [29, 1, 2]);

        let trip =
            &event("DTSTART;VALUE=DATE:20261220\nDTEND;VALUE=DATE:20261230\nSUMMARY:Trip")[0];
        let events = trip.events("a", date(2026, 12, 28), date(2026, 12, 28));
        assert_eq!(events.len(), 1);
        assert_eq!(
            (events[0].start.date, events[0].last_day()),
            (date(2026, 12, 20), date(2026, 12, 29))
        );
        assert!(trip.starts(date(2026, 12, 30), date(2027, 1, 5)).is_empty());
    }

    #[test]
    fn nonsense_never_panics() {
        let parts = [
            "BEGIN:VEVENT",
            "END:VEVENT",
            "BEGIN:VALARM",
            "END:VALARM",
            "DTSTART",
            "DTEND",
            ":",
            ";",
            "VALUE=DATE",
            "20261228",
            "99999999",
            "00000000",
            "T",
            "Z",
            "2599",
            "é",
            "\\",
            "\n",
            "\r\n",
            "\n ",
            "\"",
            "RRULE:",
            "FREQ=DAILY",
            "FREQ=WEEKLY",
            "FREQ=YEARLY",
            "INTERVAL=0",
            "INTERVAL=999",
            "COUNT=9999999999",
            "COUNT=0",
            "BYDAY=-6MO",
            "BYDAY=é",
            "BYDAY=5SU",
            "BYMONTHDAY=-31",
            "BYMONTH=13",
            "BYMONTH=2",
            "UNTIL=1",
            "EXDATE:",
            ",",
            "DURATION:P",
            "99999999999999999999D",
            "SUMMARY:x",
            "\u{0}",
        ];
        let mut seed = 11_u64;
        let mut next = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
            (seed >> 33) as usize % below
        };
        for _ in 0..20_000 {
            let mut text = "BEGIN:VEVENT\nDTSTART:20261228\n".to_owned();
            for _ in 0..next(16) {
                text.push_str(parts[next(parts.len())]);
            }
            text.push_str("\nEND:VEVENT");
            for entry in read(&text, |_| 3600) {
                let _ = entry.starts(date(2026, 12, 1), date(2027, 1, 31));
                let _ = entry.starts(date(9999, 12, 1), date(9999, 12, 31));
            }
        }
    }
}
