//! What pictures and videos show, in the words of the user.
//!
//! The system knows some hundred things by their English names. A list has the Russian words for
//! them and more English ones.

use super::{
    fit::{Wanted, plain},
    words::{stem, stems},
};

const LIST: &str = include_str!("../../data/things.txt");
/// Words that only connect others, as in "a cat on a sofa".
const SMALL: &[&str] = &[
    "a", "an", "and", "at", "by", "in", "of", "on", "the", "with", "в", "во", "и", "к", "на", "о",
    "под", "с", "со", "у",
];
/// Two letters begin too many words.
const LEAST: usize = 3;

pub struct Things(Vec<Thing>);

struct Thing {
    name: &'static str,
    words: Vec<Words>,
}

/// A word or a group of words for a thing, and the stem of each of them.
type Words = (String, Vec<String>);

impl Default for Things {
    /// Reads the list, which takes a moment.
    fn default() -> Self {
        let lines = LIST.lines().filter(|line| !line.starts_with('#'));
        let thing = |line: &'static str| {
            let mut parts = line.split('|');
            let name = parts.next()?;
            let own = name.replace('_', " ");
            let more = parts.flat_map(|words| words.split(", ")).map(plain);
            let words = std::iter::once(plain(&own)).chain(more);
            Some(Thing { name, words: words.map(|word| (word.clone(), stems(&word))).collect() })
        };
        Self(lines.filter_map(thing).collect())
    }
}

impl Things {
    /// The names of the system for what was typed. Each group stands for a part of it, and a
    /// picture has to show one of every group. Empty when there is no such thing.
    pub fn find(&self, wanted: &Wanted) -> Vec<Vec<&'static str>> {
        let whole = self.named(wanted.text());
        if !whole.is_empty() {
            return vec![whole];
        }
        let words = wanted.words().iter().filter(|word| !SMALL.contains(&word.as_str()));
        let groups: Vec<_> = words.map(|word| self.named(word)).collect();
        if groups.iter().any(Vec::is_empty) { Vec::new() } else { groups }
    }

    /// Either all things with this name, or all that it can become with more letters.
    fn named(&self, text: &str) -> Vec<&'static str> {
        let typed = stems(text);
        let same = |(_, own): &Words| *own == typed;
        let begins = |(own, _): &Words| own.starts_with(text);
        let all = |is_it: &dyn Fn(&Words) -> bool| -> Vec<_> {
            let things = self.0.iter().filter(|thing| thing.words.iter().any(is_it));
            things.map(|thing| thing.name).collect()
        };
        let named = all(&same);
        if named.is_empty() && text.chars().count() >= LEAST { all(&begins) } else { named }
    }
}

/// Whether a text says this somewhere, in any form of the words.
pub fn mentions(text: &str, wanted: &Wanted) -> bool {
    let words = stems(&plain(text));
    wanted.words().iter().all(|word| words.contains(&stem(word)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn find(text: &str) -> Vec<Vec<&'static str>> {
        Wanted::new(text).map(|wanted| Things::default().find(&wanted)).unwrap_or_default()
    }

    #[test]
    fn every_line_of_the_list_is_whole() {
        let mut before = "";
        for line in LIST.lines().filter(|line| !line.starts_with('#')) {
            let parts: Vec<_> = line.split('|').collect();
            assert!(matches!(parts.len(), 2 | 3), "{line}");
            assert!(before < parts[0], "{line} is out of order");
            before = parts[0];
            let words = parts[1..].iter().flat_map(|words| words.split(", "));
            assert!(words.clone().all(|word| !word.is_empty() && word.trim() == word), "{line}");
            let russian = |word: &str| word.chars().any(|letter| matches!(letter, 'а'..='я' | 'ё'));
            assert!(parts[1].split(", ").all(russian), "{line}");
            assert!(parts.get(2).is_none_or(|words| !words.split(", ").any(russian)), "{line}");
        }
        assert_eq!(Things::default().0.len(), 1303);
    }

    #[test]
    fn a_thing_has_a_name_in_both_languages() {
        for text in ["pineapple", "Pineapples", "ананас", "Ананасы", "ананасов"]
        {
            assert_eq!(find(text), [["pineapple"]], "{text}");
        }
        assert_eq!(find("красное вино"), [["red_wine"]]);
        assert!(find("кошка")[0].contains(&"cat"));
        assert!(find("машина")[0].contains(&"car"));
        assert!(find("снимок экрана")[0].contains(&"screenshot"));
    }

    #[test]
    fn a_word_that_is_not_finished_finds_what_it_can_become() {
        assert_eq!(find("анана"), [["pineapple"]]);
        // It is a whole word already, so there are no carrots.
        let cars = find("car");
        assert!(cars[0].contains(&"automobile") && !cars[0].contains(&"carrot"), "{cars:?}");
        assert!(find("ан").is_empty());
        assert!(find("ананасыч").is_empty());
    }

    #[test]
    fn several_things_are_several_groups() {
        let groups = find("кошка на диване");
        assert_eq!(groups.len(), 2);
        assert!(groups[0].contains(&"cat") && groups[1] == ["sofa"], "{groups:?}");
        assert_eq!(find("a dog and a ball").len(), 2);
        // Nobody has taught the system this word.
        assert!(find("кошка и синхрофазотрон").is_empty());
    }

    #[test]
    fn a_text_says_a_word_in_any_form() {
        let says = |text, wanted| mentions(text, &Wanted::new(wanted).unwrap());
        assert!(says("Договор аренды квартиры", "аренда"));
        assert!(says("Меню: ананасы, манго", "ананас"));
        assert!(!says("Договор аренды", "ананас"));
    }
}
