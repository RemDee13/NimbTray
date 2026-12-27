//! Finding a place by its name, by its country or by a phone code.

use super::codes::{self, Issuer, Service};
use super::places::Places;

/// More than this nobody reads.
const MOST: usize = 40;
/// Cities named for one offset of a country.
const NAMED: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    /// Cities of one country with the same time, the best known first.
    Country(Vec<usize>),
    City(usize),
    /// A code that belongs to no country.
    Service(Service),
}

impl Hit {
    /// The city that the row stands for.
    pub fn city(&self) -> Option<usize> {
        match self {
            Self::Country(cities) => cities.first().copied(),
            Self::City(city) => Some(*city),
            Self::Service(_) => None,
        }
    }
}

/// How well a name fits, the better the smaller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Exact,
    Begins,
    Word,
}

/// Small letters without accents, words divided by one space.
pub fn simple(text: &str) -> String {
    let mut simple = String::with_capacity(text.len());
    for letter in text.chars().flat_map(char::to_lowercase) {
        let letter = match letter {
            'ё' => 'е',
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' => 'a',
            'ç' | 'č' | 'ć' => 'c',
            'é' | 'è' | 'ê' | 'ë' | 'ė' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ı' => 'i',
            'ñ' | 'ń' => 'n',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ş' | 'ș' | 'š' | 'ś' => 's',
            'ł' => 'l',
            'ý' => 'y',
            'ž' | 'ź' | 'ż' => 'z',
            // A dot above that is left over from a Turkish capital letter, and apostrophes.
            '\u{307}' | '\'' | '’' | 'ʻ' | '`' | '.' | ',' => continue,
            letter if letter.is_alphanumeric() => letter,
            _ => ' ',
        };
        if letter != ' ' || !(simple.is_empty() || simple.ends_with(' ')) {
            simple.push(letter);
        }
    }
    simple.truncate(simple.trim_end().len());
    simple
}

fn fit(names: impl Iterator<Item = &'static str>, wanted: &str) -> Option<Fit> {
    names
        .filter_map(|name| {
            let name = simple(name);
            if name == wanted {
                Some(Fit::Exact)
            } else if name.starts_with(wanted) {
                Some(Fit::Begins)
            } else {
                name.match_indices(wanted)
                    .any(|(at, _)| name[..at].ends_with(' '))
                    .then_some(Fit::Word)
            }
        })
        .min()
}

/// What fits the text. `offset` tells how far the clock of a zone is from Greenwich at the moment
/// in question, so that a country with several times gets a row for each.
pub fn search(text: &str, offset: &dyn Fn(&str) -> i32) -> Vec<Hit> {
    let places = Places::get();
    if let Some(number) = codes::digits(text) {
        return by_code(places, &number.issuers(), offset);
    }
    let wanted = simple(text);
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut countries: Vec<(Fit, usize)> = places
        .countries
        .iter()
        .enumerate()
        .filter_map(|(index, country)| {
            let short = country.code.eq_ignore_ascii_case(&wanted).then_some(Fit::Exact);
            Some((short.or_else(|| fit(country.names(), &wanted))?, index))
        })
        .collect();
    countries.sort_by_key(|(fit, _)| *fit);
    // A country that is meant for sure shows all its times, others only their capital.
    let sure = |fit| fit == Fit::Exact || countries.len() == 1;
    let mut hits: Vec<Hit> = Vec::new();
    for (fit, country) in &countries {
        match sure(*fit) {
            true => hits.extend(times(places, *country, offset)),
            false => hits.push(Hit::Country(vec![places.of(*country).start])),
        }
    }
    let words: Vec<&str> = wanted.split(' ').collect();
    let mut cities: Vec<(Option<Fit>, u8, usize)> = places
        .cities
        .iter()
        .enumerate()
        .filter_map(|(index, city)| {
            let fit = fit(city.names(), &wanted);
            // "Portland usa": every word fits the city or its country, and one the city.
            let both = || {
                let country = &places.countries[city.country];
                let own = |word: &&str| self::fit(city.names(), word).is_some();
                let fits = |word: &&str| own(word) || self::fit(country.names(), word).is_some();
                words.len() > 1 && words.iter().any(own) && words.iter().all(fits)
            };
            (fit.is_some() || both()).then_some((fit, 3 - city.rank, index))
        })
        .collect();
    // `None` is less than any fit, but it is the worst one.
    cities.sort_by_key(|(fit, rank, _)| (fit.is_none(), *fit, *rank));
    let capital = |city: &usize| hits.iter().any(|hit| hit.city() == Some(*city));
    let cities: Vec<Hit> = cities
        .iter()
        .map(|(.., city)| *city)
        .filter(|city| !capital(city))
        .map(Hit::City)
        .collect();
    hits.extend(cities);
    hits.truncate(MOST);
    hits
}

fn by_code(places: &Places, issuers: &[Issuer], offset: &dyn Fn(&str) -> i32) -> Vec<Hit> {
    let mut hits = Vec::new();
    for issuer in issuers {
        match issuer {
            Issuer::Service(service) => hits.push(Hit::Service(*service)),
            Issuer::Country(code) => {
                let Some(country) = places.by_code(code) else { continue };
                match issuers.len() {
                    1 => hits.extend(times(places, country, offset)),
                    _ => hits.push(Hit::Country(vec![places.of(country).start])),
                }
            }
        }
    }
    hits.truncate(MOST);
    hits
}

