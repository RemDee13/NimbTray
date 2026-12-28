//! Calculates a row of tokens while it reads it.

use super::book::{Book, Kind, UnitId};
use super::number::Number;
use super::rates::Rates;
use super::tokens::Token;

/// Brackets and signs inside each other. Nobody types more, and a stack is not endless.
const DEEPEST: usize = 40;

#[derive(Debug, Clone, Copy)]
pub(super) struct Value {
    pub number: Number,
    pub unit: Option<UnitId>,
    /// The number counts hundredths.
    pub percent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    Nonsense,
    /// Such as a division by zero.
    Impossible,
    /// It needs an exchange rate, and there is none.
    NoRate,
}

type Result<T = Value> = std::result::Result<T, Stop>;

#[derive(Clone, Copy)]
pub(super) struct Means<'a> {
    pub book: &'a Book,
    pub rates: Option<&'a Rates>,
}

pub(super) struct Sum {
    pub value: Value,
    /// What was converted into it.
    pub source: Option<Value>,
}

impl Value {
    fn plain(number: Number) -> Self {
        Self { number, unit: None, percent: false }
    }

    fn of(number: Number, unit: UnitId) -> Self {
        Self { number, unit: Some(unit), percent: false }
    }
}

pub(super) fn calculate(tokens: &[Token], means: Means) -> Result<Sum> {
    use Token::{HowMany, Into, Unit, Worth};
    match tokens {
        // "Сколько бат в 100 долларах" asks for the first unit.
        [HowMany, Unit(unit), rest @ ..] if !rest.is_empty() => asked(*unit, rest, means),
        // "Сколько стоит доллар в рублях" asks for the last one.
        [Worth, Unit(_), Unit(_), ..] | [Worth, Unit(_), Into, Unit(_), ..] => typed(tokens, means),
        // "Сколько будет рублей в 100 долларах" and "how much is $100 in rubles" are both here.
        [Worth, Unit(unit), rest @ ..] if !rest.is_empty() => match asked(*unit, rest, means) {
            Err(Stop::Nonsense) => typed(tokens, means),
            found => found,
        },
        _ => typed(tokens, means),
    }
}

/// The unit of the answer comes before the sum.
fn asked(unit: UnitId, rest: &[Token], means: Means) -> Result<Sum> {
    let rest = if matches!(rest[0], Token::Into) { &rest[1..] } else { rest };
    let mut reader = Reader { tokens: rest, at: 0, depth: 0, means };
    let source = reader.sum()?;
    if reader.next().is_none() {
        Ok(Sum { value: means.convert(source, unit)?, source: Some(source) })
    } else {
        Err(Stop::Nonsense)
    }
}

/// The units of the answer come after the sum, if there are any.
fn typed(tokens: &[Token], means: Means) -> Result<Sum> {
    let is_question = |token: &Token| matches!(token, Token::HowMany | Token::Worth);
    let tokens: Vec<Token> = tokens.iter().copied().filter(|token| !is_question(token)).collect();
    let mut reader = Reader { tokens: &tokens, at: 0, depth: 0, means };
    let mut value = reader.sum()?;
    let mut source = None;
    while let Some(token) = reader.take() {
        // The word in between can be left out: "100 thb usd".
        let target = if matches!(token, Token::Into) { reader.take() } else { Some(token) };
        let converted = match target {
            Some(Token::Unit(unit)) => means.convert(value, unit)?,
            Some(Token::Percent) if value.percent => value,
            Some(Token::Percent) if value.unit.is_none() => {
                let number = value.number.multiply(Number::whole(100)).ok_or(Stop::Nonsense)?;
                Value { number, unit: None, percent: true }
            }
            _ => return Err(Stop::Nonsense),
        };
        source.get_or_insert(value);
        value = converted;
    }
    Ok(Sum { value, source })
}

