//! UPower knows the battery on the large desktops, and tells when something about it changes. Where
//! nobody has installed it, the kernel is asked.

use std::{
    fs::{self, File},
    io::{self, PipeReader, PipeWriter, Read},
    os::fd::{AsRawFd, FromRawFd},
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use nimb_core::support::Support;

use super::{
    Observer, Status,
    linux_status::{Device, Supply, status_of, status_of_supplies},
};
use crate::{
    Callback, Error, Result,
    bus::{self, Watch, changes_of, get, life_of, system, values},
};

const SERVICE: &str = "org.freedesktop.UPower";
const PATH: &str = "/org/freedesktop/UPower";
const DEVICE: &str = "org.freedesktop.UPower.Device";
/// All batteries of the computer together.
const ALL: &str = "/org/freedesktop/UPower/devices/DisplayDevice";

const SUPPLIES: &str = "/sys/class/power_supply";
/// The kernel tells of the charger, but only some batteries tell of their charge.
const EVERY: Duration = Duration::from_secs(60);

pub(super) fn support() -> Support {
    Support::Full
}

pub(super) fn status() -> Result<Status> {
    Ok(from_service().unwrap_or_else(|_| from_kernel()))
}

/// The first question starts the service if it does not run.
fn from_service() -> Result<Status> {
    let system = system()?;
    let computer = values(&system, SERVICE, PATH, SERVICE)?;
    let device = values(&system, SERVICE, ALL, DEVICE)?;
    let device = Device {
        kind: get(&device, "Type").unwrap_or_default(),
        is_present: get(&device, "IsPresent").unwrap_or_default(),
        state: get(&device, "State").unwrap_or_default(),
        percentage: get(&device, "Percentage"),
        to_empty: get(&device, "TimeToEmpty").unwrap_or_default(),
        to_full: get(&device, "TimeToFull").unwrap_or_default(),
    };
    Ok(status_of(get(&computer, "OnBattery").unwrap_or_default(), device))
}

fn from_kernel() -> Status {
    const FILES: [&str; 12] = [
        "type",
        "scope",
        "present",
        "online",
        "status",
        "capacity",
        "energy_now",
        "energy_full",
        "power_now",
        "charge_now",
        "charge_full",
        "current_now",
    ];

    let folders = fs::read_dir(SUPPLIES).into_iter().flatten().flatten();
    let supplies = folders.map(|folder| {
        let read = |name: &str| {
            let text = fs::read_to_string(folder.path().join(name)).ok()?;
            Some((name.to_owned(), text))
        };
        Supply(FILES.into_iter().filter_map(read).collect())
    });
    status_of_supplies(&supplies.collect::<Vec<_>>())
}

pub(super) struct Backend {
    observer: Arc<Observer>,
    _service: Option<Watch>,
    _kernel: Option<KernelWatch>,
}

impl Backend {
    pub(super) fn new(on_change: Callback<Status>) -> Result<Self> {
        let first = from_service();
        let has_service = first.is_ok();
        let status = first.unwrap_or_else(|_| from_kernel());
        let observer = Arc::new(Observer::new(on_change, status));
        let told = {
            let observer = observer.clone();
            move || observer.refresh()
        };
        let (mut service, mut kernel) = (None, None);
        if has_service {
            let rules = [changes_of(SERVICE, PATH), changes_of(SERVICE, ALL), life_of(SERVICE)];
            service = Some(Watch::new(bus::connect_system()?, &rules, move |_| told())?);
        } else if status.battery.is_some() {
            kernel = Some(KernelWatch::new(told).map_err(|error| Error::Os {
                call: "follow the battery",
                code: error.raw_os_error().unwrap_or_default(),
            })?);
        }
        // It may have changed before the watch began.
        observer.refresh();
        Ok(Self { observer, _service: service, _kernel: kernel })
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.observer.close();
    }
}

/// Calls back when the kernel tells of a source of power, and once in a while. Only for a computer
/// that has a battery and no UPower.
struct KernelWatch {
    /// The thread ends when this is gone.
    stop: Option<PipeWriter>,
    thread: Option<JoinHandle<()>>,
}

impl KernelWatch {
    fn new(told: impl Fn() + Send + 'static) -> io::Result<Self> {
        let mut news = news()?;
        let (end, stop) = io::pipe()?;
        let work = move || {
            let mut message = [0_u8; 8192];
            while wait(&end, &news) {
                let mut is_power = false;
                let mut has_read = false;
                while let Ok(length @ 1..) = news.read(&mut message) {
                    has_read = true;
                    let mut lines = message[..length].split(|byte| *byte == 0);
                    is_power |= lines.any(|line| line == b"SUBSYSTEM=power_supply");
                }
                // Without news the time is over.
                if is_power || !has_read {
                    told();
                }
            }
        };
        let thread = thread::Builder::new().name("battery".into()).spawn(work)?;
        Ok(Self { stop: Some(stop), thread: Some(thread) })
    }
}

impl Drop for KernelWatch {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take()
            // A callback may drop its own handle. The thread then ends by itself.
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

/// Where the kernel tells of changes of the hardware.
fn news() -> io::Result<File> {
    let kind = libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK;
    // SAFETY: a plain system call.
    let socket = unsafe { libc::socket(libc::AF_NETLINK, kind, libc::NETLINK_KOBJECT_UEVENT) };
    if socket < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the socket was just opened, and nobody else has it.
    let socket = unsafe { File::from_raw_fd(socket) };
    // SAFETY: a structure of numbers, for which zero is a value.
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    // What the kernel itself says, and not what udev makes of it.
    address.nl_groups = 1;
    let length = size_of::<libc::sockaddr_nl>() as libc::socklen_t;
    // SAFETY: the address lives until the call returns, and the length is its own.
    let bound = unsafe { libc::bind(socket.as_raw_fd(), (&raw const address).cast(), length) };
    if bound < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(socket)
}

/// Sleeps until there is news or the time is over. `false` if the watch is over.
fn wait(end: &PipeReader, news: &File) -> bool {
    let time = EVERY.as_millis().try_into().unwrap_or(-1);
    loop {
        let mut files = [
            libc::pollfd { fd: end.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: news.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: both files are open as long as the call lasts, and the length is right.
        let found = unsafe { libc::poll(files.as_mut_ptr(), files.len() as libc::nfds_t, time) };
        if found >= 0 {
            return files[0].revents == 0;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return false;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_watch_of_the_kernel_ends_at_once() {
        let watch = KernelWatch::new(|| {}).unwrap();
        let begun = Instant::now();
        drop(watch);
        assert!(begun.elapsed() < Duration::from_secs(5));
    }
}
