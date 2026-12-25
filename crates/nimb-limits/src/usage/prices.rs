//! What the same work would cost through the API, in dollars per million tokens.
//!
//! Taken from <https://platform.claude.com/docs/en/about-claude/pricing> and the model pages of
//! <https://developers.openai.com/api/docs/models> on 2026-12-26. A model that is not in the
//! table has no price, because a guess would look like a fact.

use super::Tokens;
use crate::Service;

/// Requests of one model can have different prices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Rate {
    pub fast: bool,
    /// The prompt was longer than the usual price allows.
    pub long: bool,
}

#[derive(Debug, Clone, Copy)]
struct Price {
    input: f64,
    /// Kept in the cache for minutes and for an hour.
    write: [f64; 2],
    read: f64,
    output: f64,
    /// Factors for everything that goes in and for the answer when the prompt is long.
    long: [f64; 2],
}

const SAME: [f64; 2] = [1.0, 1.0];

const fn claude(input: f64, read: f64, long: [f64; 2]) -> Price {
    Price { input, write: [input * 1.25, input * 2.0], read, output: input * 5.0, long }
}

const fn openai(input: f64, read: f64, write: f64, output: f64, long: [f64; 2]) -> Price {
    Price { input, write: [write, write], read, output, long }
}

fn price(service: Service, model: &str) -> Option<Price> {
    const LONG: [f64; 2] = [2.0, 1.5];
    Some(match service {
        Service::Claude => match model {
            "claude-fable-5-2" => claude(8.0, 0.20, SAME),
            "claude-fable-5-1" => claude(10.0, 0.25, SAME),
            "claude-fable-5" => claude(10.0, 1.0, SAME),
            "claude-opus-5-6" | "claude-opus-5-5" => claude(4.0, 0.20, SAME),
            "claude-opus-5" | "claude-opus-4-8" | "claude-opus-4-7" | "claude-opus-4-6"
            | "claude-opus-4-5" => claude(5.0, 0.50, SAME),
            "claude-opus-4-1" | "claude-opus-4" => claude(15.0, 1.50, SAME),
            "claude-sonnet-5-6" | "claude-sonnet-5-5" => claude(2.0, 0.10, SAME),
            "claude-sonnet-5" => claude(2.0, 0.20, SAME),
            "claude-sonnet-4-6" | "claude-sonnet-4-5" | "claude-sonnet-4" => {
                claude(3.0, 0.30, SAME)
            }
            "claude-haiku-5-5" => claude(0.10, 0.01, [5.0, 5.0]),
            "claude-haiku-4-5" => claude(1.0, 0.10, SAME),
            _ => return None,
        },
        Service::ChatGpt => match model {
            "gpt-6.3-astra" => openai(8.0, 0.40, 10.0, 40.0, SAME),
            "gpt-6.2-astra" => openai(8.0, 0.40, 10.0, 40.0, LONG),
            "gpt-6-astra" => openai(10.0, 1.0, 12.5, 50.0, LONG),
            "gpt-6.2-sol" | "gpt-6.1-sol" => openai(2.0, 0.10, 2.5, 10.0, LONG),
            "gpt-6-sol" => openai(2.0, 0.20, 2.5, 10.0, LONG),
            "gpt-6-luna" => openai(0.10, 0.01, 0.125, 0.50, LONG),
            "gpt-5.5" => openai(5.0, 0.50, 5.0, 30.0, LONG),
            "gpt-5.4" => openai(2.5, 0.25, 2.5, 15.0, LONG),
            "gpt-5.4-mini" => openai(0.75, 0.075, 0.75, 4.5, SAME),
            "gpt-5.4-nano" => openai(0.20, 0.02, 0.20, 1.25, SAME),
            "gpt-5.3-codex" | "gpt-5.2-codex" | "gpt-5.2" => openai(1.75, 0.175, 1.75, 14.0, SAME),
            "gpt-5.1-codex-max" | "gpt-5.1-codex" | "gpt-5.1" | "gpt-5-codex" | "gpt-5" => {
                openai(1.25, 0.125, 1.25, 10.0, SAME)
            }
            "gpt-5.1-codex-mini" => openai(0.25, 0.025, 0.25, 2.0, SAME),
            _ => return None,
        },
        Service::Gemini => return None,
    })
}

/// Longest prompt at the usual price.
pub fn usual_prompt(service: Service) -> u64 {
    if service == Service::Claude { 100_000 } else { 272_000 }
}

pub fn dollars(service: Service, model: &str, rate: Rate, tokens: &Tokens) -> Option<f64> {
    let price = price(service, model)?;
    let [input, output] = if rate.long { price.long } else { SAME };
    let count = |tokens: u64| tokens as f64 / 1e6;
    let entered = count(tokens.input) * price.input
        + count(tokens.write[0]) * price.write[0]
        + count(tokens.write[1]) * price.write[1]
        + count(tokens.read) * price.read;
    let total = entered * input + count(tokens.output) * price.output * output;
    // Every model that has a fast mode asks twice the price for it.
    Some(if rate.fast { total * 2.0 } else { total })
}

/// `claude-haiku-4-5-20251001` and `claude-opus-5-6[1m]` cost the same as without the ending.
pub fn plain_model(model: &str) -> &str {
    let model = model.split('[').next().unwrap_or(model);
    match model.rsplit_once('-') {
        Some((name, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => model,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const MILLION: u64 = 1_000_000;

    fn cost(service: Service, model: &str, rate: Rate) -> f64 {
        let tokens = Tokens {
            input: MILLION,
            write: [MILLION, MILLION],
            read: 10 * MILLION,
            output: MILLION,
        };
        dollars(service, model, rate, &tokens).unwrap()
    }

    #[test]
    fn prices_match_the_published_tables() {
        let usual = Rate::default();
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} is not {b}");
        near(cost(Service::Claude, "claude-opus-5-6", usual), 4.0 + 5.0 + 8.0 + 2.0 + 20.0);
        near(cost(Service::Claude, "claude-fable-5-1", usual), 10.0 + 12.5 + 20.0 + 2.5 + 50.0);
        let long = Rate { long: true, ..usual };
        near(cost(Service::Claude, "claude-haiku-5-5", long), 0.5 + 0.625 + 1.0 + 0.5 + 2.5);
        near(cost(Service::ChatGpt, "gpt-6.1-sol", usual), 2.0 + 2.5 * 2.0 + 1.0 + 10.0);
        near(cost(Service::ChatGpt, "gpt-6.1-sol", long), 2.0 * (2.0 + 2.5 * 2.0 + 1.0) + 15.0);
        let fast = Rate { fast: true, ..usual };
        near(cost(Service::Claude, "claude-opus-5-6", fast), 2.0 * 39.0);
    }

    #[test]
    fn an_unknown_model_has_no_price() {
        let tokens = Tokens { input: MILLION, ..Tokens::default() };
        assert_eq!(dollars(Service::Claude, "claude-opus-9", Rate::default(), &tokens), None);
        assert_eq!(dollars(Service::Gemini, "gemini", Rate::default(), &tokens), None);
    }

    #[test]
    fn endings_do_not_change_the_model() {
        assert_eq!(plain_model("claude-haiku-4-5-20251001"), "claude-haiku-4-5");
        assert_eq!(plain_model("claude-opus-5-6[1m]"), "claude-opus-5-6");
        assert_eq!(plain_model("gpt-6.1-sol"), "gpt-6.1-sol");
    }
}
