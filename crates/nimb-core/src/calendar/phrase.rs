//! Understands an event written in one line, in Russian and in English.
//!
//! "Созвон завтра в 15:00 на час", "dentist 5 Jan 9am". What is understood leaves the line, and
//! the rest is the title. Nothing here has to be right every time: the result is shown while the
//! user types, and every part of it can be corrected. Text in quotes always stays in the title.

use std::ops::Range;

use super::{
    date::{Date, Moment},
    event::Repeat,
};

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;
/// How long an event is if the line does not say it.
const USUAL: i64 = HOUR;
/// Nobody types more into this line, and a pasted page must not cost anything.
const LONGEST: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phrase {
    /// What was not understood as something else. It can be empty.
    pub title: String,
    /// A web address in the line.
    pub address: String,
    pub start: Moment,
    /// The first minute after it, as in an event.
    pub end: Moment,
    pub all_day: bool,
    pub repeat: Repeat,
    /// Minutes before the start.
    pub alarm: Option<u32>,
}

/// Reads the line. `day` is used if it names no day. `month_first` says how `1/5` is meant.
pub fn read(text: &str, now: Moment, day: Date, month_first: bool) -> Phrase {
    let mut end = text.len().min(LONGEST);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut reader = Reader::new(&text[..end], now, month_first);
    reader.read();
    reader.finish(day)
}

/// A day that was typed by itself, such as `5 Jan`, `tomorrow` or `05.01`.
pub fn day(text: &str, today: Date, month_first: bool) -> Option<Date> {
    let phrase = Reader::new(text, Moment::new(today, 0), month_first);
    let ((date, _), next) = phrase.date(0)?;
    (next == phrase.tokens.len()).then_some(date)
}

/// A time that was typed by itself, such as `15:00`, `9am` or `15`, in minutes of the day.
pub fn time(text: &str) -> Option<u16> {
    let phrase = Reader::new(text, Moment::new(Date::from_days(0), 0), false);
    let at = phrase.skip(0, &["в", "at", "до", "until"]);
    let (clock, next) = phrase.clock(at, Before::Sure)?;
    // Nobody corrects a time into the other half of the day without saying so.
    let exact = Clock { exact: true, ..clock };
    let minutes = u16::try_from(exact.minutes(true)).ok()?;
    (next == phrase.tokens.len()).then_some(minutes % (24 * 60))
}

/// Whether the first number of `1/5` is the month there.
pub fn month_comes_first(language: &str) -> bool {
    let region = language.split(['-', '_']).rfind(|part| part.len() == 2);
    region.is_some_and(|region| ["US", "PH", "FM", "MH", "PW"].contains(&region))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// Its value and how many digits it was written with.
    Number(u32, usize),
    /// In small letters and without `ё`.
    Word(String),
    Sign(char),
    /// An address or a quoted text. Nothing is looked for in it.
    Closed,
}

#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    place: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Morning,
    Day,
    Evening,
    Night,
}

/// A time as it was said.
#[derive(Debug, Clone, Copy)]
struct Clock {
    hour: u32,
    minute: u32,
    half: Option<Half>,
    /// Written as `15:00` or `03`, which leaves no doubt.
    exact: bool,
}

#[derive(Debug, Clone, Copy)]
enum Amount {
    Minutes(i64),
    Days(i64),
    Months(i64),
}

/// What stood before a time, and how sure it makes that a number is an hour.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Nothing,
    /// "в 3" is an hour.
    Sure,
    /// "с 3 друзьями" is not.
    Unsure,
}

struct Reader<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    taken: Vec<Range<usize>>,
    address: String,
    now: Moment,
    month_first: bool,
    /// A line in Russian uses the clock of 24 hours.
    russian: bool,
    day: Option<Date>,
    /// The last day, if there are several.
    until: Option<Date>,
    start: Option<Clock>,
    end: Option<Clock>,
    /// "через час" gives both the day and the time.
    moment: Option<Moment>,
    length: Option<Amount>,
    whole: bool,
    repeat: Repeat,
    alarm: Option<u32>,
}

type Found<T> = Option<(T, usize)>;

impl<'a> Reader<'a> {
    fn new(text: &'a str, now: Moment, month_first: bool) -> Self {
        let (tokens, address) = tokens(text);
        let russian = text.chars().any(|letter| ('А'..='я').contains(&letter));
        Self {
            text,
            taken: address.iter().map(|(place, _)| place.clone()).collect(),
            address: address.map(|(_, address)| address).unwrap_or_default(),
            tokens,
            now,
            month_first,
            russian,
            day: None,
            until: None,
            start: None,
            end: None,
            moment: None,
            length: None,
            whole: false,
            repeat: Repeat::Never,
            alarm: None,
        }
    }

    fn read(&mut self) {
        let mut at = 0;
        while at < self.tokens.len() {
            let next = if self.begins(at) { self.step(at) } else { None };
            match next {
                Some(next) if next > at && self.ends(next) => {
                    self.taken.push(self.tokens[at].place.start..self.tokens[next - 1].place.end);
                    at = next;
                }
                _ => at += 1,
            }
        }
    }

    // --- Looking at the tokens ---

    fn word(&self, at: usize) -> &str {
        match self.tokens.get(at).map(|token| &token.kind) {
            Some(Kind::Word(word)) => word,
            _ => "",
        }
    }

    fn is(&self, at: usize, words: &[&str]) -> bool {
        let word = self.word(at);
        !word.is_empty() && words.contains(&word)
    }

    /// The next position, one further if there is one of these words.
    fn skip(&self, at: usize, words: &[&str]) -> usize {
        at + usize::from(self.is(at, words))
    }

    fn sign(&self, at: usize, signs: &[char]) -> bool {
        matches!(self.tokens.get(at).map(|token| &token.kind), Some(Kind::Sign(sign)) if signs.contains(sign))
    }

    fn digits(&self, at: usize) -> Option<(u32, usize)> {
        match self.tokens.get(at)?.kind {
            Kind::Number(value, digits) => Some((value, digits)),
            _ => None,
        }
    }

    /// Whether nothing stands between this token and the one before it.
    fn glued(&self, at: usize) -> bool {
        at > 0
            && self
                .tokens
                .get(at)
                .is_some_and(|token| token.place.start == self.tokens[at - 1].place.end)
    }

    /// Not in the middle of "B12" or "1.2.3".
    fn begins(&self, at: usize) -> bool {
        if !self.glued(at) {
            return true;
        }
        match self.tokens[at - 1].kind {
            Kind::Sign(sign) => !(".:/-+#$".contains(sign) && at > 1 && self.glued(at - 1)),
            _ => false,
        }
    }

