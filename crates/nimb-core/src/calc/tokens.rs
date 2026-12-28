//! Gives every word its meaning. Some have several: "in" is a conversion and an inch, "фунт" is a
//! weight and money. The first reading that makes sense wins later.

use super::atoms::Atom;
use super::book::{Book, Kind, UnitId};
use super::number::Number;

#[derive(Debug, Clone, Copy)]
pub(super) enum Token {
    /// Digits.
    Number(Number),
    /// A number in words, which adds up with its neighbours: "сто двадцать".
    Part(Number),
    /// Thousand, million.
    Times(Number),
    /// "С половиной" after a number.
    AndHalf,
    Unit(UnitId),
    Percent,
    Plus,
    Minus,
    Multiply,
    Divide,
    Power,
    Open,
    Close,
    /// What follows is the unit of the answer.
    Into,
    Of,
    Root,
    /// "Сколько", which turns a conversion around: "сколько бат в долларе".
    HowMany,
    /// "Сколько стоит", which does not: "сколько стоит доллар в рублях".
    Worth,
}

impl Token {
    /// Whether something has to follow.
    pub(super) fn is_open(self) -> bool {
        matches!(
            self,
            Self::Plus
                | Self::Minus
                | Self::Multiply
                | Self::Divide
                | Self::Power
                | Self::Open
                | Self::Into
                | Self::Of
                | Self::Root
                | Self::HowMany
                | Self::Worth
        )
    }
}

const THOUSAND: Number = Number::whole(1_000);
const MILLION: Number = Number::whole(1_000_000);
const BILLION: Number = Number::whole(1_000_000_000);
const PI: Number = Number::Exact(314_159_265_358_979_323_846, 100_000_000_000_000_000_000);

const TWO: Token = Token::Number(Number::whole(2));
const THREE: Token = Token::Number(Number::whole(3));

/// Every phrase and what it stands for, one after another. Nothing for words without a meaning.
const PHRASES: &[(&str, &[Token])] = &[
    ("+, плюс, plus", &[Token::Plus]),
    ("-, минус, minus", &[Token::Minus]),
    (
        "*, x, х, умножить на, помножить на, умножен* на, умножь на, times, multiplied by",
        &[Token::Multiply],
    ),
    (
        "/, разделить на, поделить на, делить на, деленн* на, раздели на, divided by, over",
        &[Token::Divide],
    ),
    ("^, в степени, to the power of", &[Token::Power]),
    ("в квадрате, squared", &[Token::Power, TWO]),
    ("в кубе, cubed", &[Token::Power, THREE]),
    ("(, [", &[Token::Open]),
    ("), ]", &[Token::Close]),
    ("%, процент*, percent, pct", &[Token::Percent]),
    ("→, =, в, во, на, к, in, to, into, as, равно, равняется, equals", &[Token::Into]),
    ("от, из, of, out of", &[Token::Of]),
    (
        "√, корень, корень из, квадратн* корень из, sqrt, square root, square root of",
        &[Token::Root],
    ),
    ("сколько, how many, how much", &[Token::HowMany]),
    (
        "сколько стоит, сколько стоят, сколько будет, сколько составит, сколько это, how much is, \
         how much are",
        &[Token::Worth],
    ),
    ("с половиной, and a half", &[Token::AndHalf]),
    ("пи, pi, π", &[Token::Number(PI)]),
    (
        "и, and, будет, это, составит, стоит, стоят, курс, посчитай, пожалуйста, переведи, \
         перевести, конвертируй, convert, calculate, please, what is, what ' s, is, rate",
        &[],
    ),
];

