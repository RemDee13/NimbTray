//! What the tools write down about the question they work on: when it was asked, when it was
//! answered and how many tokens the answer took. The text is stepped over, see `usage/logs.rs`.

use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant, SystemTime},
};

use crate::{
    Service,
    usage::{
        self,
        logs::{self, Event, Log, Question},
    },
};

/// The beginning of a long question can be far from the end of its log.
const FAR_BACK: u64 = 32 << 20;
/// Finding a new log means a look at every folder. It is likely when something was written, and
/// not to the known logs.
const LIST_EVERY: Duration = Duration::from_secs(20);
const LIST_AT_LEAST: Duration = Duration::from_secs(120);
/// Nothing is written while a program runs for the tool. After this long the tool is gone.
const GONE: u32 = 30 * 60;
/// Older ends are history and no news.
const NEWS: u32 = 60;

/// A question that a tool works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub service: Service,
    /// Name of the project folder. Empty if it is unknown.
    pub project: String,
    pub started: SystemTime,
    /// Tokens that the model wrote, if the tool tells.
    pub output: Option<u64>,
}

/// A question that has just been answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub task: Task,
    pub took: Duration,
}

#[derive(Debug, Default)]
pub(super) struct Tasks {
    logs: HashMap<u64, (Log, u64, Turn)>,
    listed: Option<Instant>,
    finished: Vec<Finished>,
}

/// The last question of a log.
#[derive(Debug, Default)]
struct Turn {
    project: Option<String>,
    /// It counts only when an answer begins. Commands of the tool itself have none.
    asked: Option<u32>,
    started: Option<u32>,
    last: u32,
    /// The answer that was read last, because it is written down in parts.
    answer: (u64, u64),
    output: u64,
    /// The tool names its requests, so the older counts would be the same ones again.
    named: bool,
}

impl Tasks {
    /// Reads what is new in the logs of a service.
    pub(super) fn read(&mut self, service: Service, folders: &[impl AsRef<Path>], now: u32) {
        let grew = self.read_known(service, now);
        let wait = if grew { LIST_AT_LEAST } else { LIST_EVERY };
        if self.listed.is_none_or(|listed| listed.elapsed() >= wait) {
            self.listed = Some(Instant::now());
            let mut found = Vec::new();
            for folder in folders {
                logs::list_sessions(service, folder.as_ref(), &mut found);
            }
            found.retain(|log| is_recent(log, now));
            for log in found {
                let start = log.size.saturating_sub(FAR_BACK);
                self.logs.entry(log.id).or_insert_with(|| (log, start, Turn::default()));
            }
            self.read_known(service, now);
        }
        self.logs.retain(|_, (log, ..)| is_recent(log, now));
    }

    /// Returns whether there was anything new.
    fn read_known(&mut self, service: Service, now: u32) -> bool {
        let mut grew = false;
        for (log, done, turn) in self.logs.values_mut() {
            let Some(current) = logs::look(service, log.path.clone()) else { continue };
            // Begun anew.
            if current.size < *done {
                (*done, *turn) = (0, Turn::default());
            }
            *log = current;
            if log.size == *done {
                continue;
            }
            grew = true;
            let read = logs::read_lines(&log.path, *done, |line| {
                if let Some(finished) = turn.take(service, line, now) {
                    self.finished.push(finished);
                }
                true
            });
            // A log that cannot be read now may be readable after the next change.
            if let Ok(end) = read {
                *done = end;
            }
        }
        grew
    }

    /// With the moment after which a silent question no longer counts.
    pub(super) fn running(&self) -> impl Iterator<Item = (Task, SystemTime)> {
        self.logs.values().filter_map(|(log, _, turn)| {
            let task = turn.task(log.service, turn.started?)?;
            Some((task, moment(log.changed.saturating_add(GONE))?))
        })
    }

    pub(super) fn take_finished(&mut self) -> Vec<Finished> {
        std::mem::take(&mut self.finished)
    }
}

impl Turn {
    fn task(&self, service: Service, started: u32) -> Option<Task> {
        Some(Task {
            service,
            project: self.project.clone().unwrap_or_default(),
            started: moment(started)?,
            output: Some(self.output),
        })
    }

