//! Starts a tool, reads its answer and makes sure that it ends.

use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use crate::{Failure, job::Job};

/// Far more than any answer needs. A tool that sends more has gone wrong.
const MAX_LINE: u64 = 1024 * 1024;
const MAX_LINES: usize = 512;
const MAX_ERRORS: u64 = 4096;
/// Time to end on its own after the answer, before the tool is stopped by force.
const FAREWELL: Duration = Duration::from_millis(500);

/// The tool that is running now. Shared, so that another thread can stop it.
#[derive(Default)]
pub struct Slot(Mutex<Running>);

#[derive(Default)]
struct Running {
    child: Option<Child>,
    job: Option<Job>,
    closed: bool,
}

impl Slot {
    /// Stops the tool and lets no other one start.
    pub fn close(&self) {
        let mut running = self.lock();
        running.closed = true;
        if let Some(job) = running.job.take() {
            job.end();
        }
        if let Some(child) = &mut running.child {
            stop(child);
        }
    }

    pub fn is_closed(&self) -> bool {
        self.lock().closed
    }

    fn lock(&self) -> MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Everything a tool wrote until it ended.
pub struct Output {
    pub text: Vec<u8>,
    /// Only for recognising known messages. It must not be shown or logged.
    pub errors: String,
    pub success: bool,
}

pub struct Helper<'a> {
    slot: &'a Slot,
    lines: Receiver<Vec<u8>>,
    errors: Receiver<Vec<u8>>,
    deadline: Instant,
    _folder: EmptyFolder,
}

impl<'a> Helper<'a> {
    /// The tool gets no shell, only a few variables and an empty working folder, so nothing from
    /// the user's projects can run.
    pub fn start(
        slot: &'a Slot,
        program: &Path,
        arguments: &[&str],
        timeout: Duration,
    ) -> Result<Self, Failure> {
        let folder = EmptyFolder::create().map_err(|_| Failure::Stopped)?;
        let mut command = Command::new(program);
        command
            .args(arguments)
            .env_clear()
            .envs(environment(program))
            .current_dir(&folder.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        }

        let mut running = slot.lock();
        if running.closed {
            return Err(Failure::Stopped);
        }
        let mut child = command.spawn().map_err(|_| Failure::Stopped)?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        running.job = Job::around(&child);
        running.child = Some(child);
        drop(running);

        // From here on, dropping the helper ends the process.
        let (line, lines) = mpsc::sync_channel(16);
        let (error, errors) = mpsc::sync_channel(1);
        let helper =
            Self { slot, lines, errors, deadline: Instant::now() + timeout, _folder: folder };
        let (Some(stdout), Some(stderr)) = (stdout, stderr) else { return Err(Failure::Stopped) };
        let spawn = |work: Box<dyn FnOnce() + Send>| {
            thread::Builder::new().name("nimb-limits-pipe".into()).spawn(work)
        };
        spawn(Box::new(move || {
            let mut stdout = BufReader::new(stdout);
            for _ in 0..MAX_LINES {
                let mut bytes = Vec::new();
                match stdout.by_ref().take(MAX_LINE).read_until(b'\n', &mut bytes) {
                    Ok(1..) if line.send(bytes).is_ok() => {}
                    _ => break,
                }
            }
        }))
        .and_then(|_| {
            spawn(Box::new(move || {
                let mut stderr = stderr;
                let mut bytes = Vec::new();
                let _ = stderr.by_ref().take(MAX_ERRORS).read_to_end(&mut bytes);
                let _ = error.send(bytes);
                // The rest is thrown away, but a full pipe must not hold the tool back.
                let _ = io::copy(&mut stderr, &mut io::sink());
            }))
        })
        .map_err(|_| Failure::Stopped)?;
        Ok(helper)
    }