/// The cities of a country, those with the same time together. The time of the capital is first,
/// the others go from west to east.
fn times(places: &Places, country: usize, offset: &dyn Fn(&str) -> i32) -> Vec<Hit> {
    let mut groups: Vec<(i32, Vec<usize>)> = Vec::new();
    for city in places.of(country) {
        let offset = offset(places.cities[city].zone());
        match groups.iter_mut().find(|(other, _)| *other == offset) {
            Some((_, cities)) => cities.push(city),
            None => groups.push((offset, vec![city])),
        }
    }
    if let Some((_, others)) = groups.split_first_mut() {
        others.sort_by_key(|(offset, _)| *offset);
    }
    groups
        .into_iter()
        .enumerate()
        .map(|(index, (_, mut cities))| {
            // The capital stays first in its group, whatever its size.
            let from = usize::from(index == 0);
            cities[from..].sort_by_key(|city| std::cmp::Reverse(places.cities[*city].rank));
            cities.truncate(NAMED);
            Hit::Country(cities)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hours that are enough to tell the zones of these tests apart.
    fn offset(zone: &str) -> i32 {
        match zone {
            "Atlantic/Azores" => -1,
            "Europe/Lisbon" | "Atlantic/Madeira" => 0,
            "Europe/Kaliningrad" => 2,
            "Europe/Samara" | "Europe/Saratov" | "Europe/Astrakhan" | "Europe/Ulyanovsk" => 4,
            "Asia/Vladivostok" => 10,
            _ => 3,
        }
    }

    fn found(text: &str) -> Vec<String> {
        let places = Places::get();
        search(text, &offset)
            .iter()
            .map(|hit| match hit {
                Hit::Country(cities) => {
                    let names: Vec<&str> =
                        cities.iter().map(|city| places.cities[*city].name(true)).collect();
                    format!("{}: {}", places.country(cities[0]).name(true), names.join(", "))
                }
                Hit::City(city) => {
                    let country = places.country(*city).name(true);
                    format!("{}, {country}", places.cities[*city].name(true))
                }
                Hit::Service(service) => format!("{service:?}"),
            })
            .collect()
    }

    #[test]
    fn countries_come_first_and_then_the_cities() {
        let found = found("порт");
        assert_eq!(found[0], "Португалия: Лиссабон, Порту, Фуншал");
        assert_eq!(found[1], "Португалия: Понта-Делгада");
        for city in ["Портленд, США", "Порт-о-Пренс, Гаити", "Порт-Луи, Маврикий"]
        {
            assert!(found.iter().any(|row| row == city), "{city}: {found:?}");
        }
    }

    #[test]
    fn a_name_is_found_however_it_is_written() {
        for (text, expected) in [
            ("лиссабон", "Лиссабон, Португалия"),
            ("LISBON", "Лиссабон, Португалия"),
            ("são paulo", "Сан-Паулу, Бразилия"),
            ("sao paulo", "Сан-Паулу, Бразилия"),
            ("нью-йорк", "Нью-Йорк, США"),
            ("нью йорк", "Нью-Йорк, США"),
            ("йорк", "Йорк, Великобритания"),
            ("ярославль", "Ярославль, Россия"),
            ("aurora il", "Орора, IL, США"),
            ("питер", "Санкт-Петербург, Россия"),
            ("kiev", "Киев, Украина"),
            ("кёльн", "Кёльн, Германия"),
            ("кельн", "Кёльн, Германия"),
            ("портленд сша", "Портленд, США"),
            ("usa portland", "Портленд, США"),
        ] {
            assert_eq!(found(text).first().map(String::as_str), Some(expected), "{text}");
        }
        for (text, country) in
            [("uk", "Великобритания"), ("кз", ""), ("kz", "Казахстан"), ("оаэ", "ОАЭ")]
        {
            let first = found(text).first().cloned().unwrap_or_default();
            let country = if country == "ОАЭ" {
                "Объединённые Арабские Эмираты"
            } else {
                country
            };
            assert!(first.starts_with(country), "{text}: {first}");
        }
        for nothing in ["", "  ", "-", "йцукен"] {
            assert!(found(nothing).is_empty(), "{nothing}");
        }
    }

    #[test]
    fn a_country_with_several_times_has_a_row_for_each() {
        let rows = found("россия");
        assert_eq!(rows[0], "Россия: Москва, Санкт-Петербург, Екатеринбург");
        assert_eq!(rows[1], "Россия: Калининград");
        assert_eq!(rows[2], "Россия: Самара, Ижевск, Саратов");
        assert!(rows[3].starts_with("Россия: Владивосток"));
    }

    #[test]
    fn a_code_gives_countries_and_a_whole_number_one() {
        assert_eq!(found("+7"), ["Россия: Москва", "Казахстан: Астана"]);
        assert_eq!(found("+7 701 555 01 23"), ["Казахстан: Астана, Алматы, Шымкент"]);
        assert_eq!(found("66"), ["Таиланд: Бангкок, Пхукет, Паттайя"]);
        assert_eq!(found("+351 9").len(), 2);
        assert_eq!(found("+870"), ["Satellite"]);
        assert!(found("+999").is_empty());
        assert!(found("+1").len() > 20);
    }
}
