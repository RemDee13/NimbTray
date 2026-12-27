//! Countries and their cities: names in English and Russian, the zone and the place on the map.
//!
//! In the list a line with `#` begins a country: its code of ISO 3166, the phone code, and the
//! names, of which the first is shown and the others are only found. The lines after it are its
//! cities, the capital first: names, the zone if it differs from that of the line before,
//! latitude, longitude, and how well known the city is, from 0 to 3. A line with `~` is a point
//! without a city that says which zone the land around it has.
//!
//! A second list has all the other cities with 100,000 people or more, the largest of a zone first.
//! It is made by `xtask/places/cities.py` from GeoNames, <https://www.geonames.org>, CC BY 4.0.

use std::sync::OnceLock;

const DATA: &str = include_str!("../../data/places.txt");
const MORE: &str = include_str!("../../data/cities.txt");

/// Names that systems still report for zones which the database calls differently now.
const RENAMED: [(&str, &str); 44] = [
    ("Africa/Asmera", "Africa/Asmara"),
    ("America/Buenos_Aires", "America/Argentina/Buenos_Aires"),
    ("America/Cordoba", "America/Argentina/Cordoba"),
    ("America/Coral_Harbour", "America/Atikokan"),
    ("America/Fort_Wayne", "America/Indiana/Indianapolis"),
    ("America/Godthab", "America/Nuuk"),
    ("America/Indianapolis", "America/Indiana/Indianapolis"),
    ("America/Louisville", "America/Kentucky/Louisville"),
    ("America/Mendoza", "America/Argentina/Mendoza"),
    ("America/Montreal", "America/Toronto"),
    ("Asia/Ashkhabad", "Asia/Ashgabat"),
    ("Asia/Calcutta", "Asia/Kolkata"),
    ("Asia/Chongqing", "Asia/Shanghai"),
    ("Asia/Dacca", "Asia/Dhaka"),
    ("Asia/Harbin", "Asia/Shanghai"),
    ("Asia/Istanbul", "Europe/Istanbul"),
    ("Asia/Katmandu", "Asia/Kathmandu"),
    ("Asia/Macao", "Asia/Macau"),
    ("Asia/Rangoon", "Asia/Yangon"),
    ("Asia/Saigon", "Asia/Ho_Chi_Minh"),
    ("Asia/Tel_Aviv", "Asia/Jerusalem"),
    ("Asia/Thimbu", "Asia/Thimphu"),
    ("Asia/Ujung_Pandang", "Asia/Makassar"),
    ("Asia/Ulan_Bator", "Asia/Ulaanbaatar"),
    ("Asia/Urumqi", "Asia/Shanghai"),
    ("Atlantic/Faeroe", "Atlantic/Faroe"),
    ("Australia/ACT", "Australia/Sydney"),
    ("Australia/Canberra", "Australia/Sydney"),
    ("Europe/Kiev", "Europe/Kyiv"),
    ("Europe/Nicosia", "Asia/Nicosia"),
    ("Europe/Uzhgorod", "Europe/Kyiv"),
    ("Europe/Zaporozhye", "Europe/Kyiv"),
    ("GB", "Europe/London"),
    ("Pacific/Enderbury", "Pacific/Kanton"),
    ("Pacific/Ponape", "Pacific/Pohnpei"),
    ("Pacific/Truk", "Pacific/Chuuk"),
    ("US/Alaska", "America/Anchorage"),
    ("US/Arizona", "America/Phoenix"),
    ("US/Central", "America/Chicago"),
    ("US/Eastern", "America/New_York"),
    ("US/Hawaii", "Pacific/Honolulu"),
    ("US/Mountain", "America/Denver"),
    ("US/Pacific", "America/Los_Angeles"),
    ("W-SU", "Europe/Moscow"),
];

/// The first two fields of a line: the names in English and in Russian, each with other ones after a
/// slash. They stay in one piece, because there are thousands of them.
type Names = &'static str;

fn split(names: Names) -> [&'static str; 2] {
    names.split_once('|').unwrap_or_default().into()
}

/// The first name. Smaller cities may have no Russian one.
fn shown(names: Names, russian: bool) -> &'static str {
    let [english, other] = split(names);
    let names = if russian && !other.is_empty() { other } else { english };
    names.split('/').next().unwrap_or_default()
}

fn all(names: Names) -> impl Iterator<Item = &'static str> {
    split(names).into_iter().flat_map(|names| names.split('/')).filter(|name| !name.is_empty())
}

/// The names, and what comes after them.
fn names_and_rest(line: &'static str) -> (Names, &'static str) {
    let end = line.match_indices('|').nth(1).map_or(line.len(), |(at, _)| at);
    (&line[..end], line.get(end + 1..).unwrap_or_default())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Country {
    /// Two letters of ISO 3166.
    pub code: &'static str,
    /// The phone code, with a space where the part that several countries share ends.
    pub dial: &'static str,
    names: Names,
}

impl Country {
    pub fn name(&self, russian: bool) -> &'static str {
        shown(self.names, russian)
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        all(self.names)
    }
}

