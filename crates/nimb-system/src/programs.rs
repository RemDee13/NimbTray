//! The programs of the user: what each of them needs, and how to hold one of them back.
//!
//! Nothing here runs by itself. Somebody who wants the use of the processor looks twice and
//! compares, see [`Process::worked`].

use std::{io, path::PathBuf, time::Duration};

pub use nimb_core::load::{Id, Process};

#[cfg(target_os = "linux")]
#[path = "programs/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "programs/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "programs/windows.rs"]
mod platform;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
#[path = "programs/other.rs"]
mod platform;

/// The list can be read here.
pub const LISTS: bool = cfg!(any(target_os = "linux", target_os = "macos", windows));
/// A program can be held back here and be let go again without an administrator.
pub const EASES: bool = LISTS;
/// A program can get a share of the processor, by short pauses.
pub const PAUSES: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// Reads the processes of this user. It remembers where the program files are, because that is
/// the slow part.
#[derive(Default)]
pub struct Programs(platform::Programs);

impl Programs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Everything that belongs to the user. Other processes cannot be read without an
    /// administrator, and are left out.
    pub fn look(&mut self) -> Vec<Process> {
        self.0.look()
    }
}

/// Only the slow cores, and the disk and the network after everybody else. `false` takes it back.
/// Children that are born meanwhile have it as well, and each of them has to be let go by itself.
pub fn ease(id: Id, on: bool) -> io::Result<()> {
    check(id)?;
    platform::ease(id.number, on)
}

/// Whether somebody holds back this process already, and with it everything that it starts. A test
/// that compares before and after has nothing to see then.
#[cfg(test)]
pub(crate) fn is_held_back() -> bool {
    let own = std::process::id();
    let eased =
        Programs::new().look().iter().any(|process| process.id.number == own && process.eased);
    if eased {
        eprintln!("not checked: the tests are held back themselves");
    }
    eased
}

/// Stops it where it is, or lets it go on.
pub fn pause(id: Id, on: bool) -> io::Result<()> {
    check(id)?;
    platform::pause(id.number, on)
}

/// Ends it. By force it ends at once and saves nothing, otherwise it is asked first. Where nobody
/// can be asked it is always by force.
pub fn end(id: Id, by_force: bool) -> io::Result<()> {
    check(id)?;
    platform::end(id, by_force)
}

/// The folder that it works in, as a terminal shows it.
pub fn folder(id: Id) -> Option<PathBuf> {
    check(id).ok()?;
    platform::folder(id.number)
}

/// The time that it has worked so far. `None` if it has ended.
pub fn worked(id: Id) -> Option<Duration> {
    platform::worked(id.number)
}

/// On the clock of [`Id::started`].
pub fn now() -> u64 {
    #[cfg(target_os = "linux")]
    return platform::now();
    #[cfg(not(target_os = "linux"))]
    {
        use std::time::SystemTime;

        let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        time.as_micros().try_into().unwrap_or(u64::MAX)
    }
}

pub fn is_alive(id: Id) -> bool {
    platform::started(id.number) == Some(id.started)
}