    fn ends(&self, at: usize) -> bool {
        if at >= self.tokens.len() || !self.glued(at) {
            return true;
        }
        match self.tokens[at].kind {
            // A sign that something else hangs on, as in "1.2.3" and "50%".
            Kind::Sign('%') => false,
            Kind::Sign(sign) => !(".:/-".contains(sign) && self.glued(at + 1)),
            Kind::Closed => true,
            _ => false,
        }
    }

    // --- What a line can say ---

    fn step(&mut self, at: usize) -> Option<usize> {
        if let Some(next) = self.all_day(at) {
            self.whole = true;
            return Some(next);
        }
        if self.repeat == Repeat::Never
            && let Some(((repeat, day), next)) = self.repeats(at)
        {
            self.repeat = repeat;
            if self.day.is_none() {
                self.day = day;
            }
            return Some(next);
        }
        if self.alarm.is_none()
            && let Some((minutes, next)) = self.reminder(at)
        {
            self.alarm = Some(minutes);
            return Some(next);
        }
        if self.length.is_none()
            && let Some((amount, next)) = self.lasts(at)
        {
            self.length = Some(amount);
            return Some(next);
        }
        let empty = self.day.is_none() && self.start.is_none() && self.moment.is_none();
        if empty && let Some((amount, next)) = self.after(at) {
            match amount {
                Amount::Minutes(minutes) => self.moment = Some(self.now.plus(minutes)),
                Amount::Days(days) => self.day = Some(self.now.date.plus(days)),
                Amount::Months(months) => self.day = Some(self.now.date.plus_months(months)),
            }
            return Some(next);
        }
        // "в 10.10" is a time, "10.10" is a day.
        let time_first = self.is(at, &["в", "во", "к", "at"]);
        let mut order = [Self::take_day, Self::take_time];
        if time_first {
            order.reverse();
        }
        order.into_iter().find_map(|take| take(self, at))
    }

    fn all_day(&self, at: usize) -> Option<usize> {
        let at = self.skip(at, &["на"]);
        if self.is(at, &["весь", "целый"]) && self.is(at + 1, &["день"]) {
            return Some(at + 2);
        }
        if self.is(at, &["all"]) {
            let next = at + 1 + usize::from(self.sign(at + 1, &['-']));
            return self.is(next, &["day"]).then_some(next + 1);
        }
        None
    }

    fn repeats(&self, at: usize) -> Found<(Repeat, Option<Date>)> {
        let single = [
            ("ежедневно", Repeat::Daily),
            ("еженедельно", Repeat::Weekly),
            ("ежемесячно", Repeat::Monthly),
            ("ежегодно", Repeat::Yearly),
        ];
        if let Some((_, repeat)) = single.iter().find(|(word, _)| self.is(at, &[word])) {
            return Some(((*repeat, None), at + 1));
        }
        let weekly = |day: u8| (Repeat::Weekly, Some(self.coming(day, true)));
        if self.is(at, &["каждый", "каждую", "каждое", "every", "each"]) {
            let next = at + 1;
            if self.is(next, &["будний", "рабочий", "working", "business"]) {
                let done = self.is(next + 1, &["день", "day"]).then_some(next + 2)?;
                return Some(((Repeat::Workdays, None), done));
            }
            let repeat = match self.word(next) {
                "день" | "day" => Repeat::Daily,
                "неделю" | "week" => Repeat::Weekly,
                "месяц" | "month" => Repeat::Monthly,
                "год" | "year" => Repeat::Yearly,
                "weekday" | "workday" => Repeat::Workdays,
                word => return weekday(word).map(|day| (weekly(day), next + 1)),
            };
            return Some(((repeat, None), next + 1));
        }
        let next = self.skip(at, &["по", "on"]);
        if self.is(next, &["будням", "weekdays", "workdays"]) {
            return Some(((Repeat::Workdays, None), next + 1));
        }
        let several = [
            ("понедельникам", "mondays"),
            ("вторникам", "tuesdays"),
            ("средам", "wednesdays"),
            ("четвергам", "thursdays"),
            ("пятницам", "fridays"),
            ("субботам", "saturdays"),
            ("воскресеньям", "sundays"),
        ];
        let day = several.iter().position(|(russian, english)| self.is(next, &[russian, english]));
        day.map(|day| (weekly(day as u8), next + 1))
    }

    /// "напомнить за 10 минут", "remind me 10 minutes before".
    fn reminder(&self, at: usize) -> Found<u32> {
        let word = self.word(at);
        let (amount, next) = if word.starts_with("напомн") || word.starts_with("напомин")
        {
            let next = self.skip(at + 1, &["мне"]);
            self.is(next, &["за"]).then(|| self.amount(next + 1))??
        } else if ["remind", "reminder", "alert", "alarm"].contains(&word) {
            let (amount, next) = self.amount(self.skip(at + 1, &["me"]))?;
            (amount, self.skip(next, &["before", "earlier", "prior", "ahead"]))
        } else if self.is(at, &["с", "with"]) && !self.word(at + 1).is_empty() {
            let (minutes, next) = self.reminder(at + 1)?;
            return Some((minutes, next));
        } else {
            return None;
        };
        let minutes = match amount {
            Amount::Minutes(minutes) => minutes,
            Amount::Days(days) => days * DAY,
            Amount::Months(_) => return None,
        };
        Some((u32::try_from(minutes).ok()?, next))
    }

    /// "на час", "for 30 min", and also "30 min" without a word before it.
    fn lasts(&self, at: usize) -> Found<Amount> {
        if self.is(at, &["на", "for"]) {
            return self.amount(at + 1);
        }
        self.digits(at)?;
        let (amount, next) = self.amount(at)?;
        // One letter is too little: "2 м ткани".
        let clear = self.word(next - 1).chars().count() > 1 || self.is(next - 1, &["ч", "h"]);
        // "3 часа ночи" is a time of the day.
        let time = half(self.word(next)).is_some();
        (matches!(amount, Amount::Minutes(_)) && clear && !time).then_some((amount, next))
    }

    /// "через 2 часа", "in a week".
    fn after(&self, at: usize) -> Found<Amount> {
        self.is(at, &["через", "in"]).then(|| self.amount(at + 1))?
    }