    fn take(&mut self, service: Service, line: &[u8], now: u32) -> Option<Finished> {
        let question = if service == Service::Claude { logs::question(line) } else { None };
        if let Some(Question { at, folder, stop }) = question {
            self.belongs(folder.as_deref());
            if stop {
                (self.asked, self.started) = (None, None);
            } else if self.started.is_none() || at > self.last.saturating_add(GONE) {
                (self.asked, self.started) = (Some(at), None);
            }
            self.last = at;
            return None;
        }
        if service == Service::ChatGpt && logs::is_aborted(line) {
            self.started = None;
            return None;
        }
        match logs::parse(service, line)? {
            Event::Answer(answer) => {
                self.named = true;
                self.belongs(answer.folder.as_deref());
                self.answer(answer.id, answer.at, answer.tokens.output, answer.over);
                return if answer.over { self.end(service, answer.at, now) } else { None };
            }
            Event::Count(answer) if !self.named => {
                self.answer(answer.id, answer.at, answer.tokens.output, false);
            }
            Event::Turn { at, over: false } => {
                self.begin(at);
                self.last = at;
            }
            Event::Turn { at, over: true } => return self.end(service, at, now),
            Event::Setting { folder, .. } => self.belongs(folder.as_deref()),
            Event::Count(_) => {}
        }
        None
    }

    fn begin(&mut self, at: u32) {
        self.started = Some(self.asked.take().unwrap_or(at));
        (self.answer, self.output) = ((0, 0), 0);
    }

    fn answer(&mut self, id: u64, at: u32, output: u64, over: bool) {
        self.last = at;
        // The last part of an answer that has ended already begins nothing.
        if self.started.is_none() && (self.asked.is_some() || !over) {
            self.begin(at);
        }
        if self.answer.0 == id {
            self.output += output.saturating_sub(self.answer.1);
            self.answer.1 = self.answer.1.max(output);
        } else {
            self.output += output;
            self.answer = (id, output);
        }
    }

    fn end(&mut self, service: Service, at: u32, now: u32) -> Option<Finished> {
        let started = self.started.take()?;
        let took = Duration::from_secs(at.saturating_sub(started).into());
        let is_news = at.saturating_add(NEWS) >= now;
        self.task(service, started).filter(|_| is_news).map(|task| Finished { task, took })
    }

    fn belongs(&mut self, folder: Option<&str>) {
        if self.project.is_none() {
            self.project = folder.and_then(usage::project_name);
        }
    }
}

fn moment(seconds: u32) -> Option<SystemTime> {
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds.into()))
}