impl Means<'_> {
    pub(super) fn convert(self, value: Value, unit: UnitId) -> Result {
        let from = value.unit.ok_or(Stop::Nonsense)?;
        if from == unit {
            return Ok(value);
        }
        let (one, other) = (self.book.unit(from), self.book.unit(unit));
        if one.kind != other.kind {
            return Err(Stop::Nonsense);
        }
        let number = if one.kind == Kind::Currency {
            let rates = self.rates.ok_or(Stop::NoRate)?;
            rates.convert(value.number, one.code, other.code).ok_or(Stop::NoRate)?
        } else {
            let base = one.to_base(value.number).ok_or(Stop::Impossible)?;
            other.of_base(base).ok_or(Stop::Impossible)?
        };
        Ok(Value::of(number, unit))
    }

    fn unit(self, kind: Kind, code: &str) -> Result<UnitId> {
        self.book.find(kind, code).ok_or(Stop::Nonsense)
    }

    fn add(self, one: Value, other: Value) -> Result {
        if other.percent && !one.percent {
            let share = one.number.multiply(hundredths(other)?).ok_or(Stop::Nonsense)?;
            let number = one.number.plus(share).ok_or(Stop::Nonsense)?;
            return Ok(Value { number, ..one });
        }
        let (one, percent) =
            if one.percent && !other.percent { (plain(one)?, false) } else { (one, one.percent) };
        // "5 + 3 km" are kilometres too.
        let (unit, right) = match (one.unit, other.unit) {
            (Some(unit), Some(_)) => (Some(unit), self.convert(other, unit)?.number),
            (unit, own) => (unit.or(own), other.number),
        };
        let number = one.number.plus(right).ok_or(Stop::Nonsense)?;
        Ok(Value { number, unit, percent })
    }

    fn multiply(self, one: Value, other: Value) -> Result {
        let (one, other) = (plain(one)?, plain(other)?);
        let product = |one: Value, other: Value, unit| {
            let number = one.number.multiply(other.number).ok_or(Stop::Nonsense)?;
            Ok(Value { number, unit, percent: false })
        };
        let (Some(first), Some(second)) = (one.unit, other.unit) else {
            return product(one, other, one.unit.or(other.unit));
        };
        let (left, right) = (self.book.unit(first), self.book.unit(second));
        let (sides, unit) = match (left.kind, right.kind) {
            (Kind::Length, Kind::Length) => {
                let (side, square) = squared(left.code);
                ([side, side], (Kind::Area, square))
            }
            (Kind::Area, Kind::Length) => {
                let (square, side, cube) = cubed(left.code);
                ([square, side], (Kind::Volume, cube))
            }
            (Kind::Speed, Kind::Time) => {
                let (time, way) = way(left.code);
                ([left.code, time], (Kind::Length, way))
            }
            (Kind::Power, Kind::Time) => {
                let (power, energy) = work(left.code);
                ([power, "h"], (Kind::Energy, energy))
            }
            (Kind::Length, Kind::Area) | (Kind::Time, Kind::Speed) | (Kind::Time, Kind::Power) => {
                return self.multiply(other, one);
            }
            _ => return Err(Stop::Nonsense),
        };
        let one = self.convert(one, self.unit(left.kind, sides[0])?)?;
        let other = self.convert(other, self.unit(right.kind, sides[1])?)?;
        product(one, other, Some(self.unit(unit.0, unit.1)?))
    }

    fn divide(self, one: Value, other: Value) -> Result {
        let (one, other) = (plain(one)?, plain(other)?);
        if other.number.is_zero() {
            return Err(Stop::Impossible);
        }
        let quotient = |one: Value, other: Value, unit| {
            let number = one.number.divide(other.number).ok_or(Stop::Nonsense)?;
            Ok(Value { number, unit, percent: false })
        };
        let (first, second) = match (one.unit, other.unit) {
            (Some(first), Some(second)) => (first, second),
            (unit, None) => return quotient(one, other, unit),
            (None, Some(_)) => return Err(Stop::Nonsense),
        };
        let (left, right) = (self.book.unit(first), self.book.unit(second));
        if left.kind == right.kind {
            return quotient(one, self.convert(other, first)?, None);
        }
        let (sides, unit) = match (left.kind, right.kind) {
            (Kind::Area, Kind::Length) => {
                let (square, side, _) = cubed(left.code);
                ([square, side], (Kind::Length, side))
            }
            (Kind::Volume, Kind::Length) => (["m3", "m"], (Kind::Area, "m2")),
            (Kind::Volume, Kind::Area) => (["m3", "m2"], (Kind::Length, "m")),
            (Kind::Length, Kind::Time) => match (left.code, right.code) {
                ("mi", _) => (["mi", "h"], (Kind::Speed, "mph")),
                ("km", _) | (_, "h") => (["km", "h"], (Kind::Speed, "km/h")),
                _ => (["m", "s"], (Kind::Speed, "m/s")),
            },
            (Kind::Length, Kind::Speed) => {
                let (time, way) = way(right.code);
                ([way, right.code], (Kind::Time, time))
            }
            (Kind::Energy, Kind::Time) => (["kWh", "h"], (Kind::Power, "kW")),
            (Kind::Energy, Kind::Power) => (["kWh", "kW"], (Kind::Time, "h")),
            _ => return Err(Stop::Nonsense),
        };
        let one = self.convert(one, self.unit(left.kind, sides[0])?)?;
        let other = self.convert(other, self.unit(right.kind, sides[1])?)?;
        quotient(one, other, Some(self.unit(unit.0, unit.1)?))
    }

    fn power(self, base: Value, exponent: Value) -> Result {
        let (base, exponent) = (plain(base)?, plain(exponent)?);
        if exponent.unit.is_some() {
            return Err(Stop::Nonsense);
        }
        let times = exponent.number;
        if base.unit.is_some() {
            return match times {
                Number::Exact(1, 1) => Ok(base),
                Number::Exact(2, 1) => self.multiply(base, base),
                Number::Exact(3, 1) => self.multiply(self.multiply(base, base)?, base),
                _ => Err(Stop::Nonsense),
            };
        }
        let impossible = base.number.is_zero() && times.is_negative()
            || base.number.is_negative() && !times.is_whole();
        if impossible {
            return Err(Stop::Impossible);
        }
        base.number.power(times).map(Value::plain).ok_or(Stop::Nonsense)
    }
}