    /// An amount of time: "час", "полтора часа", "1,5 ч", "1h 30m", "two weeks".
    fn amount(&self, at: usize) -> Found<Amount> {
        match self.word(at) {
            "полчаса" => return Some((Amount::Minutes(30), at + 1)),
            "полтора" if self.is(at + 1, &["часа"]) => {
                return Some((Amount::Minutes(90), at + 2));
            }
            "half" => {
                let next = self.skip(at + 1, &["an", "a"]);
                return self.is(next, &["hour"]).then_some((Amount::Minutes(30), next + 1));
            }
            _ => {}
        }
        // Tenths, so "1,5" stays a whole number.
        let (tenths, next) = if let Some((value, digits)) = self.digits(at) {
            if digits > 4 {
                return None;
            }
            let part = self.sign(at + 1, &['.', ',']) && self.glued(at + 1) && self.glued(at + 2);
            match self.digits(at + 2) {
                Some((tenth, 1)) if part => (value * 10 + tenth, at + 3),
                _ => (value * 10, at + 1),
            }
        } else if self.is(at, &["a", "an"]) {
            (10, at + 1)
        } else if let Some(value) = number(self.word(at)) {
            (value * 10, at + 1)
        } else {
            (10, at)
        };
        let tenths = i64::from(tenths);
        let amount = match self.word(next) {
            "м" | "мин" | "минут" | "минута" | "минуту" | "минуты" | "m" | "min" | "mins"
            | "minute" | "minutes" => Amount::Minutes(tenths / 10),
            "ч" | "час" | "часа" | "часов" | "часик" | "h" | "hr" | "hrs" | "hour" | "hours" => {
                Amount::Minutes(tenths * HOUR / 10)
            }
            "д" | "дн" | "день" | "дня" | "дней" | "сутки" | "суток" | "d" | "day" | "days" => {
                Amount::Days(tenths / 10)
            }
            "нед" | "неделя" | "неделю" | "недели" | "недель" | "w" | "week" | "weeks" => {
                Amount::Days(tenths * 7 / 10)
            }
            "мес" | "месяц" | "месяца" | "месяцев" | "month" | "months" => {
                Amount::Months(tenths / 10)
            }
            "год" | "года" | "лет" | "year" | "years" => Amount::Months(tenths * 12 / 10),
            _ => return None,
        };
        let next = next + 1;
        // "1h 30m", "2 часа 15 минут", "an hour and 15 minutes".
        if let Amount::Minutes(hours) = amount
            && hours >= HOUR
        {
            let more = self.skip(next, &["и", "and"]);
            if self.digits(more).is_some()
                && let Some((Amount::Minutes(minutes), after)) = self.amount(more)
                && minutes < HOUR
            {
                return Some((Amount::Minutes(hours + minutes), after));
            }
        }
        // Without a number a unit of one letter is only a letter.
        let bare = next == at + 1 && self.word(at).chars().count() < 3;
        (!bare).then_some((amount, next))
    }

    // --- Days ---

    fn take_day(&mut self, at: usize) -> Option<usize> {
        if self.day.is_some() || self.moment.is_some() {
            return None;
        }
        let before = ["в", "во", "на", "к", "on", "с", "со", "from", "by"];
        let (first, next) = self.date(self.skip(at, &before))?;
        // The last day of several: "с 5 по 8 января", "5-8 января", "5 Jan to 8 Jan".
        let more = if self.is(next, &["по", "до", "to", "till", "until", "through"]) {
            Some(next + 1)
        } else {
            self.sign(next, DASHES).then_some(next + 1)
        };
        if let Some((last, after)) = more.and_then(|more| self.date(more))
            && last.0 > first.0
        {
            self.day = Some(first.0);
            self.until = Some(last.0);
            return Some(after);
        }
        self.day = Some(first.0);
        Some(next)
    }

    /// A day, and whether its year was said.
    fn date(&self, at: usize) -> Found<(Date, bool)> {
        let today = self.now.date;
        let near = |days: i64| Some(((today.plus(days), true), at + 1));
        match self.word(at) {
            "сегодня" | "today" | "tonight" => return near(0),
            "завтра" | "tomorrow" | "tmrw" | "tmr" => return near(1),
            "послезавтра" => return near(2),
            "day" if self.is(at + 1, &["after"]) && self.is(at + 2, &["tomorrow"]) => {
                return Some(((today.plus(2), true), at + 3));
            }
            _ => {}
        }
        if let Some((day, next)) = self.named_weekday(at) {
            // "пт, 5 января": the date is what counts.
            let comma = next + usize::from(self.sign(next, &[',', '.']));
            return Some(self.plain_date(comma).unwrap_or(((day, true), next)));
        }
        let (found, next) = self.plain_date(at)?;
        // "5 января, пятница".
        let comma = next + usize::from(self.sign(next, &[',']));
        let same = weekday(self.word(comma)) == Some(found.0.weekday());
        Some((found, if same { comma + 1 } else { next }))
    }

    fn named_weekday(&self, at: usize) -> Found<Date> {
        let next_week = ["следующий", "следующую", "следующее", "след", "next"];
        let this = ["этот", "эту", "это", "ближайший", "ближайшую", "ближайшее", "this"];
        if self.is(at, &next_week) {
            let day = weekday(self.word(at + 1))?;
            let monday = self.now.date.plus(7 - i64::from(self.now.date.weekday()));
            return Some((monday.plus(day.into()), at + 2));
        }
        let near = self.is(at, &this);
        let at = at + usize::from(near);
        Some((self.coming(weekday(self.word(at))?, near), at + 1))
    }

    /// The next day with this name. Who means today says so, except in "every Monday".
    fn coming(&self, day: u8, today_counts: bool) -> Date {
        let ahead = (7 + i64::from(day) - i64::from(self.now.date.weekday())) % 7;
        self.now.date.plus(if ahead == 0 && !today_counts { 7 } else { ahead })
    }

