//! The units and the currencies with the words people use for them.
//!
//! `data/units.txt` begins every kind with a line without a tab. The other lines hold, separated by
//! tabs: a name for the code, the size in the base unit of its kind, the unit that a lone amount is
//! shown in, the sign and the name in Russian and in English, and the words. `data/currencies.txt`
//! is the same without the size and the partner, and with one sign for both languages.
//!
//! In a word `*` stands for the ending of a case or of the plural.

use super::atoms::Atom;
use super::number::Number;

const UNITS: &str = include_str!("../../data/units.txt");
const CURRENCIES: &str = include_str!("../../data/currencies.txt");

const ENDINGS: [&str; 44] = [
    "", "а", "я", "у", "ю", "е", "и", "ы", "о", "й", "ь", "ом", "ем", "ов", "ев", "ей", "ой", "ам",
    "ям", "ах", "ях", "ою", "ею", "ью", "ами", "ями", "ия", "ии", "ию", "ие", "ий", "ый", "ая",
    "ое", "ые", "ых", "их", "ым", "им", "ую", "ого", "ому", "ыми", "ими",
];
/// Endings of stems on "и", such as "унция".
const LONG_ENDINGS: [&str; 5] = ["ией", "иям", "иях", "иями", "ием"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Currency,
    Length,
    Area,
    Volume,
    Weight,
    Temperature,
    Speed,
    Time,
    Data,
    Pressure,
    Energy,
    Power,
    Angle,
    Fuel,
}

impl Kind {
    pub const ALL: [Self; 14] = [
        Self::Currency,
        Self::Length,
        Self::Area,
        Self::Volume,
        Self::Weight,
        Self::Temperature,
        Self::Speed,
        Self::Time,
        Self::Data,
        Self::Pressure,
        Self::Energy,
        Self::Power,
        Self::Angle,
        Self::Fuel,
    ];

    fn read(name: &str) -> Option<Self> {
        Some(match name {
            "length" => Self::Length,
            "area" => Self::Area,
            "volume" => Self::Volume,
            "weight" => Self::Weight,
            "temperature" => Self::Temperature,
            "speed" => Self::Speed,
            "time" => Self::Time,
            "data" => Self::Data,
            "pressure" => Self::Pressure,
            "energy" => Self::Energy,
            "power" => Self::Power,
            "angle" => Self::Angle,
            "fuel" => Self::Fuel,
            _ => return None,
        })
    }

