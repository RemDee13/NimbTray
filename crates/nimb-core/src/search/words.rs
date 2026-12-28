//! The part of a word that stays the same in all its forms, so that "ананасы" finds "ананас".

use rust_stemmers::{Algorithm, Stemmer};

/// `word` is one word in the small letters of [`super::fit::plain`].
pub fn stem(word: &str) -> String {
    if !word.chars().any(|letter| matches!(letter, 'а'..='я')) {
        return Stemmer::create(Algorithm::English).stem(word).into_owned();
    }
    let mut stem = Stemmer::create(Algorithm::Russian).stem(word).into_owned();
    stem.extend(lost(&stem, word));
    stem
}

/// The algorithm takes "диван" for a verb such as "дан", and then it differs from "диване". People
/// look for things much more often than for what somebody did, so the letter comes back.
fn lost(stem: &str, word: &str) -> Option<char> {
    if !stem.ends_with(['а', 'я']) {
        return None;
    }
    match word.strip_prefix(stem)? {
        "в" => Some('в'),
        "л" | "ла" | "ли" | "ло" => Some('л'),
        "н" | "на" | "но" | "ны" => Some('н'),
        "ть" => Some('т'),
        _ => None,
    }
}

/// The letters that every form of the word begins with. A text without them does not have it.
pub fn root(word: &str) -> &str {
    let stem = stem(word);
    let same = word.char_indices().zip(stem.chars()).find(|((_, own), other)| own != other);
    let end = same.map_or(stem.len().min(word.len()), |((at, _), _)| at);
    let root = &word[..end];
    // "cherry" and "cherries", "hope" and "hoping", "possible" and "possibility".
    let root = root.strip_suffix("bl").map_or(root, |short| &root[..=short.len()]);
    root.trim_end_matches(['e', 'i', 'y'])
}

/// The same for every word of a text.
pub fn stems(text: &str) -> Vec<String> {
    text.split(' ').filter(|word| !word.is_empty()).map(stem).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_of_a_word_have_one_stem() {
        for forms in [
            ["ананас", "ананасы", "ананасов"],
            ["кошка", "кошки", "кошкой"],
            ["москва", "москве", "москвы"],
            ["диван", "диваны", "диване"],
            ["банан", "бананов", "банана"],
            ["вокзал", "вокзала", "вокзалы"],
            ["кровать", "кровати", "кроватью"],
            ["рукав", "рукава", "рукаве"],
            ["зеркало", "зеркала", "зеркалу"],
            ["трамвай", "трамваю", "трамваи"],
            ["pineapple", "pineapples", "pineapple"],
        ] {
            let stems = forms.map(stem);
            assert!(stems.iter().all(|stem| *stem == stems[0]), "{stems:?}");
            let has_root = |form: &str| forms.iter().all(|other| other.starts_with(root(form)));
            assert!(forms.iter().all(|form| has_root(form)), "{forms:?}");
            assert!(forms.iter().all(|form| root(form).chars().count() > 2), "{forms:?}");
        }
        for forms in [
            ["cherry", "cherries"],
            ["happy", "happiness"],
            ["hope", "hoping"],
            ["possible", "possibility"],
            ["sky", "skies"],
            ["tie", "tying"],
            ["cat", "cats"],
        ] {
            assert_eq!(stem(forms[0]), stem(forms[1]));
            assert!(forms[1].starts_with(root(forms[0])), "{forms:?}");
            assert!(forms[0].starts_with(root(forms[1])), "{forms:?}");
        }
        assert_eq!((root("cat"), root("ананасов")), ("cat", "ананас"));
        assert_ne!(stem("кошка"), stem("собака"));
        assert_ne!(stem("рукав"), stem("рука"));
        assert_eq!(stems("красные машины"), stems("красная машина"));
    }
}
