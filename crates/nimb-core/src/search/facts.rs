//! What Wikidata knows about something, as one line that answers the question.

use super::question::Fact;
use crate::calendar::date::Date;

/// More names than this do not fit into one line.
const MOST_NAMES: usize = 3;

/// The properties of Wikidata.
const BORN: &str = "P569";
const DIED: &str = "P570";
const GENDER: &str = "P21";
const FEMALE: &str = "Q6581072";

impl Fact {
    /// All of them are asked for at once. The first one that says something is the answer.
    pub fn properties(self) -> &'static [&'static str] {
        match self {
            Self::Age => &[BORN, DIED, GENDER],
            Self::Height => &["P2048", "P2044"],
            Self::Weight => &["P2067"],
            Self::Distance => &["P2583"],
            Self::Population => &["P1082"],
            Self::Capital => &["P36"],
            Self::Depth => &["P4511"],
            Self::Length => &["P2043"],
            Self::Area => &["P2046"],
            Self::Born => &[BORN],
            Self::Died => &[DIED],
            Self::Founded => &["P571"],
            Self::Head => &["P35"],
            Self::Government => &["P6"],
            Self::Author => &["P50"],
            Self::Director => &["P57"],
            Self::Inventor => &["P61"],
            Self::Composer => &["P86"],
        }
    }
}

/// A day, a month or only a year. What is not known is zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct When {
    /// Before the common era it is negative, and there is no year zero.
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    When(When),
    /// The unit is an entry of Wikidata.
    Amount(f64, Option<String>),
    /// Another entry, whose name has to be asked for.
    Entry(String),
    /// It is so, but nobody knows more.
    Unknown,
}

/// One statement, as far as it matters here.
#[derive(Debug, Clone, PartialEq)]
pub struct Claim {
    pub property: String,
    pub value: Value,
    /// Marked as the best one there.
    pub preferred: bool,
    /// It was true for some time only.
    pub ended: bool,
    pub since: Option<When>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// What was asked for.
    pub text: String,
    /// What stands small below it, or nothing.
    pub note: String,
}

/// The entries whose names the answer needs.
pub fn entries(fact: Fact, claims: &[Claim]) -> Vec<&str> {
    let property = |property: &&&str| claims.iter().any(|claim| claim.property == ***property);
    let Some(property) = fact.properties().iter().find(property) else { return Vec::new() };
    let mut entries = Vec::new();
    for claim in best(claims, property) {
        if let Value::Entry(entry) = &claim.value
            && !entries.contains(&entry.as_str())
        {
            entries.push(entry.as_str());
        }
    }
    entries.truncate(MOST_NAMES);
    entries
}

/// `names` are those of [`entries`]. `None` when Wikidata does not know it.
pub fn tell(
    fact: Fact,
    claims: &[Claim],
    names: &[String],
    today: Date,
    russian: bool,
) -> Option<Told> {
    if fact == Fact::Age {
        return age(claims, today, russian);
    }
    let claim = fact.properties().iter().find_map(|property| best(claims, property).next())?;
    match &claim.value {
        Value::When(when) => Some(Told { text: when.write(russian), note: String::new() }),
        Value::Amount(number, unit) => {
            let text = amount(fact, *number, unit.as_deref(), russian)?;
            let note = claim.since.filter(|_| fact == Fact::Population);
            let note = note.map(|since| When { month: 0, day: 0, ..since }.write(russian));
            Some(Told { text, note: note.unwrap_or_default() })
        }
        Value::Entry(_) => {
            let text = names.join(", ");
            (!text.is_empty()).then(|| Told { text, note: String::new() })
        }
        Value::Unknown => None,
    }
}

/// Those that count: what is still true, what is marked as the best, and then the newest.
fn best<'a>(claims: &'a [Claim], property: &str) -> impl Iterator<Item = &'a Claim> {
    let mut own: Vec<&Claim> = claims.iter().filter(|claim| claim.property == property).collect();
    let narrow = |own: &mut Vec<&Claim>, wanted: fn(&Claim) -> bool| {
        if own.iter().any(|claim| wanted(claim)) {
            own.retain(|claim| wanted(claim));
        }
    };
    narrow(&mut own, |claim| !claim.ended);
    narrow(&mut own, |claim| claim.preferred);
    let newest = own.iter().filter_map(|claim| claim.since).max();
    if newest.is_some() {
        own.retain(|claim| claim.since == newest);
    }
    own.into_iter()
}

