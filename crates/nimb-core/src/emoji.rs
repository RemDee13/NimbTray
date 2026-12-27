//! All emoji in the order of Unicode, with their names and search words in Russian and English.
//!
//! The list is made from `emoji-test.txt` of Unicode Emoji 18.0 and from the annotations of the
//! Common Locale Data Repository. A line without a tab begins a group. The others hold, separated
//! by tabs: the emoji, ten times the version of Unicode Emoji that brought it, how it takes a skin
//! tone, and a name and more search words in Russian and in English.

use std::ops::Range;

use serde::{Deserialize, Serialize};

const DATA: &str = include_str!("../data/emoji.txt");

/// How many groups there are. The interface has their names.
pub const GROUPS: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Emoji {
    pub text: &'static str,
    /// Ten times the version, such as 160 for 16.0.
    pub version: u16,
    tones: Tones,
    names: [&'static str; 2],
    words: [&'static str; 2],
}

/// Where a skin tone goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tones {
    None,
    /// After the first character.
    One,
    /// Two people have the same tone: after the first character and at the end.
    Both,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tone {
    #[default]
    None,
    Light,
    MediumLight,
    Medium,
    MediumDark,
    Dark,
}

impl Tone {
    pub const ALL: [Self; 6] =
        [Self::None, Self::Light, Self::MediumLight, Self::Medium, Self::MediumDark, Self::Dark];

    fn sign(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Light => "\u{1f3fb}",
            Self::MediumLight => "\u{1f3fc}",
            Self::Medium => "\u{1f3fd}",
            Self::MediumDark => "\u{1f3fe}",
            Self::Dark => "\u{1f3ff}",
        }
    }
}

impl Emoji {
    fn read(line: &'static str) -> Option<Self> {
        let mut parts = line.split('\t');
        let mut next = || parts.next();
        let (text, version, tones) = (next()?, next()?.parse().ok()?, next()?);
        let tones = match tones {
            "1" => Tones::One,
            "2" => Tones::Both,
            _ => Tones::None,
        };
        let (russian, russian_words) = (next()?, next()?);
        let (english, english_words) = (next()?, next()?);
        let (names, words) = ([russian, english], [russian_words, english_words]);
        Some(Self { text, version, tones, names, words })
    }

    pub fn name(&self, russian: bool) -> &'static str {
        self.names[usize::from(!russian)]
    }

    pub fn has_tones(&self) -> bool {
        self.tones != Tones::None
    }

    /// An emoji without tones stays as it is.
    pub fn with(&self, tone: Tone) -> String {
        if tone == Tone::None || !self.has_tones() {
            return self.text.to_owned();
        }
        let first = self.text.chars().next().map_or(0, char::len_utf8);
        let (person, rest) = self.text.split_at(first);
        // The tone says already that a picture is meant and not a sign.
        let rest = rest.strip_prefix('\u{fe0f}').unwrap_or(rest);
        let last = if self.tones == Tones::Both { tone.sign() } else { "" };
        [person, tone.sign(), rest, last].concat()
    }

    fn fits(&self, query: &str) -> Option<u8> {
        fits(self.names, self.words, query)
    }
}

/// How well something fits, 0 is the best. Every word has to be the beginning of one of its words.
pub(crate) fn fits(names: [&str; 2], more: [&str; 2], query: &str) -> Option<u8> {
    let begins = |texts: [&str; 2], query: &str| {
        let words = |text: &'_ str| words(text).any(|word| begins_with(word, query));
        texts.into_iter().any(words)
    };
    let mut worst = 0;
    for word in words(query) {
        if begins(names, word) {
            worst = worst.max(1);
        } else if begins(more, word) {
            worst = worst.max(2);
        } else {
            return None;
        }
    }
    let is_name = names.iter().any(|name| begins_with(name, query.trim()));
    Some(if is_name { 0 } else { worst })
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty())
}

/// Without a difference between capitals and small letters, and between «ё» and «е».
fn begins_with(text: &str, start: &str) -> bool {
    let mut letters = plain(text);
    plain(start).all(|letter| letters.next() == Some(letter))
}

fn plain(text: &str) -> impl Iterator<Item = char> {
    let small = text.chars().flat_map(char::to_lowercase);
    small.map(|letter| if letter == 'ё' { 'е' } else { letter })
}

/// All emoji up to a version. Read from the program every time, so nothing stays in memory after
/// the list is gone.
pub struct List {
    pub emoji: Vec<Emoji>,
    /// The places of each group.
    pub groups: [Range<usize>; GROUPS],
}

impl List {
    pub fn read(version: u16) -> Self {
        let (mut emoji, mut groups) = (Vec::new(), [const { 0..0 }; GROUPS]);
        let mut group = 0;
        for line in DATA.lines() {
            if let Some(read) = Emoji::read(line) {
                if read.version <= version {
                    emoji.push(read);
                }
                groups[group].end = emoji.len();
            } else if !emoji.is_empty() {
                group += 1;
                groups[group] = emoji.len()..emoji.len();
            }
        }
        Self { emoji, groups }
    }