/// The unit of both sides and of their product.
fn squared(side: &str) -> (&'static str, &'static str) {
    match side {
        "mm" => ("mm", "mm2"),
        "cm" => ("cm", "cm2"),
        "km" => ("km", "km2"),
        "in" => ("in", "in2"),
        "ft" => ("ft", "ft2"),
        "yd" => ("yd", "yd2"),
        "mi" => ("mi", "mi2"),
        _ => ("m", "m2"),
    }
}

/// An area, the length that belongs to it, and what both make.
fn cubed(square: &str) -> (&'static str, &'static str, &'static str) {
    match square {
        "mm2" => ("mm2", "mm", "mm3"),
        "cm2" => ("cm2", "cm", "cm3"),
        "in2" => ("in2", "in", "in3"),
        "ft2" => ("ft2", "ft", "ft3"),
        _ => ("m2", "m", "m3"),
    }
}

/// The time and the way of a speed.
fn way(speed: &str) -> (&'static str, &'static str) {
    match speed {
        "km/h" => ("h", "km"),
        "mph" => ("h", "mi"),
        "kn" => ("h", "nmi"),
        "ft/s" => ("s", "ft"),
        _ => ("s", "m"),
    }
}

fn work(power: &str) -> (&'static str, &'static str) {
    if power == "W" { ("W", "Wh") } else { ("kW", "kWh") }
}

