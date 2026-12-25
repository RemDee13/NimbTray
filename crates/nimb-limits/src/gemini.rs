//! Gemini plans through the Antigravity tool. These are the limits of Antigravity.

use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use serde_json::Value;

use crate::{
    Failure, Problem, Reading, Source, Window, find,
    helper::{Helper, Slot},
    short_name, time, version,
};

const PLACES: &[&str] =
    &["~/.gemini/bin/agy", "~/.local/bin/agy", "/opt/homebrew/bin/agy", "/usr/local/bin/agy"];
const TIMEOUT: Duration = Duration::from_secs(10);
/// The first version that has the command.
const NEEDED: &str = "1.5.22";

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

pub fn read(chosen: Option<&Path>, slot: &Slot) -> Result<Reading, Problem> {
    let program = find::first(chosen, PLACES).ok_or(Problem::NotInstalled)?;
    let output = Helper::start(slot, &program, &["usage", "--json"], TIMEOUT)?.finish()?;
    if let Some(reading) = parse(&output.text, SystemTime::now()) {
        return Ok(reading);
    }
    if output.errors.to_lowercase().contains("sign in") {
        return Err(Problem::SignedOut { program });
    }
    let version = Helper::start(slot, &program, &["--version"], TIMEOUT)?.finish()?;
    match version::find(&version.text) {
        Some(found) if version::is_older(&found, NEEDED) => {
            Err(Problem::TooOld { program, found: Some(found), needed: Some(NEEDED) })
        }
        _ if output.success => Err(Failure::Unreadable.into()),
        _ => Err(Failure::NoLimits.into()),
    }
}

fn parse(text: &[u8], read_at: SystemTime) -> Option<Reading> {
    let answer: Value = serde_json::from_slice(text).ok()?;
    let groups = answer["command"]["data"]["groups"].as_array()?;
    let mut windows = Vec::new();
    for group in groups {
        // One group is the whole plan, so its name would say nothing.
        let scope =
            (groups.len() > 1).then(|| group["name"].as_str().and_then(short_name)).flatten();
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let Some(left) = bucket["remaining_fraction"].as_f64() else { continue };
            windows.push(Window {
                scope: scope.clone(),
                length: bucket["window"].as_str().and_then(length),
                resets_at: bucket["reset_time"].as_str().and_then(time::parse),
                ..Window::new(100.0 * (1.0 - left))
            });
        }
    }
    (!windows.is_empty()).then_some(Reading { plan: None, windows, read_at, source: Source::Tool })
}

/// Only `weekly` was seen so far. Other names are understood when they are unambiguous.
fn length(window: &str) -> Option<Duration> {
    let window = window.to_lowercase();
    let digits: String = window.chars().take_while(char::is_ascii_digit).collect();
    let seconds = match (digits.parse::<u64>(), &window[digits.len()..]) {
        (Err(_), "weekly" | "week") => 7 * DAY,
        (Err(_), "daily" | "day") => DAY,
        (Ok(count @ 1..=1000), unit) => match unit.trim_start_matches([' ', '-', '_']) {
            "h" | "hour" | "hours" | "hourly" => count * HOUR,
            "d" | "day" | "days" => count * DAY,
            _ => return None,
        },
        _ => return None,
    };
    Some(Duration::from_secs(seconds))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn answer(groups: Value) -> Vec<u8> {
        json!({
            "conversation_id": "x", "status": "SUCCESS",
            "command": { "name": "usage", "data": { "groups": groups } },
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn one_group() {
        let text = answer(json!([{
            "name": "Gemini Models",
            "buckets": [
                { "window": "weekly", "remaining_fraction": 0.75, "reset_time": "2027-01-01T20:05:56Z" },
                { "window": "5h", "remaining_fraction": 1, "reset_time": "1970-01-01T00:00:00Z" },
            ],
        }]));
        let reading = parse(&text, SystemTime::UNIX_EPOCH).unwrap();
        let [week, hours] = &reading.windows[..] else { panic!("{reading:?}") };
        assert_eq!((week.scope.as_deref(), week.used_percent), (None, 25.0));
        assert_eq!(week.length, Some(Duration::from_secs(7 * DAY)));
        assert_eq!(week.resets_at, time::parse("2027-01-01T20:05:56Z"));
        assert_eq!(hours.length, Some(Duration::from_secs(5 * HOUR)));
        // A group that was never used has a reset time in 1970.
        assert_eq!((hours.used_percent, hours.resets_at), (0.0, None));
    }

    #[test]
    fn several_groups_keep_their_names() {
        let bucket = json!([{ "window": "fortnight", "remaining_fraction": 0.5 }]);
        let text = answer(json!([
            { "name": "Gemini Models", "buckets": bucket },
            { "name": "Other Models", "buckets": bucket },
            { "name": "Broken" },
        ]));
        let reading = parse(&text, SystemTime::UNIX_EPOCH).unwrap();
        let names: Vec<_> = reading.windows.iter().map(|window| window.scope.as_deref()).collect();
        assert_eq!(names, [Some("Gemini Models"), Some("Other Models")]);
        assert_eq!(reading.windows[0].length, None);
    }

    #[test]
    fn lengths() {
        let hours = |text| length(text).map(|length| length.as_secs() / HOUR);
        for text in ["5h", "5-hour", "5_hours", "5 hours"] {
            assert_eq!(hours(text), Some(5), "{text}");
        }
        assert_eq!(hours("daily"), Some(24));
        assert_eq!(hours("Weekly"), Some(168));
        assert_eq!(hours("30d"), Some(720));
        for text in ["", "monthly", "5", "0h", "h", "99999h"] {
            assert_eq!(hours(text), None, "{text}");
        }
    }

    #[test]
    fn other_answers_are_not_guessed() {
        assert_eq!(parse(b"", SystemTime::UNIX_EPOCH), None);
        assert_eq!(parse(b"Error: something", SystemTime::UNIX_EPOCH), None);
        assert_eq!(parse(&answer(json!([])), SystemTime::UNIX_EPOCH), None);
    }

    #[test]
    #[ignore = "starts the real Antigravity tool, which uses the network"]
    fn live() {
        println!("{:#?}", read(None, &Slot::default()));
    }
}
