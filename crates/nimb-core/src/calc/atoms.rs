//! Cuts what was typed into words, numbers and signs.

use super::book::{self, Book};
use super::number::Number;

#[derive(Debug, Clone)]
pub(super) enum Atom {
    /// In small letters, and "е" for "ё".
    Word(String),
    /// The number and its digits as they were typed.
    Number(Number, String),
    Sign(char),
}

impl Atom {
    pub(super) fn first_letter(&self) -> Option<char> {
        match self {
            Self::Word(text) | Self::Number(_, text) => text.chars().next(),
            Self::Sign(sign) => Some(*sign),
        }
    }

    /// Whether it is this word of a table.
    pub(super) fn is(&self, pattern: &str) -> bool {
        match self {
            Self::Word(word) => book::is_form(word, pattern),
            Self::Number(_, digits) => digits == pattern,
            Self::Sign(sign) => {
                let mut signs = pattern.chars();
                signs.next() == Some(*sign) && signs.next().is_none()
            }
        }
    }
}

/// `None` when there is a number nobody can read, such as "1.2.3".
pub(super) fn cut(text: &str, commas_group: bool, book: &Book) -> Option<Vec<Atom>> {
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).map(simple).collect();
    let mut atoms: Vec<Atom> = Vec::new();
    let mut at = 0;
    while let Some(&letter) = text.get(at) {
        let next = text.get(at + 1).copied();
        let starts_number = letter.is_ascii_digit()
            || matches!(letter, '.' | ',') && next.is_some_and(|next| next.is_ascii_digit());
        if letter.is_whitespace() {
            at += 1;
        } else if starts_number {
            let (end, digits) = digits(&text, at);
            atoms.push(Atom::Number(read(&digits, commas_group)?, digits));
            at = end;
        } else if letter.is_alphabetic() {
            let length = text[at..].iter().take_while(|letter| letter.is_alphabetic()).count();
            let mut word: String = text[at..at + length].iter().collect();
            at += length;
            at += take_exponent(&text[at..], &mut word, book);
            // The point of an abbreviation.
            if text.get(at) == Some(&'.') {
                at += 1;
            }
            // "Watt-hour" and "usd-eur", but not "5 m-3 m".
            if text.get(at) == Some(&'-')
                && text.get(at + 1).is_some_and(|next| next.is_alphabetic())
            {
                at += 1;
            }
            atoms.push(Atom::Word(word));
        } else {
            let (sign, length) = match (letter, next) {
                ('-' | '=', Some('>')) => ('→', 2),
                ('*', Some('*')) => ('^', 2),
                ('\'', Some('\'')) => ('"', 2),
                _ => (letter, 1),
            };
            at += length;
            match sign {
                '²' | '³' => {
                    let power = if sign == '²' { 2 } else { 3 };
                    atoms.push(Atom::Sign('^'));
                    atoms.push(Atom::Number(Number::whole(power), power.to_string()));
                }
                // Says nothing after a whole number and at the end of a sentence.
                '.' | '?' | '!' | '…' => {}
                _ => atoms.push(Atom::Sign(sign)),
            }
        }
    }
    add_inches(&mut atoms);
    Some(atoms)
}

/// One sign for the many that mean the same.
fn simple(letter: char) -> char {
    match letter {
        'ё' => 'е',
        '×' | '✕' | '✖' | '·' | '∙' | '•' | '⋅' => '*',
        '÷' | ':' | '∕' | '⁄' => '/',
        '−' | '–' | '—' | '‐' | '‑' => '-',
        '’' | '‘' | '′' | '`' => '\'',
        '″' | '”' | '“' | '„' | '«' | '»' => '"',
        '≈' => '=',
        '⇒' | '➡' | '⟶' => '→',
        'º' | '˚' => '°',
        letter => letter,
    }
}

