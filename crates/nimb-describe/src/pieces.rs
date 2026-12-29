//! Cuts a phrase into the pieces that the model knows by their numbers.
//!
//! The model was made for all languages. Only the pieces of Russian and English words are left of
//! its list, so a word that had one of its own may have to be put together from several here.

use std::collections::HashMap;

/// Stands for the space in front of a word.
const SPACE: char = '\u{2581}';
/// The model reads so many of them.
pub const LONGEST: usize = 64;
/// What fills the rest, and what comes at the end of a phrase.
const NOTHING: i32 = 0;
const END: i32 = 1;

/// Every piece with its place in the list. The earlier ones are put together first.
pub struct Pieces(HashMap<String, i32>);

impl Pieces {
    /// `list` has one of them in each line. A line without one stands for something that nobody
    /// types, such as a new line.
    pub fn read(list: &str) -> Self {
        let lines = list.lines().zip(0..).filter(|(piece, _)| !piece.is_empty());
        Self(lines.map(|(piece, place)| (piece.to_owned(), place)).collect())
    }

    /// The numbers of a phrase, always [`LONGEST`] of them.
    pub fn of(&self, phrase: &str) -> Vec<i32> {
        let phrase = phrase.to_lowercase();
        let mut all = Vec::new();
        for (index, word) in phrase.split_whitespace().enumerate() {
            let marked = self.cut(&format!("{SPACE}{word}"));
            // The model has learned that no space stands before the first word. Many words are
            // there only with it, and one piece is better than two halves or a lost letter.
            let bare = (index == 0).then(|| self.cut(word));
            let bare =
                bare.filter(|bare| bare.lost == 0 && bare.places.len() <= marked.places.len());
            all.extend(bare.unwrap_or(marked).places);
        }
        all.truncate(LONGEST - 1);
        all.push(END);
        all.resize(LONGEST, NOTHING);
        all
    }

    fn cut(&self, word: &str) -> Cut {
        let mut parts: Vec<String> = word.chars().map(String::from).collect();
        loop {
            let pairs = parts.windows(2).enumerate();
            let known = pairs.filter_map(|(at, pair)| Some((*self.0.get(&pair.concat())?, at)));
            let Some((_, at)) = known.min() else { break };
            let next = parts.remove(at + 1);
            parts[at].push_str(&next);
        }
        let places: Vec<_> = parts.iter().filter_map(|part| self.0.get(part).copied()).collect();
        Cut { lost: parts.len() - places.len(), places }
    }
}

struct Cut {
    places: Vec<i32>,
    /// Letters that the list does not have.
    lost: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the order of the real list, where the parts of a piece stand before it. There is no
    /// single "g" or "r".
    const LIST: [&str; 22] = [
        "<pad>",
        "<eos>",
        "",
        "d",
        "по",
        "пу",
        "га",
        "гай",
        "попу",
        "попугай",
        "at",
        "cat",
        "ed",
        "\u{2581}g",
        "\u{2581}r",
        "ol",
        "olf",
        "\u{2581}golf",
        "\u{2581}red",
        "\u{2581}c",
        "\u{2581}cat",
        "\u{2581}",
    ];

    /// The pieces of a phrase, without the end and what follows it.
    fn of(phrase: &str) -> Vec<&'static str> {
        let all = Pieces::read(&LIST.join("\n")).of(phrase);
        assert_eq!(all.len(), LONGEST);
        let end = all.iter().position(|place| *place == END).unwrap_or(LONGEST);
        assert!(all[end + 1..].iter().all(|place| *place == NOTHING));
        all[..end].iter().map(|place| LIST[*place as usize]).collect()
    }

    #[test]
    fn a_word_is_put_together() {
        assert_eq!(of("попугай"), ["попугай"]);
        assert_eq!(of("Попугай  cat"), ["попугай", "\u{2581}cat"]);
        assert_eq!(of("пугай"), ["пу", "гай"]);
        assert_eq!(of("©"), ["\u{2581}"], "nobody knows this sign");
        assert!(of("").is_empty());
    }

    #[test]
    fn the_first_word_loses_no_letter() {
        assert_eq!(of("golf"), ["\u{2581}golf"]);
        assert_eq!(of("red cat"), ["\u{2581}red", "\u{2581}cat"]);
        assert_eq!(of("cat"), ["cat"], "without the space, as the model has learned it");
    }

    #[test]
    fn a_long_phrase_still_has_an_end() {
        let all = Pieces::read(&LIST.join("\n")).of(&"cat ".repeat(100));
        assert_eq!((all.len(), all[0], all[LONGEST - 1]), (LONGEST, 11, END));
    }
}
