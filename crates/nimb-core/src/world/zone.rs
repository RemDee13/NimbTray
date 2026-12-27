//! A time zone, read from a compiled file of the IANA database (TZif, RFC 9636).
//!
//! The file has a list of changes that ends somewhere in the past or in 2037, and a rule for all
//! years after that. Both are read, so summer time is right for a date in ten years too.

use super::date::{DAY, Date, Wall, days_in_month, is_leap};

/// No file of the database is nearly as long.
const LONGEST: usize = 256 * 1024;
/// As the standard says: a day and a bit to both sides.
const FURTHEST: i32 = 26 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    /// The moment of a change in seconds since 1970, and the seconds east of Greenwich from then
    /// on.
    changes: Vec<(i64, i32)>,
    /// Before the first change.
    first: i32,
    /// After the last one.
    rule: Option<Rule>,
}

/// What a time that was typed means in a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meaning {
    One(i64),
    /// The clock goes back, so it shows this time twice.
    Twice(i64, i64),
    /// The clock jumps over this time. This is the moment as many minutes after the jump.
    Never(i64),
}

impl Meaning {
    /// The one that most people mean.
    pub fn moment(self) -> i64 {
        match self {
            Self::One(at) | Self::Twice(at, _) | Self::Never(at) => at,
        }
    }
}

impl Zone {
    pub const UTC: Self = Self { changes: Vec::new(), first: 0, rule: None };

    /// For a system that has no files but can list the changes, in seconds since 1970 with the
    /// seconds east of Greenwich from then on. After the last one everything stays as it is.
    pub fn from_changes(first: i32, changes: Vec<(i64, i32)>) -> Option<Self> {
        let in_order = changes.is_sorted_by(|(before, _), (after, _)| before < after);
        let mut offsets = changes.iter().map(|(_, offset)| *offset).chain([first]);
        let known = in_order && offsets.all(|offset| offset.abs() <= FURTHEST);
        known.then_some(Self { changes, first, rule: None })
    }

    /// Reads the bytes of a file. `None` if they are something else.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > LONGEST {
            return None;
        }
        let head = Head::read(bytes)?;
        if head.version == 0 {
            return Self::body(&head, bytes.get(Head::SIZE..)?, 4, None);
        }
        // Later versions repeat everything with longer numbers, and only that part has the rule.
        let rest = bytes.get(Head::SIZE + head.size(4)?..)?;
        let head = Head::read(rest)?;
        let body = rest.get(Head::SIZE..)?;
        let footer = body.get(head.size(8)?..)?.strip_prefix(b"\n")?;
        let end = footer.iter().position(|byte| *byte == b'\n')?;
        let footer = std::str::from_utf8(footer.get(..end)?).ok()?;
        Self::body(&head, body, 8, Some(footer))
    }

    fn body(head: &Head, body: &[u8], width: usize, footer: Option<&str>) -> Option<Self> {
        let times = body.get(..head.times * width)?;
        let kinds = body.get(times.len()..times.len() + head.times)?;
        let types = body.get(times.len() + kinds.len()..)?.get(..head.types * 6)?;
        let offset = |index: usize| {
            let offset = types.get(index * 6..index * 6 + 4)?;
            let offset = i32::from_be_bytes(offset.try_into().ok()?);
            (offset.abs() <= FURTHEST).then_some(offset)
        };
        let mut changes = Vec::with_capacity(head.times);
        for (time, kind) in times.chunks_exact(width).zip(kinds) {
            let at = match width {
                8 => i64::from_be_bytes(time.try_into().ok()?),
                _ => i32::from_be_bytes(time.try_into().ok()?).into(),
            };
            if changes.last().is_some_and(|(before, _)| *before >= at) {
                return None;
            }
            changes.push((at, offset(usize::from(*kind))?));
        }
        let rule = match footer {
            None | Some("") => None,
            Some(footer) => Some(Rule::read(footer)?),
        };
        Some(Self { changes, first: offset(0)?, rule })
    }

    /// Seconds east of Greenwich at a moment.
    pub fn offset(&self, at: i64) -> i32 {
        let after = self.changes.partition_point(|(change, _)| *change <= at);
        match (&self.rule, after.checked_sub(1)) {
            (Some(rule), _) if after == self.changes.len() => rule.offset(at),
            (_, Some(last)) => self.changes[last].1,
            (_, None) => self.first,
        }
    }

    pub fn wall(&self, at: i64) -> Wall {
        Wall::from_seconds(at + i64::from(self.offset(at)))
    }

    /// The moment at which the clock of this zone shows this.
    pub fn meaning(&self, wall: Wall) -> Meaning {
        let seconds = wall.seconds();
        // No zone is further away than this, so all that can matter lies in between.
        let (before, after) = (self.offset(seconds - DAY), self.offset(seconds + DAY));
        let (early, late) = (seconds - i64::from(before), seconds - i64::from(after));
        let fits = |at: i64| at + i64::from(self.offset(at)) == seconds;
        match (fits(early), fits(late)) {
            (true, true) if early == late => Meaning::One(early),
            (true, true) => Meaning::Twice(early.min(late), early.max(late)),
            (true, false) => Meaning::One(early),
            (false, true) => Meaning::One(late),
            (false, false) => Meaning::Never(early),
        }
    }
}

