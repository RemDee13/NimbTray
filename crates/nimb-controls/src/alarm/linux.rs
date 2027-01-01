//! A timer of the kernel that takes a moment of the wall clock. It follows the clock when the user
//! sets it, and after a sleep it is due at once if the moment has passed. All alarms share one
//! thread, which sleeps until the first of them.

use std::{
    fs::File,
    io::{self, Read},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    ptr,
    sync::{Arc, Mutex, OnceLock, PoisonError},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{Error, Result};

type Ring = Arc<dyn Fn() + Send + Sync>;

struct Entry {
    id: u64,
    at: SystemTime,
    ring: Ring,
}

/// For the thread, which does little more than call somebody.
const ROOM: usize = 128 * 1024;

struct Alarms {
    timer: File,
    entries: Mutex<(u64, Vec<Entry>)>,
}

pub(super) struct Backend {
    id: u64,
    alarms: &'static Alarms,
    /// Lives as long as the alarm, also after it has rung, as on the other systems.
    _ring: Ring,
}

impl Backend {
    pub(super) fn new(at: SystemTime, ring: Box<dyn Fn() + Send + Sync>) -> Result<Self> {
        let alarms = alarms()?;
        let ring: Ring = Arc::from(ring);
        let mut entries = alarms.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.0 += 1;
        let id = entries.0;
        entries.1.push(Entry { id, at, ring: ring.clone() });
        // From here on the entry goes together with this.
        let this = Self { id, alarms, _ring: ring };
        let set = alarms.set(&entries.1);
        drop(entries);
        set.map_err(|error| os("timerfd_settime", &error))?;
        Ok(this)
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let mut entries = self.alarms.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let place = entries.1.iter().position(|entry| entry.id == self.id);
        let gone = place.map(|place| entries.1.swap_remove(place));
        // If it fails, the thread wakes up once for nothing.
        let _ = self.alarms.set(&entries.1);
        drop(entries);
        // Whatever the callback holds goes without the lock.
        drop(gone);
    }
}

fn alarms() -> Result<&'static Alarms> {
    static ALARMS: OnceLock<std::result::Result<Alarms, Error>> = OnceLock::new();
    static THREAD: OnceLock<std::result::Result<(), Error>> = OnceLock::new();

    let alarms = ALARMS
        .get_or_init(|| {
            let timer = create().map_err(|error| os("timerfd_create", &error))?;
            Ok(Alarms { timer, entries: Mutex::new((0, Vec::new())) })
        })
        .as_ref()
        .map_err(Clone::clone)?;
    THREAD
        .get_or_init(|| {
            let thread = thread::Builder::new().name("alarms".into()).stack_size(ROOM);
            let thread = thread.spawn(|| alarms.wait());
            thread.map(drop).map_err(|error| os("pthread_create", &error))
        })
        .clone()?;
    Ok(alarms)
}

fn create() -> io::Result<File> {
    // SAFETY: the call takes only numbers.
    let timer = unsafe { libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_CLOEXEC) };
    if timer < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the number is a new descriptor that belongs to nobody else.
    Ok(File::from(unsafe { OwnedFd::from_raw_fd(timer) }))
}

fn os(call: &'static str, error: &io::Error) -> Error {
    Error::Os { call, code: error.raw_os_error().unwrap_or_default() }
}

impl Alarms {
    /// Wakes the thread at the first of these moments, or never.
    fn set(&self, entries: &[Entry]) -> io::Result<()> {
        // Zero would mean never, and the kernel takes no moment before it.
        let first = entries.iter().map(|entry| since_start(entry.at)).min();
        let first = first.map(|first| first.max(Duration::from_nanos(1)));
        let moment = libc::timespec {
            tv_sec: first.map_or(0, |first| first.as_secs().try_into().unwrap_or(i64::MAX)),
            tv_nsec: first.map_or(0, |first| first.subsec_nanos().into()),
        };
        let once = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        let when = libc::itimerspec { it_interval: once, it_value: moment };
        let timer = self.timer.as_raw_fd();
        // SAFETY: the descriptor is open as long as `self`, and the structure outlives the call.
        let done = unsafe {
            libc::timerfd_settime(timer, libc::TFD_TIMER_ABSTIME, &raw const when, ptr::null_mut())
        };
        if done < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    fn wait(&self) {
        loop {
            // How often it was due since the last time.
            let mut count = [0; 8];
            match (&self.timer).read_exact(&mut count) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            }
            // Called without the lock, because a callback may set the next alarm.
            for ring in self.take_due(SystemTime::now()) {
                ring();
            }
        }
    }

    fn take_due(&self, now: SystemTime) -> Vec<Ring> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let due = entries.1.extract_if(.., |entry| entry.at <= now).map(|entry| entry.ring);
        let due = due.collect();
        // The moments are good ones, because they were taken before.
        let _ = self.set(&entries.1);
        due
    }
}

fn since_start(at: SystemTime) -> Duration {
    at.duration_since(UNIX_EPOCH).unwrap_or_default()
}
