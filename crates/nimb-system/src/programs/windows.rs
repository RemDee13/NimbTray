//! The list of processes, and the mode in which Windows runs them on the slow cores.

use std::{
    collections::HashMap, ffi::OsString, io, mem::size_of, os::windows::ffi::OsStringExt,
    path::PathBuf, ptr::null_mut, time::Duration,
};

use windows::{
    Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation},
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE},
        System::{
            Diagnostics::Debug::ReadProcessMemory,
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            ProcessStatus::{
                K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
            },
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcessId, GetExitCodeProcess,
                GetPriorityClass, GetProcessInformation, GetProcessTimes, IDLE_PRIORITY_CLASS,
                OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_BASIC_INFORMATION, PROCESS_NAME_WIN32,
                PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_INFORMATION,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_TERMINATE,
                PROCESS_VM_READ, ProcessPowerThrottling, QueryFullProcessImageNameW,
                SetProcessInformation, TerminateProcess,
            },
        },
    },
    core::PWSTR,
};

use super::{Id, Process};

/// From 1601, where Windows begins to count, to 1970. In microseconds.
const BEFORE_1970: u64 = 11_644_473_600_000_000;

#[derive(Default)]
pub struct Programs {
    paths: HashMap<Id, PathBuf>,
}

impl Programs {
    pub fn look(&mut self) -> Vec<Process> {
        // SAFETY: a plain system call.
        let session = session(unsafe { GetCurrentProcessId() });
        let processes: Vec<_> = list()
            .into_iter()
            // Services have a session of their own.
            .filter(|(number, _)| session.is_some() && self::session(*number) == session)
            .filter_map(|(number, parent)| {
                let process = Open::new(number, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
                let (started, worked) = process.times()?;
                let id = Id { number, started };
                let path = match self.paths.get(&id) {
                    Some(path) => path.clone(),
                    None => {
                        let path = process.path()?;
                        self.paths.insert(id, path.clone());
                        path
                    }
                };
                Some(Process {
                    id,
                    parent,
                    path,
                    worked,
                    memory: process.memory(),
                    // Nothing is paused here.
                    terminal: false,
                    eased: process.is_slowed(),
                    modest: process.is_modest(),
                    // There are no groups like that here.
                    leads: false,
                })
            })
            .collect();
        if self.paths.len() > processes.len() * 2 {
            self.paths.retain(|id, _| processes.iter().any(|process| process.id == *id));
        }
        processes
    }
}

/// All processes and the ones that have started them.
fn list() -> Vec<(u32, u32)> {
    // SAFETY: a plain system call. The handle is closed below.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    let snapshot = Open(snapshot);
    let mut entry =
        PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = Vec::new();
    // SAFETY: the entry knows its own size.
    let mut next = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while next.is_ok() {
        found.push((entry.th32ProcessID, entry.th32ParentProcessID));
        // SAFETY: as above.
        next = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    found
}

fn session(number: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: the call writes one number.
    unsafe { ProcessIdToSessionId(number, &mut session) }.ok().map(|()| session)
}

struct Open(HANDLE);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Open {
    fn new(number: u32, access: PROCESS_ACCESS_RIGHTS) -> io::Result<Self> {
        // SAFETY: a plain system call.
        let handle = unsafe { OpenProcess(access, false, number) };
        handle.map(Self).map_err(|_| io::Error::last_os_error())
    }

    /// When it started, and how long it has worked.
    /// Nothing for a program that has ended. Windows keeps its number as long as anybody has a
    /// handle to it, for example the program that has started it.
    fn times(&self) -> Option<(u64, Duration)> {
        /// Stands there instead of a result.
        const RUNS: u32 = 259;
        let mut code = 0;
        // SAFETY: the call fills in one number.
        unsafe { GetExitCodeProcess(self.0, &mut code) }.ok()?;
        if code != RUNS {
            return None;
        }
        let mut times = [FILETIME::default(); 4];
        let [created, ended, kernel, user] = &mut times;
        // SAFETY: the call fills in four times.
        unsafe { GetProcessTimes(self.0, created, ended, kernel, user) }.ok()?;
        let [created, _, kernel, user] = times.map(units);
        let worked = Duration::from_nanos(kernel.saturating_add(user).saturating_mul(100));
        Some(((created / 10).saturating_sub(BEFORE_1970), worked))
    }

    fn path(&self) -> Option<PathBuf> {
        let mut buffer = [0_u16; 1024];
        let mut length = buffer.len() as u32;
        let text = PWSTR(buffer.as_mut_ptr());
        // SAFETY: the call knows how long the buffer is.
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, text, &mut length) }
            .ok()?;
        Some(OsString::from_wide(buffer.get(..length as usize)?).into())
    }

