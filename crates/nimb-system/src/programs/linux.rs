//! Everything about a process is in its folder in `/proc`.
//!
//! A lower priority cannot be taken back without an administrator. What holds a program back is
//! therefore the choice of the cores, together with the class of its questions to the disk. Both
//! can be undone by everybody, and children inherit both.

use std::{
    collections::HashMap,
    fs, io,
    mem::{size_of, zeroed},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

use super::{Id, Process};
use crate::backend::since_boot;

/// A program that is nicer than that wants to be in the background.
const NICE: i32 = 10;
/// From `linux/ioprio.h`.
const IO_PROCESS: libc::c_int = 1;
const IO_CLASS: u32 = 13;
const IO_NONE: libc::c_int = 0;
const IO_IDLE: libc::c_int = 3 << IO_CLASS;

#[derive(Default)]
pub struct Programs {
    /// They change only when the process becomes another program, and with it the short name.
    paths: HashMap<Id, (String, PathBuf)>,
}

impl Programs {
    pub fn look(&mut self) -> Vec<Process> {
        // SAFETY: a plain system call that cannot fail.
        let user = unsafe { libc::getuid() };
        let entries = fs::read_dir("/proc").into_iter().flatten().flatten();
        let processes: Vec<_> = entries
            .filter_map(|entry| {
                let number = entry.file_name().to_str()?.parse().ok()?;
                if entry.metadata().ok()?.uid() != user {
                    return None;
                }
                let stat = Stat::read(number)?;
                let id = Id { number, started: stat.started };
                let path = match self.paths.get(&id) {
                    Some((name, path)) if *name == stat.name => path.clone(),
                    _ => {
                        let path = path(number)?;
                        self.paths.insert(id, (stat.name.clone(), path.clone()));
                        path
                    }
                };
                Some(Process {
                    id,
                    parent: stat.parent,
                    path,
                    worked: worked(number)?,
                    memory: memory(number)?,
                    terminal: stat.terminal,
                    eased: is_eased(number),
                    modest: stat.nice >= NICE || stat.policy == libc::SCHED_IDLE,
                    leads: stat.group == number,
                })
            })
            .collect();
        if self.paths.len() > processes.len() * 2 {
            self.paths.retain(|id, _| processes.iter().any(|process| process.id == *id));
        }
        processes
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Stat {
    name: String,
    parent: u32,
    group: u32,
    terminal: bool,
    nice: i32,
    started: u64,
    policy: i32,
}

impl Stat {
    fn read(number: u32) -> Option<Self> {
        Self::from(&fs::read_to_string(format!("/proc/{number}/stat")).ok()?)
    }

    /// See `proc_pid_stat`. The name can hold spaces and brackets, the rest cannot.
    fn from(text: &str) -> Option<Self> {
        let (_, text) = text.split_once('(')?;
        let (name, text) = text.rsplit_once(") ")?;
        let words: Vec<&str> = text.split_whitespace().collect();
        // The first one of them is the third one in the description.
        let word = |number: usize| words.get(number - 3).copied();
        let ticks: u64 = word(22)?.parse().ok()?;
        Some(Self {
            name: name.to_owned(),
            parent: word(4)?.parse().ok()?,
            group: word(5)?.parse().ok()?,
            terminal: word(7)? != "0",
            nice: word(19)?.parse().ok()?,
            started: ticks * tick(),
            policy: word(41)?.parse().ok()?,
        })
    }
}

/// Microseconds.
fn tick() -> u64 {
    // SAFETY: a plain call that only returns a number.
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    1_000_000 / u64::try_from(ticks).unwrap_or(100).max(1)
}

/// Since the computer was started. The time of the day can be set, and then a process would not
/// be the same one any more.
pub fn now() -> u64 {
    let now = u64::try_from(since_boot().as_micros()).unwrap_or(u64::MAX);
    // What starts in the same moment must not seem to be older.
    now - now % tick()
}

fn path(number: u32) -> Option<PathBuf> {
    let path = fs::read_link(format!("/proc/{number}/exe")).ok()?;
    // An update has put a new file there.
    let text = path.to_str().and_then(|path| path.strip_suffix(" (deleted)"));
    Some(text.map(PathBuf::from).unwrap_or(path))
}

/// Without what it shares with others, such as the code of a library.
fn memory(number: u32) -> Option<u64> {
    let text = fs::read_to_string(format!("/proc/{number}/status")).ok()?;
    let kilobytes = |name: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(name))?;
        line.trim_end_matches("kB").trim().parse::<u64>().ok()
    };
    Some((kilobytes("RssAnon:")? + kilobytes("VmSwap:").unwrap_or_default()) * 1024)
}

/// The cores of the computer, one bit for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cores([u64; 16]);

impl Cores {
    const ALL: Self = Self([u64::MAX; 16]);

    fn of(thread: u32) -> io::Result<Self> {
        let mut cores = [0_u64; 16];
        let thread = thread.try_into().map_err(|_| io::ErrorKind::InvalidInput)?;
        // SAFETY: the buffer is as large as the call is told, and is made of the same bits.
        let status = unsafe {
            libc::sched_getaffinity(thread, size_of::<Self>(), cores.as_mut_ptr().cast())
        };
        if status == 0 { Ok(Self(cores)) } else { Err(io::Error::last_os_error()) }
    }

    fn give(self, thread: u32) -> io::Result<()> {
        let thread = thread.try_into().map_err(|_| io::ErrorKind::InvalidInput)?;
        // SAFETY: as above, and the call only reads.
        let status =
            unsafe { libc::sched_setaffinity(thread, size_of::<Self>(), self.0.as_ptr().cast()) };
        if status == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    fn numbers(self) -> impl Iterator<Item = usize> {
        (0..1024).filter(move |number| self.has(*number))
    }

    fn has(self, number: usize) -> bool {
        self.0.get(number / 64).is_some_and(|word| word >> (number % 64) & 1 == 1)
    }

    fn with(mut self, number: usize) -> Self {
        if let Some(word) = self.0.get_mut(number / 64) {
            *word |= 1 << (number % 64);
        }
        self
    }

    fn holds(self, other: Self) -> bool {
        self.0.iter().zip(other.0).all(|(own, other)| own & other == other)
    }

    /// The kernel writes `0-3,8`.
    fn from(text: &str) -> Option<Self> {
        let mut cores = Self([0; 16]);
        for part in text.trim().split(',').filter(|part| !part.is_empty()) {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            let (first, last): (usize, usize) = (first.parse().ok()?, last.parse().ok()?);
            cores = (first..=last.min(1023)).fold(cores, Self::with);
        }
        Some(cores)
    }
}

struct Computer {
    /// Those that this process may use, and with it every other one of the user.
    all: Cores,
    slow: Cores,
}

fn computer() -> &'static Computer {
    static COMPUTER: OnceLock<Computer> = OnceLock::new();
    COMPUTER.get_or_init(|| {
        let all = Cores::of(0).unwrap_or(Cores::ALL);
        Computer { all, slow: slow_cores(Path::new("/sys/devices"), all) }
    })
}

/// The cores that need the least power, if there are two kinds. Otherwise a quarter of them.
fn slow_cores(devices: &Path, all: Cores) -> Cores {
    let within = |cores: Cores| {
        let cores = all.numbers().filter(|number| cores.has(*number));
        cores.fold(Cores([0; 16]), Cores::with)
    };
    let is_part = |cores: &Cores| *cores != Cores([0; 16]) && *cores != all;
    // Intel.
    let atoms = fs::read_to_string(devices.join("cpu_atom/cpus")).ok();
    if let Some(atoms) = atoms.and_then(|text| Cores::from(&text)).map(within).filter(is_part) {
        return atoms;
    }
    // ARM.
    let strength = |number: usize| {
        let file = devices.join(format!("system/cpu/cpu{number}/cpu_capacity"));
        fs::read_to_string(file).ok()?.trim().parse::<u32>().ok()
    };
    if let Some(least) = all.numbers().filter_map(strength).min() {
        let small = all.numbers().filter(|number| strength(*number) == Some(least));
        let small = small.fold(Cores([0; 16]), Cores::with);
        if is_part(&small) {
            return small;
        }
    }
    let numbers: Vec<_> = all.numbers().collect();
    let count = (numbers.len() / 4).max(1);
    numbers.into_iter().rev().take(count).fold(Cores([0; 16]), Cores::with)
}

fn io_class(thread: u32) -> Option<libc::c_int> {
    // SAFETY: a plain system call.
    let value = unsafe { libc::syscall(libc::SYS_ioprio_get, IO_PROCESS, thread) };
    libc::c_int::try_from(value).ok().filter(|value| *value >= 0)
}

fn set_io_class(thread: u32, class: libc::c_int) -> io::Result<()> {
    // SAFETY: a plain system call.
    match unsafe { libc::syscall(libc::SYS_ioprio_set, IO_PROCESS, thread, class) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

fn is_idle(thread: u32) -> bool {
    io_class(thread).is_some_and(|class| class >> IO_CLASS == IO_IDLE >> IO_CLASS)
}

fn is_eased(number: u32) -> bool {
    Cores::of(number).is_ok_and(|cores| cores == computer().slow) && is_idle(number)
}

/// Both belong to a thread. New ones get them from the one that starts them, so a second look
/// finds those that were born during the first one.
pub fn ease(number: u32, on: bool) -> io::Result<()> {
    let Computer { all, slow } = *computer();
    // A program that has chosen its cores keeps them, because nobody could give them back.
    let is_free = |cores: Cores| cores.holds(all);
    if on && !is_free(Cores::of(number)?) && !is_eased(number) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    for _ in 0..3 {
        let mut is_done = true;
        for thread in threads(number)? {
            // It may have ended by now.
            let Ok(cores) = Cores::of(thread) else { continue };
            let wants = if on {
                is_free(cores) && !(cores == slow && is_idle(thread))
            } else {
                cores == slow && is_idle(thread)
            };
            if !wants {
                continue;
            }
            is_done = false;
            let changed = if on {
                slow.give(thread).and_then(|()| set_io_class(thread, IO_IDLE))
            } else {
                set_io_class(thread, IO_NONE).and_then(|()| Cores::ALL.give(thread))
            };
            match changed {
                Err(error) if error.raw_os_error() != Some(libc::ESRCH) => return Err(error),
                _ => {}
            }
        }
        if is_done {
            break;
        }
    }
    Ok(())
}

fn threads(number: u32) -> io::Result<Vec<u32>> {
    let threads = fs::read_dir(format!("/proc/{number}/task"))?.flatten();
    Ok(threads.filter_map(|thread| thread.file_name().to_str()?.parse().ok()).collect())
}

pub fn pause(number: u32, on: bool) -> io::Result<()> {
    signal(number, if on { libc::SIGSTOP } else { libc::SIGCONT })
}

pub fn end(id: Id, by_force: bool) -> io::Result<()> {
    signal(id.number, if by_force { libc::SIGKILL } else { libc::SIGTERM })?;
    if !by_force {
        // One that is paused would never hear it.
        let _ = signal(id.number, libc::SIGCONT);
    }
    Ok(())
}

fn signal(number: u32, signal: libc::c_int) -> io::Result<()> {
    let number = libc::pid_t::try_from(number).map_err(|_| io::ErrorKind::InvalidInput)?;
    if number <= 1 {
        // Zero and below mean whole groups.
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: a plain system call. The caller has made sure that the number is still the same one.
    match unsafe { libc::kill(number, signal) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

pub fn folder(number: u32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{number}/cwd")).ok()
}

/// The clock of the process itself is much finer than the ticks in its folder.
pub fn worked(number: u32) -> Option<Duration> {
    let mut clock = 0;
    // SAFETY: the number is the one that the call fills in.
    if unsafe { libc::clock_getcpuclockid(number.try_into().ok()?, &mut clock) } != 0 {
        return None;
    }
    // SAFETY: the struct is made of integers, for which zero is valid.
    let mut time: libc::timespec = unsafe { zeroed() };
    // SAFETY: the struct is the one that the call fills in.
    if unsafe { libc::clock_gettime(clock, &mut time) } != 0 {
        return None;
    }
    Some(Duration::new(time.tv_sec.try_into().ok()?, time.tv_nsec.try_into().ok()?))
}

pub fn started(number: u32) -> Option<u64> {
    Stat::read(number).map(|stat| stat.started)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_name_can_look_like_the_rest() {
        let text = "42 (a) R 1 (b) S 7 42 42 34816 42 4194560 1 2 3 4 5 6 7 8 20 19 3 0 200 9 9 9 \
                    0 0 0 0 0 0 0 0 0 0 0 0 17 2 0 5 0 0 0";
        let stat = Stat::from(text).unwrap();
        let wanted = Stat {
            name: "a) R 1 (b".into(),
            parent: 7,
            group: 42,
            terminal: true,
            nice: 19,
            started: 200 * tick(),
            policy: libc::SCHED_IDLE,
        };
        assert_eq!(stat, wanted);
        assert_eq!(Stat::from("42 (sh) S 7"), None);
    }

    #[test]
    fn slow_cores_are_found() {
        let name = format!("nimbtray-cores-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let cores = |text: &str| Cores::from(text).unwrap();
        assert_eq!(cores("0-3,8\n").numbers().collect::<Vec<_>>(), [0, 1, 2, 3, 8]);
        assert_eq!(Cores::from("x"), None);
        assert_eq!(slow_cores(&folder, cores("0-7")), cores("6-7"));
        assert_eq!(slow_cores(&folder, cores("0-1")), cores("1"));
        assert_eq!(slow_cores(&folder, cores("0")), cores("0"));
        for (number, strength) in [(0, 400), (1, 400), (2, 1024), (3, 1024)] {
            let core = folder.join(format!("system/cpu/cpu{number}"));
            fs::create_dir_all(&core).unwrap();
            fs::write(core.join("cpu_capacity"), format!("{strength}\n")).unwrap();
        }
        assert_eq!(slow_cores(&folder, cores("0-3")), cores("0-1"));
        fs::create_dir_all(folder.join("cpu_atom")).unwrap();
        fs::write(folder.join("cpu_atom/cpus"), "3\n").unwrap();
        assert_eq!(slow_cores(&folder, cores("0-3")), cores("3"));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_clock_is_the_one_of_the_processes() {
        let started = started(std::process::id()).unwrap();
        let age = now().saturating_sub(started);
        assert!(started <= now() && age < 600_000_000, "{age}");
    }
}