const NUMBERS: &[(&str, i128)] = &[
    ("ноль, нуль, zero", 0),
    ("один, одна, одно, одну, one", 1),
    ("два, две, two", 2),
    ("три, three", 3),
    ("четыре, four", 4),
    ("пять, five", 5),
    ("шесть, six", 6),
    ("семь, seven", 7),
    ("восемь, eight", 8),
    ("девять, nine", 9),
    ("десять, ten", 10),
    ("одиннадцать, eleven", 11),
    ("двенадцать, twelve", 12),
    ("тринадцать, thirteen", 13),
    ("четырнадцать, fourteen", 14),
    ("пятнадцать, fifteen", 15),
    ("шестнадцать, sixteen", 16),
    ("семнадцать, seventeen", 17),
    ("восемнадцать, eighteen", 18),
    ("девятнадцать, nineteen", 19),
    ("двадцать, twenty", 20),
    ("тридцать, thirty", 30),
    ("сорок, forty", 40),
    ("пятьдесят, fifty", 50),
    ("шестьдесят, sixty", 60),
    ("семьдесят, seventy", 70),
    ("восемьдесят, eighty", 80),
    ("девяносто, ninety", 90),
    ("сто", 100),
    ("двести", 200),
    ("триста", 300),
    ("четыреста", 400),
    ("пятьсот", 500),
    ("шестьсот", 600),
    ("семьсот", 700),
    ("восемьсот", 800),
    ("девятьсот", 900),
];

const FRACTIONS: &[(&str, Number)] = &[
    ("половин*, пол, half", Number::Exact(1, 2)),
    ("треть, трети", Number::Exact(1, 3)),
    ("четверть, четверти, quarter", Number::Exact(1, 4)),
    ("полтора, полторы, полутора", Number::Exact(3, 2)),
];

const TIMES: &[(&str, Number)] = &[
    ("hundred*", Number::whole(100)),
    ("дюжин*, dozen*", Number::whole(12)),
    ("тысяч*, тыс, тыщ*, thousand*", THOUSAND),
    ("миллион*, млн, лям*, million*, mln, mio", MILLION),
    ("миллиард*, млрд, billion*, bn, bln", BILLION),
    ("триллион*, трлн, trillion*, trn", Number::whole(1_000_000_000_000)),
];

/// The meanings of every place, or `None` when there is a word that nobody knows. The last word can
/// be half typed: it is left out then.
pub(super) fn read(atoms: &[Atom], book: &Book) -> Option<Vec<Vec<Token>>> {
    let mut tokens: Vec<Vec<Token>> = Vec::new();
    // Beside degrees "300 K" are not thousands.
    let degrees = atoms.iter().any(|atom| atom.is("°"));
    let mut at = 0;
    while at < atoms.len() {
        let rest = &atoms[at..];
        let after_number = matches!(
            tokens.last().and_then(|last| last.first()),
            Some(Token::Number(_) | Token::Part(_))
        );
        // "100 a" is an area, but "half a mile" is not.
        let after_half = at > 0 && atoms[at - 1].is("half");
        if (!after_number || after_half) && is_article(rest, book) {
            at += 1;
            continue;
        }
        if let Atom::Number(number, _) = rest[0] {
            tokens.push(vec![Token::Number(number)]);
            at += 1;
            continue;
        }
        let (unit_length, units) = book.read(rest);
        let units = units.into_iter().map(Token::Unit);
        let (length, phrase) = longest(rest, PHRASES).unwrap_or((0, &[]));
        let before = tokens.len().checked_sub(2).map(|at| &tokens[at][..]);
        let short = if after_number && !degrees { short_times(rest, before, book) } else { None };

        if let Some(times) = short {
            let mut meanings = vec![Token::Times(times)];
            meanings.extend(units.filter(|_| unit_length == 1));
            meanings.extend(phrase.iter().filter(|_| length == 1));
            tokens.push(meanings);
            at += 1;
        } else if unit_length > length {
            tokens.push(units.collect());
            at += unit_length;
        } else if length > 0 {
            for (place, token) in phrase.iter().enumerate() {
                tokens.push(vec![*token]);
                if place == 0 && matches!(rest[0], Atom::Word(ref word) if word == "на") {
                    tokens.last_mut()?.push(Token::Multiply);
                }
            }
            if unit_length == length
                && let Some(last) = tokens.last_mut()
            {
                last.extend(units);
            }
            at += length;
        } else if let Some((length, number)) = longest(rest, NUMBERS) {
            tokens.push(vec![Token::Part(Number::whole(number))]);
            at += length;
        } else if let Some((length, times)) = longest(rest, TIMES) {
            tokens.push(vec![Token::Times(times)]);
            at += length;
        } else if let Some((length, number)) = longest(rest, FRACTIONS) {
            at += length;
            // "Half of" is fifty percent of.
            if atoms.get(at).is_some_and(|next| next.is("of") || next.is("от") || next.is("из"))
            {
                tokens.push(vec![Token::Number(number.multiply(Number::whole(100))?)]);
                tokens.push(vec![Token::Percent]);
            } else {
                tokens.push(vec![Token::Part(number)]);
            }
        } else if let Some(units) = half_a_unit(&rest[0], book) {
            tokens.push(vec![Token::Part(Number::Exact(1, 2))]);
            tokens.push(units);
            at += 1;
        } else if rest.len() == 1 && is_beginning(&rest[0], book) {
            break;
        } else {
            return None;
        }
    }
    Some(tokens)
}