    /// A day of a month: "5 января 2027", "Jan 5th", "05.01", "2027-01-05", "5 числа".
    fn plain_date(&self, at: usize) -> Found<(Date, bool)> {
        if let Some(month) = month(self.word(at)) {
            let dot = at + 1 + usize::from(self.sign(at + 1, &['.']));
            let (day, digits) = self.digits(dot)?;
            // "May 2027" has no day, and "Jan 5:30" is a time.
            if digits > 2 || self.sign(dot + 1, &[':']) || self.is(dot + 1, &["am", "pm"]) {
                return None;
            }
            let next = self.skip(dot + 1, &["st", "nd", "rd", "th"]);
            return self.with_year(day, month, next);
        }
        let (first, digits) = self.digits(at)?;
        if let Some(found) = self.numeric_date(at, first, digits) {
            return Some(found);
        }
        if digits > 2 {
            return None;
        }
        let mut next = at + 1;
        // "5-го", "5го", "5th of".
        let ending = next + usize::from(self.sign(next, &['-']) && self.glued(next));
        let endings = ["го", "ое", "е", "st", "nd", "rd", "th"];
        let ordinal = self.glued(ending) && self.is(ending, &endings);
        if ordinal {
            next = self.skip(ending + 1, &["of"]);
        }
        if let Some(month) = month(self.word(next)) {
            let next = next + 1 + usize::from(self.sign(next + 1, &['.']) && self.glued(next + 1));
            return self.with_year(first, month, next);
        }
        // The first of two days: "5-8 января", "с 5 по 8 января".
        let more = self.sign(next, DASHES) || self.is(next, &["по"]);
        if more && matches!(self.digits(next + 1), Some((_, 1..=2))) {
            let after = self.skip(next + 2, &["го", "th"]);
            if let Some(month) = month(self.word(after)) {
                let ((date, _), _) = self.with_year(first, month, after + 1)?;
                return Some(((date, false), next));
            }
        }
        let of_month = self.is(next, &["числа"]);
        if of_month || (ordinal && self.is(ending, &["го"])) {
            let day = u8::try_from(first).ok()?;
            let month = self.now.date.first_of_month();
            // A month without this day is left out.
            let found = (0..3).find_map(|ahead| {
                let (year, month, _) = month.plus_months(ahead).parts();
                Date::new(year, month, day).filter(|date| *date >= self.now.date)
            })?;
            return Some(((found, false), next + usize::from(of_month)));
        }
        None
    }

    fn numeric_date(&self, at: usize, first: u32, digits: usize) -> Found<(Date, bool)> {
        let sign = [at + 1, at + 3];
        let part = |index: usize| {
            (self.glued(index) && self.glued(index - 1)).then(|| self.digits(index)).flatten()
        };
        let same = |signs: &[char]| self.sign(sign[0], signs);
        let (second, second_digits) = part(at + 2)?;
        let third = part(at + 4).filter(|_| self.tokens[sign[0]].kind == self.tokens[sign[1]].kind);
        let build = |year: Option<u32>, month: u32, day: u32, next: usize| {
            let (month, day) = (u8::try_from(month).ok()?, u8::try_from(day).ok()?);
            let date = match year {
                Some(year) => Date::new(i32::try_from(year).ok()?, month, day)?,
                None => self.next_such_day(month, day)?,
            };
            Some(((date, year.is_some()), next))
        };
        if same(&['-']) && digits == 4 {
            let (third, _) = third?;
            return build(Some(first), second, third, at + 5);
        }
        if digits > 2 || second_digits > 2 || !same(&['.', '/']) {
            return None;
        }
        let year = third.and_then(|(year, digits)| match digits {
            2 => Some(2000 + year),
            4 => Some(year),
            _ => None,
        });
        // "1.5" is a number and "1.05" is a day.
        if year.is_none() && same(&['.']) && second_digits != 2 {
            return None;
        }
        let (day, month) =
            if same(&['/']) && self.month_first { (second, first) } else { (first, second) };
        build(year, month, day, if year.is_some() { at + 5 } else { at + 3 })
    }

    /// The year after a day and a month, if there is one.
    fn with_year(&self, day: u32, month: u8, next: usize) -> Found<(Date, bool)> {
        let day = u8::try_from(day).ok()?;
        let comma = next + usize::from(self.sign(next, &[',']));
        if let Some((year @ 1900..=2999, 4)) = self.digits(comma) {
            let date = Date::new(i32::try_from(year).ok()?, month, day)?;
            let after = self.skip(comma + 1, &["года", "г"]);
            return Some(((date, true), after));
        }
        Some(((self.next_such_day(month, day)?, false), next))
    }

    /// This year, or the next one that has it if it is over. The 29th of February waits longer.
    fn next_such_day(&self, month: u8, day: u8) -> Option<Date> {
        let year = self.now.date.year();
        (year..year + 9)
            .find_map(|year| Date::new(year, month, day).filter(|date| *date >= self.now.date))
    }

    // --- Times ---

    fn take_time(&mut self, at: usize) -> Option<usize> {
        if self.moment.is_some() {
            return None;
        }
        if self.start.is_some() {
            // "до 16:00" only means the end if there is a beginning.
            let until = self.is(at, &["до", "till", "until", "to"]) || self.sign(at, DASHES);
            if !until || self.end.is_some() {
                return None;
            }
            let (end, next) = self.clock(at + 1, Before::Sure)?;
            self.end = Some(end);
            return Some(next);
        }
        let (before, first) = if self.is(at, &["в", "во", "к", "at"]) || self.sign(at, &['@']) {
            (Before::Sure, at + 1)
        } else if self.is(at, &["с", "со", "from", "на", "by", "около", "around"]) {
            (Before::Unsure, at + 1)
        } else {
            (Before::Nothing, at)
        };
        let range = self.range(first, before);
        if let Some(((start, end), next)) = range {
            (self.start, self.end) = (Some(start), Some(end));
            return Some(next);
        }
        let (start, next) = self.clock(first, before)?;
        self.start = Some(start);
        Some(next)
    }

    /// "с 15 до 16", "15:00-16:30", "3-4pm".
    fn range(&self, at: usize, before: Before) -> Found<(Clock, Clock)> {
        let (mut start, next) = self.clock(at, Before::Sure)?;
        let dash = self.sign(next, DASHES);
        if !dash && !self.is(next, &["до", "to", "till", "until"]) {
            return None;
        }
        let (end, next) = self.clock(next + 1, Before::Sure)?;
        if start.half.is_none() && !start.exact {
            start.half = end.half.filter(|_| start.hour <= 12);
            // "11-1pm" begins in the morning.
            let later = |clock: Clock| clock.minutes(self.russian);
            if start.half.is_some() && later(start) >= later(end) {
                start.half = Some(Half::Morning);
            }
        }
        let clear = [start, end].iter().any(|clock| clock.exact || clock.half.is_some());
        // "10-12 человек" are not hours, "обед 13-14" are.
        let alone = self.word(next).is_empty()
            || self.is(next, &["в", "во", "на", "с", "со", "у", "at", "on", "in", "with"])
            || self.date(next).is_some();
        let hours = start.hour >= 7 && end.hour > start.hour && alone;
        (clear || hours || before != Before::Nothing).then_some(((start, end), next))
    }

