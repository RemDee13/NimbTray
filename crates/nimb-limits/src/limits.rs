//! Decides when to ask a service, and remembers what it said.

use std::{
    fmt,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, SystemTime},
};

use crate::{Problem, Reading, Service, chatgpt, claude, gemini, helper::Slot};

const MINUTE: Duration = Duration::from_secs(60);
/// A reading younger than this is good enough, unless the user wants it otherwise.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// A stopped tool is gone in a few milliseconds. This is only a limit.
const FAREWELL: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// Only these are ever asked.
    pub services: Vec<Service>,
    /// Chosen by the user instead of the usual places.
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    pub antigravity: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Services whose last reading is old, unless they failed a short while ago.
    WhenOld,
    /// Every service, because the user pressed a button.
    Now,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub service: Service,
    /// The last good reading. It stays while a new one is on its way, and after a failure.
    pub reading: Option<Reading>,
    pub problem: Option<Problem>,
    pub busy: bool,
}

type OnChange = Box<dyn Fn(Vec<Status>) + Send + Sync>;

/// Holds the readings in memory. A thread and a helper process exist only while one is asked.
/// Dropping it stops both.
pub struct Limits(Arc<Shared>);

struct Shared {
    options: Options,
    state: Mutex<State>,
    /// Told when the thread has nothing more to do.
    idle: Condvar,
    slot: Slot,
    on_change: OnChange,
}

struct State {
    entries: Vec<Entry>,
    fresh_for: Duration,
    working: bool,
}

struct Entry {
    service: Service,
    reading: Option<Reading>,
    problem: Option<Problem>,
    asked_at: Option<SystemTime>,
    failures: u32,
    /// Waits for its turn or is being asked.
    wanted: bool,
}

impl fmt::Debug for Limits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Limits").field("options", &self.0.options).finish_non_exhaustive()
    }
}

impl Limits {
    /// Asks nothing yet. `on_change` is called on a background thread.
    pub fn new(options: Options, on_change: impl Fn(Vec<Status>) + Send + Sync + 'static) -> Self {
        let entries = options.services.iter().map(|service| Entry::new(*service)).collect();
        Self(Arc::new(Shared {
            options,
            state: Mutex::new(State { entries, fresh_for: FRESH, working: false }),
            idle: Condvar::new(),
            slot: Slot::default(),
            on_change: Box::new(on_change),
        }))
    }

    pub fn options(&self) -> &Options {
        &self.0.options
    }

    /// A reading is asked again when it is older than this. Asks nothing now.
    pub fn set_fresh_for(&self, time: Duration) {
        self.0.lock().fresh_for = time;
    }

    pub fn statuses(&self) -> Vec<Status> {
        self.0.lock().statuses()
    }

    /// Returns at once. Services are asked one after another.
    pub fn ask(&self, ask: Ask) {
        self.want(|entry, is_due| ask == Ask::Now || is_due(entry));
    }

    /// The same for some of the services, if their last reading is old.
    pub fn ask_for(&self, services: &[Service]) {
        self.want(|entry, is_due| services.contains(&entry.service) && is_due(entry));
    }

    fn want(&self, wanted: impl Fn(&Entry, &dyn Fn(&Entry) -> bool) -> bool) {
        let now = SystemTime::now();
        let mut state = self.0.lock();
        let fresh_for = state.fresh_for;
        for entry in &mut state.entries {
            entry.wanted |= wanted(entry, &|entry| entry.is_due(fresh_for, now));
        }
        if state.working || !state.entries.iter().any(|entry| entry.wanted) {
            return;
        }
        let shared = Arc::clone(&self.0);
        let worker = thread::Builder::new().name("nimb-limits".into());
        match worker.spawn(move || shared.work()) {
            Ok(_) => state.working = true,
            Err(_) => state.entries.iter_mut().for_each(|entry| entry.wanted = false),
        }
    }
}