    /// Its own memory, also the part that is in the page file.
    fn memory(&self) -> u64 {
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let counters = (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>();
        // SAFETY: the longer struct begins with the shorter one, and the call is told its size.
        let known = unsafe { K32GetProcessMemoryInfo(self.0, counters, size) };
        if known.as_bool() { memory.PrivateUsage as u64 } else { 0 }
    }

    fn read<const LENGTH: usize>(&self, address: usize) -> Option<[u8; LENGTH]> {
        let mut bytes = [0; LENGTH];
        self.read_into(address, &mut bytes).map(|()| bytes)
    }

    /// A copy from the memory of the process. A wrong address is only an error.
    fn read_into(&self, address: usize, bytes: &mut [u8]) -> Option<()> {
        let mut read = 0;
        let into = bytes.as_mut_ptr().cast();
        // SAFETY: the call writes at most as many bytes as there is room for.
        let done = unsafe {
            ReadProcessMemory(self.0, address as *const _, into, bytes.len(), Some(&mut read))
        };
        (done.is_ok() && read == bytes.len()).then_some(())
    }

    fn is_slowed(&self) -> bool {
        let mut state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ..Default::default()
        };
        let size = size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;
        // SAFETY: the struct belongs to this class of information.
        let known = unsafe {
            GetProcessInformation(self.0, ProcessPowerThrottling, (&raw mut state).cast(), size)
        };
        known.is_ok() && state.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0
    }

    fn is_modest(&self) -> bool {
        // SAFETY: a plain system call.
        let class = unsafe { GetPriorityClass(self.0) };
        class == IDLE_PRIORITY_CLASS.0 || class == BELOW_NORMAL_PRIORITY_CLASS.0
    }
}

fn units(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// Without a mask Windows decides by itself again.
pub fn ease(number: u32, on: bool) -> io::Result<()> {
    let process = Open::new(number, PROCESS_SET_INFORMATION)?;
    let speed = if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: speed,
        StateMask: speed,
    };
    let size = size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;
    // SAFETY: the struct belongs to this class of information.
    let done = unsafe {
        SetProcessInformation(process.0, ProcessPowerThrottling, (&raw const state).cast(), size)
    };
    done.map_err(|_| io::Error::last_os_error())
}

pub fn pause(_: u32, _: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Nobody can be asked here. Whoever has a window is asked by its own button.
pub fn end(id: Id, _: bool) -> io::Result<()> {
    let process = Open::new(id.number, PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION)?;
    // With the handle in hand the number can no longer become somebody else.
    if process.times().is_none_or(|(started, _)| started != id.started) {
        return Err(io::ErrorKind::NotFound.into());
    }
    // SAFETY: a plain system call.
    unsafe { TerminateProcess(process.0, 1) }.map_err(|_| io::Error::last_os_error())
}

/// Windows has no call for it. The folder is in the memory of the process, at places that have
/// been the same since the first Windows with 64 bits.
pub fn folder(number: u32) -> Option<PathBuf> {
    const PARAMETERS: usize = 0x20;
    const FOLDER: usize = 0x38;
    /// Longer than any path.
    const MOST: usize = 0xFFFE;
    if cfg!(target_pointer_width = "32") {
        return None;
    }
    let process = Open::new(number, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ).ok()?;
    let mut basic = PROCESS_BASIC_INFORMATION::default();
    let size = size_of::<PROCESS_BASIC_INFORMATION>() as u32;
    // SAFETY: the struct belongs to this class of information.
    let status = unsafe {
        NtQueryInformationProcess(
            process.0,
            ProcessBasicInformation,
            (&raw mut basic).cast(),
            size,
            null_mut(),
        )
    };
    status.ok().ok()?;
    let block = basic.PebBaseAddress as usize;
    let parameters = usize::from_ne_bytes(process.read(block.checked_add(PARAMETERS)?)?);
    let text = parameters.checked_add(FOLDER)?;
    let length = u16::from_ne_bytes(process.read(text)?);
    let start = usize::from_ne_bytes(process.read(text.checked_add(size_of::<usize>())?)?);
    let mut bytes = vec![0; usize::from(length).min(MOST)];
    process.read_into(start, &mut bytes)?;
    let units: Vec<u16> =
        bytes.as_chunks().0.iter().map(|pair| u16::from_ne_bytes(*pair)).collect();
    (!units.is_empty()).then(|| OsString::from_wide(&units).into())
}

pub fn worked(number: u32) -> Option<Duration> {
    Open::new(number, PROCESS_QUERY_LIMITED_INFORMATION).ok()?.times().map(|(_, worked)| worked)
}

pub fn started(number: u32) -> Option<u64> {
    Open::new(number, PROCESS_QUERY_LIMITED_INFORMATION).ok()?.times().map(|(started, _)| started)
}
