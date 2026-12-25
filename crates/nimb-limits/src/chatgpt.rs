//! ChatGPT plans through Codex. These are the limits of Codex, not of ordinary chats.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use serde_json::{Value, json};

use crate::{
    Failure, Problem, Reading, Source, Window, find,
    helper::{Helper, Slot},
    short_name, time,
};

const PLACES: &[&str] = &[
    "/Applications/Codex.app/Contents/Resources/codex",
    "~/Applications/Codex.app/Contents/Resources/codex",
    "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
    "/opt/homebrew/bin/codex",
    "/usr/local/bin/codex",
    "~/.local/bin/codex",
];
const TIMEOUT: Duration = Duration::from_secs(10);
/// The limit that covers the whole plan.
const MAIN: &str = "codex";
/// Records are small and frequent, so the last one is near the end of the file.
const TAIL: u64 = 1024 * 1024;

pub fn read(chosen: Option<&Path>, slot: &Slot) -> Result<Reading, Problem> {
    let program = find::first(chosen, PLACES).ok_or(Problem::NotInstalled)?;
    let helper = Helper::start(slot, &program, &["app-server"], TIMEOUT)?;
    let client =
        json!({ "name": "nimbtray", "title": "NimbTray", "version": env!("CARGO_PKG_VERSION") });
    ask(&helper, 1, "initialize", Some(json!({ "clientInfo": client })))?;
    answer(&helper, 1)?.map_err(|_| Failure::Unreadable)?;
    helper.send(&format!("{}\n", json!({ "method": "initialized" })))?;
    ask(&helper, 2, "account/rateLimits/read", None)?;
    match answer(&helper, 2)? {
        Ok(result) => parse(&result, SystemTime::now()).ok_or(Failure::Unreadable.into()),
        Err(message) if message.contains("authentication required") => {
            Err(Problem::SignedOut { program })
        }
        Err(message) if message.contains("unknown variant") => {
            Err(Problem::TooOld { program, found: None, needed: None })
        }
        Err(_) => Err(Failure::NoLimits.into()),
    }
}

fn ask(helper: &Helper, id: u32, method: &str, params: Option<Value>) -> Result<(), Failure> {
    let mut request = json!({ "id": id, "method": method });
    if let Some(params) = params {
        request["params"] = params;
    }
    helper.send(&format!("{request}\n"))
}

/// Skips everything the server says on its own. The inner error is the server's message.
fn answer(helper: &Helper, id: u32) -> Result<Result<Value, String>, Failure> {
    while let Some(line) = helper.line()? {
        let Ok(mut message) = serde_json::from_slice::<Value>(&line) else { continue };
        if message["id"] != id {
            continue;
        }
        let error = message["error"]["message"].as_str().map(str::to_owned);
        return Ok(match error {
            Some(error) => Err(error),
            None => Ok(message["result"].take()),
        });
    }
    Err(Failure::Stopped)
}

fn parse(result: &Value, read_at: SystemTime) -> Option<Reading> {
    let main = &result["rateLimits"];
    let mut limits: Vec<(&str, &Value)> = match result["rateLimitsByLimitId"].as_object() {
        Some(limits) if !limits.is_empty() => {
            limits.iter().map(|(id, limit)| (id.as_str(), limit)).collect()
        }
        _ => vec![(MAIN, main)],
    };
    limits.sort_by_key(|(id, _)| *id != MAIN);

    let mut windows = Vec::new();
    for (id, limit) in limits {
        let scope = (id != MAIN)
            .then(|| limit["limitName"].as_str().and_then(short_name).or_else(|| short_name(id)))
            .flatten();
        for window in ["primary", "secondary"].map(|name| &limit[name]) {
            let Some(used) = window["usedPercent"].as_f64() else { continue };
            windows.push(Window {
                scope: scope.clone(),
                length: window["windowDurationMins"].as_u64().and_then(minutes),
                resets_at: window["resetsAt"].as_i64().and_then(time::from_seconds),
                ..Window::new(used)
            });
        }
    }
    let plan = main["planType"].as_str().and_then(plan_name);
    (!windows.is_empty()).then_some(Reading { plan, windows, read_at, source: Source::Tool })
}