    fn clock(&self, at: usize, before: Before) -> Found<Clock> {
        let exact = |hour, minute| Clock { hour, minute, half: None, exact: true };
        match self.word(at) {
            "полдень" | "noon" | "midday" => return Some((exact(12, 0), at + 1)),
            "полночь" | "midnight" => return Some((exact(0, 0), at + 1)),
            "утром" => return Some((exact(9, 0), at + 1)),
            "вечером" => return Some((exact(19, 0), at + 1)),
            // "в половине третьего" and "в полтретьего" are half past two.
            "половине" | "половину" => {
                let hour = started_hour(self.word(at + 1))?;
                return Some(self.with_half(guess(hour, 30), at + 2));
            }
            "half" if self.is(at + 1, &["past"]) => {
                let hour = self.digits(at + 2).map(|(value, _)| value);
                let hour = hour.or_else(|| number(self.word(at + 2))).filter(|hour| *hour <= 12)?;
                return Some(self.with_half(guess(hour, 30), at + 3));
            }
            "час" if before == Before::Sure => {
                return Some(self.with_half(guess(1, 0), at + 1));
            }
            word => {
                if let Some(hour) = word.strip_prefix("пол").and_then(started_hour) {
                    return Some(self.with_half(guess(hour, 30), at + 1));
                }
            }
        }
        let (hour, digits) = match self.digits(at) {
            Some(found) => found,
            None => (number(self.word(at)).filter(|hour| *hour <= 12)?, 1),
        };
        if digits > 2 || hour > 24 {
            return None;
        }
        let mut clock = Clock { hour, minute: 0, half: None, exact: digits == 2 && hour < 10 };
        clock.exact |= hour > 12 || hour == 0;
        let mut next = at + 1;
        let mut clear = false;
        let minutes = self.digits(at + 2).filter(|(value, digits)| *digits == 2 && *value < 60);
        let glued = self.glued(at + 1) && self.glued(at + 2);
        if let Some((minute, _)) = minutes.filter(|_| glued) {
            let quarter = minute % 15 == 0 && before == Before::Sure;
            // "в 15-00" is a time, "15-30" is not.
            if self.sign(at + 1, &[':', '.']) || (self.sign(at + 1, &['-']) && quarter) {
                clock.minute = minute;
                clock.exact |= self.russian;
                (next, clear) = (at + 3, true);
            }
        }
        if hour == 24 && clock.minute > 0 {
            return None;
        }
        if !clear && self.is(next, &["час", "часа", "часов", "ч", "o'clock", "oclock"])
        {
            next += 1;
            clear = before != Before::Nothing;
            // "в 3 часа 30 минут".
            let minutes = self.digits(next).filter(|(value, _)| *value < 60);
            if let Some((minute, _)) = minutes
                && self.is(next + 1, &["минут", "минуты", "минуту", "мин", "м"])
            {
                (clock.minute, next, clear) = (minute, next + 2, true);
            }
        }
        let (clock, next) = self.with_half(clock, next);
        let sure = clear || clock.half.is_some() || before == Before::Sure;
        // "в 5 января" is a slip, not an hour.
        let month = !clear && clock.half.is_none() && month(self.word(next)).is_some();
        (sure && !month).then_some((clock, next))
    }

    /// The word after a time: "утра", "pm", "in the evening".
    fn with_half(&self, mut clock: Clock, at: usize) -> (Clock, usize) {
        let mut next = at;
        let mut found = half(self.word(at));
        if found.is_some() {
            next += 1;
        } else if self.is(at, &["a", "p"]) && self.sign(at + 1, &['.']) && self.is(at + 2, &["m"]) {
            found = Some(if self.is(at, &["a"]) { Half::Morning } else { Half::Day });
            next = at + 3 + usize::from(self.sign(at + 3, &['.']));
        } else if self.is(at, &["in"]) && self.is(at + 1, &["the"]) {
            found = match self.word(at + 2) {
                "morning" => Some(Half::Morning),
                "afternoon" => Some(Half::Day),
                "evening" => Some(Half::Evening),
                _ => None,
            };
            next += if found.is_some() { 3 } else { 0 };
        }
        clock.half = found;
        (clock, next)
    }

    // --- The result ---

    fn finish(self, day: Date) -> Phrase {
        let title = self.title();
        let now = self.now;
        let mut date = self.day.unwrap_or(day);
        let length = |start: Moment| match self.length {
            Some(Amount::Minutes(minutes)) => start.plus(minutes),
            Some(Amount::Days(days)) => start.plus(days.saturating_mul(DAY)),
            Some(Amount::Months(months)) => {
                Moment { date: start.date.plus_months(months), ..start }
            }
            None => start.plus(USUAL),
        };
        let has_minutes = matches!(self.length, Some(Amount::Minutes(_)));
        let start = if let Some(moment) = self.moment {
            Some(moment)
        } else if let Some(clock) = self.start.filter(|_| !self.whole) {
            let mut minutes = clock.minutes(self.russian);
            let passed = |date, minutes: i64| Moment { date, minute: 0 }.plus(minutes) < now;
            if passed(date, minutes) && date == now.date {
                let later = minutes + DAY / 2;
                if self.day.is_some() && !clock.exact && clock.half.is_none() && later < DAY {
                    // "сегодня в 7" in the afternoon means the evening.
                    minutes = later;
                } else if self.day.is_none() {
                    date = date.plus(1);
                }
            }
            Some(Moment { date, minute: 0 }.plus(minutes))
        } else if has_minutes && !self.whole {
            // An hour of something, but nobody said when.
            let next_hour = now.plus(HOUR - i64::from(now.minute) % HOUR);
            let morning = Moment::new(date, 9 * 60);
            Some(if date == now.date { next_hour } else { morning })
        } else {
            None
        };
        let (start, end, all_day) = match start {
            Some(start) => {
                let mut end = match self.end {
                    Some(clock) => self.end_after(start, clock),
                    None => length(start),
                };
                if let Some(until) = self.until {
                    end = Moment { date: until, ..end };
                }
                (start, end.max(start), false)
            }
            None => {
                let start = Moment::new(date, 0);
                let last = self.until.map(|until| Moment::new(until.plus(1), 0));
                let end = last.unwrap_or_else(|| match self.length {
                    Some(Amount::Days(_) | Amount::Months(_)) => length(start),
                    _ => start.plus(DAY),
                });
                (start, end.max(start.plus(DAY)), true)
            }
        };
        let (repeat, alarm) = (self.repeat, self.alarm);
        Phrase { title, address: self.address, start, end, all_day, repeat, alarm }
    }