/// The part of a file that says how much of everything follows.
struct Head {
    version: u8,
    universal: usize,
    standard: usize,
    leaps: usize,
    times: usize,
    types: usize,
    letters: usize,
}

impl Head {
    const SIZE: usize = 44;

    fn read(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(b"TZif")?;
        let count = |index: usize| {
            let number = rest.get(16 + index * 4..20 + index * 4)?;
            let number = u32::from_be_bytes(number.try_into().ok()?) as usize;
            (number <= LONGEST).then_some(number)
        };
        let head = Self {
            version: *rest.first()?,
            universal: count(0)?,
            standard: count(1)?,
            leaps: count(2)?,
            times: count(3)?,
            types: count(4)?,
            letters: count(5)?,
        };
        (head.types > 0).then_some(head)
    }

    /// Of the part after it, where a moment takes `width` bytes.
    fn size(&self, width: usize) -> Option<usize> {
        let times = self.times * (width + 1) + self.types * 6 + self.letters;
        let size = times + self.leaps * (width + 4) + self.standard + self.universal;
        (size <= LONGEST).then_some(size)
    }
}

/// The rule at the end of a file, such as `WET0WEST,M3.5.0/1,M10.5.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rule {
    usual: i32,
    summer: Option<Summer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Summer {
    offset: i32,
    begins: Change,
    ends: Change,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Change {
    day: On,
    /// Seconds after midnight, also less than none or more than a day.
    time: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    /// From 1 to 365, and 29 February has no number.
    Julian(u32),
    /// From 0 to 365, with 29 February.
    Day(u32),
    /// Month, week and day of the week. Week 5 is the last one.
    Week(u32, u32, u32),
}

impl Rule {
    fn read(text: &str) -> Option<Self> {
        let mut text = Text(text);
        text.name()?;
        // West is positive here, and everywhere else it is east.
        let usual = -text.time()?;
        if text.0.is_empty() {
            return Some(Self { usual, summer: None });
        }
        text.name()?;
        let offset = if text.0.starts_with(',') { usual + 60 * 60 } else { -text.time()? };
        let (begins, ends) = (text.change()?, text.change()?);
        let known = text.0.is_empty() && offset.abs() <= FURTHEST && usual.abs() <= FURTHEST;
        known.then_some(Self { usual, summer: Some(Summer { offset, begins, ends }) })
    }

    fn offset(&self, at: i64) -> i32 {
        let Some(summer) = self.summer else { return self.usual };
        let year = Wall::from_seconds(at + i64::from(self.usual)).date.year;
        let begins = summer.begins.at(year) - i64::from(self.usual);
        let ends = summer.ends.at(year) - i64::from(summer.offset);
        let is_summer = if begins < ends {
            (begins..ends).contains(&at)
        } else {
            // South of the equator the new year is in the summer.
            !(ends..begins).contains(&at)
        };
        if is_summer { summer.offset } else { self.usual }
    }
}

impl Change {
    /// On the clock that is right until then.
    fn at(self, year: i32) -> i64 {
        let day = |month, day| Date { year, month, day }.days();
        let days = match self.day {
            On::Julian(number) => {
                let leap = is_leap(year) && number > 59;
                day(1, 1) + i64::from(number) - 1 + i64::from(leap)
            }
            On::Day(number) => day(1, 1) + i64::from(number),
            On::Week(month, week, weekday) => {
                let first = Date { year, month, day: 1 };
                let mut wanted = 1 + (weekday + 7 - first.weekday()) % 7 + (week - 1) * 7;
                while wanted > days_in_month(year, month) {
                    wanted -= 7;
                }
                day(month, wanted)
            }
        };
        days * DAY + i64::from(self.time)
    }
}

/// What is left of a rule.
struct Text<'a>(&'a str);

