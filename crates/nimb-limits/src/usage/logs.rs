//! Reads what Claude Code and Codex write down about their own requests.
//!
//! A line is parsed only when it describes a request, and only the counters, the model, the time
//! and the folder are taken from it. The parser steps over the conversation without storing it.

use std::{
    borrow::Cow,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::Deserialize;

use super::{
    Tokens,
    prices::{Rate, usual_prompt},
};
use crate::{Service, time};

/// Longer lines hold pictures and files. An answer never gets close to it.
const LONGEST_LINE: u64 = 4 << 20;
/// The type of a line of Claude Code stands before the conversation or after it.
const EDGE: usize = 4096;
const DEEPEST: usize = 8;

/// Something that a log says.
#[derive(Debug, PartialEq)]
pub enum Event<'a> {
    Answer(Answer<'a>),
    /// The same in the words of an older Codex. Newer ones write both.
    Count(Answer<'a>),
    /// What the next answers belong to.
    Setting {
        model: Option<Cow<'a, str>>,
        folder: Option<Cow<'a, str>>,
    },
    /// Work on a question began or ended.
    Turn {
        at: u32,
        over: bool,
    },
}

#[derive(Debug, PartialEq)]
pub struct Answer<'a> {
    /// The same request can be written down several times.
    pub id: u64,
    pub at: u32,
    pub model: Option<Cow<'a, str>>,
    pub rate: Rate,
    pub tokens: Tokens,
    pub folder: Option<Cow<'a, str>>,
    /// The question is answered. Otherwise the model wants to go on.
    pub over: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Log {
    pub service: Service,
    pub path: PathBuf,
    pub id: u64,
    pub size: u64,
    pub changed: u32,
}

/// Folders where the tools keep their logs.
pub fn folders(service: Service, home: &Path) -> Vec<PathBuf> {
    let places: &[&str] = match service {
        Service::Claude => &[".claude/projects", ".config/claude/projects"],
        Service::ChatGpt => &[".codex/sessions", ".codex/archived_sessions"],
        // Antigravity writes no token counts.
        Service::Gemini => &[],
    };
    places.iter().map(|place| home.join(place)).collect()
}

/// Finds the logs in a folder. Links are not followed.
pub fn list(service: Service, folder: &Path, logs: &mut Vec<Log>) {
    walk(service, folder, DEEPEST, logs);
}

/// The logs of the sessions themselves, without those of their helpers. They are further down,
/// in folders so many that a look at each of them takes a while.
pub fn list_sessions(service: Service, folder: &Path, logs: &mut Vec<Log>) {
    let depth = match service {
        // Projects.
        Service::Claude => 1,
        // Years, months and days.
        Service::ChatGpt | Service::Gemini => 3,
    };
    walk(service, folder, depth, logs);
}

fn walk(service: Service, folder: &Path, depth: usize, logs: &mut Vec<Log>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() && depth > 0 {
            walk(service, &path, depth - 1, logs);
        } else if kind.is_file() && path.extension().is_some_and(|end| end == "jsonl") {
            logs.extend(look(service, path));
        }
    }
}

pub fn look(service: Service, path: PathBuf) -> Option<Log> {
    let about = fs::metadata(&path).ok()?;
    let id = hash(&[path.as_os_str().as_encoded_bytes()]);
    Some(Log { service, id, size: about.len(), changed: seconds(about.modified().ok()?)?, path })
}

/// Reads whole lines after `start` and returns where the next one begins.
///
/// `each` gets the event and says whether to go on. A tool may be in the middle of a line, and
/// that line is left for the next time.
pub fn read(
    log: &Log,
    start: u64,
    mut each: impl FnMut(Option<Event<'_>>) -> bool,
) -> io::Result<u64> {
    read_lines(&log.path, start, |line| each(parse(log.service, line)))
}

pub fn parse(service: Service, line: &[u8]) -> Option<Event<'_>> {
    match service {
        Service::Claude => claude(line),
        Service::ChatGpt => codex(line),
        Service::Gemini => None,
    }
}

/// The same with the lines themselves. A line that is too long is given as an empty one.
pub fn read_lines(path: &Path, start: u64, mut each: impl FnMut(&[u8]) -> bool) -> io::Result<u64> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut file = BufReader::with_capacity(256 << 10, file);
    let mut line = Vec::new();
    let mut done = start;
    loop {
        line.clear();
        let mut length = file.by_ref().take(LONGEST_LINE).read_until(b'\n', &mut line)? as u64;
        let mut whole = line.last() == Some(&b'\n');
        if !whole && length == LONGEST_LINE {
            line.clear();
            // Free the memory at once, because such lines are rare.
            line.shrink_to(64 << 10);
            let (rest, ended) = skip_line(&mut file)?;
            length += rest;
            whole = ended;
        }
        if !whole {
            return Ok(done);
        }
        done += length;
        if !each(&line) {
            return Ok(done);
        }
    }
}