fn minutes(minutes: u64) -> Option<Duration> {
    // A year is longer than any plan window, so more than that is a mistake.
    (1..=525_600).contains(&minutes).then(|| Duration::from_secs(minutes * 60))
}

/// `plus` becomes `Plus`.
fn plan_name(name: &str) -> Option<String> {
    let name = short_name(name).filter(|name| name != "unknown")?;
    let mut letters = name.chars();
    let first = letters.next()?.to_uppercase();
    Some(first.chain(letters).map(|letter| if letter == '_' { ' ' } else { letter }).collect())
}

/// The last limits that Codex wrote down during its work on this computer.
pub fn saved() -> Option<Reading> {
    let sessions = std::env::home_dir()?.join(".codex/sessions");
    let newest = newest_session(&sessions, 0)?.1;
    last_record(&tail(&newest)?)
}

/// Sessions are sorted into folders by year, month and day.
fn newest_session(folder: &Path, depth: u8) -> Option<(SystemTime, PathBuf)> {
    let entries = fs::read_dir(folder).ok()?.filter_map(Result::ok);
    entries
        .filter_map(|entry| {
            let (path, kind) = (entry.path(), entry.file_type().ok()?);
            if kind.is_dir() && depth < 4 {
                newest_session(&path, depth + 1)
            } else if kind.is_file() && path.extension().is_some_and(|end| end == "jsonl") {
                Some((entry.metadata().ok()?.modified().ok()?, path))
            } else {
                None
            }
        })
        .max()
}