fn age(claims: &[Claim], today: Date, russian: bool) -> Option<Told> {
    let when = |property| {
        best(claims, property).find_map(|claim| match claim.value {
            Value::When(when) => Some(when),
            _ => None,
        })
    };
    let female = best(claims, GENDER).any(|claim| claim.value == Value::Entry(FEMALE.to_owned()));
    let born = when(BORN)?;
    let (year, month, day) = today.parts();
    let died = when(DIED);
    let (low, high) = born.years_until(died.unwrap_or(When { year, month, day }))?;
    // Nobody is older. The day of the death is not known then.
    let is_dead = best(claims, DIED).next().is_some() || high > 125;
    if died.is_none() && is_dead {
        return Some(Told { text: born.write(russian), note: String::new() });
    }
    let years =
        if low == high { years(low, russian) } else { format!("{low}–{}", years(high, russian)) };
    Some(match (died, russian) {
        (None, true) => {
            let word = if female { "родилась" } else { "родился" };
            Told { text: years, note: format!("{word} {}", born.write(true)) }
        }
        (None, false) => Told { text: years, note: format!("born {}", born.write(false)) },
        (Some(died), _) => {
            let text = match (russian, female) {
                (true, true) => format!("Умерла в {years}"),
                (true, false) => format!("Умер в {years}"),
                (false, _) => format!("Died at {low}"),
            };
            Told { text, note: format!("{} — {}", born.write(russian), died.write(russian)) }
        }
    })
}

impl When {
    /// The fewest and the most full years, which differ when a day is not known.
    fn years_until(self, later: Self) -> Option<(u32, u32)> {
        let years = later.year.checked_sub(self.year)?;
        // There is no year zero.
        let years = if self.year < 0 && later.year > 0 { years - 1 } else { years };
        let years = u32::try_from(years).ok()?;
        let low = |part: u8, least: u8| if part == 0 { least } else { part };
        let before = |own: (u8, u8), other: (u8, u8)| u32::from(other < own);
        let latest = (low(self.month, 12), low(self.day, 31));
        let earliest = (low(self.month, 1), low(self.day, 1));
        let later_low = (low(later.month, 1), low(later.day, 1));
        let later_high = (low(later.month, 12), low(later.day, 31));
        Some((
            years.saturating_sub(before(latest, later_low)),
            years.saturating_sub(before(earliest, later_high)),
        ))
    }

    /// As people of that language write it.
    pub fn write(self, russian: bool) -> String {
        let year = self.year.unsigned_abs();
        let month = usize::from(self.month).checked_sub(1);
        let names = if russian { &MONTHS_RU } else { &MONTHS_EN };
        let month = month.and_then(|month| names.get(month));
        let text = match (month, self.day, russian) {
            (None, ..) if russian => format!("{year} год"),
            (None, ..) => year.to_string(),
            (Some((name, _)), 0, true) => format!("{name} {year}"),
            (Some((name, _)), 0, false) => format!("{name} {year}"),
            (Some((_, of)), day, true) => format!("{day} {of} {year}"),
            (Some((_, of)), day, false) => format!("{of} {day}, {year}"),
        };
        match (self.year < 0, russian) {
            (false, _) => text,
            (true, true) => format!("{} до н. э.", text.trim_end_matches(" год")),
            (true, false) => format!("{text} BC"),
        }
    }
}

/// Alone and after a day.
const MONTHS_RU: [(&str, &str); 12] = [
    ("январь", "января"),
    ("февраль", "февраля"),
    ("март", "марта"),
    ("апрель", "апреля"),
    ("май", "мая"),
    ("июнь", "июня"),
    ("июль", "июля"),
    ("август", "августа"),
    ("сентябрь", "сентября"),
    ("октябрь", "октября"),
    ("ноябрь", "ноября"),
    ("декабрь", "декабря"),
];
const MONTHS_EN: [(&str, &str); 12] = [
    ("January", "January"),
    ("February", "February"),
    ("March", "March"),
    ("April", "April"),
    ("May", "May"),
    ("June", "June"),
    ("July", "July"),
    ("August", "August"),
    ("September", "September"),
    ("October", "October"),
    ("November", "November"),
    ("December", "December"),
];

