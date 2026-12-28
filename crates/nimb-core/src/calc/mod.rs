//! A calculator that understands words, units and currencies in Russian and in English.
//!
//! What was typed is cut into atoms, the atoms get their meanings, and the first reading that makes
//! sense is calculated. What makes no sense has no answer: nothing here complains.

mod atoms;
mod book;
mod history;
mod number;
mod rates;
mod show;
mod sum;
mod tokens;

use serde::{Deserialize, Serialize};

pub use book::{Book, Kind, Unit, UnitId};
pub use history::{Entry, History};
pub use number::Number;
pub use rates::Rates;
pub use show::Style;

use sum::{Means, Stop, Value};
use tokens::Token;

/// Nobody types more into one line.
const LONGEST: usize = 400;
/// Readings of one line that are tried.
const MOST_READINGS: usize = 128;
/// Unfinished words at the end that are left out.
const UNFINISHED: usize = 4;

/// The most places after the point.
pub const MOST_DECIMALS: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Choices {
    /// The codes of the favourite currencies, in their order.
    pub currencies: Vec<String>,
    pub history: bool,
    /// Places after the point of a rounded number.
    pub decimals: u32,
}

impl Default for Choices {
    fn default() -> Self {
        let currencies = ["USD", "EUR", "RUB", "CNY"].map(str::to_owned).to_vec();
        Self { currencies, history: true, decimals: 2 }
    }
}

impl Choices {
    pub fn style(&self, russian: bool) -> Style {
        Style { russian, decimals: self.decimals.min(MOST_DECIMALS) }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Amount {
    pub number: Number,
    pub unit: Option<UnitId>,
    /// The number counts hundredths.
    pub percent: bool,
}

impl Amount {
    pub fn of(number: Number, unit: UnitId) -> Self {
        Self { number, unit: Some(unit), percent: false }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Answer {
    pub amount: Amount,
    /// What was converted into it.
    pub source: Option<Amount>,
    /// A number that was typed and nothing else.
    pub trivial: bool,
    /// Whether an exchange rate can be behind it.
    pub money: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum Outcome {
    /// Not a calculation, or not yet.
    Nothing,
    /// Such as a division by zero.
    Impossible,
    /// It needs exchange rates.
    NoRates,
    Answer(Answer),
}

/// Everything a calculation needs.
#[derive(Clone, Copy)]
pub struct Calculator<'a> {
    pub book: &'a Book,
    pub rates: Option<&'a Rates>,
    /// The codes of currencies. An amount without a target is shown in the first of them.
    pub favourites: &'a [String],
    pub russian: bool,
}

impl Calculator<'_> {
    pub fn calculate(&self, text: &str) -> Outcome {
        self.read(text).unwrap_or(Outcome::Nothing)
    }

    /// `None` when both are of different kinds or a rate is missing.
    pub fn convert(&self, number: Number, from: UnitId, to: UnitId) -> Option<Number> {
        let value = Value { number, unit: Some(from), percent: false };
        self.means().convert(value, to).ok().map(|value| value.number)
    }

    /// A number as it is typed into a field of the converter.
    pub fn number(&self, text: &str) -> Option<Number> {
        match self.calculate(text) {
            Outcome::Answer(Answer { amount, .. }) if amount.unit.is_none() => {
                if amount.percent {
                    amount.number.divide(Number::whole(100))
                } else {
                    Some(amount.number)
                }
            }
            _ => None,
        }
    }

    fn means(&self) -> Means<'_> {
        Means { book: self.book, rates: self.rates }
    }

    fn read(&self, text: &str) -> Option<Outcome> {
        if text.chars().count() > LONGEST {
            return None;
        }
        let atoms = atoms::cut(text, !self.russian, self.book)?;
        let mut line = tokens::read(&atoms, self.book)?;
        while matches!(line.first().and_then(|first| first.first()), Some(Token::Into)) {
            line.remove(0);
        }
        for _ in 0..=UNFINISHED {
            match self.first_reading(&line) {
                Ok(answer) => return Some(Outcome::Answer(answer)),
                Err(Stop::Impossible) => return Some(Outcome::Impossible),
                Err(Stop::NoRate) => return Some(Outcome::NoRates),
                Err(Stop::Nonsense) => {}
            }
            let last = line.pop()?;
            // "6 ft 2" becomes "6 ft 2 in".
            let begins_part = matches!(last[..], [Token::Number(_) | Token::Part(_), ..])
                && matches!(line.last().and_then(|last| last.first()), Some(Token::Unit(_)));
            if !begins_part && !last.iter().any(|token| token.is_open()) {
                return None;
            }
        }
        None
    }

    fn first_reading(&self, line: &[Vec<Token>]) -> Result<Answer, Stop> {
        if line.is_empty() {
            return Err(Stop::Nonsense);
        }
        let mut problem = Stop::Nonsense;
        let mut chosen = vec![0; line.len()];
        for _ in 0..MOST_READINGS {
            let reading: Vec<Token> =
                line.iter().zip(&chosen).map(|(meanings, at)| meanings[*at]).collect();
            match self.answer(&reading) {
                Ok(answer) => return Ok(answer),
                Err(Stop::Nonsense) => {}
                Err(other) if problem == Stop::Nonsense => problem = other,
                Err(_) => {}
            }
            // The next one: the last place changes first.
            let Some(place) = (0..line.len()).rev().find(|at| chosen[*at] + 1 < line[*at].len())
            else {
                break;
            };
            chosen[place] += 1;
            chosen[place + 1..].fill(0);
        }
        Err(problem)
    }

    fn answer(&self, tokens: &[Token]) -> Result<Answer, Stop> {
        let sum = sum::calculate(tokens, self.means())?;
        let (mut value, mut source) = (sum.value, sum.source);
        let is_number = |token: &Token| {
            matches!(token, Token::Number(_) | Token::Part(_) | Token::Times(_) | Token::AndHalf)
        };
        let is_unit = |token: &Token| matches!(token, Token::Unit(_));
        let amount = match tokens {
            [Token::Minus | Token::HowMany | Token::Worth, rest @ ..] => rest,
            all => all,
        };
        let is_amount = amount.iter().all(|token| is_number(token) || is_unit(token));
        if source.is_none()
            && is_amount
            && let Some(unit) = value.unit
            && let Some(target) = self.other_unit(unit)
        {
            source = Some(value);
            value = self.means().convert(value, target)?;
        } else if value.percent && source.is_none() && matches!(tokens, [.., Token::Percent]) {
            // A percentage alone is a number.
            let is_alone = tokens.len() == 2;
            if is_alone {
                value.number = value.number.divide(Number::whole(100)).ok_or(Stop::Nonsense)?;
                value.percent = false;
            }
        }
        let is_money = |token: &Token| matches!(token, Token::Unit(unit) if self.book.unit(*unit).kind == Kind::Currency);
        Ok(Answer {
            amount: value.into(),
            source: source.map(Into::into),
            trivial: tokens.iter().all(is_number),
            money: tokens.iter().any(is_money),
        })
    }

    /// What an amount without a target is shown in.
    fn other_unit(&self, unit: UnitId) -> Option<UnitId> {
        let own = self.book.unit(unit);
        if own.kind != Kind::Currency {
            return self.book.partner(unit, self.russian);
        }
        let other = self.favourites.iter().find(|code| *code != own.code)?;
        self.book.find(Kind::Currency, other)
    }
}

impl From<Value> for Amount {
    fn from(value: Value) -> Self {
        Self { number: value.number, unit: value.unit, percent: value.percent }
    }
}

#[cfg(test)]
mod tests;
