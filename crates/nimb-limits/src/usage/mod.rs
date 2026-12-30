//! Tokens that Claude Code and Codex used on this computer, counted from their own logs.
//!
//! The logs of a few months can take gigabytes, so every byte is read once: the counts and the
//! places where reading stopped are kept in a small file. The rules are in `docs/ai-limits.md`.

mod local;
pub(crate) mod logs;
mod prices;
mod report;
mod store;

use std::{
    collections::HashSet,
    fmt, io,
    ops::AddAssign,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// The time zone, for everything that shows the time of day.
pub use local::offset as local_offset;
use logs::Log;
pub use report::{Activity, Bar, Cell, Part, Period, Report, Start, WEEKS, Work};
pub(crate) use store::project_name;
use store::{KEEP, Store};

use crate::Service;

/// How soon a new answer appears on the page.
const TICK: Duration = Duration::from_secs(5);
/// Finding new logs means a look at every folder, so it happens less often.
const TICKS_PER_LISTING: u32 = 6;
/// Between looks at every folder only logs that changed this recently are looked at.
const RECENT: u32 = 60 * 60;
/// The first reading takes seconds, and the page shows the numbers as they grow.
const SHOW_EVERY: Duration = Duration::from_millis(400);
/// Even without news, because the page tells how long ago something was.
const SHOW_AGAIN: Duration = Duration::from_secs(30);
/// Answers that are counted before the next look at the clock.
const LINES_PER_LOOK: u32 = 256;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    /// Written to the cache for minutes and for an hour.
    pub write: [u64; 2],
    pub read: u64,
    pub output: u64,
}

impl Tokens {
    fn prompt(&self) -> u64 {
        self.input + self.write[0] + self.write[1] + self.read
    }

    fn all(&self) -> u64 {
        self.prompt() + self.output
    }
}

impl AddAssign for Tokens {
    fn add_assign(&mut self, other: Self) {
        self.input += other.input;
        self.write[0] += other.write[0];
        self.write[1] += other.write[1];
        self.read += other.read;
        self.output += other.output;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub services: Vec<Service>,
    /// The home folder, where the tools keep their logs.
    pub home: PathBuf,
    /// Where the counts are kept. Without it they are lost at the end.
    pub folder: Option<PathBuf>,
}

type OnChange = Box<dyn Fn(Report) + Send>;

/// Counts while it exists. Dropping it returns at once, and the thread saves its work and ends.
pub struct Usage(Arc<Shared>);

#[derive(Default)]
struct Shared {
    stop: Mutex<bool>,
    changed: Condvar,
}

impl fmt::Debug for Usage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Usage").finish_non_exhaustive()
    }
}

impl Usage {
    /// `on_change` is called on a background thread.
    pub fn start(
        options: Options,
        on_change: impl Fn(Report) + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let worker = Worker {
            options,
            shared: Arc::clone(&shared),
            on_change: Box::new(on_change),
            logs: Vec::new(),
            shown: None,
            latest: Report::default(),
        };
        thread::Builder::new().name("nimb-usage".into()).spawn(move || worker.work())?;
        Ok(Self(shared))
    }
}

impl Drop for Usage {
    fn drop(&mut self) {
        *self.0.lock() = true;
        self.0.changed.notify_all();
    }
}

/// Whether any of the services keeps logs on this computer.
pub fn exists(services: &[Service], home: &Path) -> bool {
    services.iter().flat_map(|service| logs::folders(*service, home)).any(|folder| folder.is_dir())
}

/// Forgets the counts.
pub fn erase(folder: &Path) -> io::Result<()> {
    let _turn = turn();
    Store::erase(folder)
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, bool> {
        self.stop.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stopped(&self) -> bool {
        *self.lock()
    }
}

/// Two threads must not write one file. The next one waits until the last one has saved it.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Worker {
    options: Options,
    shared: Arc<Shared>,
    on_change: OnChange,
    logs: Vec<Log>,
    shown: Option<Instant>,
    latest: Report,
}