fn skip_line(file: &mut impl BufRead) -> io::Result<(u64, bool)> {
    let mut length = 0;
    loop {
        let part = file.fill_buf()?;
        if part.is_empty() {
            return Ok((length, false));
        }
        let end = part.iter().position(|byte| *byte == b'\n');
        let used = end.map_or(part.len(), |end| end + 1);
        file.consume(used);
        length += used as u64;
        if end.is_some() {
            return Ok((length, true));
        }
    }
}

fn claude(line: &[u8]) -> Option<Event<'_>> {
    #[derive(Deserialize)]
    struct Line<'a> {
        #[serde(rename = "type", borrow)]
        kind: Cow<'a, str>,
        #[serde(borrow)]
        timestamp: Cow<'a, str>,
        #[serde(rename = "requestId", borrow)]
        request: Option<Cow<'a, str>>,
        #[serde(borrow)]
        cwd: Option<Cow<'a, str>>,
        #[serde(borrow)]
        message: Message<'a>,
    }
    #[derive(Deserialize)]
    struct Message<'a> {
        #[serde(borrow)]
        id: Cow<'a, str>,
        #[serde(borrow)]
        model: Cow<'a, str>,
        #[serde(borrow)]
        stop_reason: Option<Cow<'a, str>>,
        #[serde(borrow)]
        usage: Usage<'a>,
    }
    #[derive(Deserialize)]
    struct Usage<'a> {
        input_tokens: Option<u64>,
        cache_creation_input_tokens: Option<u64>,
        cache_read_input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        cache_creation: Option<Written>,
        #[serde(borrow)]
        speed: Option<Cow<'a, str>>,
    }
    #[derive(Deserialize)]
    struct Written {
        ephemeral_1h_input_tokens: Option<u64>,
    }

    const MARK: &[u8] = br#""type":"assistant""#;
    let (start, end) = (&line[..line.len().min(EDGE)], &line[line.len().saturating_sub(EDGE)..]);
    if !contains(end, MARK) && !contains(start, MARK) {
        return None;
    }
    let line: Line<'_> = serde_json::from_slice(line).ok()?;
    if line.kind != "assistant" {
        return None;
    }
    let Message { id, model, stop_reason, usage } = line.message;
    let written = usage.cache_creation_input_tokens.unwrap_or(0);
    let for_an_hour = usage.cache_creation.and_then(|kinds| kinds.ephemeral_1h_input_tokens);
    let for_an_hour = for_an_hour.unwrap_or(0).min(written);
    let tokens = Tokens {
        input: usage.input_tokens.unwrap_or(0),
        write: [written - for_an_hour, for_an_hour],
        read: usage.cache_read_input_tokens.unwrap_or(0),
        output: usage.output_tokens.unwrap_or(0),
    };
    let request = line.request.unwrap_or_default();
    Some(Event::Answer(Answer {
        id: hash(&[id.as_bytes(), request.as_bytes()]),
        at: moment(&line.timestamp)?,
        model: Some(model),
        rate: Rate {
            fast: usage.speed.is_some_and(|speed| speed == "fast"),
            long: tokens.prompt() > usual_prompt(Service::Claude),
        },
        tokens,
        folder: line.cwd,
        over: stop_reason.is_some_and(|reason| reason != "tool_use" && reason != "pause_turn"),
    }))
}