fn years(count: u32, russian: bool) -> String {
    let word = match (russian, count % 10, count % 100) {
        (false, ..) if count == 1 => "year",
        (false, ..) => "years",
        (true, _, 11..=14) => "лет",
        (true, 1, _) => "год",
        (true, 2..=4, _) => "года",
        _ => "лет",
    };
    format!("{count} {word}")
}

/// What a unit of Wikidata measures and how much of the basic one it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Measure {
    Metres,
    Grams,
    SquareMetres,
}

/// The entry of a unit, what it measures, how much it is, and whether it is metric.
const UNITS: &[(&str, Measure, f64, bool)] = &[
    ("Q11573", Measure::Metres, 1.0, true),
    ("Q828224", Measure::Metres, 1e3, true),
    ("Q174728", Measure::Metres, 0.01, true),
    ("Q174789", Measure::Metres, 0.001, true),
    ("Q218593", Measure::Metres, 0.0254, false),
    ("Q3710", Measure::Metres, 0.3048, false),
    ("Q253276", Measure::Metres, 1609.344, false),
    ("Q11570", Measure::Grams, 1e3, true),
    ("Q41803", Measure::Grams, 1.0, true),
    ("Q191118", Measure::Grams, 1e6, true),
    ("Q100995", Measure::Grams, 453.592_37, false),
    ("Q712226", Measure::SquareMetres, 1e6, true),
    ("Q25343", Measure::SquareMetres, 1.0, true),
    ("Q35852", Measure::SquareMetres, 1e4, true),
    ("Q232291", Measure::SquareMetres, 2_589_988.110_336, false),
];

/// The distances of the stars. In Russian after a number: one, a few, many, a part.
const FAR: &[(&str, [&str; 4], [&str; 2])] = &[
    (
        "Q531",
        ["световой год", "световых года", "световых лет", "светового года"],
        ["light-year", "light-years"],
    ),
    ("Q12129", ["парсек", "парсека", "парсеков", "парсека"], ["parsec", "parsecs"]),
    ("Q1811", ["а. е.", "а. е.", "а. е.", "а. е."], ["AU", "AU"]),
];

/// `None` when the unit is unknown, because a number without one says nothing.
fn amount(fact: Fact, value: f64, unit: Option<&str>, russian: bool) -> Option<String> {
    let Some(unit) = unit else {
        return (fact == Fact::Population).then(|| number(value, russian));
    };
    if let Some((_, ru, en)) = FAR.iter().find(|(entry, ..)| *entry == unit) {
        let written = number(value, russian);
        let whole = value.fract() == 0.0;
        // Only the last digits decide.
        let count = (value.abs() % 100.0) as u32;
        let word = match (russian, whole, count % 10, count) {
            (false, true, 1, 1) if value == 1.0 => en[0],
            (false, ..) => en[1],
            (true, false, ..) => ru[3],
            (true, _, _, 11..=14) => ru[2],
            (true, _, 1, _) => ru[0],
            (true, _, 2..=4, _) => ru[1],
            _ => ru[2],
        };
        return Some(format!("{written} {word}"));
    }
    let (_, measure, size, metric) = UNITS.iter().find(|(entry, ..)| *entry == unit)?;
    let basic = value * size;
    // Whoever reads English may think in feet, so what Wikidata has in them stays so.
    if !metric && !russian {
        let name = match unit {
            "Q218593" => "in",
            "Q3710" => "ft",
            "Q253276" => "mi",
            "Q100995" => "lb",
            _ => "sq mi",
        };
        return Some(format!("{} {name}", number(value, false)));
    }
    let (value, ru, en) = match measure {
        Measure::Metres if fact == Fact::Height && basic < 3.0 => (basic * 100.0, "см", "cm"),
        Measure::Metres if basic < 0.01 => (basic * 1e3, "мм", "mm"),
        Measure::Metres if basic < 1.0 => (basic * 100.0, "см", "cm"),
        Measure::Metres if basic >= 1e4 => (basic / 1e3, "км", "km"),
        Measure::Metres => (basic, "м", "m"),
        Measure::Grams if basic < 1e3 => (basic, "г", "g"),
        Measure::Grams if (1e6..1e18).contains(&basic) => (basic / 1e6, "т", "t"),
        Measure::Grams => (basic / 1e3, "кг", "kg"),
        Measure::SquareMetres if basic >= 1e6 => (basic / 1e6, "км²", "km²"),
        Measure::SquareMetres => (basic, "м²", "m²"),
    };
    Some(format!("{} {}", number(value, russian), if russian { ru } else { en }))
}

