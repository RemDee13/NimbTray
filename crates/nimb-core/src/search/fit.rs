//! How well a name fits what was typed.

use crate::world::search::simple;

/// The better the smaller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fit {
    /// The whole name.
    Exact,
    Begins,
    /// Every word that was typed begins a word of the name.
    Word,
    /// The first letters of the words, such as "vsc" for "Visual Studio Code".
    Letters,
    /// Somewhere in the name.
    Inside,
}

/// What was typed, prepared for many names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    text: String,
    words: Vec<String>,
}

impl Wanted {
    /// `None` when there is nothing to look for.
    pub fn new(text: &str) -> Option<Self> {
        let text = plain(text);
        let words: Vec<_> = text.split(' ').map(str::to_owned).collect();
        (!text.is_empty()).then_some(Self { text, words })
    }

    /// The same letters for the same search.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn words(&self) -> &[String] {
        &self.words
    }

    pub fn fit(&self, name: &str) -> Option<Fit> {
        self.fit_plain(&plain(name))
    }

    /// The best of several names of the same thing.
    pub fn best<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Option<Fit> {
        names.into_iter().filter_map(|name| self.fit(name)).min()
    }

    /// `name` has gone through [`plain`] already.
    pub fn fit_plain(&self, name: &str) -> Option<Fit> {
        if name == self.text {
            return Some(Fit::Exact);
        }
        if name.starts_with(&self.text) {
            return Some(Fit::Begins);
        }
        // "quicktime" and "quick time" are the same.
        if name.contains(' ') && begins_joined(name, &self.text) {
            let same = |text: &str| text.chars().filter(|letter| *letter != ' ').count();
            return Some(if same(name) == same(&self.text) { Fit::Exact } else { Fit::Begins });
        }
        let begins = |word: &String| name.split(' ').any(|own| own.starts_with(word.as_str()));
        if self.words.iter().all(begins) {
            return Some(Fit::Word);
        }
        if self.words.len() == 1 && self.are_first_letters(name) {
            return Some(Fit::Letters);
        }
        // One letter is inside of nearly everything.
        let inside = |word: &String| name.contains(word.as_str());
        (self.text.chars().nth(1).is_some() && self.words.iter().all(inside)).then_some(Fit::Inside)
    }

    fn are_first_letters(&self, name: &str) -> bool {
        let mut first = name.split(' ').filter_map(|word| word.chars().next());
        self.text.chars().nth(1).is_some()
            && self.text.chars().all(|letter| first.next() == Some(letter))
    }
}

/// Whether one text begins with the other when nobody looks at the spaces.
fn begins_joined(name: &str, wanted: &str) -> bool {
    let mut name = name.chars().filter(|letter| *letter != ' ');
    wanted.chars().filter(|letter| *letter != ' ').all(|letter| name.next() == Some(letter))
}

/// Small letters without accents and signs. A capital letter in the middle begins a word of its
/// own, because names such as "QuickTime" and "IMG_2041.jpg" are written without spaces.
pub fn plain(name: &str) -> String {
    let mut parted = String::with_capacity(name.len() + 4);
    let mut before = None;
    for letter in name.chars() {
        if is_mark(letter) {
            // macOS writes the names of files so: the letter first, and then what is above it.
            let whole = before.and_then(|before| whole(before, letter));
            if let Some(whole) = whole {
                parted.pop();
                parted.push(whole);
                before = Some(whole);
            }
            continue;
        }
        if letter.is_uppercase() && before.is_some_and(char::is_lowercase) {
            parted.push(' ');
        }
        // This one belongs to the words around it, but separates them in the name of a file.
        parted.push(if matches!(letter, '.' | ',') { ' ' } else { letter });
        before = Some(letter);
    }
    simple(&parted)
}

fn is_mark(letter: char) -> bool {
    matches!(letter, '\u{300}'..='\u{36f}')
}

/// Those that are letters of their own. The others lose what is above them anyway.
fn whole(letter: char, mark: char) -> Option<char> {
    Some(match (letter, mark) {
        ('и', '\u{306}') => 'й',
        ('И', '\u{306}') => 'Й',
        ('у', '\u{306}') => 'ў',
        ('У', '\u{306}') => 'Ў',
        ('і', '\u{308}') => 'ї',
        ('І', '\u{308}') => 'Ї',
        _ => return None,
    })
}