impl Worker {
    fn work(mut self) {
        let _turn = turn();
        if self.shared.stopped() {
            return;
        }
        local::step_back();
        let mut store = self.options.folder.as_deref().map(Store::load).unwrap_or_default();
        self.show(&store, true);
        for tick in 0_u32.. {
            let now = seconds_now();
            let oldest = now.saturating_sub(KEEP);
            if tick % TICKS_PER_LISTING == 0 {
                self.list(oldest);
                let known: HashSet<u64> = self.logs.iter().map(|log| log.id).collect();
                store.forget(oldest, |id| known.contains(&id));
            } else {
                self.look_again(now);
            }
            self.count(&mut store, oldest);
            self.show(&store, false);
            if tick == 0 {
                // The long part is over, and the application can be closed at any moment.
                self.save(&mut store);
            }
            let stop = self.shared.lock();
            let wait = self.shared.changed.wait_timeout_while(stop, TICK, |stop| !*stop);
            if *wait.unwrap_or_else(PoisonError::into_inner).0 {
                break;
            }
        }
        self.save(&mut store);
    }

    fn save(&self, store: &mut Store) {
        if let Some(folder) = &self.options.folder
            && store.changed
            && let Err(error) = store.save(folder)
        {
            nimb_core::log_error!("cannot save the AI usage: {error}");
        }
    }

    /// Newest first, so today is ready before last month.
    fn list(&mut self, oldest: u32) {
        self.logs.clear();
        for service in &self.options.services {
            for folder in logs::folders(*service, &self.options.home) {
                logs::list(*service, &folder, &mut self.logs);
            }
        }
        self.logs.retain(|log| log.changed >= oldest);
        self.logs.sort_by_key(|log| std::cmp::Reverse(log.changed));
    }

    fn look_again(&mut self, now: u32) {
        for log in &mut self.logs {
            if log.changed.saturating_add(RECENT) >= now
                && let Some(new) = logs::look(log.service, std::mem::take(&mut log.path))
            {
                *log = new;
            }
        }
    }

    fn count(&mut self, store: &mut Store, oldest: u32) {
        for index in 0..self.logs.len() {
            let log = self.logs[index].clone();
            let mut mark = store.marks.get(&log.id).copied().unwrap_or_default();
            if mark.read == log.size {
                continue;
            }
            if mark.read > log.size {
                // The file was written anew. Its requests are known, so nothing counts twice.
                mark.read = 0;
            }
            if self.shared.stopped() {
                return;
            }
            let mut lines = 0;
            let read = logs::read(&log, mark.read, |event| {
                if let Some(event) = event {
                    store.take(log.service, &mut mark, event, oldest);
                }
                lines += 1;
                if lines % LINES_PER_LOOK == 0 {
                    if self.shown.is_some_and(|shown| shown.elapsed() >= SHOW_EVERY) {
                        self.show(store, true);
                    }
                    return !self.shared.stopped();
                }
                true
            });
            // A log that cannot be read now may be readable later.
            if let Ok(read) = read {
                store.changed |= mark.read != read;
                mark.read = read;
                store.marks.insert(log.id, mark);
            }
        }
    }

    fn show(&mut self, store: &Store, counting: bool) {
        if self.shared.stopped() {
            return;
        }
        let services = &self.options.services;
        let report = report::report(store, services, seconds_now(), local::offset);
        let report = Report { counting, ..report };
        // Every report is drawn. Without news it is sent only for the minutes on the page.
        let old = self.shown.is_none_or(|shown| shown.elapsed() >= SHOW_AGAIN);
        if old || self.latest != report {
            self.latest = report.clone();
            self.shown = Some(Instant::now());
            (self.on_change)(report);
        }
    }
}

pub(crate) fn seconds_now() -> u32 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs().try_into().unwrap_or(u32::MAX))
}