    pub fn send(&self, line: &str) -> Result<(), Failure> {
        let mut running = self.slot.lock();
        let stdin = running.child.as_mut().and_then(|child| child.stdin.as_mut());
        let written =
            stdin.map(|stdin| stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()));
        written.and_then(Result::ok).ok_or(Failure::Stopped)
    }

    /// The next line, or `None` when the tool has closed its output.
    pub fn line(&self) -> Result<Option<Vec<u8>>, Failure> {
        match self.lines.recv_timeout(self.deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => Ok(Some(line)),
            Err(RecvTimeoutError::Disconnected) => Ok(None),
            Err(RecvTimeoutError::Timeout) => Err(Failure::TimedOut),
        }
    }

    /// Waits until the tool ends.
    pub fn finish(self) -> Result<Output, Failure> {
        if let Some(child) = &mut self.slot.lock().child {
            // Nothing more to say, and some tools wait for the end of their input.
            drop(child.stdin.take());
        }
        let mut text = Vec::new();
        while let Some(line) = self.line()? {
            text.extend(line);
        }
        let rest = self.deadline.saturating_duration_since(Instant::now());
        let errors = self.errors.recv_timeout(rest).unwrap_or_default();
        let errors = String::from_utf8_lossy(&errors).into_owned();
        let success = self.wait(rest).ok_or(Failure::TimedOut)?;
        Ok(Output { text, errors, success })
    }

    /// Whether the tool ended well, or `None` if it is still running.
    fn wait(&self, patience: Duration) -> Option<bool> {
        let deadline = Instant::now() + patience;
        loop {
            match self.slot.lock().child.as_mut()?.try_wait() {
                Ok(Some(status)) => return Some(status.success()),
                Ok(None) if Instant::now() < deadline => {}
                _ => return None,
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Helper<'_> {
    fn drop(&mut self) {
        if let Some(child) = &mut self.slot.lock().child {
            drop(child.stdin.take());
        }
        let ended = Instant::now() < self.deadline && self.wait(FAREWELL).is_some();
        let (child, job) = {
            let mut running = self.slot.lock();
            (running.child.take(), running.job.take())
        };
        if ended {
            if let Some(job) = job {
                job.let_go();
            }
        } else if let Some(mut child) = child {
            if let Some(job) = job {
                job.end();
            }
            stop(&mut child);
            // Reaps the process. It cannot refuse to end.
            let _ = child.wait();
        }
    }
}

/// Ends the tool together with everything it started.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    if let (Ok(None), Ok(group)) = (child.try_wait(), i32::try_from(child.id())) {
        // SAFETY: plain system calls, and `info` is valid memory that may hold any bits. The tool
        // leads its own group, and it is not reaped in between, so the number stays its own.
        unsafe {
            libc::killpg(group, libc::SIGKILL);
            // A program that was just being started can miss the signal. Once the leader is gone,
            // the second signal reaches it.
            let mut info: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(
                libc::P_PID,
                child.id() as libc::id_t,
                &raw mut info,
                libc::WEXITED | libc::WNOWAIT,
            );
            libc::killpg(group, libc::SIGKILL);
        }
    }
    // Fails only when the process has already ended.
    let _ = child.kill();
}

/// Just enough for a tool to find the user's sign-in and its own files.
fn environment(program: &Path) -> Vec<(OsString, OsString)> {
    const KEPT: &[&str] = if cfg!(windows) {
        &["SystemRoot", "USERPROFILE", "USERNAME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP"]
    } else {
        &["HOME", "USER", "LOGNAME", "TMPDIR", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
    };
    let mut variables: Vec<(OsString, OsString)> =
        KEPT.iter().filter_map(|name| Some((name.into(), env::var_os(name)?))).collect();
    let system = if cfg!(windows) {
        env::var_os("SystemRoot").map(|root| vec![Path::new(&root).join("System32")])
    } else {
        Some(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from).to_vec())
    };
    // Tools installed by a package manager start their runtime from the same folder.
    let folders =
        program.parent().map(Path::to_owned).into_iter().chain(system.unwrap_or_default());
    if let Ok(path) = env::join_paths(folders) {
        variables.push(("PATH".into(), path));
    }
    variables
}

/// A private folder that disappears together with the helper.
struct EmptyFolder(PathBuf);