/// The keys of the Russian keyboard and of the American one, in the same places.
const RUSSIAN: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";
const LATIN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";

/// The same keys on the other keyboard, for a text that was typed with the wrong one. `None` when
/// the text belongs to neither.
pub fn other_keyboard(text: &str) -> Option<String> {
    let has = |keys: &str| {
        text.chars()
            .flat_map(char::to_lowercase)
            .any(|letter| letter.is_alphabetic() && keys.contains(letter))
    };
    let (from, to) = match (has(RUSSIAN), has(LATIN)) {
        (true, false) => (RUSSIAN, LATIN),
        (false, true) => (LATIN, RUSSIAN),
        _ => return None,
    };
    let other = |letter: char| {
        let small = letter.to_lowercase().next().unwrap_or(letter);
        let place = from.chars().position(|key| key == small)?;
        to.chars().nth(place)
    };
    Some(text.chars().map(|letter| other(letter).unwrap_or(letter)).collect())
}

/// Where the words that were typed are in a text, as places of its bytes, for showing them.
pub fn places(text: &str, wanted: &Wanted) -> Vec<(usize, usize)> {
    let mut places = Vec::new();
    let mut begin = None;
    let mut check = |from: usize, to: usize| {
        let word = plain(&text[from..to]);
        // `plain` parts some words, and then the first part counts.
        if wanted.words.iter().any(|wanted| word.starts_with(wanted.as_str())) {
            places.push((from, to));
        }
    };
    for (at, letter) in text.char_indices() {
        match (letter.is_alphanumeric() || is_mark(letter), begin) {
            (true, None) => begin = Some(at),
            (false, Some(from)) => {
                check(from, at);
                begin = None;
            }
            _ => {}
        }
    }
    if let Some(from) = begin {
        check(from, text.len());
    }
    places
}

/// A piece of a long text around the first place that fits, for one line of a list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Excerpt {
    pub before: String,
    pub found: String,
    pub after: String,
}

/// Letters in front of what was found, and after it.
const BEFORE: usize = 32;
const AFTER: usize = 160;

