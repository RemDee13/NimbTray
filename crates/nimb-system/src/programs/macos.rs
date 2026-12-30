//! `libproc` tells about the processes of the same user without any permission.

use std::{
    collections::HashMap,
    ffi::OsStr,
    io,
    mem::{size_of, zeroed},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    ptr::null_mut,
    sync::OnceLock,
    time::Duration,
};

use super::{Id, Process};

/// From `sys/proc_info.h`: the background that a process has chosen, and the one that somebody
/// else has given it.
const OWN_BACKGROUND: u32 = 0x8000;
const GIVEN_BACKGROUND: u32 = 0x1_0000;
/// Its session has a terminal, or it has one itself.
const HAS_TERMINAL: u32 = 0x40 | 0x80;
const PROC_UID_ONLY: u32 = 4;

type ShortName = [libc::c_char; libc::MAXCOMLEN];

#[derive(Default)]
pub struct Programs {
    numbers: Vec<libc::pid_t>,
    /// Asking for a path takes longer than everything else together. It changes only when the
    /// process becomes another program, and with it the short name.
    paths: HashMap<Id, (ShortName, PathBuf)>,
}

impl Programs {
    pub fn look(&mut self) -> Vec<Process> {
        self.list();
        let processes: Vec<_> = self
            .numbers
            .iter()
            .filter_map(|number| {
                let info = info(*number)?;
                let usage = usage(*number)?;
                let id = Id { number: *number as u32, started: started_at(&info) };
                let path = match self.paths.get(&id) {
                    Some((name, path)) if *name == info.pbi_comm => path.clone(),
                    _ => {
                        let path = path(*number)?;
                        self.paths.insert(id, (info.pbi_comm, path.clone()));
                        path
                    }
                };
                Some(Process {
                    id,
                    parent: info.pbi_ppid,
                    path,
                    worked: time(usage.ri_user_time.saturating_add(usage.ri_system_time)),
                    memory: usage.ri_phys_footprint,
                    terminal: info.pbi_flags & HAS_TERMINAL != 0,
                    eased: info.pbi_flags & GIVEN_BACKGROUND != 0,
                    modest: info.pbi_flags & OWN_BACKGROUND != 0,
                    leads: info.pbi_pgid == info.pbi_pid,
                })
            })
            .collect();
        if self.paths.len() > processes.len() * 2 {
            self.paths.retain(|id, _| processes.iter().any(|process| process.id == *id));
        }
        processes
    }

    fn list(&mut self) {
        // SAFETY: a plain system call that cannot fail.
        let user = unsafe { libc::getuid() };
        // SAFETY: without a buffer the call only returns the size that it would need.
        let size = unsafe { libc::proc_listpids(PROC_UID_ONLY, user, null_mut(), 0) };
        // Some may start between the two calls.
        let room = usize::try_from(size).unwrap_or_default() / size_of::<libc::pid_t>() + 32;
        self.numbers.resize(room, 0);
        // SAFETY: the buffer is as long as the call is told.
        let size = unsafe {
            libc::proc_listpids(
                PROC_UID_ONLY,
                user,
                self.numbers.as_mut_ptr().cast(),
                (room * size_of::<libc::pid_t>()) as i32,
            )
        };
        self.numbers.truncate(usize::try_from(size).unwrap_or_default() / size_of::<libc::pid_t>());
        self.numbers.retain(|number| *number > 0);
    }
}