    /// "с 9 до 6" ends in the evening, "с 22 до 6" on the next morning.
    fn end_after(&self, start: Moment, clock: Clock) -> Moment {
        let day = Moment { minute: 0, ..start };
        let guess = clock.minutes(self.russian);
        let plain = i64::from(clock.hour * 60 + clock.minute);
        let sure = clock.exact || clock.half.is_some();
        let evening = if sure || clock.hour >= 12 { guess } else { plain + DAY / 2 };
        let all = [guess, evening, plain + DAY, guess + DAY];
        let ends = all.into_iter().map(|minutes| day.plus(minutes));
        ends.into_iter().find(|end| *end > start).unwrap_or_else(|| start.plus(USUAL))
    }

    /// What nothing else took, with single spaces.
    fn title(&self) -> String {
        let mut taken = self.taken.clone();
        taken.sort_by_key(|range| range.start);
        let mut title = String::new();
        let mut at = 0;
        for range in taken.iter().chain([&(self.text.len()..self.text.len())]) {
            if let Some(kept) = self.text.get(at..range.start) {
                title.push_str(kept);
                title.push(' ');
            }
            at = at.max(range.end);
        }
        let words: Vec<_> = title.split_whitespace().collect();
        let mut title = words.join(" ");
        for sign in [" ,", " ;", " ."] {
            title = title.replace(sign, &sign[1..]);
        }
        let loose = |letter: char| letter.is_whitespace() || ",;:-–—.@".contains(letter);
        title.trim_matches(loose).to_owned()
    }
}

impl Clock {
    /// Minutes of the day that are most likely meant.
    fn minutes(self, russian: bool) -> i64 {
        let hour = match (self.half, self.hour) {
            (_, 13..) => self.hour,
            (Some(Half::Morning), 12) => 0,
            (Some(Half::Morning), hour) => hour,
            (Some(Half::Night), 12) => 0,
            (Some(Half::Night), hour) => hour + if hour > 6 { 12 } else { 0 },
            (Some(Half::Evening), 12) => 24,
            (Some(Half::Day | Half::Evening), hour) => hour % 12 + 12,
            // Nobody plans a call for three at night. In Russian "3:30" is written for it.
            (None, 1..=6) if !self.exact && !(russian && self.minute % 30 != 0) => self.hour + 12,
            (None, hour) => hour,
        };
        i64::from(hour * 60 + self.minute)
    }
}

fn guess(hour: u32, minute: u32) -> Clock {
    Clock { hour, minute, half: None, exact: false }
}

const DASHES: &[char] = &['-', '–', '—'];

/// The hour that has begun in "половина третьего".
fn started_hour(word: &str) -> Option<u32> {
    let hours = [
        "первого",
        "второго",
        "третьего",
        "четвертого",
        "пятого",
        "шестого",
        "седьмого",
        "восьмого",
        "девятого",
        "десятого",
        "одиннадцатого",
        "двенадцатого",
    ];
    let at = hours.iter().position(|hour| *hour == word)?;
    Some(if at == 0 { 12 } else { at as u32 })
}

fn half(word: &str) -> Option<Half> {
    Some(match word {
        "утра" | "am" => Half::Morning,
        "дня" | "pm" => Half::Day,
        "вечера" => Half::Evening,
        "ночи" => Half::Night,
        _ => return None,
    })
}

fn number(word: &str) -> Option<u32> {
    Some(match word {
        "один" | "одну" | "одна" | "one" => 1,
        "два" | "две" | "two" => 2,
        "три" | "three" => 3,
        "четыре" | "four" => 4,
        "пять" | "five" => 5,
        "шесть" | "six" => 6,
        "семь" | "seven" => 7,
        "восемь" | "eight" => 8,
        "девять" | "nine" => 9,
        "десять" | "ten" => 10,
        "одиннадцать" | "eleven" => 11,
        "двенадцать" | "twelve" => 12,
        "пятнадцать" | "fifteen" => 15,
        "двадцать" | "twenty" => 20,
        "тридцать" | "thirty" => 30,
        "сорок" | "forty" => 40,
        _ => return None,
    })
}

/// 0 is Monday.
fn weekday(word: &str) -> Option<u8> {
    Some(match word {
        "понедельник" | "понедельника" | "понедельнику" | "пн" | "monday" | "mon" => {
            0
        }
        "вторник" | "вторника" | "вторнику" | "вт" | "tuesday" | "tue" | "tues" => {
            1
        }
        "среда" | "среду" | "среды" | "среде" | "ср" | "wednesday" | "wed" => {
            2
        }
        "четверг" | "четверга" | "четвергу" | "чт" | "thursday" | "thu" | "thur" | "thurs" => {
            3
        }
        "пятница" | "пятницу" | "пятницы" | "пятнице" | "пт" | "friday" | "fri" => {
            4
        }
        "суббота" | "субботу" | "субботы" | "субботе" | "сб" | "saturday" | "sat" => {
            5
        }
        "воскресенье" | "воскресенья" | "воскресенью" | "вс" | "sunday" | "sun" => {
            6
        }
        _ => return None,
    })
}

fn month(word: &str) -> Option<u8> {
    Some(match word {
        "января" | "янв" | "january" | "jan" => 1,
        "февраля" | "фев" | "февр" | "february" | "feb" => 2,
        "марта" | "мар" | "march" | "mar" => 3,
        "апреля" | "апр" | "april" | "apr" => 4,
        "мая" | "май" | "may" => 5,
        "июня" | "июн" | "june" | "jun" => 6,
        "июля" | "июл" | "july" | "jul" => 7,
        "августа" | "авг" | "august" | "aug" => 8,
        "сентября" | "сен" | "сент" | "september" | "sep" | "sept" => 9,
        "октября" | "окт" | "october" | "oct" => 10,
        "ноября" | "ноя" | "нояб" | "november" | "nov" => 11,
        "декабря" | "дек" | "december" | "dec" => 12,
        _ => return None,
    })
}

/// The parts of the line, and the first web address in it.
fn tokens(text: &str) -> (Vec<Token>, Option<(Range<usize>, String)>) {
    let mut tokens: Vec<Token> = Vec::new();
    let mut address = None;
    let mut at = 0;
    while let Some(letter) = text[at..].chars().next() {
        let rest = &text[at..];
        let length = |fits: &dyn Fn(char) -> bool| {
            rest.find(|letter| !fits(letter)).unwrap_or(rest.len()).max(letter.len_utf8())
        };
        let (kind, size) = if letter.is_whitespace() {
            at += letter.len_utf8();
            continue;
        } else if letter.is_ascii_digit() {
            let size = length(&|letter| letter.is_ascii_digit());
            // A number that does not fit is longer than any that means something here.
            (Kind::Number(rest[..size].parse().unwrap_or(u32::MAX), size), size)
        } else if let Some(size) = address_length(rest) {
            if address.is_none() {
                address = Some((at..at + size, rest[..size].to_owned()));
            }
            (Kind::Closed, size)
        } else if letter.is_alphabetic() {
            let size = length(&|letter| letter.is_alphabetic() || letter == '\'');
            let word = rest[..size].to_lowercase().replace('ё', "е");
            (Kind::Word(word), size)
        } else if let Some(size) = quoted_length(rest, letter) {
            (Kind::Closed, size)
        } else {
            (Kind::Sign(letter), letter.len_utf8())
        };
        tokens.push(Token { kind, place: at..at + size });
        at += size;
    }
    (tokens, address)
}

