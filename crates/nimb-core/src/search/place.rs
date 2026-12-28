//! Questions about the time in another place, such as "время в Токио".

use super::{fit::plain, words::stems};
use crate::world::places::Places;

/// One of these says that the question is about the time.
const ABOUT_TIME: [&str; 4] = ["время", "времени", "час", "time"];
/// "Час" alone can be a length of time, as in "час в минутах".
const HOUR: &str = "час";
const WHICH: [&str; 2] = ["который", "какой"];
/// Said around it, without a meaning of their own.
const FILLING: [&str; 21] = [
    "сколько",
    "сейчас",
    "текущее",
    "точное",
    "местное",
    "который",
    "какой",
    "какое",
    "what",
    "whats",
    "s",
    "is",
    "it",
    "the",
    "now",
    "current",
    "local",
    "right",
    "there",
    "tell",
    "me",
];
/// They stand before the place.
const BEFORE: [&str; 5] = ["в", "во", "на", "in", "at"];

/// The city that the text asks about, as a place in the list of cities. For a country it is the
/// best known one. A name alone counts only if it is whole.
pub fn read(text: &str) -> Option<usize> {
    let text = plain(text);
    let words: Vec<&str> = text.split(' ').collect();
    let asks = words.iter().any(|word| ABOUT_TIME.contains(word))
        && (!words.contains(&HOUR) || words.iter().any(|word| WHICH.contains(word)));
    if !asks {
        return find(&text, false);
    }
    let names = |word: &&str| !ABOUT_TIME.contains(word) && !FILLING.contains(word);
    let place: Vec<&str> = words.into_iter().filter(names).collect();
    let begins = place.iter().take_while(|word| BEFORE.contains(word)).count();
    find(&place[begins..].join(" "), true)
}

/// `bent`: also in another case, such as "москве".
fn find(name: &str, bent: bool) -> Option<usize> {
    // Nobody means a place with one letter.
    name.chars().nth(1)?;
    let places = Places::get();
    let exact = |own: &str| plain(own) == name;
    if let Some(city) = best(places, &exact) {
        return Some(city);
    }
    if !bent {
        return None;
    }
    let wanted = stems(name);
    // Looking at the first letter first spares most of the work.
    let first = name.chars().next();
    best(places, &|own| {
        let own = plain(own);
        own.chars().next() == first && stems(&own) == wanted
    })
}

fn best(places: &Places, fits: &dyn Fn(&str) -> bool) -> Option<usize> {
    let cities = places.cities.iter().enumerate();
    let city = cities.filter(|(_, city)| city.names().any(fits)).max_by_key(|(index, city)| {
        // The first of several that are equally large.
        (city.rank, std::cmp::Reverse(*index))
    });
    city.map(|(index, _)| index).or_else(|| {
        let country = places.countries.iter().position(|country| country.names().any(fits))?;
        Some(places.of(country).start)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn city(text: &str) -> Option<&'static str> {
        read(text).map(|city| Places::get().cities[city].name(false))
    }

    #[test]
    fn a_place_is_found_in_its_question() {
        for text in [
            "время в Токио",
            "Токио",
            "tokyo",
            "time in Tokyo",
            "Tokyo time",
            "который час в токио",
            "сколько сейчас времени в Токио",
            "what time is it in Tokyo",
            "What's the time in Tokyo?",
        ] {
            assert_eq!(city(text), Some("Tokyo"), "{text}");
        }
        for (text, name) in [
            ("время в Москве", "Moscow"),
            ("время в Лондоне", "London"),
            ("время в Нью-Йорке", "New York"),
            ("время во Владивостоке", "Vladivostok"),
            ("время в Санкт-Петербурге", "Saint Petersburg"),
            ("время в Казани", "Kazan"),
            ("время в Париже", "Paris"),
            ("время в Бангкоке", "Bangkok"),
        ] {
            assert_eq!(city(text), Some(name), "{text}");
        }
    }

    #[test]
    fn a_country_has_the_time_of_its_first_city() {
        assert_eq!(city("время в Японии"), Some("Tokyo"));
        assert_eq!(city("time in France"), Some("Paris"));
    }

    #[test]
    fn other_texts_are_no_places() {
        for text in ["", "т", "ток", "Москве", "время", "time", "час в минутах", "время в кастрюле"]
        {
            assert_eq!(city(text), None, "{text}");
        }
    }
}