    /// The places of everything that fits, the best first.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let fits = |(at, emoji): (usize, &Emoji)| Some((emoji.fits(query)?, at));
        let mut found: Vec<_> = self.emoji.iter().enumerate().filter_map(fits).collect();
        found.sort_unstable();
        found.into_iter().map(|(_, at)| at).collect()
    }

    /// The emoji that a text shows, with or without a skin tone.
    pub fn find(&self, text: &str) -> Option<usize> {
        let same = |emoji: &Emoji| {
            emoji.text == text
                || emoji.has_tones() && Tone::ALL.iter().any(|tone| emoji.with(*tone) == text)
        };
        self.emoji.iter().position(same)
    }
}

/// One emoji of every version, the newest first, to find out what a system can draw.
pub fn samples() -> Vec<(u16, &'static str)> {
    let mut samples: Vec<(u16, &str)> = Vec::new();
    for emoji in DATA.lines().filter_map(Emoji::read) {
        if samples.iter().all(|(version, _)| *version != emoji.version) {
            samples.push((emoji.version, emoji.text));
        }
    }
    samples.sort_unstable_by_key(|(version, _)| std::cmp::Reverse(*version));
    samples
}

/// The newest version of which something, such as a font, has the emoji.
pub fn newest(knows: impl Fn(&str) -> bool) -> Option<u16> {
    samples().into_iter().find(|(_, text)| knows(text)).map(|(version, _)| version)
}

/// Puts what was used just now in front.
pub fn remember(recent: &mut Vec<String>, text: &str, most: usize) {
    recent.retain(|known| known != text);
    recent.insert(0, text.to_owned());
    recent.truncate(most);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_complete() {
        let list = List::read(u16::MAX);
        assert_eq!(list.emoji.len(), 1923);
        assert_eq!(DATA.lines().count(), list.emoji.len() + GROUPS, "a line was not understood");
        let mut end = 0;
        for group in &list.groups {
            assert_eq!(group.start, end);
            assert!(group.len() > 80, "{group:?}");
            end = group.end;
        }
        assert_eq!(end, list.emoji.len());
        for emoji in &list.emoji {
            assert!(!emoji.name(true).is_empty() && !emoji.name(false).is_empty(), "{emoji:?}");
        }
    }

    #[test]
    fn newer_ones_are_left_out() {
        let (all, older) = (List::read(u16::MAX), List::read(150));
        assert!(older.emoji.len() < all.emoji.len());
        assert!(older.emoji.iter().all(|emoji| emoji.version <= 150));
        assert_eq!(older.groups[GROUPS - 1].end, older.emoji.len());
        let samples = samples();
        assert!(samples[0].0 >= 180);
        assert!(samples.is_sorted_by(|a, b| a.0 > b.0));
    }

    #[test]
    fn the_search_knows_both_languages() {
        let list = List::read(150);
        let best = |query: &str| list.search(query).first().map(|at| list.emoji[*at].text);
        let cats: Vec<_> = list.search("кот").iter().map(|at| list.emoji[*at].text).collect();
        assert_eq!(cats[0], "🙀", "its name begins with the word");
        assert!(cats[1..].starts_with(&["😺", "😸"]) && cats.contains(&"🐈"), "{cats:?}");
        assert_eq!(best("pizza"), Some("🍕"));
        assert_eq!(best("ПИЦЦА"), Some("🍕"));
        assert_eq!(best("ёж"), best("еж"));
        assert!(best("ёж").is_some());
        assert_eq!(best("щщщ"), None);
        assert_eq!(best("алое сердце"), Some("❤️"));
        assert!(list.search("сердце разб").len() < list.search("сердце").len());
        assert_eq!(list.search("  ").len(), list.emoji.len());
        let inside = list.search("кот").into_iter().map(|at| list.emoji[at].name(true));
        assert!(inside.clone().all(|name| !name.contains("скот")), "only beginnings count");
    }

    #[test]
    fn a_tone_goes_to_its_place() {
        let list = List::read(150);
        let with = |text: &str, tone| list.emoji[list.find(text).unwrap()].with(tone);
        assert_eq!(with("👍", Tone::Dark), "👍🏿");
        assert_eq!(with("👍", Tone::None), "👍");
        assert_eq!(with("🧑‍💻", Tone::Medium), "🧑🏽‍💻");
        assert_eq!(with("☝️", Tone::Light), "☝🏻");
        assert_eq!(with("🧑‍🤝‍🧑", Tone::Light), "🧑🏻‍🤝‍🧑🏻");
        assert_eq!(with("🍕", Tone::Dark), "🍕");
        assert_eq!(list.find("👍🏿"), list.find("👍"));
        assert_eq!(list.find("word"), None);
    }

    #[test]
    fn the_last_one_comes_first() {
        let mut recent = Vec::new();
        for text in ["a", "b", "c", "a", "d"] {
            remember(&mut recent, text, 3);
        }
        assert_eq!(recent, ["d", "a", "c"]);
    }
}