/// Groups of three digits, and as many places after the point as anybody reads.
fn number(value: f64, russian: bool) -> String {
    let point = if russian { ',' } else { '.' };
    if value.abs() >= 1e15 {
        let power = value.abs().log10().floor();
        let first = number(value / 10f64.powf(power), russian);
        let raised: String = format!("{power:.0}")
            .bytes()
            .filter_map(|digit| "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth(usize::from(digit.wrapping_sub(b'0'))))
            .collect();
        return format!("{first} × 10{raised}");
    }
    // A thousandth of a kilometre says nothing about the way to the Moon.
    let value = if value.abs() >= 1e5 { value.trunc() } else { value };
    let places = if value.abs() < 1.0 { 3 } else { 2 };
    let text = format!("{:.places$}", value.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let part = part.trim_end_matches('0');
    let mut written = String::new();
    if value < 0.0 {
        written.push('−');
    }
    let space = if russian { '\u{a0}' } else { ',' };
    for (place, digit) in whole.chars().enumerate() {
        if place > 0 && (whole.len() - place).is_multiple_of(3) {
            written.push(space);
        }
        written.push(digit);
    }
    if !part.is_empty() {
        written.push(point);
        written.push_str(part);
    }
    written
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn when(year: i32, month: u8, day: u8) -> When {
        When { year, month, day }
    }

    fn claim(property: &str, value: Value) -> Claim {
        Claim { property: property.to_owned(), value, preferred: false, ended: false, since: None }
    }

    fn today() -> Date {
        Date::new(2026, 12, 28).unwrap()
    }

    fn told(fact: Fact, claims: &[Claim], russian: bool) -> Option<(String, String)> {
        let told = tell(fact, claims, &[], today(), russian)?;
        Some((told.text, told.note))
    }

    #[test]
    fn the_age_is_counted() {
        let born = claim(BORN, Value::When(when(1964, 9, 2)));
        let list = [born.clone()];
        let expected = ("62 года".to_owned(), "родился 2 сентября 1964".to_owned());
        assert_eq!(told(Fact::Age, &list, true), Some(expected));
        let expected = ("62 years".to_owned(), "born September 2, 1964".to_owned());
        assert_eq!(told(Fact::Age, &list, false), Some(expected));
        // The birthday is still to come.
        let list = [
            claim(BORN, Value::When(when(1965, 12, 31))),
            claim(GENDER, Value::Entry(FEMALE.to_owned())),
        ];
        let expected = ("60 лет".to_owned(), "родилась 31 декабря 1965".to_owned());
        assert_eq!(told(Fact::Age, &list, true), Some(expected));
    }

    #[test]
    fn somebody_who_is_dead_does_not_grow_older() {
        let list = [
            claim(BORN, Value::When(when(1891, 5, 15))),
            claim(DIED, Value::When(when(1940, 3, 10))),
        ];
        let (text, note) = told(Fact::Age, &list, true).unwrap();
        assert_eq!(text, "Умер в 48 лет");
        assert_eq!(note, "15 мая 1891 — 10 марта 1940");
        assert_eq!(told(Fact::Age, &list, false).unwrap().0, "Died at 48");
        // Nobody wrote down when, but that person is not alive.
        let list = [claim(BORN, Value::When(when(1700, 0, 0)))];
        assert_eq!(told(Fact::Age, &list, true).unwrap().0, "1700 год");
        let list = [claim(BORN, Value::When(when(1930, 0, 0))), claim(DIED, Value::Unknown)];
        assert_eq!(told(Fact::Age, &list, true), Some(("1930 год".to_owned(), String::new())));
    }

    #[test]
    fn an_unknown_day_gives_two_numbers() {
        assert_eq!(when(1980, 0, 0).years_until(when(2026, 12, 28)), Some((45, 46)));
        assert_eq!(when(1980, 12, 0).years_until(when(2026, 12, 28)), Some((45, 46)));
        assert_eq!(when(1980, 3, 0).years_until(when(2026, 12, 28)), Some((46, 46)));
        assert_eq!(when(-63, 9, 23).years_until(when(14, 8, 19)), Some((75, 75)));
        assert_eq!(when(2027, 1, 1).years_until(when(2026, 1, 1)), None);
    }

    #[test]
    fn dates_are_written_as_people_do() {
        assert_eq!(when(1964, 9, 0).write(true), "сентябрь 1964");
        assert_eq!(when(1964, 0, 0).write(false), "1964");
        assert_eq!(when(-44, 3, 15).write(true), "15 марта 44 до н. э.");
        assert_eq!(when(-753, 0, 0).write(true), "753 до н. э.");
        assert_eq!(when(-753, 0, 0).write(false), "753 BC");
    }

    #[test]
    fn numbers_have_their_units() {
        let text = |fact, value, unit: &str, russian| {
            let property = Fact::properties(fact)[0];
            let list = [claim(property, Value::Amount(value, Some(unit.to_owned())))];
            told(fact, &list, russian).map(|told| told.0.replace('\u{a0}', " "))
        };
        for (fact, value, unit, ru, en) in [
            (Fact::Distance, 385_000.5, "Q828224", "385 000 км", "385,000 km"),
            (Fact::Height, 8848.86, "Q11573", "8 848,86 м", "8,848.86 m"),
            (Fact::Height, 1.86, "Q11573", "186 см", "186 cm"),
            (Fact::Height, 6.0, "Q3710", "182,88 см", "6 ft"),
            (Fact::Depth, 1642.0, "Q11573", "1 642 м", "1,642 m"),
            (Fact::Length, 3690.0, "Q828224", "3 690 км", "3,690 km"),
            (Fact::Weight, 7.342e22, "Q11570", "7,34 × 10²² кг", "7.34 × 10²² kg"),
            (Fact::Weight, 4.5, "Q11570", "4,5 кг", "4.5 kg"),
            (Fact::Area, 17_125_191.0, "Q712226", "17 125 191 км²", "17,125,191 km²"),
            (Fact::Distance, 4.24, "Q531", "4,24 светового года", "4.24 light-years"),
            (Fact::Distance, 642.0, "Q531", "642 световых года", "642 light-years"),
        ] {
            assert_eq!(text(fact, value, unit, true).as_deref(), Some(ru));
            assert_eq!(text(fact, value, unit, false).as_deref(), Some(en));
        }
        assert_eq!(text(Fact::Weight, 1.0, "Q1", true), None, "nobody knows this unit");
    }

    #[test]
    fn the_newest_number_counts() {
        let people = |number, year, preferred| Claim {
            preferred,
            since: Some(when(year, 1, 1)),
            ..claim("P1082", Value::Amount(number, None))
        };
        let list =
            [people(900.0, 2010, false), people(1234.0, 2024, false), people(1000.0, 2020, false)];
        let expected = ("1\u{a0}234".to_owned(), "2024 год".to_owned());
        assert_eq!(told(Fact::Population, &list, true), Some(expected));
        let list = [people(900.0, 2010, true), people(1234.0, 2024, false)];
        assert_eq!(told(Fact::Population, &list, true).unwrap().0, "900");
    }

    #[test]
    fn names_belong_to_those_who_are_there_now() {
        let head =
            |entry: &str, ended| Claim { ended, ..claim("P35", Value::Entry(entry.to_owned())) };
        let list = [head("Q1", true), head("Q2", false)];
        assert_eq!(entries(Fact::Head, &list), ["Q2"]);
        let told = tell(Fact::Head, &list, &["Somebody".to_owned()], today(), false).unwrap();
        assert_eq!(told.text, "Somebody");
        assert_eq!(tell(Fact::Head, &list, &[], today(), false), None);
        // Two people have written it together.
        let author = |entry: &str| claim("P50", Value::Entry(entry.to_owned()));
        assert_eq!(entries(Fact::Author, &[author("Q1"), author("Q2")]), ["Q1", "Q2"]);
        assert_eq!(entries(Fact::Capital, &[]), [""; 0]);
    }

    #[test]
    fn a_mountain_and_a_person_have_different_heights() {
        let metres = Some("Q11573".to_owned());
        let list = [claim("P2044", Value::Amount(8848.86, metres))];
        assert_eq!(told(Fact::Height, &list, false).unwrap().0, "8,848.86 m");
    }
}