fn address_length(rest: &str) -> Option<usize> {
    let size = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let address = rest[..size].trim_end_matches([',', '.', ';', ')']);
    crate::link::is_web(address).then_some(address.len())
}

fn quoted_length(rest: &str, open: char) -> Option<usize> {
    let close = match open {
        '"' => '"',
        '«' => '»',
        '“' => '”',
        _ => return None,
    };
    let inside = &rest[open.len_utf8()..];
    Some(open.len_utf8() + inside.find(close)? + close.len_utf8())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A Monday, half past two in the afternoon.
    fn now() -> Moment {
        Moment::new(Date::new(2026, 12, 28).unwrap(), 14 * 60 + 30)
    }

    /// The title, and the times as `12-29 15:00 > 12-29 16:00`, or days without a time.
    fn understood(text: &str) -> (String, String) {
        let phrase = read(text, now(), now().date, false);
        let day = |date: Date| {
            let text = date.to_string();
            if date.year() == 2026 { text[5..].to_owned() } else { text[2..].to_owned() }
        };
        let times = if phrase.all_day {
            let last = phrase.end.plus(-1).date;
            if last == phrase.start.date {
                day(last)
            } else {
                format!("{} > {}", day(phrase.start.date), day(last))
            }
        } else {
            let point = |moment: Moment| format!("{} {}", day(moment.date), moment.clock());
            format!("{} > {}", point(phrase.start), point(phrase.end))
        };
        (phrase.title, times)
    }

    #[test]
    fn lines_are_understood() {
        for (text, title, times) in [
            // The examples of the plan.
            ("Созвон завтра в 15:00 на час", "Созвон", "12-29 15:00 > 12-29 16:00"),
            ("обед в пятницу 13:30", "обед", "27-01-01 13:30 > 27-01-01 14:30"),
            ("dentist 5 Jan 9am", "dentist", "27-01-05 09:00 > 27-01-05 10:00"),
            // Days.
            ("Отпуск", "Отпуск", "12-28"),
            ("Сдать отчёт послезавтра", "Сдать отчёт", "12-30"),
            ("в среду кино в 19:00", "кино", "12-30 19:00 > 12-30 20:00"),
            ("Планёрка в понедельник в 10", "Планёрка", "27-01-04 10:00 > 27-01-04 11:00"),
            ("Обед в следующую среду", "Обед", "27-01-06"),
            ("lunch next friday at noon", "lunch", "27-01-08 12:00 > 27-01-08 13:00"),
            ("lunch this fri at 1", "lunch", "27-01-01 13:00 > 27-01-01 14:00"),
            ("Врач через неделю в 11", "Врач", "27-01-04 11:00 > 27-01-04 12:00"),
            ("Звонок через 2 часа", "Звонок", "12-28 16:30 > 12-28 17:30"),
            ("Call Bob in 30 min for 15 min", "Call Bob", "12-28 15:00 > 12-28 15:15"),
            ("День рождения 8 марта", "День рождения", "27-03-08"),
            ("Концерт 31.12 20:00", "Концерт", "12-31 20:00 > 12-31 21:00"),
            ("Концерт 05.01.2027 в 20:00", "Концерт", "27-01-05 20:00 > 27-01-05 21:00"),
            ("Release 2027-02-10", "Release", "27-02-10"),
            ("Party on Jan 5th, 2028 at 7pm", "Party", "28-01-05 19:00 > 28-01-05 20:00"),
            ("Оплата 5 числа", "Оплата", "27-01-05"),
            ("Оплата 30-го", "Оплата", "12-30"),
            ("Встреча пт, 8 января 12:00", "Встреча", "27-01-08 12:00 > 27-01-08 13:00"),
            ("Встреча 8 января, пятница", "Встреча", "27-01-08"),
            // Several days.
            ("Поездка с 5 по 8 января", "Поездка", "27-01-05 > 27-01-08"),
            ("Поездка 5-8 января", "Поездка", "27-01-05 > 27-01-08"),
            ("Trip 5 Jan - 8 Jan", "Trip", "27-01-05 > 27-01-08"),
            ("Trip from friday to sunday", "Trip", "27-01-01 > 27-01-03"),
            ("Отпуск с 11 января на 2 недели", "Отпуск", "27-01-11 > 27-01-24"),
            // Times.
            ("Кофе завтра в 3", "Кофе", "12-29 15:00 > 12-29 16:00"),
            ("Кофе завтра в три часа дня", "Кофе", "12-29 15:00 > 12-29 16:00"),
            ("Поезд завтра в 3 часа ночи", "Поезд", "12-29 03:00 > 12-29 04:00"),
            ("Поезд завтра в 05:40", "Поезд", "12-29 05:40 > 12-29 06:40"),
            ("Ужин завтра в 8 вечера", "Ужин", "12-29 20:00 > 12-29 21:00"),
            ("Ужин завтра в полвосьмого вечера", "Ужин", "12-29 19:30 > 12-29 20:30"),
            ("Обед завтра в час", "Обед", "12-29 13:00 > 12-29 14:00"),
            ("Созвон завтра в 15-00", "Созвон", "12-29 15:00 > 12-29 16:00"),
            ("Созвон завтра в 13.30", "Созвон", "12-29 13:30 > 12-29 14:30"),
            ("Call tomorrow 3:30", "Call", "12-29 15:30 > 12-29 16:30"),
            ("Call tomorrow at 11 a.m.", "Call", "12-29 11:00 > 12-29 12:00"),
            ("Ужин сегодня в 7", "Ужин", "12-28 19:00 > 12-28 20:00"),
            ("Созвон в 9", "Созвон", "12-29 09:00 > 12-29 10:00"),
            ("Созвон в 16", "Созвон", "12-28 16:00 > 12-28 17:00"),
            // Beginning and end.
            ("Работа завтра с 9 до 6", "Работа", "12-29 09:00 > 12-29 18:00"),
            ("Дежурство завтра с 22 до 6", "Дежурство", "12-29 22:00 > 12-30 06:00"),
            ("Обед завтра 13-14", "Обед", "12-29 13:00 > 12-29 14:00"),
            ("Workshop tomorrow 3-4:30pm", "Workshop", "12-29 15:00 > 12-29 16:30"),
            ("Workshop tomorrow 11-1pm", "Workshop", "12-29 11:00 > 12-29 13:00"),
            ("Workshop tomorrow from 10 to 12", "Workshop", "12-29 10:00 > 12-29 12:00"),
            ("Урок завтра 10:00–11:30 с Ильёй", "Урок с Ильёй", "12-29 10:00 > 12-29 11:30"),
            // How long.
            ("Бег завтра в 8 на полчаса", "Бег", "12-29 08:00 > 12-29 08:30"),
            ("Бег завтра в 8 на 1,5 часа", "Бег", "12-29 08:00 > 12-29 09:30"),
            ("Бег завтра в 8 на полтора часа", "Бег", "12-29 08:00 > 12-29 09:30"),
            ("Run tomorrow 8am for 1h 30m", "Run", "12-29 08:00 > 12-29 09:30"),
            ("Run tomorrow 8am 45 min", "Run", "12-29 08:00 > 12-29 08:45"),
            ("Run tomorrow for an hour", "Run", "12-29 09:00 > 12-29 10:00"),
            ("Конференция завтра весь день", "Конференция", "12-29"),
            ("Offsite tomorrow all-day", "Offsite", "12-29"),
        ] {
            assert_eq!(understood(text), (title.to_owned(), times.to_owned()), "{text}");
        }
    }

    #[test]
    fn what_only_looks_like_a_time_stays_in_the_title() {
        for text in [
            "Встреча с 3 друзьями",
            "Заказ на 5 человек",
            "Купить 1.5 литра молока",
            "Купить 2-3 яблока",
            "План на 2027",
            "Релиз 1.2.3",
            "Дом B12",
            "Созвон с Машей",
            "iPhone 17 Pro",
            "Скидка 50%",
            "May day",
            "«Завтра в 15:00»",
        ] {
            assert_eq!(understood(text), (text.to_owned(), "12-28".to_owned()), "{text}");
        }
    }

    #[test]
    fn repeats_and_reminders() {
        let of = |text| {
            let phrase = read(text, now(), now().date, false);
            let start = format!("{} {}", phrase.start.date, phrase.start.clock());
            (phrase.title, phrase.repeat, phrase.alarm, start)
        };
        for (text, title, repeat, alarm, start) in [
            ("Зарядка каждый день в 8", "Зарядка", Repeat::Daily, None, "2026-12-29 08:00"),
            ("Стендап по будням в 10:00", "Стендап", Repeat::Workdays, None, "2026-12-29 10:00"),
            ("Йога по средам в 19:00", "Йога", Repeat::Weekly, None, "2026-12-30 19:00"),
            ("Sync every monday at 3pm", "Sync", Repeat::Weekly, None, "2026-12-28 15:00"),
            ("Rent every month", "Rent", Repeat::Monthly, None, "2026-12-28 00:00"),
            ("ДР Маши 8 марта каждый год", "ДР Маши", Repeat::Yearly, None, "2027-03-08 00:00"),
            (
                "Созвон завтра в 15:00 напомнить за 10 минут",
                "Созвон",
                Repeat::Never,
                Some(10),
                "2026-12-29 15:00",
            ),
            (
                "Flight tomorrow 6am remind me 2 hours before",
                "Flight",
                Repeat::Never,
                Some(120),
                "2026-12-29 06:00",
            ),
            (
                "Напомнить купить хлеб",
                "Напомнить купить хлеб",
                Repeat::Never,
                None,
                "2026-12-28 00:00",
            ),
        ] {
            assert_eq!(of(text), (title.to_owned(), repeat, alarm, start.to_owned()), "{text}");
        }
    }

    #[test]
    fn an_address_leaves_the_title() {
        let phrase =
            read("Созвон https://zoom.us/j/1?pwd=2 завтра в 15:00", now(), now().date, false);
        assert_eq!((&*phrase.title, &*phrase.address), ("Созвон", "https://zoom.us/j/1?pwd=2"));
        assert_eq!(phrase.start, Moment::new(now().date.plus(1), 15 * 60));
    }

    #[test]
    fn the_chosen_day_is_used_and_slashes_follow_the_region() {
        let chosen = now().date.plus(10);
        let phrase = read("Кофе в 9", now(), chosen, false);
        assert_eq!(phrase.start, Moment::new(chosen, 9 * 60));
        let date = |month_first| read("Call 1/5", now(), chosen, month_first).start.date;
        assert_eq!((date(false).month(), date(true).month()), (5, 1));
        assert!(month_comes_first("en-US") && !month_comes_first("en-GB"));
        assert!(!month_comes_first("ru") && !month_comes_first(""));
    }

    #[test]
    fn nonsense_never_panics() {
        let parts = [
            "в",
            "с",
            "до",
            "на",
            "через",
            "за",
            "at",
            "in",
            "for",
            "every",
            "next",
            "half",
            "past",
            "0",
            "00",
            "24",
            "25",
            "99",
            "5",
            "31",
            "2027",
            "99999999999999999999",
            ":",
            ".",
            ",",
            "/",
            "-",
            "—",
            "@",
            "%",
            "\"",
            "«",
            "»",
            "a",
            "m",
            "am",
            "pm",
            "час",
            "часов",
            "мин",
            "дней",
            "недель",
            "января",
            "feb",
            "пт",
            "monday",
            "завтра",
            "th",
            "го",
            "числа",
            "напомнить",
            "remind",
            "me",
            "the",
            "https://a.b",
            "é",
            "日本",
            "🎉",
            "\u{0}",
            "\n",
            "İ",
        ];
        // A simple generator is enough: it only has to be the same every time.
        let mut seed = 7_u64;
        let mut next = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
            (seed >> 33) as usize % below
        };
        for _ in 0..60_000 {
            let mut text = String::new();
            for _ in 0..next(9) + 1 {
                text.push_str(parts[next(parts.len())]);
                if next(3) > 0 {
                    text.push(' ');
                }
            }
            let phrase = read(&text, now(), now().date, next(2) == 0);
            assert!(phrase.end >= phrase.start, "{text}");
            let _ = (day(&text, now().date, false), time(&text));
        }
        let _ = read(&"🎉".repeat(1000), now(), now().date, false);
    }
}
