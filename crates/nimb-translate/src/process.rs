//! A program that answers questions. Each one is a line of JSON, and so is each answer, in the
//! same order.

use std::{
    io::{BufRead, BufReader, Write},
    mem,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use serde_json::Value;

/// The program while it runs. The child has a lock of its own, so that it can be ended while
/// somebody waits for an answer.
#[derive(Debug)]
struct Running {
    child: Mutex<Child>,
    pipes: Mutex<(ChildStdin, BufReader<ChildStdout>)>,
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Waits,
    Runs(Arc<Running>),
    /// Nobody wants an answer any more, so nothing starts again.
    Ended,
}

/// Starts with the first question.
#[derive(Debug, Default)]
pub struct Process(Mutex<State>);

/// A thread that has failed leaves nothing half done here.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Running {
    fn start(mut command: Command) -> Option<Self> {
        // It needs nothing from the surroundings of this program.
        command.env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        hide(&mut command);
        let mut child = command.spawn().ok()?;
        let pipes = child.stdin.take().zip(child.stdout.take().map(BufReader::new))?;
        Some(Self { child: Mutex::new(child), pipes: Mutex::new(pipes) })
    }

    fn ask(&self, wish: &Value) -> Option<Value> {
        let (input, output) = &mut *lock(&self.pipes);
        writeln!(input, "{wish}").ok()?;
        input.flush().ok()?;
        let mut line = String::new();
        output.read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }

    fn end(&self) {
        let mut child = lock(&self.child);
        // It may have ended by itself.
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Without a window, and with the one variable that Windows itself needs.
#[cfg(windows)]
pub fn hide(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    command.envs(std::env::var_os("SystemRoot").map(|root| ("SystemRoot", root)));
}

impl Process {
    fn running(&self, command: impl FnOnce() -> Option<Command>) -> Option<Arc<Running>> {
        let mut state = lock(&self.0);
        match &*state {
            State::Runs(running) => Some(running.clone()),
            State::Ended => None,
            State::Waits => {
                let running = Arc::new(Running::start(command()?)?);
                *state = State::Runs(running.clone());
                Some(running)
            }
        }
    }

    /// The answer: what became of the wish, and a text. `command` starts the program.
    pub fn ask(
        &self,
        command: impl FnOnce() -> Option<Command>,
        wish: &Value,
    ) -> Option<(String, String)> {
        let running = self.running(command)?;
        let Some(answer) = running.ask(wish) else {
            // It is gone, and the next wish starts another one.
            let mut state = lock(&self.0);
            if matches!(&*state, State::Runs(other) if Arc::ptr_eq(other, &running)) {
                *state = State::Waits;
            }
            drop(state);
            running.end();
            return None;
        };
        let text = |key: &str| answer.get(key)?.as_str().map(str::to_owned);
        Some((text("state")?, text("text")?))
    }

    /// For good.
    pub fn end(&self) {
        let state = mem::replace(&mut *lock(&self.0), State::Ended);
        if let State::Runs(running) = state {
            running.end();
        }
    }

    #[cfg(all(test, unix))]
    pub fn has_ended(&self) -> bool {
        matches!(&*lock(&self.0), State::Ended)
    }
}

/// Nobody ends a session that fails, and a program must not outlive it.
impl Drop for Process {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{thread, time::Duration};

    use serde_json::json;

    use super::*;

    /// Gives every line back.
    fn echo() -> Option<Command> {
        Some(Command::new("/bin/cat"))
    }

    #[test]
    fn a_program_that_is_gone_is_started_again() {
        let process = Process::default();
        // It ends without an answer.
        let wish = json!({ "state": "done", "text": "привет" });
        assert_eq!(process.ask(|| Some(Command::new("/usr/bin/true")), &wish), None);
        assert_eq!(process.ask(echo, &wish), Some(("done".to_owned(), "привет".to_owned())));
        assert_eq!(process.ask(|| None, &wish).map(|(state, _)| state).as_deref(), Some("done"));
    }

    #[test]
    fn nothing_starts_after_the_end() {
        let process = Arc::new(Process::default());
        let own = process.clone();
        // It never answers.
        let silent = || {
            let mut command = Command::new("/bin/sleep");
            command.arg("20");
            Some(command)
        };
        let asks = thread::spawn(move || own.ask(silent, &json!({})));
        thread::sleep(Duration::from_millis(200));
        process.end();
        assert_eq!(asks.join().unwrap(), None);
        assert!(process.has_ended());
        assert_eq!(process.ask(echo, &json!({ "state": "", "text": "" })), None);
    }
}
