//! Windows readings. Temperatures are missing: no official interface covers most computers
//! without a driver.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;
use std::slice;
use std::time::Duration;

use nimb_core::support::Support;
use windows::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessorPerformanceInformation,
};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Memory::{
    CreateMemoryResourceNotification, LowMemoryResourceNotification,
    QueryMemoryResourceNotification,
};
use windows::Win32::System::SystemInformation::{
    GetSystemWindowsDirectoryW, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::System::WindowsProgramming::{
    QueryInterruptTimePrecise, SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION,
};
use windows::core::{BOOL, PCWSTR};

use crate::rates::{CpuTicks, Link, Ticks};
use crate::{DiskUse, Group, MemoryPressure, MemoryUse, Temperatures};

/// The largest number of logical processors in one processor group.
const GROUP_SIZE: usize = 64;

pub(crate) struct Backend {
    /// Signalled by the system while physical memory is short.
    low_memory: Option<HANDLE>,
    /// The Windows folder, ending with a zero.
    system_folder: Option<Vec<u16>>,
}

impl Backend {
    /// Windows counts CPU time in 64 bits, in units of 100 ns.
    pub const TICK_BITS: u32 = 64;

    pub fn new() -> Self {
        // SAFETY: takes a constant. The handle is closed in `drop`.
        let low_memory =
            unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) }.ok();
        Self { low_memory, system_folder: system_folder() }
    }

    /// Time since boot, including sleep.
    pub fn now(&self) -> Duration {
        // SAFETY: takes no arguments and cannot fail.
        let units = unsafe { QueryInterruptTimePrecise() };
        Duration::from_nanos(units.saturating_mul(100))
    }

    pub fn cpu(&self) -> Option<CpuTicks> {
        let (mut idle, mut kernel, mut user) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: all three point to live variables.
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        let total = ticks(time(idle), time(kernel), time(user));
        Some(CpuTicks { total: Some(total), cores: cores().unwrap_or_default() })
    }

    pub fn memory(&self) -> Option<MemoryUse> {
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..MEMORYSTATUSEX::default()
        };
        // SAFETY: `status` is live and carries its own size.
        unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
        Some(MemoryUse {
            used: status.ullTotalPhys.saturating_sub(status.ullAvailPhys),
            total: status.ullTotalPhys,
            pressure: self.pressure(),
        })
    }

    /// Windows has a single signal. It comes when only some dozens of megabytes are free, which
    /// is as bad as it gets, so `Warning` is never reported.
    fn pressure(&self) -> Option<MemoryPressure> {
        let mut low = BOOL::default();
        // SAFETY: the handle stays open until `drop`, and `low` is a live variable.
        unsafe { QueryMemoryResourceNotification(self.low_memory?, &mut low) }.ok()?;
        Some(if low.as_bool() { MemoryPressure::Critical } else { MemoryPressure::Normal })
    }

    pub fn disk(&self) -> Option<DiskUse> {
        let folder = PCWSTR(self.system_folder.as_ref()?.as_ptr());
        let (mut total, mut free) = (0, 0);
        // SAFETY: the path ends with a zero, and both results point to live variables.
        unsafe { GetDiskFreeSpaceExW(folder, None, Some(&mut total), Some(&mut free)) }.ok()?;
        Some(DiskUse { used: total.saturating_sub(free), total })
    }

    pub fn links(&self) -> Option<Vec<Link>> {
        let mut table: *mut MIB_IF_TABLE2 = null_mut();
        // SAFETY: `table` is a live variable. The table is released below.
        if unsafe { GetIfTable2(&mut table) } != NO_ERROR || table.is_null() {
            return None;
        }
        // SAFETY: on success the table holds `NumEntries` rows, starting at `Table`. The pointer
        // is made from the whole table, not from its one-element array.
        let rows = unsafe {
            let first = (&raw const (*table).Table).cast::<MIB_IF_ROW2>();
            slice::from_raw_parts(first, (*table).NumEntries as usize)
        };
        let links = rows
            .iter()
            .filter(|row| is_hardware(row.InterfaceAndOperStatusFlags._bitfield))
            .map(|row| Link {
                // SAFETY: every bit pattern of this union is a valid integer.
                id: unsafe { row.InterfaceLuid.Value },
                received: row.InOctets,
                sent: row.OutOctets,
            })
            .collect();
        // SAFETY: the table came from `GetIfTable2`, and `rows` is not used any more.
        unsafe { FreeMibTable(table.cast_const().cast()) };
        Some(links)
    }

    pub fn temperatures(&self) -> Temperatures {
        Temperatures::default()
    }

    pub fn support(&self, group: Group) -> Support {
        match group {
            Group::Cpu | Group::Memory | Group::Disk | Group::Network => Support::Full,
            Group::CpuTemperature | Group::GpuTemperature => Support::Unavailable(
                "Windows has no temperature interface that works without a driver".into(),
            ),
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        if let Some(handle) = self.low_memory {
            // SAFETY: the handle was opened in `new` and is not used after this. A failure
            // leaves nothing to clean up.
            let _ = unsafe { CloseHandle(handle) };
        }
    }
}