    /// The two units a converter begins with.
    pub fn first_pair(self) -> [&'static str; 2] {
        match self {
            Self::Currency => ["USD", "EUR"],
            Self::Length => ["mi", "km"],
            Self::Area => ["a", "m2"],
            Self::Volume => ["gal", "l"],
            Self::Weight => ["lb", "kg"],
            Self::Temperature => ["C", "F"],
            Self::Speed => ["km/h", "mph"],
            Self::Time => ["h", "min"],
            Self::Data => ["GB", "MB"],
            Self::Pressure => ["bar", "psi"],
            Self::Energy => ["kcal", "kJ"],
            Self::Power => ["kW", "PS"],
            Self::Angle => ["deg", "rad"],
            Self::Fuel => ["L/100", "mpg"],
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Size {
    /// The base unit is the amount plus `shift`, times `scale`.
    Plain { scale: Number, shift: Number },
    /// The base unit is `scale` divided by the amount: the way per litre and litres per way.
    Inverse(Number),
    /// Known by its rate only.
    Rate,
}

/// A place in the book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitId(u16);

#[derive(Debug)]
pub struct Unit {
    /// For currencies the code of ISO 4217.
    pub code: &'static str,
    pub kind: Kind,
    size: Size,
    partners: &'static str,
    signs: [&'static str; 2],
    names: [&'static str; 2],
    words: &'static str,
}

impl Unit {
    pub fn sign(&self, russian: bool) -> &'static str {
        self.signs[usize::from(!russian)]
    }

    pub fn name(&self, russian: bool) -> &'static str {
        self.names[usize::from(!russian)]
    }

    /// The currency without its country, for a narrow column: "доллар", "baht".
    pub fn short(&self, russian: bool) -> &'static str {
        let name = self.name(russian);
        if !russian {
            return name.rsplit(' ').next().unwrap_or(name);
        }
        let is_country =
            |word: &&str| ["ий", "ый", "ой", "ая", "ое"].iter().any(|end| word.ends_with(end));
        name.split(' ').find(|word| !is_country(word)).or(name.rsplit(' ').next()).unwrap_or(name)
    }

    /// Whether the sign is a picture such as "$" and not the code.
    pub fn has_own_sign(&self) -> bool {
        self.kind == Kind::Currency && self.signs[0] != self.code
    }

    pub(super) fn to_base(&self, amount: Number) -> Option<Number> {
        match self.size {
            Size::Plain { scale, shift } => amount.plus(shift)?.multiply(scale),
            Size::Inverse(scale) => scale.divide(amount),
            Size::Rate => None,
        }
    }

    pub(super) fn of_base(&self, amount: Number) -> Option<Number> {
        match self.size {
            Size::Plain { scale, shift } => amount.divide(scale)?.subtract(shift),
            Size::Inverse(scale) => scale.divide(amount),
            Size::Rate => None,
        }
    }

    /// Smaller than `other`, as inches are after feet.
    pub(super) fn is_part_of(&self, other: &Self) -> bool {
        match (self.size, other.size) {
            (Size::Plain { scale: one, shift }, Size::Plain { scale: two, .. }) => {
                self.kind == other.kind && shift.is_zero() && one.to_f64() < two.to_f64()
            }
            _ => false,
        }
    }
}

/// All units. It is built when a calculation begins and can be dropped afterwards.
#[derive(Debug)]
pub struct Book {
    units: Vec<Unit>,
    /// The words of all units by their first letter.
    words: Vec<(char, UnitId, &'static str)>,
}

impl Default for Book {
    fn default() -> Self {
        Self::new()
    }
}

impl Book {
    pub fn new() -> Self {
        let mut units = Vec::with_capacity(300);
        let mut kind = None;
        for line in UNITS.lines() {
            if !line.contains('\t') {
                kind = Kind::read(line);
            } else if let Some(unit) = kind.and_then(|kind| read_unit(kind, line)) {
                units.push(unit);
            }
        }
        units.extend(CURRENCIES.lines().filter_map(read_currency));

        let ids = (0..).map(UnitId);
        let mut words: Vec<_> = ids
            .zip(&units)
            .flat_map(|(id, unit)| unit.words.split(", ").map(move |words| (id, words)))
            .filter_map(|(id, words)| Some((words.chars().next()?, id, words)))
            .collect();
        words.sort_by_key(|(first, id, _)| (*first, id.0));
        Self { units, words }
    }

    pub fn unit(&self, id: UnitId) -> &Unit {
        &self.units[usize::from(id.0)]
    }

    pub fn find(&self, kind: Kind, code: &str) -> Option<UnitId> {
        self.all().find(|(_, unit)| unit.kind == kind && unit.code == code).map(|(id, _)| id)
    }

    fn all(&self) -> impl Iterator<Item = (UnitId, &Unit)> {
        (0..).map(UnitId).zip(&self.units)
    }

    pub fn of_kind(&self, kind: Kind) -> impl Iterator<Item = UnitId> {
        self.all().filter(move |(_, unit)| unit.kind == kind).map(|(id, _)| id)
    }

    /// The unit that a lone amount of this one is shown in.
    pub(super) fn partner(&self, id: UnitId, russian: bool) -> Option<UnitId> {
        let unit = self.unit(id);
        let mut partners = unit.partners.split(' ');
        let first = partners.next()?;
        let code = if russian { first } else { partners.next().unwrap_or(first) };
        self.find(unit.kind, code)
    }

    /// The units of a kind that have all words of the query at the beginning of a word of theirs.
    pub fn search(&self, kind: Kind, query: &str) -> Vec<UnitId> {
        let query = plain(query);
        let has = |unit: &Unit, word: &str| {
            let names = unit.names.iter().flat_map(|name| name.split([' ', '-']));
            names.map(plain).any(|name| name.starts_with(word))
                || unit.signs.iter().any(|sign| plain(sign).starts_with(word))
                || unit.words.split([',', ' ']).any(|own| own.starts_with(word))
        };
        self.of_kind(kind)
            .filter(|id| query.split_whitespace().all(|word| has(self.unit(*id), word)))
            .collect()
    }

    /// The units whose longest words stand at the beginning, and how many atoms these take.
    pub(super) fn read(&self, atoms: &[Atom]) -> (usize, Vec<UnitId>) {
        let Some(first) = atoms.first().and_then(Atom::first_letter) else {
            return (0, Vec::new());
        };
        let (mut longest, mut found) = (0, Vec::new());
        let start = self.words.partition_point(|(letter, ..)| *letter < first);
        for (_, id, words) in self.words[start..].iter().take_while(|word| word.0 == first) {
            let Some(length) = length(words, atoms).filter(|length| *length >= longest) else {
                continue;
            };
            if length > longest {
                found.clear();
                longest = length;
            }
            if found.last() != Some(id) {
                found.push(*id);
            }
        }
        (longest, found)
    }

    /// Whether somebody who types a unit has come this far.
    pub(super) fn has_beginning(&self, word: &str) -> bool {
        self.words.iter().flat_map(|(.., words)| words.split(' ')).any(|own| {
            own.starts_with(word)
                || own.strip_suffix('*').filter(|stem| !stem.is_empty()).is_some_and(|stem| {
                    word.strip_prefix(stem).is_some_and(|rest| rest.chars().count() < 4)
                })
        })
    }

    pub(super) fn has_word(&self, word: &str) -> bool {
        self.words.iter().flat_map(|(.., words)| words.split(' ')).any(|own| own == word)
    }
}

/// How many atoms the words take, if they are there.
fn length(words: &str, atoms: &[Atom]) -> Option<usize> {
    let mut count = 0;
    for word in words.split(' ') {
        if !atoms.get(count)?.is(word) {
            return None;
        }
        count += 1;
    }
    Some(count)
}

/// Whether `word` is `pattern`, where a star at the end stands for the ending of a case.
pub(super) fn is_form(word: &str, pattern: &str) -> bool {
    // A star alone is the sign of a multiplication.
    let Some(stem) = pattern.strip_suffix('*').filter(|stem| !stem.is_empty()) else {
        return word == pattern;
    };
    let Some(ending) = word.strip_prefix(stem) else { return false };
    if stem.ends_with(|last: char| last.is_ascii_alphabetic()) {
        matches!(ending, "" | "s" | "es")
    } else {
        ENDINGS.contains(&ending) || LONG_ENDINGS.contains(&ending)
    }
}

fn plain(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

fn read_unit(kind: Kind, line: &'static str) -> Option<Unit> {
    let mut fields = line.split('\t');
    let mut next = || fields.next();
    let (code, size, partners) = (next()?, next()?, next()?);
    let size = if let Some(scale) = size.strip_prefix(':') {
        Size::Inverse(Number::read_ratio(scale)?)
    } else {
        let (scale, shift) = size.split_once('+').unwrap_or((size, "0"));
        Size::Plain { scale: Number::read_ratio(scale)?, shift: Number::read(shift)? }
    };
    let (signs, names) = ([next()?, next()?], [next()?, next()?]);
    Some(Unit { code, kind, size, partners, signs, names, words: next()? })
}

fn read_currency(line: &'static str) -> Option<Unit> {
    let mut fields = line.split('\t');
    let mut next = || fields.next();
    let (code, sign) = (next()?, next()?);
    let sign = if sign == "-" { code } else { sign };
    let names = [next()?, next()?];
    let kind = Kind::Currency;
    let signs = [sign; 2];
    Some(Unit { code, kind, size: Size::Rate, partners: "", signs, names, words: next()? })
}