impl Drop for Limits {
    fn drop(&mut self) {
        for entry in &mut self.0.lock().entries {
            entry.wanted = false;
        }
        self.0.slot.close();
        // The thread still has to delete the folder of the tool, and the process may be ending.
        let state = self.0.lock();
        let _ = self.0.idle.wait_timeout_while(state, FAREWELL, |state| state.working);
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self) {
        loop {
            let mut state = self.lock();
            let next = state.entries.iter().find(|entry| entry.wanted).map(|entry| entry.service);
            let Some(service) = next else {
                state.working = false;
                self.idle.notify_all();
                return;
            };
            let statuses = state.statuses();
            drop(state);
            self.publish(statuses);

            let answer = self.read(service);
            let saved = if answer.is_err() { saved(service) } else { None };
            let mut state = self.lock();
            if let Some(entry) = state.entries.iter_mut().find(|entry| entry.service == service) {
                entry.store(answer, saved, SystemTime::now());
            }
            let statuses = state.statuses();
            drop(state);
            self.publish(statuses);
        }
    }

    fn publish(&self, statuses: Vec<Status>) {
        // After a change of options the news come from the next instance.
        if !self.slot.is_closed() {
            (self.on_change)(statuses);
        }
    }

    fn read(&self, service: Service) -> Result<Reading, Problem> {
        let (options, slot) = (&self.options, &self.slot);
        match service {
            Service::Claude => claude::read(options.claude.as_deref(), slot),
            Service::ChatGpt => chatgpt::read(options.codex.as_deref(), slot),
            Service::Gemini => gemini::read(options.antigravity.as_deref(), slot),
        }
    }
}

/// Files of the services' own applications, for when the tool gives nothing.
fn saved(service: Service) -> Option<Reading> {
    match service {
        Service::Claude => claude::saved(),
        Service::ChatGpt => chatgpt::saved(),
        Service::Gemini => None,
    }
}

impl State {
    fn statuses(&self) -> Vec<Status> {
        self.entries
            .iter()
            .map(|entry| Status {
                service: entry.service,
                reading: entry.reading.clone(),
                problem: entry.problem.clone(),
                busy: entry.wanted,
            })
            .collect()
    }
}

impl Entry {
    fn new(service: Service) -> Self {
        Self { service, reading: None, problem: None, asked_at: None, failures: 0, wanted: false }
    }

    fn is_due(&self, fresh_for: Duration, now: SystemTime) -> bool {
        // Looking for a program costs nothing, so a new installation is noticed at once.
        if self.problem == Some(Problem::NotInstalled) {
            return true;
        }
        let wait = match self.failures {
            0 => fresh_for,
            1 => 5 * MINUTE,
            2 => 15 * MINUTE,
            _ => 60 * MINUTE,
        };
        let Some(asked_at) = self.asked_at else { return true };
        // An error means that the clock was set back.
        now.duration_since(asked_at).map_or(true, |age| age >= wait)
    }