impl Text<'_> {
    fn skip(&mut self, sign: char) -> Option<()> {
        self.0 = self.0.strip_prefix(sign)?;
        Some(())
    }

    /// Letters, or anything between angle brackets. Nobody here needs to know what they are.
    fn name(&mut self) -> Option<()> {
        let length = if self.0.starts_with('<') {
            self.0.find('>')? + 1
        } else {
            self.0.find(|sign: char| !sign.is_ascii_alphabetic()).unwrap_or(self.0.len())
        };
        self.0 = &self.0[length..];
        (length >= 3).then_some(())
    }

    fn number(&mut self) -> Option<u32> {
        let length = self.0.find(|sign: char| !sign.is_ascii_digit()).unwrap_or(self.0.len());
        let (number, rest) = self.0.split_at(length);
        self.0 = rest;
        number.parse().ok().filter(|_| length <= 3)
    }

    /// Hours, and minutes and seconds if there are any.
    fn time(&mut self) -> Option<i32> {
        let west = self.skip('-').is_some();
        if !west {
            let _ = self.skip('+');
        }
        let mut seconds = self.number()? * 60 * 60;
        for size in [60, 1] {
            if self.skip(':').is_some() {
                seconds += self.number()? * size;
            }
        }
        // The standard allows a week.
        let seconds = i32::try_from(seconds).ok().filter(|seconds| *seconds <= 168 * 60 * 60)?;
        Some(if west { -seconds } else { seconds })
    }

    fn change(&mut self) -> Option<Change> {
        self.skip(',')?;
        let day = if self.skip('M').is_some() {
            let month = self.number()?;
            self.skip('.')?;
            let week = self.number()?;
            self.skip('.')?;
            let weekday = self.number()?;
            let known = (1..=12).contains(&month) && (1..=5).contains(&week) && weekday < 7;
            known.then_some(On::Week(month, week, weekday))?
        } else if self.skip('J').is_some() {
            On::Julian(self.number().filter(|number| (1..=365).contains(number))?)
        } else {
            On::Day(self.number().filter(|number| *number <= 365)?)
        };
        let time = if self.skip('/').is_some() { self.time()? } else { 2 * 60 * 60 };
        Some(Change { day, time })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub mod tests {
    use super::*;

    /// A file as the compiler of the database writes it: changes, then a rule.
    pub fn file(offsets: &[i32], changes: &[(i64, u8)], footer: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for width in [4, 8] {
            // Nobody reads the first part, so it may be empty except for one type.
            let changes = if width == 4 { &[] } else { changes };
            let offsets = if width == 4 { &offsets[..1] } else { offsets };
            bytes.extend(b"TZif2");
            bytes.extend([0; 15]);
            for count in [0, 0, 0, changes.len(), offsets.len(), 4] {
                bytes.extend((count as u32).to_be_bytes());
            }
            changes.iter().for_each(|(at, _)| bytes.extend(at.to_be_bytes()));
            bytes.extend(changes.iter().map(|(_, kind)| *kind));
            for offset in offsets {
                bytes.extend(offset.to_be_bytes());
                bytes.extend([0, 0]);
            }
            bytes.extend(b"ABC\0");
        }
        bytes.extend(format!("\n{footer}\n").bytes());
        bytes
    }

    pub fn by_rule(footer: &str) -> Zone {
        Zone::read(&file(&[0], &[], footer)).unwrap()
    }

    pub const LISBON: &str = "WET0WEST,M3.5.0/1,M10.5.0";
    pub const NEW_YORK: &str = "EST5EDT,M3.2.0,M11.1.0";
    pub const SYDNEY: &str = "AEST-10AEDT,M10.1.0,M4.1.0/3";
    pub const DELHI: &str = "IST-5:30";
    pub const KATHMANDU: &str = "<+0545>-5:45";
    pub const CHATHAM: &str = "<+1245>-12:45<+1345>,M9.5.0/2:45,M4.1.0/3:45";
    pub const BANGKOK: &str = "<+07>-7";

    pub fn wall(text: &str) -> Wall {
        let parts: Vec<u32> = text.split(['-', ' ', ':']).map(|n| n.parse().unwrap()).collect();
        let date = Date::new(parts[0] as i32, parts[1], parts[2]).unwrap();
        Wall { date, minute: parts[3] * 60 + parts[4] }
    }

    fn utc(text: &str) -> i64 {
        wall(text).seconds()
    }

    #[test]
    fn summer_time_begins_and_ends_to_the_minute() {
        for (name, footer, at, before, after) in [
            ("Lisbon", LISBON, "2026-03-29 01:00", 0, 60),
            ("Lisbon", LISBON, "2026-10-25 01:00", 60, 0),
            ("New York", NEW_YORK, "2026-03-08 07:00", -300, -240),
            ("New York", NEW_YORK, "2026-11-01 06:00", -240, -300),
            ("Sydney", SYDNEY, "2026-04-04 16:00", 660, 600),
            ("Sydney", SYDNEY, "2026-10-03 16:00", 600, 660),
            ("Chatham", CHATHAM, "2026-04-04 14:00", 825, 765),
            ("Chatham", CHATHAM, "2026-09-26 14:00", 765, 825),
            // Many years ahead.
            ("Lisbon", LISBON, "2041-03-31 01:00", 0, 60),
            ("New York", NEW_YORK, "2050-11-06 06:00", -240, -300),
            ("Sydney", SYDNEY, "2039-10-01 16:00", 600, 660),
        ] {
            let (zone, at) = (by_rule(footer), utc(at));
            let offsets = (zone.offset(at - 1) / 60, zone.offset(at) / 60);
            assert_eq!(offsets, (before, after), "{name}");
        }
    }

    #[test]
    fn a_new_year_in_the_summer_stays_in_the_summer() {
        let sydney = by_rule(SYDNEY);
        for at in ["2026-12-31 12:59", "2026-12-31 13:00", "2027-01-01 00:00", "2027-02-01 00:00"] {
            assert_eq!(sydney.offset(utc(at)), 11 * 60 * 60, "{at}");
        }
    }

    #[test]
    fn half_hours_are_kept() {
        let at = utc("2026-12-28 08:00");
        for (footer, expected) in [
            (DELHI, "2026-12-28 13:30"),
            (KATHMANDU, "2026-12-28 13:45"),
            (CHATHAM, "2026-12-28 21:45"),
            (BANGKOK, "2026-12-28 15:00"),
            ("<-0330>3:30", "2026-12-28 04:30"),
        ] {
            assert_eq!(by_rule(footer).wall(at), wall(expected), "{footer}");
        }
    }

    #[test]
    fn a_typed_time_finds_its_moment() {
        let lisbon = by_rule(LISBON);
        for (typed, expected) in [
            ("2026-07-01 12:00", Meaning::One(utc("2026-07-01 11:00"))),
            ("2026-12-28 08:00", Meaning::One(utc("2026-12-28 08:00"))),
            ("2026-03-29 00:59", Meaning::One(utc("2026-03-29 00:59"))),
            ("2026-03-29 01:30", Meaning::Never(utc("2026-03-29 01:30"))),
            ("2026-03-29 02:00", Meaning::One(utc("2026-03-29 01:00"))),
            ("2026-10-25 01:30", Meaning::Twice(utc("2026-10-25 00:30"), utc("2026-10-25 01:30"))),
            ("2026-10-25 02:00", Meaning::One(utc("2026-10-25 02:00"))),
        ] {
            assert_eq!(lisbon.meaning(wall(typed)), expected, "{typed}");
        }
        // Half an hour after a jump that takes an hour.
        let skipped = lisbon.meaning(wall("2026-03-29 01:30")).moment();
        assert_eq!(lisbon.wall(skipped), wall("2026-03-29 02:30"));
        // Every quarter of an hour of a year comes back, except for the four in the jump.
        for footer in [LISBON, NEW_YORK, SYDNEY, CHATHAM, KATHMANDU] {
            let (zone, start) = (by_rule(footer), utc("2027-01-01 00:00"));
            let quarters = (0..365 * 96).map(|quarter| Wall::from_seconds(start + quarter * 900));
            let lost = quarters.filter(|wall| zone.wall(zone.meaning(*wall).moment()) != *wall);
            assert_eq!(lost.count(), if footer == KATHMANDU { 0 } else { 4 }, "{footer}");
        }
    }

    #[test]
    fn the_list_of_changes_comes_before_the_rule() {
        let (first, second) = (utc("2000-01-01 00:00"), utc("2020-01-01 00:00"));
        let bytes = file(&[1_800, 3_600, 7_200], &[(first, 1), (second, 2)], "ABC-3");
        let zone = Zone::read(&bytes).unwrap();
        let offsets = [first - 1, first, second - 1, second].map(|at| zone.offset(at));
        // The rule begins with the last change, whatever its type says.
        assert_eq!(offsets, [1_800, 3_600, 3_600, 10_800]);
        let bytes = file(&[1_800, 3_600, 7_200], &[(first, 1), (second, 2)], "");
        assert_eq!(Zone::read(&bytes).unwrap().offset(second), 7_200, "no rule");
    }

    #[test]
    fn a_list_of_changes_is_enough() {
        let zone = Zone::from_changes(0, vec![(10, 3_600), (20, 0)]).unwrap();
        assert_eq!(
            [9, 10, 19, 20, i64::MAX / 2].map(|at| zone.offset(at)),
            [0, 3_600, 3_600, 0, 0]
        );
        assert_eq!(Zone::from_changes(3_600, Vec::new()).unwrap().offset(0), 3_600);
        for changes in [vec![(20, 0), (10, 0)], vec![(10, 0), (10, 1)], vec![(10, 200_000)]] {
            assert_eq!(Zone::from_changes(0, changes.clone()), None, "{changes:?}");
        }
        assert_eq!(Zone::from_changes(-200_000, Vec::new()), None);
    }

    #[test]
    fn rules_of_every_form_are_read() {
        let summer = |begins, ends| Summer { offset: -7_200, begins, ends };
        let rule = Rule::read("<-03>3<-02>,M3.5.0/-2,M10.5.0/-1").unwrap();
        let at = |month, time| Change { day: On::Week(month, 5, 0), time: time * 3_600 };
        assert_eq!(rule, Rule { usual: -10_800, summer: Some(summer(at(3, -2), at(10, -1))) });
        // Summer time during the whole year.
        let always = by_rule("XXX3EDT4,0/0,J365/23");
        for at in ["2026-01-01 04:00", "2026-07-01 00:00", "2026-12-31 23:00"] {
            assert_eq!(always.offset(utc(at)), -4 * 3_600, "{at}");
        }
        let leap = |text: &str, year| Text(text).change().unwrap().at(year);
        assert_eq!(leap(",J60/0", 2028), utc("2028-03-01 00:00"));
        assert_eq!(leap(",J60/0", 2027), utc("2027-03-01 00:00"));
        assert_eq!(leap(",59/0", 2028), utc("2028-02-29 00:00"));
        assert_eq!(leap(",M10.4.4/50", 2026), utc("2026-10-24 02:00"));
    }

    #[test]
    fn damaged_files_are_refused() {
        let whole = file(&[0, 3_600], &[(5, 1)], LISBON);
        assert!(Zone::read(&whole).is_some());
        for length in 0..whole.len() {
            assert_eq!(Zone::read(&whole[..length]), None, "{length}");
        }
        for footer in ["W", "WET", "WET0WEST", "WET0WEST,M3.5.0", "WET0WEST,M13.5.0,M1.1.0", "A B"]
        {
            assert_eq!(Zone::read(&file(&[0], &[], footer)), None, "{footer}");
        }
        assert_eq!(Zone::read(&file(&[0], &[(5, 0), (5, 0)], "")), None, "not in order");
        assert_eq!(Zone::read(&file(&[0], &[(5, 1)], "")), None, "no such type");
        assert_eq!(Zone::read(&file(&[200_000], &[], "")), None, "no such place");
        // Counts that do not fit into the file.
        let mut wrong = whole.clone();
        wrong[32..36].fill(0xff);
        assert_eq!(Zone::read(&wrong), None);
        assert_eq!(Zone::read(b"TZif"), None);
    }
}