fn codex(line: &[u8]) -> Option<Event<'_>> {
    #[derive(Deserialize)]
    struct Line<'a> {
        #[serde(borrow)]
        timestamp: Cow<'a, str>,
        #[serde(borrow)]
        payload: Payload<'a>,
    }
    #[derive(Deserialize)]
    struct Payload<'a> {
        #[serde(borrow)]
        model: Option<Cow<'a, str>>,
        #[serde(borrow)]
        cwd: Option<Cow<'a, str>>,
        #[serde(borrow)]
        response_id: Option<Cow<'a, str>>,
        usage: Option<Usage>,
        info: Option<Info>,
    }
    #[derive(Deserialize)]
    struct Info {
        total_token_usage: Usage,
        last_token_usage: Usage,
    }
    #[derive(Deserialize)]
    struct Usage {
        input_tokens: u64,
        #[serde(default)]
        cached_input_tokens: u64,
        #[serde(default)]
        cache_write_input_tokens: u64,
        output_tokens: u64,
    }

    impl Usage {
        fn answer<'a>(&self, id: u64, at: u32, model: Option<Cow<'a, str>>) -> Answer<'a> {
            // The parts that come from the cache or go there are inside the first number.
            let cached = self.cached_input_tokens + self.cache_write_input_tokens;
            let tokens = Tokens {
                input: self.input_tokens.saturating_sub(cached),
                write: [self.cache_write_input_tokens, 0],
                read: self.cached_input_tokens,
                output: self.output_tokens,
            };
            let long = self.input_tokens > usual_prompt(Service::ChatGpt);
            let rate = Rate { long, fast: false };
            Answer { id, at, model, rate, tokens, folder: None, over: false }
        }
    }

    // The names stand at the beginning, before anything that a person wrote.
    let start = &line[..line.len().min(256)];
    let is = |name: &[u8]| contains(start, name);
    let turn = if is(br#""type":"task_started""#) {
        Some(false)
    } else if is(br#""type":"task_complete""#) || is(br#""type":"turn_aborted""#) {
        Some(true)
    } else if is(br#""type":"token_usage_record""#)
        || is(br#""type":"token_count""#)
        || is(br#""type":"turn_context""#)
        || is(br#""type":"session_meta""#)
    {
        None
    } else {
        return None;
    };
    let Line { timestamp, payload } = serde_json::from_slice(line).ok()?;
    let at = moment(&timestamp)?;
    if let Some(over) = turn {
        return Some(Event::Turn { at, over });
    }
    if let (Some(id), Some(usage)) = (&payload.response_id, &payload.usage) {
        let id = hash(&[id.as_bytes()]);
        return Some(Event::Answer(usage.answer(id, at, payload.model)));
    }
    if let Some(Info { total_token_usage: total, last_token_usage: last }) = &payload.info {
        // No name here, but the running total is different after every request.
        let numbers = [
            total.input_tokens,
            total.cached_input_tokens,
            total.output_tokens,
            last.input_tokens,
            last.output_tokens,
        ];
        let id = hash(&numbers.map(u64::to_le_bytes).each_ref().map(|bytes| &bytes[..]));
        return Some(Event::Count(last.answer(id, at, None)));
    }
    let Payload { model, cwd: folder, .. } = payload;
    (model.is_some() || folder.is_some()).then_some(Event::Setting { model, folder })
}

/// Something that a person told Claude Code.
#[derive(Debug, PartialEq)]
pub struct Question<'a> {
    pub at: u32,
    pub folder: Option<Cow<'a, str>>,
    /// They stopped the answer.
    pub stop: bool,
}

/// The text is looked at only for the words that the tool itself puts there.
pub fn question(line: &[u8]) -> Option<Question<'_>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Line<'a> {
        #[serde(rename = "type", borrow)]
        kind: Cow<'a, str>,
        #[serde(borrow)]
        timestamp: Cow<'a, str>,
        #[serde(borrow)]
        cwd: Option<Cow<'a, str>>,
        #[serde(default)]
        is_sidechain: bool,
        #[serde(default)]
        is_compact_summary: bool,
    }

    const MARK: &[u8] = br#""type":"user""#;
    let (start, end) = (&line[..line.len().min(EDGE)], &line[line.len().saturating_sub(EDGE)..]);
    // A quote inside a text is written as `\"`, so these can only be keys of the tool.
    if !(contains(end, MARK) || contains(start, MARK)) || contains(line, br#""type":"tool_result""#)
    {
        return None;
    }
    let about: Line<'_> = serde_json::from_slice(line).ok()?;
    if about.kind != "user" || about.is_sidechain || about.is_compact_summary {
        return None;
    }
    let stops = [
        &br#""text":"[Request interrupted by user"#[..],
        br#""content":"[Request interrupted by user"#,
    ];
    let stop = stops.into_iter().any(|words| contains(line, words));
    Some(Question { at: moment(&about.timestamp)?, folder: about.cwd, stop })
}

/// Whether Codex says that somebody stopped it.
pub fn is_aborted(line: &[u8]) -> bool {
    contains(&line[..line.len().min(256)], br#""type":"turn_aborted""#)
}

fn moment(text: &str) -> Option<u32> {
    time::parse(text).and_then(seconds)
}

fn seconds(time: SystemTime) -> Option<u32> {
    time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs().try_into().ok()
}

/// The numbers are stored, so the result may never change. The standard library does not promise
/// that for its own hashes.
pub fn hash(parts: &[&[u8]]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        for byte in part.iter().chain(&[0xff]) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash = (hash ^ (hash >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash ^ (hash >> 31)
}

/// Skips ahead by the length of `what` where it can, which `windows` would not do.
fn contains(text: &[u8], what: &[u8]) -> bool {
    let Some((last, rest)) = what.split_last() else { return true };
    let mut end = rest.len();
    while let Some(byte) = text.get(end) {
        if byte == last && text[end - rest.len()..end] == *rest {
            return true;
        }
        let back = rest.iter().rev().position(|other| other == byte);
        end += back.map_or(what.len(), |back| back + 1);
    }
    false
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"parentUuid":"a","message":{"model":"claude-opus-5-6","id":"msg_1","role":"assistant","content":[{"type":"text","text":"a \"type\":\"user\" b"}],"stop_reason":"end_turn","usage":{"input_tokens":3,"cache_creation_input_tokens":100,"cache_read_input_tokens":2000,"output_tokens":40,"cache_creation":{"ephemeral_5m_input_tokens":30,"ephemeral_1h_input_tokens":70},"speed":"standard"}},"requestId":"req_1","type":"assistant","timestamp":"2001-09-09T01:46:40.500Z","cwd":"/home/someone/project"}"#;

    #[test]
    fn an_answer_of_claude_code() {
        let Some(Event::Answer(answer)) = claude(ANSWER.as_bytes()) else { panic!("no answer") };
        assert_eq!(answer.at, 1_000_000_000);
        assert_eq!(answer.model.as_deref(), Some("claude-opus-5-6"));
        assert_eq!(answer.folder.as_deref(), Some("/home/someone/project"));
        assert_eq!(answer.tokens, Tokens { input: 3, write: [30, 70], read: 2000, output: 40 });
        assert!(answer.over && answer.rate == Rate::default());
        assert!(!format!("{answer:?}").contains("user"), "the text must not get here");
    }

    #[test]
    fn other_lines_of_claude_code_are_left_alone() {
        let question = r#"{"type":"user","message":{"role":"user","content":"\"type\":\"assistant\""},"timestamp":"2001-09-09T01:46:40Z"}"#;
        assert_eq!(claude(question.as_bytes()), None);
        let nested = r#"{"type":"user","toolUseResult":{"type":"assistant"},"timestamp":"2001-09-09T01:46:40Z"}"#;
        assert_eq!(claude(nested.as_bytes()), None);
        assert_eq!(claude(b"{\"type\":\"assistant\""), None);
    }

    #[test]
    fn a_long_prompt_is_marked() {
        let long = ANSWER.replace("2000", "200000");
        let Some(Event::Answer(answer)) = claude(long.as_bytes()) else { panic!("no answer") };
        assert!(answer.rate.long);
    }

    #[test]
    fn a_request_of_codex() {
        let line = r#"{"timestamp":"2001-09-09T01:46:40Z","ordinal":16,"type":"token_usage_record","payload":{"response_id":"resp_1","model":"gpt-6.1-sol","usage":{"input_tokens":1000,"cached_input_tokens":600,"cache_write_input_tokens":100,"output_tokens":50,"reasoning_output_tokens":10,"total_tokens":1050}}}"#;
        let Some(Event::Answer(answer)) = codex(line.as_bytes()) else { panic!("no answer") };
        assert_eq!(answer.tokens, Tokens { input: 300, write: [100, 0], read: 600, output: 50 });
        assert_eq!(answer.model.as_deref(), Some("gpt-6.1-sol"));
    }

    #[test]
    fn counts_of_an_older_codex_differ_by_their_totals() {
        let line = |total: u64| {
            format!(
                r#"{{"timestamp":"2001-09-09T01:46:40Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{total},"output_tokens":5}},"last_token_usage":{{"input_tokens":10,"output_tokens":5}}}}}}}}"#
            )
        };
        let id = |total| match codex(line(total).as_bytes()) {
            Some(Event::Count(answer)) => answer.id,
            other => panic!("{other:?}"),
        };
        assert_eq!(id(10), id(10));
        assert_ne!(id(10), id(20));
    }

    #[test]
    fn codex_names_the_model_and_the_folder_before_the_work() {
        let line = r#"{"timestamp":"2001-09-09T01:46:40Z","type":"turn_context","payload":{"cwd":"/a/b","model":"gpt-6-luna","summary":"auto"}}"#;
        let expected =
            Event::Setting { model: Some("gpt-6-luna".into()), folder: Some("/a/b".into()) };
        assert_eq!(codex(line.as_bytes()), Some(expected));
        let line = r#"{"timestamp":"2001-09-09T01:46:40Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"private"}}"#;
        assert_eq!(codex(line.as_bytes()), Some(Event::Turn { at: 1_000_000_000, over: true }));
        assert_eq!(
            codex(br#"{"timestamp":"2001-09-09T01:46:40Z","type":"response_item","payload":{}}"#),
            None
        );
    }

    #[test]
    fn half_a_line_waits_for_the_rest() {
        let path =
            std::env::temp_dir().join(format!("nimb-usage-half-{}.jsonl", std::process::id()));
        let whole = format!("{ANSWER}\n");
        let filler = format!("{{\"type\":\"user\",\"text\":\"{}\"}}\n", "x".repeat(5 << 20));
        fs::write(&path, format!("{filler}{whole}{}", &ANSWER[..50])).unwrap();
        let log = look(Service::Claude, path.clone()).unwrap();
        let mut answers = 0;
        let end = read(&log, 0, |event| {
            answers += usize::from(event.is_some());
            true
        });
        assert_eq!((end.unwrap(), answers), ((filler.len() + whole.len()) as u64, 1));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn searching_finds_what_is_there() {
        assert!(
            contains(b"abcabd", b"abd") && contains(b"abd", b"abd") && contains(b"xabd", b"abd")
        );
        assert!(!contains(b"abcabe", b"abd") && !contains(b"ab", b"abd") && !contains(b"", b"a"));
        assert!(contains(b"aaab", b"aab"));
    }
}
