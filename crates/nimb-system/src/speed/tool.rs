use std::{
    env,
    fs::{self, File},
    io::{self, Read},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::PathBuf,
    process::{self, Child, Command, Stdio},
    ptr,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
};

use super::{End, Progress, read_live, read_result};
use crate::{Backend, rates::Link};

const TOOL: &str = "/usr/bin/networkQuality";
/// It goes on for a moment after it was told to stop, and is asked five times a second.
const STEPS_AHEAD: u64 = 3;

/// Runs until its end, or until this is dropped.
pub struct SpeedTest(Arc<Shared>);

#[derive(Default)]
struct Shared {
    progress: Mutex<Progress>,
    /// `None` as soon as its number may belong to another process.
    child: Mutex<Option<Child>>,
    stopped: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SpeedTest {
    /// Measures for `seconds` and never takes much more than `most` bytes. `news` is called on
    /// another thread whenever [`Self::look`] has something new.
    pub fn start(seconds: u32, most: u64, news: impl Fn() + Send + 'static) -> io::Result<Self> {
        static TESTS: AtomicU32 = AtomicU32::new(0);
        let test = TESTS.fetch_add(1, Ordering::Relaxed);
        let result = env::temp_dir().join(format!("nimbtray-speed-{}-{test}", process::id()));
        // It shows live numbers only to a terminal.
        let (ours, its) = terminal()?;
        let child = Command::new(TOOL)
            .arg(format!("-M{seconds}"))
            .arg(format!("-c{}", result.display()))
            .stdin(Stdio::null())
            .stdout(its)
            .stderr(Stdio::null())
            .spawn()?;
        let shared = Arc::new(Shared { child: Mutex::new(Some(child)), ..Shared::default() });
        let follower = shared.clone();
        let test = Self(shared);
        thread::Builder::new()
            .name("speed test".into())
            .spawn(move || follower.follow(File::from(ours), &result, most, &news))?;
        Ok(test)
    }

    pub fn look(&self) -> Progress {
        *lock(&self.0.progress)
    }

    /// Takes less than half a second. The end comes as news.
    pub fn stop(&self) {
        self.0.stop();
    }
}

impl Drop for SpeedTest {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Shared {
    fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(child) = &*lock(&self.child) {
            // SAFETY: a plain system call. Nobody has waited for the process yet, so the number
            // is still its own.
            unsafe { libc::kill(child.id().cast_signed(), libc::SIGINT) };
        }
    }

    fn follow(&self, mut output: File, result: &PathBuf, most: u64, news: &dyn Fn()) {
        let counters = Backend::new();
        let before = counters.links().unwrap_or_default();
        let mut buffer = [0; 1024];
        let mut line = Vec::new();
        // Reading fails when the process has closed the other side.
        while let Ok(length @ 1..) = output.read(&mut buffer) {
            let mut changed = None;
            for byte in &buffer[..length] {
                if matches!(byte, b'\r' | b'\n') {
                    changed = read_live(&String::from_utf8_lossy(&line)).or(changed);
                    line.clear();
                } else if line.len() < buffer.len() {
                    line.push(*byte);
                }
            }
            // The newest line is not ended before the next one begins.
            let Some(live) = read_live(&String::from_utf8_lossy(&line)).or(changed) else {
                continue;
            };
            let spent = moved(&before, &counters.links().unwrap_or_default());
            let step = {
                let mut progress = lock(&self.progress);
                let step = spent.saturating_sub(progress.spent);
                *progress = Progress { spent, ..live };
                step
            };
            if spent + step * STEPS_AHEAD >= most && !self.stopped.load(Ordering::Relaxed) {
                self.stop();
            }
            news();
        }
        let mut child = lock(&self.child);
        let succeeded =
            child.as_mut().is_some_and(|child| child.wait().is_ok_and(|end| end.success()));
        *child = None;
        drop(child);
        let found = fs::read_to_string(result).ok().and_then(|text| read_result(&text));
        let _ = fs::remove_file(result);
        {
            let mut progress = lock(&self.progress);
            progress.end = Some(match found {
                Some((reading, spent)) if succeeded => {
                    progress.spent = spent;
                    End::Done(reading)
                }
                _ if self.stopped.load(Ordering::Relaxed) => End::Stopped,
                _ => End::Failed,
            });
        }
        news();
    }
}

/// Bytes in both directions. An interface that has appeared meanwhile begins at zero.
fn moved(before: &[Link], after: &[Link]) -> u64 {
    let count = |link: &Link| link.received + link.sent;
    let start = |id| before.iter().find(|link| link.id == id).map_or(0, count);
    after.iter().map(|link| count(link).saturating_sub(start(link.id))).sum()
}

/// Our side of a new terminal, and the side of the program that runs in it.
fn terminal() -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut ours, mut its) = (-1, -1);
    // SAFETY: both numbers are written before success is reported. The other three may be null.
    let made = unsafe {
        libc::openpty(&mut ours, &mut its, ptr::null_mut(), ptr::null_mut(), ptr::null_mut())
    };
    if made != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both were just opened and belong to nobody else.
    let (ours, its) = unsafe { (OwnedFd::from_raw_fd(ours), OwnedFd::from_raw_fd(its)) };
    for side in [&ours, &its] {
        // Another program that starts right now would keep the terminal open.
        // SAFETY: a plain system call on an open descriptor.
        if unsafe { libc::fcntl(side.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((ours, its))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_counted_from_the_start() {
        let link = |id, received, sent| Link { id, received, sent };
        let before = [link(1, 100, 10), link(2, 5, 5)];
        let after = [link(1, 150, 20), link(3, 7, 0), link(2, 0, 0)];
        assert_eq!(moved(&before, &after), 67);
        assert_eq!(moved(&before, &before), 0);
    }

    /// How it ends, and what was known the last time before.
    fn run(seconds: u32, most: u64) -> (Progress, Progress) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let test = SpeedTest::start(seconds, most, move || {
            let _ = sender.send(());
        })
        .unwrap_or_else(|error| panic!("{error}"));
        let mut before = Progress::default();
        loop {
            let waited = receiver.recv_timeout(std::time::Duration::from_secs(30));
            assert!(waited.is_ok(), "nothing new for half a minute");
            let now = test.look();
            if now.end.is_some() {
                return (before, now);
            }
            before = now;
        }
    }

    #[test]
    #[ignore = "measures the real line, which takes up to 500 MB"]
    fn the_real_line_is_measured() {
        let (before, done) = run(5, 1_000_000_000);
        println!("{before:?}\n{done:?}");
        assert!(matches!(done.end, Some(End::Done(_))));
        assert!(before.down.is_some() && before.spent > 0);
    }

    #[test]
    #[ignore = "measures the real line, which takes up to 100 MB"]
    fn a_test_ends_at_its_limit() {
        let start = std::time::Instant::now();
        let (before, done) = run(20, 60_000_000);
        println!("{before:?}\n{done:?} after {:?}", start.elapsed());
        assert_eq!(done.end, Some(End::Stopped));
        assert!(start.elapsed().as_secs() < 15);
    }

    #[test]
    fn a_terminal_carries_what_is_written() {
        use std::io::Write;
        let (ours, its) = terminal().unwrap_or_else(|error| panic!("{error}"));
        let mut its = File::from(its);
        its.write_all(b"live").unwrap_or_else(|error| panic!("{error}"));
        let mut text = [0; 4];
        File::from(ours).read_exact(&mut text).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(&text, b"live");
    }
}