fn info(number: libc::pid_t) -> Option<libc::proc_bsdinfo> {
    // SAFETY: the struct is made of integers, for which zero is valid.
    let mut info: libc::proc_bsdinfo = unsafe { zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: the call writes at most `size` bytes.
    let written = unsafe {
        libc::proc_pidinfo(number, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size)
    };
    (written == size).then_some(info)
}

fn usage(number: libc::pid_t) -> Option<libc::rusage_info_v4> {
    // SAFETY: the struct is made of integers, for which zero is valid.
    let mut usage: libc::rusage_info_v4 = unsafe { zeroed() };
    // SAFETY: the version of the struct is the one that is asked for.
    let status =
        unsafe { libc::proc_pid_rusage(number, libc::RUSAGE_INFO_V4, (&raw mut usage).cast()) };
    (status == 0).then_some(usage)
}

fn path(number: libc::pid_t) -> Option<PathBuf> {
    let mut buffer = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as large as the call is told, and it writes no more than that.
    let length =
        unsafe { libc::proc_pidpath(number, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    let path = buffer.get(..usize::try_from(length).ok()?).filter(|path| !path.is_empty())?;
    Some(OsStr::from_bytes(path).into())
}

fn started_at(info: &libc::proc_bsdinfo) -> u64 {
    info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec
}

/// The kernel counts in units of its own clock, which are not nanoseconds on Apple silicon.
fn time(units: u64) -> Duration {
    static SCALE: OnceLock<(u64, u64)> = OnceLock::new();
    let (above, below) = *SCALE.get_or_init(|| {
        let mut scale = Timebase { above: 0, below: 0 };
        // SAFETY: the struct is the one that the call fills in.
        unsafe { mach_timebase_info(&mut scale) };
        if scale.below == 0 { (1, 1) } else { (scale.above.into(), scale.below.into()) }
    });
    let nanoseconds = u128::from(units) * u128::from(above) / u128::from(below);
    Duration::from_nanos(nanoseconds.try_into().unwrap_or(u64::MAX))
}

#[repr(C)]
struct Timebase {
    above: u32,
    below: u32,
}

unsafe extern "C" {
    // libc marks its own copy as deprecated.
    fn mach_timebase_info(scale: *mut Timebase) -> libc::kern_return_t;
}

pub fn ease(number: u32, on: bool) -> io::Result<()> {
    let level = if on { libc::PRIO_DARWIN_BG } else { 0 };
    // SAFETY: a plain system call.
    match unsafe { libc::setpriority(libc::PRIO_DARWIN_PROCESS, number, level) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

pub fn pause(number: u32, on: bool) -> io::Result<()> {
    let number = libc::pid_t::try_from(number).map_err(|_| io::ErrorKind::InvalidInput)?;
    if number <= 1 {
        // Zero and below mean whole groups.
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: a plain system call. Neither signal reaches code of the process.
    match unsafe { libc::kill(number, if on { libc::SIGSTOP } else { libc::SIGCONT }) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

pub fn end(id: Id, by_force: bool) -> io::Result<()> {
    let number = libc::pid_t::try_from(id.number).map_err(|_| io::ErrorKind::InvalidInput)?;
    if number <= 1 {
        // Zero and below mean whole groups.
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: a plain system call. The caller has made sure that the number is still the same one.
    match unsafe { libc::kill(number, if by_force { libc::SIGKILL } else { libc::SIGTERM }) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

pub fn folder(number: u32) -> Option<PathBuf> {
    let number = number.try_into().ok()?;
    // SAFETY: the struct is made of integers, for which zero is valid.
    let mut paths: libc::proc_vnodepathinfo = unsafe { zeroed() };
    let size = size_of::<libc::proc_vnodepathinfo>() as i32;
    // SAFETY: the call writes at most `size` bytes.
    let written = unsafe {
        libc::proc_pidinfo(number, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut paths).cast(), size)
    };
    // The binding cuts one long text into short ones.
    let path = paths.pvi_cdir.vip_path.as_flattened();
    let bytes: Vec<u8> =
        path.iter().map(|byte| *byte as u8).take_while(|byte| *byte != 0).collect();
    (written == size && !bytes.is_empty()).then(|| OsStr::from_bytes(&bytes).into())
}

pub fn worked(number: u32) -> Option<Duration> {
    let usage = usage(number.try_into().ok()?)?;
    Some(time(usage.ri_user_time.saturating_add(usage.ri_system_time)))
}

pub fn started(number: u32) -> Option<u64> {
    info(number.try_into().ok()?).map(|info| started_at(&info))
}
