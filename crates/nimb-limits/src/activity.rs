//! Notices that an AI tool is at work, for how long, and when it is done.
//!
//! The tools write down each step of a conversation as it happens. The system reports a change in
//! that folder, and only then the new lines are read. No timer looks for news.

use std::{
    fmt, mem,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

use self::tasks::Tasks;
pub use self::tasks::{Finished, Task};
use crate::{Service, usage::seconds_now};

mod tasks;

#[cfg(target_os = "linux")]
#[path = "activity/linux.rs"]
mod backend;
#[cfg(target_os = "macos")]
#[path = "activity/macos.rs"]
mod backend;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
#[path = "activity/unsupported.rs"]
mod backend;
#[cfg(windows)]
#[path = "activity/windows.rs"]
mod backend;

/// Antigravity does not write down when it is done, so silence has to mean it.
const QUIET: Duration = Duration::from_secs(2 * 60);

type OnChange = Arc<dyn Fn() + Send + Sync>;

/// Follows the folders until it is dropped.
pub struct Activity {
    watched: Vec<Watched>,
}

struct Watched {
    state: Arc<Mutex<State>>,
    _watches: Vec<backend::Watch>,
}

/// What is known about a service. Never locked while a log is read.
#[derive(Default)]
struct State {
    /// With the moment after which it no longer counts if nothing more is written.
    running: Vec<(Task, SystemTime)>,
    finished: Vec<Finished>,
}

impl fmt::Debug for Activity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Activity").field("watched", &self.watched.len()).finish_non_exhaustive()
    }
}

impl Activity {
    /// `on_change` is called on a background thread after a service has written something, and
    /// once at the beginning.
    pub fn new(services: &[Service], on_change: impl Fn() + Send + Sync + 'static) -> Self {
        let Some(home) = std::env::home_dir() else { return Self { watched: Vec::new() } };
        let on_change: OnChange = Arc::new(on_change);
        let watched = services.iter().map(|service| {
            Watched::new(*service, folders(*service, &home), Arc::clone(&on_change))
        });
        Self { watched: watched.collect() }
    }

    /// Questions that are being worked on, the oldest first.
    pub fn tasks(&self) -> Vec<Task> {
        let now = SystemTime::now();
        let mut tasks = Vec::new();
        for watched in &self.watched {
            let state = lock(&watched.state);
            let running = state.running.iter().filter(|(_, until)| *until > now);
            tasks.extend(running.map(|(task, _)| task.clone()));
        }
        tasks.sort_by_key(|task| task.started);
        tasks
    }

    /// Time until a question no longer counts if nothing more is written.
    pub fn until_quiet(&self) -> Option<Duration> {
        let now = SystemTime::now();
        let left = self.watched.iter().filter_map(|watched| {
            let state = lock(&watched.state);
            state.running.iter().filter_map(|(_, until)| until.duration_since(now).ok()).min()
        });
        left.min()
    }

    /// Questions that were answered since the last call. Stopped ones are not among them.
    pub fn take_finished(&self) -> Vec<Finished> {
        let finished =
            self.watched.iter().flat_map(|watched| mem::take(&mut lock(&watched.state).finished));
        finished.collect()
    }
}

impl Watched {
    fn new(service: Service, folders: Vec<PathBuf>, on_change: OnChange) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let logs = matches!(service, Service::Claude | Service::ChatGpt);
        let changed: OnChange = Arc::new({
            let (state, folders) = (Arc::clone(&state), folders.clone());
            let tasks = Mutex::new(Tasks::default());
            move || {
                if logs {
                    let mut tasks = lock(&tasks);
                    tasks.read(service, &folders, seconds_now());
                    let (running, finished) = (tasks.running().collect(), tasks.take_finished());
                    let mut state = lock(&state);
                    state.running = running;
                    state.finished.extend(finished);
                } else {
                    lock(&state).seen(service, SystemTime::now());
                }
                on_change();
            }
        });
        let watches = backend::watch(&folders, &changed);
        if logs {
            // Something may be running already. The thread reads the logs once and ends.
            let look = std::thread::Builder::new().name("nimbtray-tasks".into());
            let _ = look.spawn(move || changed());
        }
        Self { state, _watches: watches }
    }
}