/// Per-core times. `NtQuerySystemInformation` is documented, but Microsoft reserves the right to
/// change it, so a failure only hides the cores. It covers one processor group, which means at
/// most 64 logical processors.
fn cores() -> Option<Vec<Ticks>> {
    const ENTRY: usize = size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>();
    let mut entries = [SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION::default(); GROUP_SIZE];
    let mut written = 0;
    // SAFETY: the size of the buffer is passed along, and `written` is a live variable.
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            entries.as_mut_ptr().cast::<c_void>(),
            (ENTRY * GROUP_SIZE) as u32,
            &mut written,
        )
    };
    status.ok().ok()?;
    let core = |entry: &SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION| {
        ticks(entry.IdleTime as u64, entry.KernelTime as u64, entry.UserTime as u64)
    };
    Some(entries.iter().take(written as usize / ENTRY).map(core).collect())
}

/// Windows counts idle time as part of kernel time.
fn ticks(idle: u64, kernel: u64, user: u64) -> Ticks {
    Ticks { user, system: kernel.saturating_sub(idle), nice: 0, idle }
}

fn time(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// Keeps physical adapters. Filter drivers show up as extra rows that repeat the counters of the
/// adapter below them.
fn is_hardware(flags: u8) -> bool {
    const HARDWARE: u8 = 1 << 0;
    const FILTER: u8 = 1 << 1;
    flags & HARDWARE != 0 && flags & FILTER == 0
}

fn system_folder() -> Option<Vec<u16>> {
    // SAFETY: without a buffer the call only returns the needed size, including the final zero.
    let size = unsafe { GetSystemWindowsDirectoryW(None) } as usize;
    let mut path = vec![0; size];
    // SAFETY: the slice carries its own length.
    let written = unsafe { GetSystemWindowsDirectoryW(Some(&mut path)) } as usize;
    // The second call does not count the final zero.
    (written > 0 && written < size).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_time_is_taken_out_of_kernel_time() {
        let expected = Ticks { user: 30, system: 20, nice: 0, idle: 100 };
        assert_eq!(ticks(100, 120, 30), expected);
        // The counters are not read at the same instant.
        assert_eq!(ticks(100, 99, 30).system, 0);
    }

    #[test]
    fn file_times_are_joined() {
        let value = FILETIME { dwLowDateTime: 5, dwHighDateTime: 2 };
        assert_eq!(time(value), (2 << 32) + 5);
    }

    #[test]
    fn only_hardware_interfaces_count() {
        assert!(is_hardware(0b0000_0101));
        assert!(!is_hardware(0b0000_0011));
        assert!(!is_hardware(0b0000_0100));
    }
}