    fn store(&mut self, answer: Result<Reading, Problem>, saved: Option<Reading>, now: SystemTime) {
        self.wanted = false;
        self.asked_at = Some(now);
        match answer {
            Ok(reading) => {
                self.reading = Some(reading);
                self.problem = None;
                self.failures = 0;
            }
            Err(problem) => {
                self.problem = Some(problem);
                self.failures = self.failures.saturating_add(1);
                let newer = |saved: &Reading| {
                    self.reading.as_ref().is_none_or(|reading| reading.read_at < saved.read_at)
                };
                if let Some(saved) = saved.filter(newer) {
                    self.reading = Some(saved);
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::{Failure, Source, Window};

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 1_000_000 * MINUTE
    }

    fn reading(age: u32, source: Source) -> Reading {
        let read_at = now() - age * MINUTE;
        Reading { plan: None, windows: vec![Window::new(10.0)], read_at, source }
    }

    #[test]
    fn a_good_reading_is_kept_for_five_minutes() {
        let mut entry = Entry::new(Service::Gemini);
        assert!(entry.is_due(FRESH, now()));
        entry.store(Ok(reading(0, Source::Tool)), None, now());
        assert!(!entry.is_due(FRESH, now() + 4 * MINUTE));
        assert!(entry.is_due(FRESH, now() + 5 * MINUTE));
        assert!(entry.is_due(FRESH, now() - MINUTE), "the clock was set back");
        // Or as long as the user wants.
        assert!(entry.is_due(MINUTE, now() + MINUTE));
        assert!(!entry.is_due(15 * MINUTE, now() + 14 * MINUTE));
    }

    #[test]
    fn failures_are_repeated_less_and_less_often() {
        let mut entry = Entry::new(Service::Gemini);
        for wait in [5, 15, 60, 60] {
            entry.store(Err(Failure::TimedOut.into()), None, now());
            assert!(!entry.is_due(FRESH, now() + (wait - 1) * MINUTE), "{wait}");
            assert!(entry.is_due(FRESH, now() + wait * MINUTE), "{wait}");
        }
        entry.store(Ok(reading(0, Source::Tool)), None, now());
        assert_eq!((entry.failures, &entry.problem), (0, &None));
        entry.store(Err(Problem::NotInstalled), None, now());
        assert!(entry.is_due(FRESH, now()));
    }

    #[test]
    fn the_last_reading_survives_a_failure_unless_a_file_is_newer() {
        let mut entry = Entry::new(Service::ChatGpt);
        entry.store(Ok(reading(30, Source::Tool)), None, now());
        let failed = || Err(Failure::NoLimits.into());
        entry.store(failed(), Some(reading(60, Source::SavedFile)), now());
        assert_eq!(entry.reading, Some(reading(30, Source::Tool)));
        entry.store(failed(), Some(reading(10, Source::SavedFile)), now());
        assert_eq!(entry.reading, Some(reading(10, Source::SavedFile)));
        assert_eq!(entry.problem, Some(Failure::NoLimits.into()));
    }

    #[test]
    fn a_missing_program_is_reported_and_the_thread_ends() {
        let options = Options {
            services: vec![Service::Gemini],
            antigravity: Some("/nothing/here".into()),
            ..Options::default()
        };
        let (sender, changes) = mpsc::channel();
        let limits = Limits::new(options, move |statuses| sender.send(statuses).unwrap());
        assert!(changes.try_recv().is_err(), "nothing is asked before it is needed");
        limits.ask(Ask::WhenOld);
        let wait = Duration::from_secs(5);
        assert!(changes.recv_timeout(wait).unwrap()[0].busy);
        let status = changes.recv_timeout(wait).unwrap().remove(0);
        assert_eq!((status.busy, status.problem), (false, Some(Problem::NotInstalled)));
        let ended = (0..100).any(|_| {
            thread::sleep(Duration::from_millis(10));
            !limits.0.lock().working
        });
        assert!(ended);
    }

    #[cfg(unix)]
    #[test]
    fn dropping_stops_the_tool_and_leaves_nothing_behind() {
        use std::os::unix::fs::PermissionsExt;

        let folder = std::env::temp_dir().join(format!("nimb-limits-drop-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (tool, note) = (folder.join("agy"), folder.join("note"));
        let script =
            format!("#!/bin/sh\npwd > '{0}.new'; mv '{0}.new' '{0}'; sleep 60\n", note.display());
        std::fs::write(&tool, script).unwrap();
        std::fs::set_permissions(&tool, PermissionsExt::from_mode(0o700)).unwrap();
        let options = Options {
            services: vec![Service::Gemini],
            antigravity: Some(tool),
            ..Options::default()
        };
        let limits = Limits::new(options, |_| {});
        limits.ask(Ask::Now);
        let started = (0..500).any(|_| {
            thread::sleep(Duration::from_millis(10));
            note.exists()
        });
        assert!(started);
        let work_folder = std::fs::read_to_string(&note).unwrap();
        assert!(PathBuf::from(work_folder.trim()).exists());
        drop(limits);
        assert!(!PathBuf::from(work_folder.trim()).exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_is_asked_without_services() {
        let limits = Limits::new(Options::default(), |_| panic!("no service is on"));
        limits.ask(Ask::Now);
        assert!(!limits.0.lock().working);
        assert!(limits.statuses().is_empty());
    }
}