impl State {
    /// Something was written, and that is all there is to know.
    fn seen(&mut self, service: Service, now: SystemTime) {
        let running = self.running.pop().filter(|(_, until)| *until > now);
        let task = running.map(|(task, _)| task);
        let task = task.unwrap_or_else(|| Task {
            service,
            project: String::new(),
            started: now,
            output: None,
        });
        self.running.push((task, now + QUIET));
    }
}

fn lock<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Only the conversations. Our own questions about the limits change other folders of the tools.
fn folders(service: Service, home: &Path) -> Vec<PathBuf> {
    let places: &[&str] = match service {
        Service::Claude => &[".claude/projects", ".config/claude/projects"],
        Service::ChatGpt => &[".codex/sessions"],
        Service::Gemini => &[
            ".gemini/antigravity-cli/conversations",
            ".gemini/antigravity-cli/brain",
            ".gemini/antigravity/conversations",
            ".gemini/antigravity/brain",
        ],
    };
    places.iter().map(|place| home.join(place)).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    #[test]
    fn a_change_deep_inside_is_noticed() {
        use std::{fs, sync::mpsc};

        use super::*;

        let folder = std::env::temp_dir().join(format!("nimb-activity-{}", std::process::id()));
        let deep = folder.join("project/session");
        fs::create_dir_all(&deep).unwrap();
        // The system reports the real path, and the temporary folder can be a link.
        let folder = fs::canonicalize(&folder).unwrap();
        let (sender, changes) = mpsc::channel();
        let change: OnChange = Arc::new(move || {
            let _ = sender.send(());
        });
        let missing = folder.join("missing");
        let watched = Watched::new(Service::Gemini, vec![missing, folder.clone()], change);
        // Creating the folder itself may still be reported to a watch that has just begun.
        std::thread::sleep(Duration::from_millis(500));
        while changes.try_recv().is_ok() {}

        fs::write(deep.join("log"), "1").unwrap();
        changes.recv_timeout(Duration::from_secs(10)).unwrap();
        let activity = Activity { watched: vec![watched] };
        let tasks = activity.tasks();
        assert_eq!((tasks.len(), tasks[0].output), (1, None));
        assert!(activity.until_quiet().unwrap() <= QUIET);
        assert_eq!(activity.take_finished(), []);

        // A tool makes a new folder for each project. What comes together is told once, later.
        let new = folder.join("another/session");
        fs::create_dir_all(&new).unwrap();
        changes.recv_timeout(Duration::from_secs(10)).unwrap();
        std::thread::sleep(Duration::from_secs(4));
        while changes.try_recv().is_ok() {}
        fs::write(new.join("log"), "1").unwrap();
        changes.recv_timeout(Duration::from_secs(10)).unwrap();

        drop(activity);
        while changes.try_recv().is_ok() {}
        fs::write(deep.join("log"), "12").unwrap();
        assert!(changes.recv_timeout(Duration::from_secs(3)).is_err(), "the watch is over");
        fs::remove_dir_all(folder).unwrap();
    }

    /// Prints what runs now on this computer: `cargo test -p nimb-limits running -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the logs of the user"]
    fn running_tasks_of_this_computer() {
        use super::*;

        let activity = Activity::new(&Service::ALL, || {});
        for _ in 0..4 {
            std::thread::sleep(Duration::from_secs(5));
            for task in activity.tasks() {
                let runs = task.started.elapsed().unwrap_or_default().as_secs();
                println!("{:?} {runs} s, {:?} tokens", task.service, task.output);
            }
            println!("finished: {}", activity.take_finished().len());
        }
    }
}
