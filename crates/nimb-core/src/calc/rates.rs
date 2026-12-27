//! The exchange rates as the server sends them: one JSON object with the dates and what a dollar
//! costs in every currency. The answer is stored as it came.

use super::number::Number;

/// A day, for an answer that does not say when the next one comes.
const DAY: u64 = 86_400;

#[derive(Debug)]
pub struct Rates {
    /// How much of a currency a dollar costs.
    values: Vec<([u8; 3], Number)>,
    /// Seconds since 1970, as everything here.
    updated: u64,
    next: u64,
}

impl Rates {
    /// `None` when it is not a complete answer.
    pub fn read(answer: &str) -> Option<Self> {
        let fine = field(answer, "result")? == "success" && field(answer, "base_code")? == "USD";
        let updated = field(answer, "time_last_update_unix")?.parse().ok()?;
        let next = field(answer, "time_next_update_unix").and_then(|next| next.parse().ok());
        let (_, rates) = answer.split_once("\"rates\"")?;
        let (rates, _) = rates.split_once('{')?.1.split_once('}')?;
        let values: Vec<_> = rates.split(',').filter_map(rate).collect();
        let next = next.unwrap_or(updated + DAY);
        (fine && values.iter().any(|(code, _)| code == b"USD")).then_some(Self {
            values,
            updated,
            next,
        })
    }

    pub fn convert(&self, amount: Number, from: &str, to: &str) -> Option<Number> {
        amount.multiply(self.of(to)?)?.divide(self.of(from)?)
    }

    fn of(&self, code: &str) -> Option<Number> {
        let found = self.values.iter().find(|(own, _)| own == code.as_bytes())?;
        Some(found.1)
    }

    pub fn has(&self, code: &str) -> bool {
        self.of(code).is_some()
    }

    pub fn updated(&self) -> u64 {
        self.updated
    }

    /// Whether the server has newer ones. A clock that was turned back does not make them new for
    /// ever.
    pub fn is_outdated(&self, now: u64) -> bool {
        now >= self.next || now + DAY < self.updated
    }

    /// The month and the day of the rates, both from one.
    pub fn date(&self) -> (u32, u32) {
        date(self.updated)
    }
}

/// The value of a name outside of the rates, without quotes.
fn field<'a>(answer: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = answer.split_once(&format!("\"{name}\""))?;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    match rest.strip_prefix('"') {
        Some(text) => text.split_once('"').map(|(value, _)| value),
        None => rest.split([',', '}', '\n', ' ']).next(),
    }
}

fn rate(text: &str) -> Option<([u8; 3], Number)> {
    let (code, value) = text.split_once(':')?;
    let code = code.trim().strip_prefix('"')?.strip_suffix('"')?;
    let code: [u8; 3] = code.as_bytes().try_into().ok()?;
    let value = Number::read(value.trim())?;
    (code.iter().all(u8::is_ascii_uppercase) && !value.is_zero()).then_some((code, value))
}

/// The month and the day in Greenwich, after "Euclidean affine functions" of the days since March.
fn date(seconds: u64) -> (u32, u32) {
    let days = seconds / DAY + 719_468;
    let of_era = days % 146_097;
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (u32::try_from(month).unwrap_or(1), u32::try_from(day).unwrap_or(1))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"result":"success","provider":"https://www.exchangerate-api.com",
        "time_last_update_unix":1798329751,"time_next_update_unix":1798417821,
        "base_code":"USD","rates":{"USD":1,"RUB":82.174129,"THB":33.931489}}"#;

    #[test]
    fn an_answer_is_read_with_its_dates() {
        let rates = Rates::read(ANSWER).unwrap();
        assert!(rates.has("RUB") && !rates.has("EUR"));
        assert_eq!(rates.updated(), 1_798_329_751);
        assert_eq!(rates.date(), (12, 27));
        assert!(!rates.is_outdated(1_798_417_820));
        assert!(rates.is_outdated(1_798_417_821));
        assert!(rates.is_outdated(1_000_000_000), "the clock was wrong");
    }

    #[test]
    fn what_is_no_answer_is_refused() {
        for text in [
            "",
            "{}",
            "<html>",
            r#"{"result":"error","error-type":"quota-reached"}"#,
            &ANSWER.replace("success", "error"),
            &ANSWER.replace(r#""base_code":"USD""#, r#""base_code":"EUR""#),
            &ANSWER.replace(r#""USD":1"#, r#""USD":0"#),
            &ANSWER[..ANSWER.len() - 2],
            &ANSWER[..60],
        ] {
            assert!(Rates::read(text).is_none(), "{text}");
        }
    }

    #[test]
    fn dates_are_those_of_the_calendar() {
        assert_eq!(date(0), (1, 1));
        assert_eq!(date(951_782_400), (2, 29));
        assert_eq!(date(1_709_251_199), (2, 29));
        assert_eq!(date(1_709_251_200), (3, 1));
        assert_eq!(date(1_798_761_599), (12, 31));
        assert_eq!(date(1_798_761_600), (1, 1));
    }
}