fn is_recent(log: &Log, now: u32) -> bool {
    log.changed.saturating_add(GONE) >= now
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{fs, io::Write, path::PathBuf};

    use super::*;

    /// 2026-12-26, 10:00 UTC.
    const TEN: u32 = 1_798_279_200;

    fn time(seconds: u32) -> String {
        let (minute, second) = (seconds / 60 % 60, seconds % 60);
        format!("2026-12-26T{}:{minute:02}:{second:02}.123Z", 10 + seconds / 3600)
    }

    fn asked(at: u32) -> String {
        format!(
            r#"{{"parentUuid":null,"isSidechain":false,"promptId":"p","type":"user","message":{{"role":"user","content":"Please fix \"type\":\"tool_result\" it"}},"uuid":"u","timestamp":"{}","cwd":"/a/Garden"}}"#,
            time(at)
        )
    }

    fn result(at: u32) -> String {
        format!(
            r#"{{"isSidechain":false,"type":"user","message":{{"role":"user","content":[{{"tool_use_id":"t","type":"tool_result","content":"done"}}]}},"timestamp":"{}","cwd":"/a/Garden"}}"#,
            time(at)
        )
    }

    fn stopped(at: u32) -> String {
        format!(
            r#"{{"isSidechain":false,"type":"user","message":{{"role":"user","content":[{{"type":"text","text":"[Request interrupted by user]"}}]}},"timestamp":"{}","cwd":"/a/Garden"}}"#,
            time(at)
        )
    }

    fn answer(at: u32, id: &str, output: u64, reason: &str) -> String {
        format!(
            r#"{{"isSidechain":false,"message":{{"model":"claude-opus-5-6","id":"{id}","type":"message","role":"assistant","content":[{{"type":"text","text":"x"}}],"stop_reason":"{reason}","usage":{{"input_tokens":2,"output_tokens":{output}}}}},"requestId":"r","type":"assistant","timestamp":"{}","cwd":"/a/Garden/src"}}"#,
            time(at)
        )
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("nimb-tasks-{name}-{}", std::process::id()));
            fs::create_dir_all(path.join("project/session/subagents")).unwrap();
            Self(path)
        }

        fn write(&self, log: &str, lines: &[String]) {
            let path = self.0.join("project").join(log);
            let mut file = fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
            for line in lines {
                writeln!(file, "{line}").unwrap();
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Reads as if the logs were written at that moment.
    fn read(tasks: &mut Tasks, folder: &Folder, at: u32) -> Vec<Task> {
        let written = SystemTime::UNIX_EPOCH + Duration::from_secs(u64::from(TEN + at));
        let mut logs = Vec::new();
        logs::list(Service::Claude, &folder.0, &mut logs);
        for log in logs {
            fs::File::options().append(true).open(log.path).unwrap().set_modified(written).unwrap();
        }
        tasks.listed = None;
        tasks.read(Service::Claude, &[&folder.0], TEN + at);
        let mut running: Vec<_> = tasks.running().map(|(task, _)| task).collect();
        running.sort_by_key(|task| task.started);
        running
    }

    fn since_ten(task: &Task) -> u64 {
        task.started.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() - u64::from(TEN)
    }

    #[test]
    fn a_question_runs_from_the_prompt_to_the_last_answer() {
        let (folder, mut tasks) = (Folder::new("turn"), Tasks::default());
        folder.write("a.jsonl", &[asked(10)]);
        assert_eq!(read(&mut tasks, &folder, 11), [], "a command of the tool looks the same");

        let parts = [answer(20, "m1", 40, "tool_use"), answer(21, "m1", 90, "tool_use")];
        folder.write("a.jsonl", &parts);
        folder.write("a.jsonl", &[result(60), answer(70, "m2", 10, "tool_use")]);
        let running = read(&mut tasks, &folder, 71);
        assert_eq!(running.len(), 1);
        assert_eq!(since_ten(&running[0]), 10, "it began with the question");
        assert_eq!(running[0].output, Some(100), "the parts of an answer are counted once");
        assert_eq!(running[0].project, "Garden");
        assert_eq!(tasks.take_finished(), []);

        // The last answer has two parts as well, and the second one is no new question.
        folder.write(
            "a.jsonl",
            &[answer(130, "m3", 5, "end_turn"), answer(131, "m3", 7, "end_turn")],
        );
        assert_eq!(read(&mut tasks, &folder, 132), []);
        let finished = tasks.take_finished();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].took, Duration::from_secs(120));
        assert_eq!(finished[0].task.output, Some(105));
        assert_eq!(tasks.take_finished(), [], "told once");
    }

    #[test]
    fn history_is_no_news() {
        let (folder, mut tasks) = (Folder::new("history"), Tasks::default());
        folder.write("a.jsonl", &[asked(10), answer(20, "m1", 5, "end_turn")]);
        folder.write("a.jsonl", &[asked(500), answer(510, "m2", 5, "tool_use")]);
        assert_eq!(read(&mut tasks, &folder, 520).len(), 1);
        assert_eq!(tasks.take_finished(), []);
    }

    #[test]
    fn an_interrupted_question_ends_without_news() {
        let (folder, mut tasks) = (Folder::new("stopped"), Tasks::default());
        folder.write("a.jsonl", &[asked(10), answer(20, "m1", 5, "tool_use")]);
        assert_eq!(read(&mut tasks, &folder, 21).len(), 1);
        folder.write("a.jsonl", &[stopped(30)]);
        assert_eq!(read(&mut tasks, &folder, 31), []);
        assert_eq!(tasks.take_finished(), []);
    }

    #[test]
    fn several_questions_run_side_by_side() {
        let (folder, mut tasks) = (Folder::new("several"), Tasks::default());
        folder.write("a.jsonl", &[asked(50), answer(60, "m1", 5, "tool_use")]);
        folder.write("b.jsonl", &[asked(10), answer(20, "m2", 5, "tool_use")]);
        folder.write("session/subagents/c.jsonl", &[asked(15), answer(25, "m3", 5, "tool_use")]);
        let running = read(&mut tasks, &folder, 61);
        assert_eq!(running.iter().map(since_ten).collect::<Vec<_>>(), [10, 50]);
        assert!(tasks.running().all(|(_, until)| Some(until) == moment(TEN + 61 + GONE)));
        tasks.listed = Some(Instant::now());
        tasks.read(Service::Claude, &[&folder.0], TEN + 62 + GONE);
        assert_eq!(tasks.running().count(), 0, "the tool was closed");
    }

    #[test]
    fn codex_says_when_it_begins_and_ends() {
        let line = |at: u32, payload: &str| {
            format!(r#"{{"timestamp":"{}","type":"event_msg","payload":{payload}}}"#, time(at))
        };
        let mut turn = Turn::default();
        let now = TEN + 100;
        let mut take = |line: String| turn.take(Service::ChatGpt, line.as_bytes(), now);
        assert_eq!(take(line(10, r#"{"type":"task_started","turn_id":"t"}"#)), None);
        let finished = take(line(95, r#"{"type":"task_complete","turn_id":"t"}"#)).unwrap();
        assert_eq!(finished.took, Duration::from_secs(85));
        take(line(96, r#"{"type":"task_started","turn_id":"t"}"#));
        assert_eq!(take(line(97, r#"{"type":"turn_aborted","turn_id":"t"}"#)), None);
        assert_eq!(turn.started, None);
    }
}