impl EmptyFolder {
    fn create() -> io::Result<Self> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let moment = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("nimbtray-{}-{number}-{moment:x}", std::process::id());
        let path = env::temp_dir().join(name);
        // Fails if the name is taken, so the folder is always new.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(&path)?;
        #[cfg(not(unix))]
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for EmptyFolder {
    fn drop(&mut self) {
        // Everything in it was written by the tool that has just ended.
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const SHELL: &str = "/bin/sh";
    const LONG: Duration = Duration::from_secs(10);

    fn run(script: &str, timeout: Duration) -> Result<Output, Failure> {
        Helper::start(&Slot::default(), Path::new(SHELL), &["-c", script], timeout)?.finish()
    }

    #[test]
    fn answer_errors_and_status_are_collected() {
        let output = run("echo one; echo two; echo Please sign in >&2; exit 3", LONG).unwrap();
        assert_eq!(output.text, b"one\ntwo\n");
        assert_eq!(output.errors, "Please sign in\n");
        assert!(!output.success);
    }

    #[test]
    fn the_tool_sees_a_small_empty_world() {
        let output = run("pwd; ls -A | wc -l; env | cut -d= -f1", LONG).unwrap();
        let text = String::from_utf8(output.text).unwrap();
        let mut lines = text.lines();
        let folder = lines.next().unwrap();
        assert!(folder.contains("nimbtray-"), "{folder}");
        assert_eq!(lines.next().unwrap().trim(), "0");
        for name in lines {
            let known =
                ["HOME", "USER", "LOGNAME", "TMPDIR", "PATH", "PWD", "SHLVL", "_", "OLDPWD"];
            assert!(
                known.contains(&name) || name.starts_with("XDG_") || name.starts_with("DBUS_"),
                "{name} should not be passed on"
            );
        }
        assert!(!Path::new(folder).exists(), "the folder must be gone");
    }

    #[test]
    fn a_conversation_goes_line_by_line() {
        let slot = Slot::default();
        let script = "read a; echo \"got $a\"; read b; echo \"got $b\"";
        let helper = Helper::start(&slot, Path::new(SHELL), &["-c", script], LONG).unwrap();
        helper.send("one\n").unwrap();
        assert_eq!(helper.line().unwrap().unwrap(), b"got one\n");
        helper.send("two\n").unwrap();
        assert_eq!(helper.line().unwrap().unwrap(), b"got two\n");
        assert_eq!(helper.line().unwrap(), None);
    }

    #[test]
    fn a_stuck_tool_is_stopped_with_its_children() {
        let slot = Slot::default();
        let script = "sleep 60 & echo $!; sleep 60";
        let started = Instant::now();
        let helper =
            Helper::start(&slot, Path::new(SHELL), &["-c", script], Duration::from_millis(400))
                .unwrap();
        let child: i32 =
            String::from_utf8(helper.line().unwrap().unwrap()).unwrap().trim().parse().unwrap();
        assert_eq!(helper.line(), Err(Failure::TimedOut));
        drop(helper);
        assert!(started.elapsed() < Duration::from_secs(5));
        // The orphan is reaped by the system a moment later.
        let gone = (0..200).any(|_| {
            thread::sleep(Duration::from_millis(10));
            // SAFETY: signal 0 only asks whether the process exists.
            unsafe { libc::kill(child, 0) == -1 }
        });
        assert!(gone, "the child of the tool is still running");
    }

    #[test]
    fn closing_stops_the_tool_and_prevents_new_ones() {
        let slot = Slot::default();
        let started = Instant::now();
        thread::scope(|scope| {
            let helper =
                Helper::start(&slot, Path::new(SHELL), &["-c", "echo ready; sleep 60"], LONG)
                    .unwrap();
            assert_eq!(helper.line().unwrap().unwrap(), b"ready\n");
            scope.spawn(|| slot.close());
            assert_eq!(helper.line(), Ok(None));
        });
        assert!(started.elapsed() < Duration::from_secs(5));
        let next = Helper::start(&slot, Path::new(SHELL), &["-c", "echo"], LONG);
        assert!(matches!(next, Err(Failure::Stopped)));
    }

    #[test]
    fn a_missing_program_is_reported() {
        let slot = Slot::default();
        let missing = Helper::start(&slot, Path::new("/nothing/here"), &[], LONG);
        assert!(matches!(missing, Err(Failure::Stopped)));
    }
}