fn longest<T: Copy>(atoms: &[Atom], table: &[(&str, T)]) -> Option<(usize, T)> {
    let mut found: Option<(usize, T)> = None;
    for (phrases, meaning) in table {
        for phrase in phrases.split(", ") {
            let words = phrase.split_whitespace();
            let length = words.clone().count();
            if length > found.map_or(0, |(length, _)| length)
                && length <= atoms.len()
                && words.zip(atoms).all(|(word, atom)| atom.is(word))
            {
                found = Some((length, *meaning));
            }
        }
    }
    found
}

/// "a mile", but not "100 a", which is an area.
fn is_article(atoms: &[Atom], book: &Book) -> bool {
    let [Atom::Word(word), rest @ ..] = atoms else { return false };
    matches!(word.as_str(), "a" | "an" | "the")
        && matches!(rest.first(), Some(Atom::Word(_)))
        && (book.read(rest).0 > 0 || longest(rest, TIMES).is_some())
}

/// A single letter after a number: "100k", "5 т.р.", "$2m".
fn short_times(atoms: &[Atom], before: Option<&[Token]>, book: &Book) -> Option<Number> {
    let Atom::Word(word) = &atoms[0] else { return None };
    let is_money = |token: &Token| matches!(token, Token::Unit(unit) if book.unit(*unit).kind == Kind::Currency);
    let money_before = before.is_some_and(|tokens| tokens.iter().any(is_money));
    let money_around = money_before
        || atoms.len() > 1 && {
            let (_, units) = book.read(&atoms[1..]);
            units.into_iter().map(Token::Unit).any(|unit| is_money(&unit))
        };
    match word.as_str() {
        "k" | "к" => Some(THOUSAND),
        "т" | "t" if money_around => Some(THOUSAND),
        "m" | "м" if money_around => Some(MILLION),
        "b" if money_around => Some(BILLION),
        _ => None,
    }
}

/// "Полчаса", "полкило".
fn half_a_unit(atom: &Atom, book: &Book) -> Option<Vec<Token>> {
    let Atom::Word(word) = atom else { return None };
    let rest = word.strip_prefix("пол").filter(|rest| rest.chars().count() > 2)?;
    let (length, units) = book.read(&[Atom::Word(rest.to_owned())]);
    (length > 0).then(|| units.into_iter().map(Token::Unit).collect())
}

/// Whether a word that means nothing yet can still become one that does.
fn is_beginning(atom: &Atom, book: &Book) -> bool {
    let word = match atom {
        Atom::Word(word) => word.as_str(),
        Atom::Sign(sign) => return matches!(sign, ',' | '"' | '\'' | '°' | '<' | '>'),
        Atom::Number(..) => return false,
    };
    let phrases = PHRASES.iter().map(|(phrases, _)| *phrases);
    let numbers = NUMBERS.iter().map(|(words, _)| *words);
    let others = FRACTIONS.iter().chain(TIMES).map(|(words, _)| *words);
    phrases
        .chain(numbers)
        .chain(others)
        .flat_map(|words| words.split([',', ' ']))
        .any(|own| own.starts_with(word))
        || book.has_beginning(word)
}