/// Another process may have got its number.
fn check(id: Id) -> io::Result<()> {
    if is_alive(id) { Ok(()) } else { Err(io::ErrorKind::NotFound.into()) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        process::{Child, Command, Stdio},
        thread,
        time::Instant,
    };

    use super::*;

    struct Ends(Child);

    impl Drop for Ends {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn sleeper() -> Ends {
        let mut command = if cfg!(windows) {
            let mut command = Command::new("ping");
            command.args(["-n", "20", "127.0.0.1"]);
            command
        } else {
            let mut command = Command::new("/bin/sleep");
            command.arg("20");
            command
        };
        let child = command.stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        thread::sleep(Duration::from_millis(100));
        Ends(child)
    }

    fn find(programs: &mut Programs, number: u32) -> Option<Process> {
        programs.look().into_iter().find(|process| process.id.number == number)
    }

    #[test]
    fn this_process_is_in_the_list() {
        if !LISTS {
            assert!(Programs::new().look().is_empty());
            return;
        }
        let mut programs = Programs::new();
        let before = find(&mut programs, std::process::id()).unwrap();
        assert_eq!(before.path, std::env::current_exe().unwrap());
        // Linux counts only what nobody else can use.
        let least = if cfg!(target_os = "linux") { 1 << 16 } else { 1 << 20 };
        assert!(before.memory > least, "{}", before.memory);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(60) {
            std::hint::spin_loop();
        }
        let after = find(&mut programs, std::process::id()).unwrap();
        let worked = after.worked - before.worked;
        assert!(worked > Duration::from_millis(20) && worked < Duration::from_secs(3));
        assert!(is_alive(before.id));
        assert!(!is_alive(Id { started: before.id.started + 1, ..before.id }));
    }

    #[test]
    #[cfg(unix)]
    fn a_program_from_a_terminal_is_told_apart() {
        let mut programs = Programs::new();
        let own = find(&mut programs, std::process::id()).unwrap();
        let outside = sleeper();
        let found = find(&mut programs, outside.0.id()).unwrap();
        assert_eq!(found.terminal, own.terminal, "it is where its parent is");
        // This tool of the system gives a program a new terminal.
        let mut script = Command::new("/usr/bin/script");
        if cfg!(target_os = "linux") {
            script.args(["-q", "-c", "exec /bin/sleep 20", "/dev/null"]);
        } else {
            script.args(["-q", "/dev/null", "/bin/sleep", "20"]);
        }
        let script = Ends(script.stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap());
        let start = Instant::now();
        let inside = loop {
            let look = programs.look();
            let child = look.into_iter().find(|process| {
                process.parent == script.0.id() && !process.path.ends_with("script")
            });
            if let Some(child) = child {
                break child;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "it does not start");
            thread::sleep(Duration::from_millis(20));
        };
        assert!(inside.terminal);
        // SAFETY: a plain system call for a process that was started here.
        unsafe { libc::kill(inside.id.number.cast_signed(), libc::SIGKILL) };
    }

    #[test]
    fn a_program_is_ended() {
        if !LISTS {
            return;
        }
        for by_force in [true, false] {
            let mut child = sleeper();
            let process = find(&mut Programs::new(), child.0.id()).unwrap();
            let other = Id { started: process.id.started + 1, ..process.id };
            assert!(end(other, by_force).is_err(), "the number belongs to somebody else by now");
            assert!(child.0.try_wait().unwrap().is_none());
            end(process.id, by_force).unwrap();
            let start = Instant::now();
            while child.0.try_wait().unwrap().is_none() {
                assert!(start.elapsed() < Duration::from_secs(5), "it goes on");
                thread::sleep(Duration::from_millis(5));
            }
            assert!(!is_alive(process.id));
            assert!(end(process.id, by_force).is_err(), "it has ended already");
        }
    }

    #[test]
    fn the_folder_of_a_program_is_known() {
        if !LISTS {
            return;
        }
        let wanted = std::env::temp_dir().canonicalize().unwrap();
        let mut command = Command::new(if cfg!(windows) { "ping" } else { "/bin/sleep" });
        command.args(if cfg!(windows) { &["-n", "20", "127.0.0.1"][..] } else { &["20"][..] });
        command.current_dir(&wanted).stdin(Stdio::null()).stdout(Stdio::null());
        let child = Ends(command.spawn().unwrap());
        thread::sleep(Duration::from_millis(100));
        let process = find(&mut Programs::new(), child.0.id()).unwrap();
        assert_eq!(folder(process.id).unwrap().canonicalize().unwrap(), wanted);
        assert_eq!(folder(Id { started: 1, ..process.id }), None);
    }

    /// Nobody is held back here, so nothing in the background can be left over from it.
    #[test]
    #[ignore = "looks at the programs of this computer"]
    fn what_the_system_has_eased_stays_so() {
        let all = Programs::new().look();
        let left = nimb_core::load::left_behind(&all, 0, &[], &[]);
        let left: Vec<_> = all.iter().filter(|process| left.contains(&process.id)).collect();
        println!("{} in the background", all.iter().filter(|process| process.eased).count());
        assert!(left.is_empty(), "{left:#?}");
    }

    #[test]
    fn a_program_is_eased_and_let_go() {
        if !EASES || is_held_back() {
            return;
        }
        let child = sleeper();
        let mut programs = Programs::new();
        let process = find(&mut programs, child.0.id()).unwrap();
        assert_eq!(process.parent, std::process::id());
        assert!(!process.eased);
        ease(process.id, true).unwrap();
        assert!(find(&mut programs, child.0.id()).unwrap().eased);
        ease(process.id, false).unwrap();
        assert!(!find(&mut programs, child.0.id()).unwrap().eased);
        let other = Id { started: process.id.started + 1, ..process.id };
        assert!(ease(other, true).is_err(), "the number belongs to somebody else by now");
        assert!(!find(&mut programs, child.0.id()).unwrap().eased);
    }
}
