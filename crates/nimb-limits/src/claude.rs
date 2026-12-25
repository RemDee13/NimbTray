//! Claude plans through Claude Code.

use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

use serde_json::Value;

use crate::{
    Failure, Problem, Reading, Source, Window, find,
    helper::{Helper, Slot},
    plan_name, short_name, time, version,
};

const PLACES: &[&str] = &[
    "~/.local/bin/claude",
    "/opt/homebrew/bin/claude",
    "/usr/local/bin/claude",
    "~/.claude/local/claude",
];
/// A signed-in session took 18 s in a trial.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The first version whose answer has the report.
const NEEDED: &str = "2.1.273";
/// `/usage` is answered by the tool itself, without a model. The rest keeps the user's hooks,
/// servers and session list out of it.
const ARGUMENTS: &[&str] = &[
    "-p",
    "/usage",
    "--output-format",
    "stream-json",
    "--verbose",
    "--no-session-persistence",
    "--strict-mcp-config",
    "--settings",
    r#"{"disableAllHooks":true}"#,
];

const SESSION: Duration = Duration::from_secs(5 * 3600);
const WEEK: Duration = Duration::from_secs(7 * 86_400);

pub fn read(chosen: Option<&Path>, slot: &Slot) -> Result<Reading, Problem> {
    let mut problem = Problem::NotInstalled;
    for program in find::all(chosen, PLACES) {
        // An old version could take the command for a question to the model, and that would use up
        // the plan. So the version comes first.
        let answer = Helper::start(slot, &program, &["--version"], TIMEOUT)?.finish()?;
        let found = version::find(&answer.text).ok_or(Failure::Unreadable)?;
        if version::is_older(&found, NEEDED) {
            problem = Problem::TooOld { program, found: Some(found), needed: Some(NEEDED) };
            continue;
        }
        let answer = Helper::start(slot, &program, &["auth", "status"], TIMEOUT)?.finish()?;
        let account = account(&answer.text);
        if account.signed_out {
            return Err(Problem::SignedOut { program });
        }
        let answer = Helper::start(slot, &program, ARGUMENTS, TIMEOUT)?.finish()?;
        return match parse(&answer.text, SystemTime::now()) {
            Report::Limits(reading) => Ok(Reading { plan: account.plan, ..reading }),
            Report::Empty => Err(Failure::NoLimits.into()),
            // The tool leaves the report out when nobody is signed in with a plan.
            Report::Missing if answer.success => Err(Problem::SignedOut { program }),
            Report::Missing => Err(Failure::Unreadable.into()),
        };
    }
    Err(problem)
}

#[derive(Debug, Default, PartialEq)]
struct Account {
    /// Only when the tool says so. An answer in another form is not a reason to stop.
    signed_out: bool,
    plan: Option<String>,
}

/// The answer also names the person and the organisation. Those fields are dropped here.
fn account(text: &[u8]) -> Account {
    let status: Value = serde_json::from_slice(text).unwrap_or_default();
    let named = |field: &str| status[field].as_str().and_then(plan_name);
    Account {
        signed_out: status["loggedIn"] == Value::Bool(false),
        plan: named("planTier").or_else(|| named("subscriptionType")),
    }
}

#[derive(Debug, PartialEq)]
enum Report {
    Limits(Reading),
    /// There is a report, but the service gave no limits for it.
    Empty,
    Missing,
}

fn parse(text: &[u8], read_at: SystemTime) -> Report {
    let report = text.split(|byte| *byte == b'\n').find_map(|line| {
        let mut message: Value = serde_json::from_slice(line).ok()?;
        Some(message.get_mut("usage_report")?.take()).filter(Value::is_object)
    });
    let Some(report) = report else { return Report::Missing };
    let rows = report["rate_limits"]["limits"].as_array().map(Vec::as_slice).unwrap_or_default();
    let windows: Vec<_> = rows.iter().filter_map(window).collect();
    if windows.is_empty() {
        return Report::Empty;
    }
    Report::Limits(Reading { plan: None, windows, read_at, source: Source::Tool })
}

/// The rows, their order and their names belong to the service, so unknown ones are kept.
fn window(row: &Value) -> Option<Window> {
    let used = row["percent"].as_f64()?;
    let (kind, group) = (row["kind"].as_str(), row["group"].as_str());
    let length = match group.or(kind)? {
        "session" => Some(SESSION),
        group if group.starts_with("weekly") => Some(WEEK),
        _ => None,
    };
    let scope = &row["scope"];
    let named = ["model", "surface"]
        .iter()
        .find_map(|part| scope[part]["display_name"].as_str().and_then(short_name));
    // A row that cannot be explained by its length is shown under the service's own word.
    let fallback = || match length {
        Some(_) => None,
        None => short_name(&kind.or(group)?.replace('_', " ")),
    };
    Some(Window {
        scope: named.or_else(fallback),
        length,
        resets_at: row["resets_at"].as_str().and_then(time::parse),
        ..Window::new(used)
    })
}

/// What the Claude desktop application noted for itself. It has no reset times, and hours can
/// pass between two notes.
pub fn saved() -> Option<Reading> {
    if !cfg!(target_os = "macos") {
        // The place of this file was only seen on macOS.
        return None;
    }
    let folder = std::env::home_dir()?.join("Library/Application Support/Claude");
    last_sample(&fs::read(folder.join("plan-usage-history.json")).ok()?)
}