/// A point of the map with its zone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub latitude: f32,
    pub longitude: f32,
    pub zone: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The index of the country.
    pub country: usize,
    pub point: Point,
    /// From 0 for a small town to 3 for a city that everybody knows.
    pub rank: u8,
    /// From the list written by hand, not only a large city.
    pub main: bool,
    names: Names,
}

impl Place {
    pub fn name(&self, russian: bool) -> &'static str {
        shown(self.names, russian)
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        all(self.names)
    }

    pub fn zone(&self) -> &'static str {
        self.point.zone
    }
}

#[derive(Debug, Default)]
pub struct Places {
    pub countries: Vec<Country>,
    /// By country, the capital first.
    pub cities: Vec<Place>,
    /// Points that only say which zone the land around them has.
    pub others: Vec<Point>,
}

impl Places {
    /// The list, read when it is needed for the first time.
    pub fn get() -> &'static Self {
        static PLACES: OnceLock<Places> = OnceLock::new();
        PLACES.get_or_init(|| Self::read(DATA, MORE))
    }

    fn read(data: &'static str, more: &'static str) -> Self {
        let mut places = Self::default();
        // Both lists have the countries in the same order.
        let mut more = more.split('#').skip(1).peekable();
        for part in data.split('#').skip(1) {
            let mut lines = part.lines();
            let mut head = lines.next().unwrap_or_default().splitn(3, '|');
            let mut next = || head.next().unwrap_or_default();
            let (code, dial, names) = (next(), next(), next());
            places.countries.push(Country { code, dial, names });
            places.read_cities(lines, true);
            if let Some(part) = more.next_if(|part| part.lines().next() == Some(code)) {
                places.read_cities(part.lines().skip(1), false);
            }
        }
        places
    }

    /// The cities of the last country.
    fn read_cities(&mut self, lines: impl Iterator<Item = &'static str>, main: bool) {
        let country = self.countries.len().saturating_sub(1);
        let mut zone = "";
        for line in lines {
            let (names, rest) = names_and_rest(line);
            let mut fields = rest.split('|');
            let mut next = || fields.next().unwrap_or_default();
            let given = next();
            // A point may name a zone of its own without changing that of the cities after it.
            let point = names.strip_prefix('~').map(|zone| zone.trim_end_matches('|'));
            if point.is_none() && !given.is_empty() {
                zone = given;
            }
            let zone = point.filter(|zone| !zone.is_empty()).unwrap_or(zone);
            let mut number = || next().parse().unwrap_or_default();
            let point_here = Point { latitude: number(), longitude: number(), zone };
            if point.is_some() {
                self.others.push(point_here);
                continue;
            }
            let rank = next().parse().unwrap_or(u8::from(main));
            self.cities.push(Place { country, point: point_here, rank, main, names });
        }
    }

    pub fn country(&self, city: usize) -> &Country {
        &self.countries[self.cities[city].country]
    }

    /// The cities of a country, the capital first.
    pub fn of(&self, country: usize) -> std::ops::Range<usize> {
        let first = self.cities.partition_point(|place| place.country < country);
        let end = self.cities.partition_point(|place| place.country <= country);
        first..end
    }

    pub fn by_code(&self, code: &str) -> Option<usize> {
        self.countries.iter().position(|country| country.code == code)
    }

    /// How a city is kept in the settings: "PT Lisbon".
    pub fn key(&self, city: usize) -> String {
        format!("{} {}", self.country(city).code, self.cities[city].name(false))
    }

    pub fn find(&self, key: &str) -> Option<usize> {
        let (code, name) = key.split_once(' ')?;
        let country = self.by_code(code)?;
        self.of(country).find(|city| self.cities[*city].names().any(|known| known == name))
    }

    /// The city that stands for a zone: the one the zone is named after, otherwise the best known.
    pub fn of_zone(&self, zone: &str) -> Option<usize> {
        let zone = today(zone);
        let name = city_of(zone);
        let here = || (0..self.cities.len()).filter(|city| self.cities[*city].zone() == zone);
        here()
            .find(|city| self.cities[*city].names().any(|known| known == name))
            // The first of the best ones, since `max_by_key` would give the last.
            .or_else(|| here().rev().max_by_key(|city| self.cities[*city].rank))
    }
}

/// The name that the database uses now.
pub fn today(zone: &str) -> &str {
    RENAMED.iter().find(|(old, _)| *old == zone).map_or(zone, |(_, new)| new)
}