/// The digit of "m2", "m²" or "m^2", when there is such a unit.
fn take_exponent(rest: &[char], word: &mut String, book: &Book) -> usize {
    let (digit, length) = match rest {
        ['²', ..] => ('2', 1),
        ['³', ..] => ('3', 1),
        ['^', digit @ ('2' | '3'), ..] => (*digit, 2),
        [digit @ ('2' | '3'), ..] => (*digit, 1),
        _ => return 0,
    };
    if rest.get(length).is_some_and(|next| next.is_alphanumeric()) {
        return 0;
    }
    word.push(digit);
    if book.has_word(word) {
        length
    } else {
        word.pop();
        0
    }
}

/// Takes the digits of one number with their points and commas. Groups of three can stand apart.
fn digits(text: &[char], start: usize) -> (usize, String) {
    let is_digit = |at: usize| text.get(at).is_some_and(char::is_ascii_digit);
    let mut digits = String::new();
    let mut at = start;
    let mut grouped = true;
    let mut leading = 0;
    while let Some(&letter) = text.get(at) {
        if letter.is_ascii_digit() {
            digits.push(letter);
            leading += 1;
        } else if matches!(letter, '.' | ',') && is_digit(at + 1) {
            digits.push(letter);
            grouped = false;
        } else if letter.is_whitespace()
            && grouped
            && leading <= 3
            && (1..4).all(|next| is_digit(at + next))
            && !is_digit(at + 4)
        {
            leading = 0;
        } else {
            break;
        }
        at += 1;
    }
    // An exponent only when nothing stands between: "2e3", but not "2 eur".
    if text.get(at) == Some(&'e') {
        let signed = matches!(text.get(at + 1), Some('+' | '-'));
        let first = at + 1 + usize::from(signed);
        let count = text[first.min(text.len())..].iter().take_while(|l| l.is_ascii_digit()).count();
        let after = text.get(first + count);
        if count > 0 && !after.is_some_and(|next| next.is_alphabetic()) {
            digits.extend(&text[at..first + count]);
            at = first + count;
        }
    }
    (at, digits)
}

fn read(digits: &str, commas_group: bool) -> Option<Number> {
    let count = |mark| digits.matches(mark).count();
    let (points, commas) = (count('.'), count(','));
    let last = digits.rfind(['.', ',']);
    let decimal = match (points, commas) {
        (0, 0) => None,
        (1, 0) => last,
        (0, 1) if commas_group && is_grouped(digits, ',') => None,
        (0, 1) => last,
        (0, _) if is_grouped(digits, ',') => None,
        (_, 0) if is_grouped(digits, '.') => None,
        (1, _) if digits.rfind('.') == last => last,
        (_, 1) if digits.rfind(',') == last => last,
        _ => return None,
    };
    let (whole, fraction) = match decimal {
        Some(at) => (&digits[..at], &digits[at + 1..]),
        None => (digits, ""),
    };
    let mark = if whole.contains(',') { ',' } else { '.' };
    if whole.contains(mark) && !is_grouped(whole, mark) {
        return None;
    }
    let mut plain: String = whole.chars().filter(|letter| *letter != mark).collect();
    if decimal.is_some() {
        plain.push('.');
        plain.push_str(fraction);
    }
    Number::read(&plain)
}

/// "1,234,567": up to three digits, then always three.
fn is_grouped(digits: &str, mark: char) -> bool {
    let mut groups = digits.split(mark);
    let first = groups.next().unwrap_or_default();
    (1..4).contains(&first.len())
        && first != "0"
        && groups.all(|group| group.len() == 3 && group.bytes().all(|digit| digit.is_ascii_digit()))
}

/// `6'2` means six feet two inches.
fn add_inches(atoms: &mut Vec<Atom>) {
    for at in (1..atoms.len().saturating_sub(1)).rev() {
        if matches!(atoms[at], Atom::Sign('\''))
            && matches!(atoms[at - 1], Atom::Number(..))
            && matches!(atoms[at + 1], Atom::Number(..))
            && !matches!(atoms.get(at + 2), Some(Atom::Sign('"' | '\'')))
        {
            atoms.insert(at + 2, Atom::Sign('"'));
        }
    }
}