fn last_sample(bytes: &[u8]) -> Option<Reading> {
    let history: Value = serde_json::from_slice(bytes).ok()?;
    let samples = history["samples"].as_array()?;
    let last = samples.iter().max_by_key(|sample| sample["t"].as_u64())?;
    let read_at = SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(last["t"].as_u64()?))?;
    let windows: Vec<_> = [("fh", SESSION), ("sd", WEEK)]
        .into_iter()
        .filter_map(|(name, length)| {
            let used = last["u"][name].as_f64()?;
            Some(Window { length: Some(length), ..Window::new(used) })
        })
        .collect();
    (!windows.is_empty()).then_some(Reading {
        plan: None,
        windows,
        read_at,
        source: Source::SavedFile,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    const MOMENT: SystemTime = SystemTime::UNIX_EPOCH;

    fn output(report: Option<Value>) -> Vec<u8> {
        let mut message = json!({ "type": "assistant", "message": { "content": [] } });
        if let Some(report) = report {
            message["usage_report"] = report;
        }
        let start = json!({ "type": "system", "subtype": "init" });
        let end = json!({ "type": "result", "subtype": "success" });
        format!("{start}\n{message}\n{end}\n").into_bytes()
    }

    #[test]
    fn rows_are_taken_as_they_come() {
        let report = json!({ "session": {}, "rate_limits": { "limits": [
            { "kind": "session", "group": "session", "percent": 41,
              "resets_at": "2026-12-26T09:59:59.5+00:00", "severity": "normal", "is_active": true },
            { "kind": "weekly_all", "group": "weekly", "percent": 12.5, "resets_at": null },
            { "kind": "weekly_scoped", "group": "weekly", "percent": 3, "resets_at": null,
              "scope": { "model": { "display_name": "Opus" }, "surface": null } },
            { "kind": "monthly_bonus", "group": "bonus", "percent": 7, "resets_at": null },
            { "kind": "broken", "group": "weekly" },
        ] } });
        let Report::Limits(reading) = parse(&output(Some(report)), MOMENT) else { panic!() };
        let seen: Vec<_> = reading
            .windows
            .iter()
            .map(|window| (window.scope.as_deref(), window.used_percent, window.length))
            .collect();
        assert_eq!(
            seen,
            [
                (None, 41.0, Some(SESSION)),
                (None, 12.5, Some(WEEK)),
                (Some("Opus"), 3.0, Some(WEEK)),
                (Some("monthly bonus"), 7.0, None),
            ]
        );
        assert_eq!(reading.windows[0].resets_at, time::parse("2026-12-26T09:59:59Z"));
    }

    #[test]
    fn only_the_plan_is_taken_from_the_account() {
        let read = |status: Value| {
            let account = account(status.to_string().as_bytes());
            (account.signed_out, account.plan)
        };
        let full = json!({ "loggedIn": true, "email": "someone@example.com", "orgName": "Someone",
                           "subscriptionType": "max", "planTier": "max_5x" });
        assert_eq!(read(full), (false, Some("Max 5x".to_owned())));
        let short = json!({ "loggedIn": true, "subscriptionType": "pro", "planTier": null });
        assert_eq!(read(short), (false, Some("Pro".to_owned())));
        assert_eq!(read(json!({ "loggedIn": false, "subscriptionType": null })), (true, None));
        assert_eq!(account(b"Not logged in"), Account::default());
    }

    #[test]
    fn missing_and_empty_reports_differ() {
        assert_eq!(parse(&output(None), MOMENT), Report::Missing);
        assert_eq!(parse(b"", MOMENT), Report::Missing);
        for limits in [json!(null), json!({ "limits": null }), json!({ "limits": [] })] {
            let report = json!({ "rate_limits": limits });
            assert_eq!(parse(&output(Some(report)), MOMENT), Report::Empty);
        }
    }

    #[test]
    fn the_latest_note_of_the_desktop_application() {
        let history = json!({ "version": 2, "samples": [
            { "t": 2_000_000, "org": "x", "u": { "fh": 23, "sd": 32 } },
            { "t": 3_000_000, "org": "x", "u": { "fh": 0, "sd": 49 } },
            { "t": 1_000_000, "org": "x", "u": { "fh": 90, "sd": 90 } },
        ] });
        let reading = last_sample(history.to_string().as_bytes()).unwrap();
        assert_eq!(reading.read_at, MOMENT + Duration::from_secs(3000));
        assert_eq!(reading.source, Source::SavedFile);
        let used: Vec<_> = reading.windows.iter().map(|window| window.used_percent).collect();
        assert_eq!(used, [0.0, 49.0]);
        assert!(reading.windows.iter().all(|window| window.resets_at.is_none()));
        for text in ["", "{}", r#"{"samples":[]}"#, r#"{"samples":[{"t":5}]}"#] {
            assert_eq!(last_sample(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    #[ignore = "starts the real Claude Code, which uses the network"]
    fn live() {
        println!("{:#?}", read(None, &Slot::default()));
        println!("saved: {:#?}", saved());
    }
}