/// The names that the database used before, for a system that does not know the new one yet.
pub fn before(zone: &str) -> impl Iterator<Item = &str> {
    RENAMED.iter().filter(move |(_, new)| *new == zone).map(|(old, _)| *old)
}

/// What the name of a zone calls its city, for a zone that no city of the list has.
pub fn city_of(zone: &str) -> String {
    zone.rsplit('/').next().unwrap_or(zone).replace('_', " ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_line_of_the_list_is_whole() {
        let places = Places::get();
        assert!(places.countries.len() > 240, "{}", places.countries.len());
        let main = places.cities.iter().filter(|city| city.main).count();
        assert!(main > 600 && places.cities.len() > 5500, "{main} {}", places.cities.len());
        // No country of the second list was left out.
        assert_eq!(
            places.cities.len() - main,
            MORE.lines().filter(|line| !line.starts_with(['#', '~'])).count()
        );
        let mut codes = HashSet::new();
        for (index, country) in places.countries.iter().enumerate() {
            assert!(codes.insert(country.code), "{country:?}");
            assert!(country.code.len() == 2 && !places.of(index).is_empty(), "{country:?}");
            assert!(country.dial.chars().all(|c| c.is_ascii_digit() || c == ' '), "{country:?}");
        }
        let mut keys = HashSet::new();
        for (index, city) in places.cities.iter().enumerate() {
            assert!(keys.insert(places.key(index)), "{city:?}");
            assert_eq!(places.find(&places.key(index)), Some(index));
            assert!(city.rank <= 3, "{city:?}");
        }
        let points = places.cities.iter().map(|city| city.point).chain(places.others.clone());
        for point in points {
            assert!(point.zone.contains('/'), "{point:?}");
            assert!(point.latitude.abs() < 85.0 && point.longitude.abs() <= 180.0, "{point:?}");
            assert!(point.latitude != 0.0 || point.longitude != 0.0, "{point:?}");
        }
    }

    #[test]
    fn russian_names_are_russian_and_english_ones_are_not() {
        let russian = |text: &str| text.chars().any(|c| ('а'..='я').contains(&c) || c == 'ё');
        let places = Places::get();
        let check = |names: Names, main: bool| {
            let [english, other] = split(names);
            let whole =
                |text: &str| text.split('/').all(|name| !name.is_empty() && name == name.trim());
            assert!(whole(english) && !russian(&english.to_lowercase()), "{names}");
            // Short names such as ОАЭ have only capital letters.
            let known = whole(other) && russian(&other.to_lowercase());
            assert!(known || (!main && other.is_empty()), "{names}");
        };
        places.countries.iter().for_each(|country| check(country.names, true));
        places.cities.iter().for_each(|city| check(city.names, city.main));
        let named = places.cities.iter().filter(|city| !split(city.names)[1].is_empty()).count();
        assert!(named * 100 > places.cities.len() * 95, "{named}");
    }

    #[test]
    fn a_city_without_a_russian_name_shows_the_other_one() {
        assert_eq!(shown("Loa Janan/Loa|", true), "Loa Janan");
        assert_eq!(shown("Loa Janan/Loa|", false), "Loa Janan");
        assert_eq!(shown("Kyiv/Kiev|Киев", true), "Киев");
        assert_eq!(all("Loa Janan/Loa|").collect::<Vec<_>>(), ["Loa Janan", "Loa"]);
    }

    #[test]
    fn a_zone_has_the_city_that_everybody_would_name() {
        let places = Places::get();
        for (zone, city) in [
            ("Asia/Bangkok", "TH Bangkok"),
            ("Europe/Lisbon", "PT Lisbon"),
            ("Europe/Moscow", "RU Moscow"),
            ("America/New_York", "US New York"),
            // The list has the city itself, so the zone means it and not the better known one.
            ("Asia/Calcutta", "IN Kolkata"),
            ("Asia/Kolkata", "IN Kolkata"),
            ("Europe/Kiev", "UA Kyiv"),
            ("America/Sao_Paulo", "BR São Paulo"),
            ("Asia/Ho_Chi_Minh", "VN Hanoi"),
        ] {
            let found = places.of_zone(zone).map(|city| places.key(city));
            assert_eq!(found.as_deref(), Some(city), "{zone}");
        }
        assert_eq!(places.of_zone("America/Indiana/Knox"), None);
        assert_eq!(city_of("America/Port-au-Prince"), "Port-au-Prince");
        assert_eq!(city_of("America/Los_Angeles"), "Los Angeles");
    }

    #[test]
    fn a_key_that_nobody_knows_finds_nothing() {
        let places = Places::get();
        for key in ["", "PT", "PT ", "XX Lisbon", "ES Lisbon", "PT Атлантида"] {
            assert_eq!(places.find(key), None, "{key}");
        }
        // A city that got another name is still found by the old one.
        assert_eq!(places.find("UA Kiev"), places.find("UA Kyiv"));
    }
}