/// Files can have a hundred megabytes, and almost all of it is conversation.
fn tail(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL))).ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Looks only at lines that can hold limits, and takes nothing else from them.
fn last_record(bytes: &[u8]) -> Option<Reading> {
    const MARK: &[u8] = b"\"rate_limits\"";
    let lines = bytes.rsplit(|byte| *byte == b'\n');
    lines.filter(|line| line.windows(MARK.len()).any(|part| part == MARK)).find_map(|line| {
        let record: Value = serde_json::from_slice(line).ok()?;
        let payload = &record["payload"];
        if payload["type"] != "token_count" {
            return None;
        }
        let limits = &payload["rate_limits"];
        // Records about a single model say nothing about the plan.
        if limits["limit_id"].as_str().is_some_and(|id| id != MAIN) {
            return None;
        }
        let windows: Vec<_> = ["primary", "secondary"]
            .iter()
            .filter_map(|name| {
                let window = &limits[name];
                Some(Window {
                    length: window["window_minutes"].as_u64().and_then(minutes),
                    resets_at: window["resets_at"].as_i64().and_then(time::from_seconds),
                    ..Window::new(window["used_percent"].as_f64()?)
                })
            })
            .collect();
        (!windows.is_empty()).then_some(Reading {
            plan: limits["plan_type"].as_str().and_then(plan_name),
            windows,
            read_at: time::parse(record["timestamp"].as_str()?)?,
            source: Source::SavedFile,
        })
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(86_400);

    #[test]
    fn answer_of_the_server() {
        let limit = |id: &str, name: Value, used| {
            json!({
                "limitId": id, "limitName": name, "planType": "plus",
                "primary": { "usedPercent": used, "windowDurationMins": 300, "resetsAt": 1_798_239_267 },
                "secondary": { "usedPercent": 18, "windowDurationMins": 10080, "resetsAt": 1_798_476_734 },
                "credits": { "balance": "0" },
            })
        };
        let result = json!({
            "rateLimits": limit("codex", Value::Null, 10),
            "rateLimitsByLimitId": {
                "a_model": limit("a_model", json!("Small model"), 70),
                "codex": limit("codex", Value::Null, 10),
            },
        });
        let reading = parse(&result, SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(reading.plan.as_deref(), Some("Plus"));
        let seen: Vec<_> = reading
            .windows
            .iter()
            .map(|w| (w.scope.as_deref(), w.used_percent, w.length.unwrap()))
            .collect();
        let five_hours = Duration::from_secs(5 * 3600);
        assert_eq!(
            seen,
            [
                (None, 10.0, five_hours),
                (None, 18.0, 7 * DAY),
                (Some("Small model"), 70.0, five_hours),
                (Some("Small model"), 18.0, 7 * DAY),
            ]
        );
        assert_eq!(reading.windows[0].resets_at, time::from_seconds(1_798_239_267));
    }

    #[test]
    fn unknown_answers_are_not_guessed() {
        let moment = SystemTime::UNIX_EPOCH;
        assert_eq!(parse(&json!({}), moment), None);
        assert_eq!(parse(&json!({ "rateLimits": { "primary": null } }), moment), None);
        // A free plan can have one window, and a field can be missing.
        let one = json!({ "rateLimits": { "primary": { "usedPercent": 12.5 } } });
        let reading = parse(&one, moment).unwrap();
        assert_eq!(reading.windows, [Window::new(12.5)]);
        assert_eq!(reading.plan, None);
    }

    #[test]
    fn the_saved_record_is_found_among_conversation() {
        let record = |time: &str, limits: Value| {
            let payload = json!({ "type": "token_count", "info": {}, "rate_limits": limits });
            json!({ "timestamp": time, "type": "event_msg", "payload": payload }).to_string()
        };
        let limits = |used| {
            json!({
                "limit_id": "codex", "plan_type": "plus",
                "primary": { "used_percent": used, "window_minutes": 300, "resets_at": 1_798_036_620 },
                "secondary": null,
            })
        };
        let talk = json!({
            "timestamp": "2026-12-23T12:05:00Z",
            "payload": { "type": "message", "text": "what does \"rate_limits\" mean?" },
        });
        let file = [
            "0,\"cut\":\"rate_limits\"}".to_owned(),
            record("2026-12-23T11:00:00Z", limits(2.0)),
            record("2026-12-23T12:00:00Z", limits(3.0)),
            record("2026-12-23T12:01:00Z", Value::Null),
            talk.to_string(),
            String::new(),
        ]
        .join("\n");
        let reading = last_record(file.as_bytes()).unwrap();
        assert_eq!(reading.source, Source::SavedFile);
        assert_eq!(reading.read_at, time::parse("2026-12-23T12:00:00Z").unwrap());
        assert_eq!(reading.windows.len(), 1);
        assert_eq!(reading.windows[0].used_percent, 3.0);
        assert_eq!(last_record(b"nothing here"), None);
    }

    #[test]
    fn the_newest_session_is_chosen_by_time_not_by_name() {
        let folder = std::env::temp_dir().join(format!("nimb-limits-test-{}", std::process::id()));
        let day = folder.join("2026/12/21");
        fs::create_dir_all(&day).unwrap();
        fs::create_dir_all(folder.join("2026/12/23")).unwrap();
        let (resumed, other) = (day.join("a.jsonl"), folder.join("2026/12/23/b.jsonl"));
        fs::write(&other, "older").unwrap();
        fs::write(day.join("notes.txt"), "not a session").unwrap();
        fs::write(&resumed, "newer").unwrap();
        let hour_ago = SystemTime::now() - Duration::from_secs(3600);
        File::options().write(true).open(&other).unwrap().set_modified(hour_ago).unwrap();
        assert_eq!(newest_session(&folder, 0).unwrap().1, resumed);
        assert_eq!(tail(&resumed).unwrap(), b"newer");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "starts the real Codex, which uses the network"]
    fn live() {
        println!("{:#?}", read(None, &Slot::default()));
        println!("saved: {:#?}", saved());
    }
}