fn hundredths(value: Value) -> Result<Number> {
    value.number.divide(Number::whole(100)).ok_or(Stop::Nonsense)
}

fn plain(value: Value) -> Result {
    if value.percent { hundredths(value).map(Value::plain) } else { Ok(value) }
}

struct Reader<'a> {
    tokens: &'a [Token],
    at: usize,
    depth: usize,
    means: Means<'a>,
}

impl Reader<'_> {
    fn next(&self) -> Option<Token> {
        self.tokens.get(self.at).copied()
    }

    fn take(&mut self) -> Option<Token> {
        let token = self.next();
        self.at += usize::from(token.is_some());
        token
    }

    fn sum(&mut self) -> Result {
        let mut value = self.product()?;
        while let Some(sign @ (Token::Plus | Token::Minus)) = self.next() {
            self.at += 1;
            let mut other = self.product()?;
            if matches!(sign, Token::Minus) {
                // Minus 50 °F are not as many degrees below zero in °C.
                if let (Some(unit), Some(_)) = (value.unit, other.unit) {
                    other = self.means.convert(other, unit)?;
                }
                other.number = other.number.negate();
            }
            value = self.means.add(value, other)?;
        }
        Ok(value)
    }

    fn product(&mut self) -> Result {
        let mut value = self.signed()?;
        // "1/2" is a part of something, "30" is not.
        let mut is_part = false;
        loop {
            let was_part = std::mem::take(&mut is_part);
            match self.next() {
                Some(Token::Multiply) => {
                    self.at += 1;
                    let other = self.signed()?;
                    value = self.means.multiply(value, other)?;
                }
                Some(Token::Divide) => {
                    self.at += 1;
                    let other = self.signed()?;
                    value = self.means.divide(value, other)?;
                    is_part = value.unit.is_none() && value.number.to_f64().abs() < 1.0;
                }
                Some(Token::Of) => {
                    self.at += 1;
                    let other = self.signed()?;
                    value = if value.percent || was_part {
                        self.means.multiply(value, other)?
                    } else {
                        // "30 of 200" is a share.
                        let share = self.means.divide(value, other)?;
                        if share.unit.is_some() {
                            return Err(Stop::Nonsense);
                        }
                        let number = share.number.multiply(Number::whole(100));
                        let number = number.ok_or(Stop::Nonsense)?;
                        Value { number, unit: None, percent: true }
                    };
                }
                Some(Token::Open) => {
                    let other = self.signed()?;
                    value = self.means.multiply(value, other)?;
                }
                _ => return Ok(value),
            }
        }
    }

    fn signed(&mut self) -> Result {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(Stop::Nonsense);
        }
        let value = match self.next() {
            Some(Token::Minus) => {
                self.at += 1;
                let value = self.signed()?;
                Value { number: value.number.negate(), ..value }
            }
            Some(Token::Plus) => {
                self.at += 1;
                self.signed()?
            }
            _ => {
                let base = self.single()?;
                if matches!(self.next(), Some(Token::Power)) {
                    self.at += 1;
                    let exponent = self.signed()?;
                    self.means.power(base, exponent)?
                } else {
                    base
                }
            }
        };
        self.depth -= 1;
        Ok(value)
    }

    fn single(&mut self) -> Result {
        match self.next() {
            Some(Token::Open) => {
                self.at += 1;
                let value = self.sum()?;
                // The last brackets can be left open.
                match self.take() {
                    Some(Token::Close) | None => {}
                    Some(_) => return Err(Stop::Nonsense),
                }
                match self.next() {
                    Some(Token::Unit(unit)) if value.unit.is_none() && !value.percent => {
                        self.at += 1;
                        Ok(Value::of(value.number, unit))
                    }
                    Some(Token::Percent) if value.unit.is_none() && !value.percent => {
                        self.at += 1;
                        Ok(Value { percent: true, ..value })
                    }
                    _ => Ok(value),
                }
            }
            Some(Token::Root) => {
                self.at += 1;
                let value = plain(self.signed()?)?;
                if value.unit.is_some() {
                    Err(Stop::Nonsense)
                } else if value.number.is_negative() {
                    Err(Stop::Impossible)
                } else {
                    value.number.root().map(Value::plain).ok_or(Stop::Nonsense)
                }
            }
            Some(Token::Unit(unit)) => {
                self.at += 1;
                // "$100" and "usd 100", but a kilometre is one.
                let money = self.means.book.unit(unit).kind == Kind::Currency;
                let number = if money { self.number()? } else { None };
                Ok(Value::of(number.unwrap_or(Number::ONE), unit))
            }
            _ => {
                let number = self.number()?.ok_or(Stop::Nonsense)?;
                match self.next() {
                    Some(Token::Percent) => {
                        self.at += 1;
                        Ok(Value { number, unit: None, percent: true })
                    }
                    Some(Token::Unit(unit)) => {
                        self.at += 1;
                        self.parts(Value::of(number, unit), unit)
                    }
                    _ => Ok(Value::plain(number)),
                }
            }
        }
    }

    /// Adds the inches to the feet: "6 ft 2 in".
    fn parts(&mut self, mut value: Value, mut last: UnitId) -> Result {
        loop {
            let start = self.at;
            let number = self.number()?;
            match (number, self.next()) {
                (Some(number), Some(Token::Unit(unit)))
                    if self.means.book.unit(unit).is_part_of(self.means.book.unit(last)) =>
                {
                    self.at += 1;
                    value = self.means.add(value, Value::of(number, unit))?;
                    last = unit;
                }
                _ => {
                    self.at = start;
                    return Ok(value);
                }
            }
        }
    }

    /// Digits and words of one number: "100 тысяч", "сто двадцать", "1 млн 200 тыс".
    fn number(&mut self) -> Result<Option<Number>> {
        let mut total: Option<Number> = None;
        let mut current: Option<Number> = None;
        let mut largest: Option<Number> = None;
        let or = |number: Option<Number>| number.ok_or(Stop::Nonsense);
        while let Some(token) = self.next() {
            match token {
                Token::Number(number) => {
                    // "5 7" are two numbers, "1 млн 200" is one.
                    let fits = largest.is_none_or(|times| number.to_f64() < times.to_f64());
                    if current.is_some() || !fits {
                        break;
                    }
                    current = Some(number);
                }
                Token::Part(part) => match current {
                    None => current = Some(part),
                    Some(number) if follows(number, part) => current = Some(or(number.plus(part))?),
                    Some(_) => break,
                },
                Token::AndHalf => match current {
                    Some(number) => current = Some(or(number.plus(Number::Exact(1, 2)))?),
                    None => return Err(Stop::Nonsense),
                },
                Token::Times(times) => match (current, total) {
                    (Some(number), _) if times.to_f64() == 100.0 => {
                        current = Some(or(number.multiply(times))?);
                    }
                    (None, Some(number)) => total = Some(or(number.multiply(times))?),
                    (number, _) => {
                        let part = or(number.unwrap_or(Number::ONE).multiply(times))?;
                        total = Some(or(total.unwrap_or(Number::ZERO).plus(part))?);
                        current = None;
                        largest = Some(times);
                    }
                },
                _ => break,
            }
            self.at += 1;
        }
        match (total, current) {
            (Some(total), Some(current)) => Ok(Some(or(total.plus(current))?)),
            (total, current) => Ok(total.or(current)),
        }
    }
}

/// "Двадцать" and "пять" are one number, "пять" and "двадцать" are not.
fn follows(number: Number, part: Number) -> bool {
    let (Number::Exact(number, 1), Number::Exact(part, 1)) = (number, part) else { return false };
    let place = match part {
        1..10 => 10,
        10..100 => 100,
        100..1000 => 1000,
        _ => return false,
    };
    number != 0 && number % place == 0
}
