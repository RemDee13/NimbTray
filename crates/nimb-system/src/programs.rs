//! The programs of the user: what each of them needs, and how to hold one of them back.
//!
//! Nothing here runs by itself. Somebody who wants the use of the processor looks twice and
//! compares, see [`Process::worked`].

use std::{io, time::Duration};

pub use nimb_core::load::{Id, Process};

#[cfg(target_os = "macos")]
#[path = "programs/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "programs/windows.rs"]
mod platform;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "programs/other.rs"]
mod platform;

/// The list can be read here.
pub const LISTS: bool = cfg!(any(target_os = "macos", windows));
/// A program can be held back here and be let go again without an administrator.
pub const EASES: bool = LISTS;
/// A program can get a share of the processor, by short pauses.
pub const PAUSES: bool = cfg!(target_os = "macos");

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

/// Stops it where it is, or lets it go on.
pub fn pause(id: Id, on: bool) -> io::Result<()> {
    check(id)?;
    platform::pause(id.number, on)
}

/// The time that it has worked so far. `None` if it has ended.
pub fn worked(id: Id) -> Option<Duration> {
    platform::worked(id.number)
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
        assert!(before.memory > 1 << 20);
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
    #[cfg(target_os = "macos")]
    fn a_program_from_a_terminal_is_told_apart() {
        let mut programs = Programs::new();
        let own = find(&mut programs, std::process::id()).unwrap();
        let outside = sleeper();
        let found = find(&mut programs, outside.0.id()).unwrap();
        assert_eq!(found.terminal, own.terminal, "it is where its parent is");
        // This tool of the system gives a program a new terminal.
        let mut script = Command::new("/usr/bin/script");
        script.args(["-q", "/dev/null", "/bin/sleep", "20"]);
        let script = Ends(script.stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap());
        let start = Instant::now();
        let inside = loop {
            let look = programs.look();
            let child = look
                .into_iter()
                .find(|process| process.parent == script.0.id() && process.path.ends_with("sleep"));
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
    fn a_program_is_eased_and_let_go() {
        if !EASES {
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
