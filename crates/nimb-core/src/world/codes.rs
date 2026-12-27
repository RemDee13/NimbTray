//! Which country a phone number was issued in.
//!
//! The table has the country codes of ITU-T E.164 and, where several countries share one, the
//! digits that tell them apart. A line begins with the code, then come the digits after it, if
//! any, and at the end the countries. A service that belongs to no country has an exclamation mark.
//! What a number says is where it was issued. Where its owner is now, nobody can tell from it.

use std::sync::OnceLock;

const DATA: &str = include_str!("../../data/phone-codes.txt");

/// The longest number that E.164 allows.
const LONGEST: usize = 15;
/// A Russian or Kazakh number as it is dialled at home: 8 instead of +7, and ten digits.
const AT_HOME: usize = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    Free,
    Shared,
    Paid,
    Personal,
    Satellite,
    Network,
    Antarctica,
}

impl Service {
    fn read(name: &str) -> Option<Self> {
        Some(match name {
            "free" => Self::Free,
            "shared" => Self::Shared,
            "paid" => Self::Paid,
            "personal" => Self::Personal,
            "satellite" => Self::Satellite,
            "network" => Self::Network,
            "antarctica" => Self::Antarctica,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Issuer {
    /// Two letters of ISO 3166.
    Country(&'static str),
    Service(Service),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    digits: String,
    issuers: Vec<Issuer>,
}

fn table() -> &'static [Entry] {
    static TABLE: OnceLock<Vec<Entry>> = OnceLock::new();
    TABLE.get_or_init(|| DATA.lines().flat_map(read).collect())
}

fn read(line: &'static str) -> Vec<Entry> {
    let digits = |word: &&str| word.bytes().all(|byte| byte.is_ascii_digit());
    let (numbers, issuers): (Vec<&str>, Vec<&str>) = line.split(' ').partition(digits);
    let issuers: Vec<Issuer> = issuers
        .into_iter()
        .filter_map(|word| match word.strip_prefix('!') {
            Some(service) => Service::read(service).map(Issuer::Service),
            None => Some(Issuer::Country(word)),
        })
        .collect();
    let entry = |digits| Entry { digits, issuers: issuers.clone() };
    match numbers.split_first() {
        Some((code, [])) => vec![entry((*code).to_owned())],
        Some((code, rest)) => rest.iter().map(|rest| entry(format!("{code}{rest}"))).collect(),
        None => Vec::new(),
    }
}

/// The digits of a phone number or of the beginning of one. `None` if the text is something else.
pub fn digits(text: &str) -> Option<Number> {
    let text = text.trim();
    let mut digits = String::new();
    let mut international = false;
    for (index, letter) in text.char_indices() {
        match letter {
            '0'..='9' => digits.push(letter),
            '+' | '＋' if index == 0 => international = true,
            ' ' | '\u{a0}' | '\u{202f}' | '(' | ')' | '-' | '‑' | '–' | '.' | '/' => {}
            _ => return None,
        }
    }
    if !international && let Some(rest) = digits.strip_prefix("00") {
        digits = rest.to_owned();
        international = true;
    }
    let known = international || !digits.is_empty();
    (known && digits.len() <= LONGEST).then_some(Number { digits, international })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number {
    digits: String,
    /// It began with a plus or with two zeros.
    international: bool,
}

impl Number {
    /// Who issued it, the most likely first. For the beginning of a code these are all it may
    /// become.
    pub fn issuers(&self) -> Vec<Issuer> {
        let mut issuers = Vec::new();
        self.add(&self.digits, &mut issuers);
        // Without a plus the number may be written as people dial it in Russia and Kazakhstan.
        if !self.international
            && self.digits.len() == AT_HOME
            && let Some(rest) = self.digits.strip_prefix('8')
        {
            self.add(&format!("7{rest}"), &mut issuers);
        }
        issuers
    }

    fn add(&self, digits: &str, issuers: &mut Vec<Issuer>) {
        if digits.is_empty() {
            return;
        }
        let own = table()
            .iter()
            .filter(|entry| digits.starts_with(&entry.digits))
            .max_by_key(|entry| entry.digits.len());
        let mut longer: Vec<&Entry> = table()
            .iter()
            .filter(|entry| entry.digits.len() > digits.len() && entry.digits.starts_with(digits))
            .collect();
        longer.sort_by_key(|entry| entry.digits.len());
        for issuer in own.into_iter().chain(longer).flat_map(|entry| &entry.issuers) {
            if !issuers.contains(issuer) {
                issuers.push(*issuer);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::places::Places;
    use super::*;

    fn countries(text: &str) -> String {
        let issuers = digits(text).unwrap().issuers();
        let names: Vec<String> = issuers
            .iter()
            .map(|issuer| match issuer {
                Issuer::Country(code) => (*code).to_owned(),
                Issuer::Service(service) => format!("{service:?}"),
            })
            .collect();
        names.join(" ")
    }

    #[test]
    fn a_whole_number_tells_its_country() {
        for (number, expected) in [
            ("+7 701 555 01 23", "KZ"),
            ("+7 (6172) 55-01-23", "KZ"),
            ("+7 495 555-01-23", "RU"),
            ("+7 912 555 01 23", "RU"),
            ("+66 81 555 0123", "TH"),
            ("0066 81 555 0123", "TH"),
            ("66 81 555 0123", "TH"),
            ("+351 912 555 012", "PT"),
            ("+1 212 555 0123", "US"),
            ("+1 (416) 555-0123", "CA"),
            ("+1 809 555 0123", "DO"),
            ("+1 829 555 0123", "DO"),
            ("+1 787 555 0123", "PR"),
            ("+1 876 555 0123", "JM"),
            ("+1 800 555 0123", "Free"),
            ("+1 900 555 0123", "Paid"),
            ("+44 20 5555 0123", "GB"),
            ("+44 1534 555012", "JE"),
            ("+44 1481 555012", "GG"),
            ("+44 1624 555012", "IM"),
            ("+44 7911 123456", "GB GG"),
            ("+39 06 5555 0123", "IT"),
            ("+39 06 698 55012", "VA"),
            ("+47 22 55 50 12", "NO"),
            ("+47 79 02 12 34", "SJ"),
            ("+262 262 55 50 12", "RE"),
            ("+262 269 55 50 12", "YT"),
            ("+262 639 55 50 12", "YT"),
            ("+590 590 55 50 12", "GP BL MF"),
            ("+599 9 555 0123", "CW"),
            ("+599 7 555 0123", "BQ"),
            ("+61 2 5555 0123", "AU"),
            ("+61 8 9162 0123", "CC"),
            ("+61 8 9164 0123", "CX"),
            ("+358 40 555 0123", "FI"),
            ("+358 18 555 012", "AX"),
            ("+212 522 555 012", "MA"),
            ("+212 5289 55012", "EH"),
            ("+383 44 555 012", "XK"),
            ("+672 3 55 012", "NF"),
            ("+870 773 555 012", "Satellite"),
            ("+883 5100 0123", "Network"),
            ("+800 5555 0123", "Free"),
        ] {
            assert_eq!(countries(number), expected, "{number}");
        }
    }

    #[test]
    fn a_number_as_it_is_dialled_at_home_is_known_too() {
        assert_eq!(countries("8 (912) 555-01-23"), "RU");
        assert_eq!(countries("8 495 555 01 23"), "VN RU", "both are possible");
        assert_eq!(countries("8 701 555 01 23"), "Satellite KZ");
        assert_eq!(countries("+8 912 555 01 23"), "", "with a plus it is only wrong");
    }

    #[test]
    fn the_beginning_of_a_code_gives_all_it_may_become() {
        assert_eq!(countries("+7"), "RU KZ");
        assert_eq!(countries("+7 7"), "KZ");
        assert_eq!(countries("+7 9"), "RU");
        assert_eq!(countries("+66"), "TH");
        assert_eq!(countries("+21"), "SS MA DZ TN LY EH");
        assert!(countries("+1").starts_with("US CA BS BB"));
        assert_eq!(countries("+39"), "IT VA");
        for nothing in ["+", "00", "+999", "+0"] {
            assert_eq!(countries(nothing), "", "{nothing}");
        }
    }

    #[test]
    fn other_texts_are_no_numbers() {
        for text in ["", " ", "порт", "utc+9", "7 дней", "+7a", "1+2", "+1234567890123456"]
        {
            assert_eq!(digits(text), None, "{text}");
        }
    }

    #[test]
    fn the_table_and_the_list_of_countries_belong_together() {
        let places = Places::get();
        for (index, line) in DATA.lines().enumerate() {
            let words: Vec<&str> = line.split(' ').collect();
            let entries = read(DATA.lines().nth(index).unwrap());
            assert!(!entries.is_empty(), "{line}");
            let issuers =
                words.iter().filter(|word| !word.starts_with(|c: char| c.is_ascii_digit()));
            assert_eq!(entries[0].issuers.len(), issuers.count(), "{line}");
        }
        let mut seen = std::collections::HashSet::new();
        for entry in table() {
            assert!(seen.insert(&entry.digits), "{} is there twice", entry.digits);
            for issuer in &entry.issuers {
                if let Issuer::Country(code) = issuer {
                    assert!(places.by_code(code).is_some(), "{code} has no cities");
                }
            }
        }
        for country in &places.countries {
            let issuers = countries(&format!("+{}", country.dial));
            assert!(issuers.split(' ').any(|code| code == country.code), "{country:?}: {issuers}");
        }
    }
}
