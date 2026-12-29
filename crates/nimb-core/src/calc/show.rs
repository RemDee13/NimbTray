//! Writes numbers the way the language of the interface does.

use super::Amount;
use super::book::{Book, Kind};
use super::number::Number;

/// Does not break a line.
const SPACE: char = '\u{a0}';
/// From here on the zeros say less than the power.
const LARGEST: f64 = 1e15;
/// Nobody reads more digits than this has.
const LONGEST: f64 = 1e21;
const SMALLEST: f64 = 1e-9;

#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub russian: bool,
    /// How many places after the point a rounded number has.
    pub decimals: u32,
}

impl Style {
    /// As it is shown: "2 947,10 $" or "$2,947.10".
    pub fn amount(self, amount: Amount, book: &Book) -> String {
        let number = self.number(amount, book);
        let Some(unit) = amount.unit.map(|unit| book.unit(unit)) else {
            return match (amount.percent, self.russian) {
                (true, true) => format!("{number}{SPACE}%"),
                (true, false) => format!("{number}%"),
                (false, _) => number,
            };
        };
        let sign = unit.sign(self.russian);
        if !self.russian && unit.has_own_sign() {
            match number.strip_prefix('−') {
                Some(number) => format!("−{sign}{number}"),
                None => format!("{sign}{number}"),
            }
        } else if matches!(sign, "°" | "′" | "″") {
            format!("{number}{sign}")
        } else {
            format!("{number}{SPACE}{}", sign.replace(' ', "\u{a0}"))
        }
    }

    /// Without the unit.
    pub fn number(self, amount: Amount, book: &Book) -> String {
        let (whole, fraction, power) = self.parts(amount, book);
        let mut text = String::new();
        if amount.number.is_negative() {
            text.push('−');
        }
        let separator = if self.russian { SPACE } else { ',' };
        for (at, digit) in whole.chars().enumerate() {
            if at > 0 && (whole.len() - at).is_multiple_of(3) {
                text.push(separator);
            }
            text.push(digit);
        }
        self.finish(text, &fraction, power)
    }

    /// For another program: digits, and nothing between them.
    pub fn copied(self, amount: Amount, book: &Book) -> String {
        let (whole, fraction, power) = self.parts(amount, book);
        let sign = if amount.number.is_negative() { "-" } else { "" };
        self.finish(format!("{sign}{whole}"), &fraction, power)
    }

    fn finish(self, mut text: String, fraction: &str, power: Option<i32>) -> String {
        if !fraction.is_empty() {
            text.push(if self.russian { ',' } else { '.' });
            text.push_str(fraction);
        }
        if let Some(power) = power {
            text.push_str(&format!("e{power}"));
        }
        text
    }

    /// The digits before and after the point, and the power of ten when it is written.
    fn parts(self, amount: Amount, book: &Book) -> (String, String, Option<i32>) {
        let number = amount.number;
        let size = number.to_f64().abs();
        // A whole number whose digits would be lost is written in full.
        let is_exact = size < LONGEST && number.has_more_digits(self.decimals + 1);
        if size != 0.0 && !(SMALLEST..LARGEST).contains(&size) && !is_exact {
            let text = format!("{size:.*e}", self.decimals as usize);
            let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
            let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
            let fraction = fraction.trim_end_matches('0').to_owned();
            return (whole.to_owned(), fraction, power.parse().ok());
        }

        let kind = amount.unit.map(|unit| book.unit(unit).kind);
        let money = kind == Some(Kind::Currency);
        // Small numbers keep as many digits as large ones have, wherever these begin.
        let small = if money { 0.1 } else { 1.0 };
        let places = if kind.is_none()
            && let Some(places) = number.places()
        {
            places
        } else if size > 0.0 && size < small {
            let first = -size.log10().floor() as i32;
            self.decimals + u32::try_from(first).unwrap_or(0)
        } else {
            self.decimals
        };
        let (whole, mut fraction) = number.digits(places);
        // Money has its cents also when there are none.
        let shortest = if money { self.decimals as usize } else { 0 };
        while fraction.len() > shortest && fraction.ends_with('0') {
            fraction.pop();
        }
        (whole, fraction, None)
    }
}

impl Number {
    /// Whether nothing was lost by writing it with these places.
    #[cfg(test)]
    pub(super) fn is(self, text: &str) -> bool {
        Self::read(text).and_then(|other| self.subtract(other)).is_some_and(Self::is_zero)
    }
}