/// The place where the most of the words stand together. `None` if none of them is there.
pub fn excerpt(text: &str, wanted: &Wanted) -> Option<Excerpt> {
    let places = places(text, wanted);
    let near = |(from, _): (usize, usize)| {
        let end = from + AFTER;
        let own = places.iter().filter(|(other, _)| (from..end).contains(other));
        let words: std::collections::HashSet<_> =
            own.map(|(from, to)| plain(&text[*from..*to])).collect();
        words.len()
    };
    // Words that follow each other are one thing, such as a name.
    let together = |(from, mut to): (usize, usize)| {
        let mut words = vec![plain(&text[from..to])];
        for (next, end) in places.iter().filter(|place| place.0 > from) {
            let between = &text[to..*next];
            let word = plain(&text[*next..*end]);
            if between.chars().count() > 2
                || between.contains(['\n', '\r'])
                || words.contains(&word)
            {
                break;
            }
            to = *end;
            words.push(word);
        }
        (words.len(), to)
    };
    // Long books have thousands of them, and the first ones are as good.
    let first = places.iter().take(500).rev();
    let best = first.max_by_key(|place| (near(**place), together(**place).0))?;
    let (from, to) = (best.0, together(*best).1);
    let tidy = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let begin = text[..from].char_indices().rev().nth(BEFORE).map(|(at, _)| at);
    let mut before = &text[begin.unwrap_or(0)..from];
    if begin.is_some() {
        // It begins with a whole word.
        before = before.split_once(char::is_whitespace).map_or("", |(_, rest)| rest);
    }
    let after = &text[to..];
    let end = after.char_indices().nth(AFTER).map_or(after.len(), |(at, _)| at);
    let after = &after[..end];
    let space = |there: bool| if there { " " } else { "" };
    Some(Excerpt {
        before: format!(
            "{}{}{}",
            if begin.is_some() { "…" } else { "" },
            tidy(before),
            space(before.ends_with(char::is_whitespace) && !tidy(before).is_empty())
        ),
        found: tidy(&text[from..to]),
        after: format!("{}{}", space(after.starts_with(char::is_whitespace)), tidy(after)),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn names_of_macos_have_their_marks_apart() {
        // Composed as the keyboard does it, and apart as Finder writes it.
        let apart = "Чаи\u{306}ковскии\u{306} е\u{308}лка cafe\u{301}.txt";
        assert_eq!(plain(apart), plain("Чайковский ёлка café.txt"));
        assert_eq!(fit("чайков", apart), Some(Fit::Begins));
    }

    #[test]
    fn an_excerpt_shows_the_words_together() {
        let text = "Общий залог.\n\nПо договору арендатор вносит залог 45 000 рублей в день \
                    подписания и получает его обратно.";
        let excerpt = |wanted| excerpt(text, &Wanted::new(wanted).unwrap());
        let found = excerpt("залог 45").unwrap();
        assert_eq!(found.found, "залог 45");
        assert_eq!(found.before, "…По договору арендатор вносит ");
        assert!(found.after.starts_with(" 000 рублей в день"), "{}", found.after);
        let first = excerpt("общ").unwrap();
        assert_eq!((first.before.as_str(), first.found.as_str()), ("", "Общий"));
        assert!(first.after.starts_with(" залог. По"), "one line: {}", first.after);
        assert_eq!(excerpt("ананас"), None);
        let long = "слово ".repeat(5000);
        let long = super::excerpt(&long, &Wanted::new("слово").unwrap()).unwrap();
        assert_eq!((long.before.as_str(), long.found.as_str()), ("", "слово"));
    }

    fn fit(wanted: &str, name: &str) -> Option<Fit> {
        Wanted::new(wanted)?.fit(name)
    }

    #[test]
    fn a_name_fits_in_different_ways() {
        for (wanted, name, expected) in [
            ("safari", "Safari", Some(Fit::Exact)),
            ("saf", "Safari", Some(Fit::Begins)),
            ("time", "QuickTime Player", Some(Fit::Word)),
            ("play quick", "QuickTime Player", Some(Fit::Word)),
            ("quicktime", "QuickTime Player", Some(Fit::Begins)),
            ("nimbtray", "NimbTray", Some(Fit::Exact)),
            ("vsc", "Visual Studio Code", Some(Fit::Letters)),
            ("ari", "Safari", Some(Fit::Inside)),
            ("a", "Safari", None),
            ("s", "Safari", Some(Fit::Begins)),
            ("mail", "Safari", None),
            ("2041", "IMG_2041.jpg", Some(Fit::Word)),
            ("jpg", "IMG_2041.jpg", Some(Fit::Word)),
        ] {
            assert_eq!(fit(wanted, name), expected, "{wanted} in {name}");
        }
    }

    #[test]
    fn russian_names_fit_as_well() {
        assert_eq!(fit("отчет", "Отчёт.docx"), Some(Fit::Begins));
        assert_eq!(fit("аренды дог", "Договор аренды.docx"), Some(Fit::Word));
        assert_eq!(fit("ЗАМЕТКИ", "Заметки"), Some(Fit::Exact));
        assert_eq!(fit("дс", "Доступ к сети"), None);
        assert_eq!(fit("дкс", "Доступ к сети"), Some(Fit::Letters));
    }

    #[test]
    fn signs_alone_find_nothing() {
        for text in ["", "  ", "?!", "..."] {
            assert_eq!(Wanted::new(text), None, "{text}");
        }
    }

    #[test]
    fn the_wrong_keyboard_is_noticed() {
        assert_eq!(other_keyboard("fyfyfc").as_deref(), Some("ананас"));
        assert_eq!(other_keyboard("ыфафкш").as_deref(), Some("safari"));
        assert_eq!(other_keyboard("Ghbdtn 5").as_deref(), Some("привет 5"));
        assert_eq!(other_keyboard("Nt,z").as_deref(), Some("тебя"));
        assert_eq!(other_keyboard("Mac и Windows"), None);
        assert_eq!(other_keyboard("2041"), None);
    }

    #[test]
    fn found_words_can_be_shown() {
        let wanted = Wanted::new("дог ар").unwrap();
        let text = "Договор, аренда (договорная)";
        let shown: Vec<_> =
            places(text, &wanted).iter().map(|(from, to)| &text[*from..*to]).collect();
        assert_eq!(shown, ["Договор", "аренда", "договорная"]);
    }
}
