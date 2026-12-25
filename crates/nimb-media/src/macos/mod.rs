//! macOS gives "now playing" data only to its own programs, so a small library runs inside the
//! system Perl binary and streams changes to us. One thread waits for its output.

mod helper;
mod tracker;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use nimb_core::support::Support;

use crate::publish::Publisher;
use crate::{Command, MediaError, MediaState};
use tracker::{Now, Tracker};

/// Pauses before starting a crashed helper again. After the last one the service gives up.
const RESTART_DELAYS: [Duration; 3] =
    [Duration::from_secs(1), Duration::from_secs(5), Duration::from_secs(30)];

/// A helper that ran this long was healthy, so its exit starts a new series of attempts.
const HEALTHY_RUN: Duration = Duration::from_secs(60);

/// The line buffer is released after a line with artwork, which can take megabytes.
const KEEP_BUFFER: usize = 16 * 1024;

pub fn support() -> Support {
    match helper::locate() {
        Ok(_) => unconfirmed(),
        Err(reason) => Support::Unavailable(reason),
    }
}

/// When access is closed, macOS answers the same way as when nothing is playing.
fn unconfirmed() -> Support {
    Support::Limited("Access to media on this macOS version is confirmed by the first track".into())
}

pub struct Service {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    process: Mutex<Process>,
    stop: Condvar,
    /// A player is known right now.
    active: AtomicBool,
    /// A player was seen at least once, so access works.
    confirmed: AtomicBool,
}

#[derive(Default)]
struct Process {
    stopping: bool,
    child: Option<Child>,
    input: Option<ChildStdin>,
    failure: Option<String>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Process> {
        self.process.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns `None` if the service was stopped in the meantime.
    fn spawn(&self, library: &Path) -> std::io::Result<Option<ChildStdout>> {
        let mut process = self.lock();
        if process.stopping {
            return Ok(None);
        }
        let mut child = helper::spawn(library)?;
        let output = child.stdout.take();
        process.input = child.stdin.take();
        process.child = Some(child);
        Ok(output)
    }
}

impl Service {
    pub fn start(
        on_change: impl Fn(Option<MediaState>) + Send + 'static,
    ) -> Result<Self, MediaError> {
        let library = helper::locate().map_err(MediaError::Unavailable)?;
        let shared = Arc::new(Shared::default());
        let output = shared.spawn(&library)?;
        // From here on `Drop` stops the helper, even if the thread does not start.
        let mut service = Self { shared: shared.clone(), thread: None };
        service.thread = Some(
            thread::Builder::new()
                .name("nimb-media".into())
                .stack_size(256 * 1024)
                .spawn(move || run(&shared, &library, output, Publisher::new(on_change)))?,
        );
        Ok(service)
    }

    pub fn send(&self, command: Command) -> Result<(), MediaError> {
        let mut process = self.shared.lock();
        if let Some(reason) = &process.failure {
            return Err(MediaError::Unavailable(reason.clone()));
        }
        // Without a player macOS would open the Music app.
        if !self.shared.active.load(Ordering::Acquire) {
            return Err(MediaError::NothingPlaying);
        }
        let Some(input) = &mut process.input else { return Err(MediaError::NothingPlaying) };
        input.write_all(encode(command).as_bytes())?;
        Ok(())
    }

    pub fn support(&self) -> Support {
        if let Some(reason) = &self.shared.lock().failure {
            Support::Unavailable(reason.clone())
        } else if self.shared.confirmed.load(Ordering::Acquire) {
            Support::Full
        } else {
            unconfirmed()
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        {
            let mut process = self.shared.lock();
            process.stopping = true;
            process.input = None;
            if let Some(child) = &mut process.child {
                // It holds nothing that needs a clean exit. An error means it is already gone.
                let _ = child.kill();
            }
        }
        self.shared.stop.notify_all();
        if let Some(thread) = self.thread.take() {
            // The callback itself may drop the service. A thread cannot wait for itself.
            if thread.thread().id() != thread::current().id() {
                let _ = thread.join();
            }
        } else if let Some(child) = self.shared.lock().child.take() {
            let _ = helper::reap(child);
        }
    }
}

fn encode(command: Command) -> String {
    match command {
        Command::PlayPause => "toggle\n".into(),
        Command::Next => "next\n".into(),
        Command::Previous => "previous\n".into(),
        Command::Seek(position) => format!("seek {}\n", position.as_micros()),
    }
}

fn run<F: Fn(Option<MediaState>)>(
    shared: &Shared,
    library: &Path,
    mut output: Option<ChildStdout>,
    mut publisher: Publisher<F>,
) {
    let mut failures = 0;
    loop {
        let started = Instant::now();
        if let Some(output) = output.take() {
            follow(shared, output, &mut publisher);
        }

        shared.active.store(false, Ordering::Release);
        let child = {
            let mut process = shared.lock();
            process.input = None;
            process.child.take()
        };
        let status = child.and_then(|child| helper::reap(child).ok());
        if shared.lock().stopping {
            return;
        }

        if started.elapsed() >= HEALTHY_RUN {
            failures = 0;
        }
        let fatal = status.and_then(helper::exit_reason);
        let delay = RESTART_DELAYS.get(failures);
        failures += 1;
        let (None, Some(&delay)) = (fatal, delay) else {
            shared.lock().failure =
                Some(fatal.unwrap_or("The media helper keeps stopping").to_owned());
            publisher.give_up();
            return;
        };
        publisher.publish(None);

        let process = shared.lock();
        let waited = shared.stop.wait_timeout_while(process, delay, |process| !process.stopping);
        drop(waited);
        // A failed start counts as one more failure on the next turn.
        output = shared.spawn(library).unwrap_or(None);
    }
}

/// Reads the helper's output until it exits.
fn follow<F: Fn(Option<MediaState>)>(
    shared: &Shared,
    output: ChildStdout,
    publisher: &mut Publisher<F>,
) {
    let mut reader = BufReader::with_capacity(KEEP_BUFFER, output);
    let mut tracker = Tracker::default();
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line).is_ok_and(|count| count > 0) {
        let state = tracker.apply(&line, Now::read());
        line.clear();
        line.shrink_to(KEEP_BUFFER);
        if let Some(state) = state {
            shared.active.store(state.is_some(), Ordering::Release);
            if state.is_some() {
                shared.confirmed.store(true, Ordering::Release);
            }
            publisher.publish(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_single_lines() {
        assert_eq!(encode(Command::PlayPause), "toggle\n");
        assert_eq!(encode(Command::Next), "next\n");
        assert_eq!(encode(Command::Previous), "previous\n");
        assert_eq!(encode(Command::Seek(Duration::from_millis(1_500))), "seek 1500000\n");
    }
}
