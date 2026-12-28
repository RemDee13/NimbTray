//! macOS readings: Mach host statistics, `sysctl`, `statfs` and the system controller.

mod smc;
pub(crate) mod volumes;

use std::cell::OnceCell;
use std::ffi::CStr;
use std::mem::{size_of, zeroed};
use std::ptr::{null_mut, slice_from_raw_parts};
use std::time::Duration;

use nimb_core::support::Support;

use crate::rates::{CpuTicks, Link, Ticks};
use crate::{DiskUse, Group, MemoryPressure, MemoryUse, Swap, Temperatures};
use smc::Sensors;

unsafe extern "C" {
    // libc marks its own copies of these as deprecated.
    static mach_task_self_: libc::mach_port_t;
    fn mach_host_self() -> libc::mach_port_t;
    fn mach_port_deallocate(
        task: libc::mach_port_t,
        name: libc::mach_port_t,
    ) -> libc::kern_return_t;
}

pub(crate) struct Backend {
    host: libc::mach_port_t,
    page_size: Option<u64>,
    memory_total: Option<u64>,
    /// Found when a temperature is wanted for the first time.
    sensors: OnceCell<Option<Sensors>>,
}

impl Backend {
    /// Mach counts CPU ticks in 32 bits, which wrap after about 16 months of uptime.
    pub const TICK_BITS: u32 = 32;

    pub fn new() -> Self {
        // SAFETY: no arguments. The returned send right is released in `drop`.
        let host = unsafe { mach_host_self() };
        // SAFETY: reads a constant of the system.
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        Self {
            host,
            page_size: page_size.try_into().ok(),
            memory_total: sysctl_by_name::<u64>(c"hw.memsize"),
            sensors: OnceCell::new(),
        }
    }

    /// Time since boot, including sleep.
    pub fn now(&self) -> Duration {
        let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `time` is a valid place for the result.
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut time) };
        Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
    }

    pub fn cpu(&self) -> Option<CpuTicks> {
        let mut cores = 0;
        let mut info = null_mut();
        let mut info_len = 0;
        // SAFETY: the host port is valid and all three results point to live variables.
        let status = unsafe {
            libc::host_processor_info(
                self.host,
                libc::PROCESSOR_CPU_LOAD_INFO,
                &mut cores,
                &mut info,
                &mut info_len,
            )
        };
        if status != libc::KERN_SUCCESS || info.is_null() {
            return None;
        }
        // SAFETY: on success the kernel returns one `processor_cpu_load_info` per core.
        let loads = unsafe {
            &*slice_from_raw_parts(
                info.cast::<libc::processor_cpu_load_info>().cast_const(),
                cores as usize,
            )
        };
        let ticks = |load: &libc::processor_cpu_load_info| Ticks {
            user: load.cpu_ticks[libc::CPU_STATE_USER as usize].into(),
            system: load.cpu_ticks[libc::CPU_STATE_SYSTEM as usize].into(),
            nice: load.cpu_ticks[libc::CPU_STATE_NICE as usize].into(),
            idle: load.cpu_ticks[libc::CPU_STATE_IDLE as usize].into(),
        };
        let cores = loads.iter().map(ticks).collect();
        // SAFETY: the kernel gave us this memory, its size is `info_len` integers, and `loads` is
        // not used any more.
        unsafe {
            libc::vm_deallocate(
                mach_task_self_,
                info as libc::vm_address_t,
                info_len as usize * size_of::<libc::integer_t>(),
            )
        };
        Some(CpuTicks { total: None, cores })
    }

    pub fn memory(&self) -> Option<MemoryUse> {
        let stats = self.pages()?;
        Some(MemoryUse {
            used: used_pages(&stats) * self.page_size?,
            total: self.memory_total?,
            pressure: sysctl_by_name::<libc::c_int>(c"kern.memorystatus_vm_pressure_level")
                .and_then(pressure),
        })
    }

    fn pages(&self) -> Option<libc::vm_statistics64> {
        // SAFETY: the struct is made of integers, for which zero is valid.
        let mut stats: libc::vm_statistics64 = unsafe { zeroed() };
        let mut len = libc::HOST_VM_INFO64_COUNT;
        // SAFETY: `len` tells the kernel how many integers fit into `stats`.
        let status = unsafe {
            libc::host_statistics64(
                self.host,
                libc::HOST_VM_INFO64,
                (&raw mut stats).cast(),
                &mut len,
            )
        };
        (status == libc::KERN_SUCCESS).then_some(stats)
    }

    pub fn swap(&self) -> Option<Swap> {
        let stats = self.pages()?;
        let used = sysctl_by_name::<libc::xsw_usage>(c"vm.swapusage")?.xsu_used;
        Some(Swap { used, moved: (stats.swapins + stats.swapouts) * self.page_size? })
    }

    /// The system volume shares its free space with the other volumes of the same APFS container,
    /// so this describes the whole container.
    pub fn disk(&self) -> Option<DiskUse> {
        volumes::room(&volumes::stats(c"/")?)
    }

    /// Reads the interface table row by row. The routing socket and `getifaddrs` would return all
    /// interfaces at once, but only with counters cut to 32 bits and rounded to 1 KB.
    pub fn links(&self) -> Option<Vec<Link>> {
        let [net, link, generic] = [libc::CTL_NET, libc::PF_LINK, libc::NETLINK_GENERIC];
        // Despite its name, this is the highest index in use. Rows may be missing.
        let last: libc::c_int =
            sysctl(&mut [net, link, generic, libc::IFMIB_SYSTEM, libc::IFMIB_IFCOUNT])?;
        let row = |index| {
            let mut path = [net, link, generic, libc::IFMIB_IFDATA, index, libc::IFDATA_GENERAL];
            let row: libc::ifmibdata = sysctl(&mut path)?;
            is_hardware(&row.ifmd_name.map(|byte| byte as u8)).then_some(Link {
                id: index as u64,
                received: row.ifmd_data.ifi_ibytes,
                sent: row.ifmd_data.ifi_obytes,
            })
        };
        Some((1..=last).filter_map(row).collect())
    }

    fn sensors(&self) -> Option<&Sensors> {
        self.sensors.get_or_init(Sensors::open).as_ref()
    }

    pub fn temperatures(&self) -> Temperatures {
        self.sensors().map(Sensors::read).unwrap_or_default()
    }

    /// Half the work of both.
    pub fn cpu_temperature(&self) -> Option<f32> {
        self.sensors()?.cpu()
    }

    pub fn support(&self, group: Group) -> Support {
        let found = match group {
            Group::Cpu | Group::Memory | Group::Disk | Group::Network => return Support::Full,
            Group::CpuTemperature => self.sensors().is_some_and(Sensors::has_cpu),
            Group::GpuTemperature => self.sensors().is_some_and(Sensors::has_gpu),
        };
        if found {
            Support::Limited(
                "Read from undocumented sensors, so a system update may remove it".into(),
            )
        } else {
            Support::Unavailable("No known temperature sensor on this Mac".into())
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // SAFETY: gives back the send right taken in `new`.
        unsafe { mach_port_deallocate(mach_task_self_, self.host) };
    }
}

/// App memory, wired memory and the compressor, the same parts that Activity Monitor adds up.
fn used_pages(stats: &libc::vm_statistics64) -> u64 {
    let app = stats.internal_page_count.saturating_sub(stats.purgeable_count);
    u64::from(app) + u64::from(stats.wire_count) + u64::from(stats.compressor_page_count)
}

/// The values match the `DISPATCH_MEMORYPRESSURE` constants.
fn pressure(level: libc::c_int) -> Option<MemoryPressure> {
    match level {
        1 => Some(MemoryPressure::Normal),
        2 => Some(MemoryPressure::Warning),
        4 => Some(MemoryPressure::Critical),
        _ => None,
    }
}

/// Ethernet, Wi-Fi and USB adapters are `en0`, `en1` and so on. Mobile data is `pdp_ip0`.
fn is_hardware(name: &[u8]) -> bool {
    [b"en".as_slice(), b"pdp_ip"].iter().any(|prefix| {
        name.strip_prefix(*prefix).and_then(<[u8]>::first).is_some_and(u8::is_ascii_digit)
    })
}

/// Types that `sysctl` may fill in: any bytes are a valid value.
///
/// # Safety
/// The type must be plain integers, or a C struct of them.
unsafe trait Plain {}
// SAFETY: an integer.
unsafe impl Plain for libc::c_int {}
// SAFETY: an integer.
unsafe impl Plain for u64 {}
// SAFETY: a C struct of integers.
unsafe impl Plain for libc::xsw_usage {}
// SAFETY: a C struct of integers and one byte array.
unsafe impl Plain for libc::ifmibdata {}

/// `None` if the value is missing or has another size than expected.
fn sysctl<T: Plain>(path: &mut [libc::c_int]) -> Option<T> {
    // SAFETY: `Plain` allows any bytes, including zero.
    let mut value: T = unsafe { zeroed() };
    let mut size = size_of::<T>();
    // SAFETY: the path and its length match, and `size` limits what is written to `value`.
    let status = unsafe {
        libc::sysctl(
            path.as_mut_ptr(),
            path.len() as libc::c_uint,
            (&raw mut value).cast(),
            &mut size,
            null_mut(),
            0,
        )
    };
    (status == 0 && size == size_of::<T>()).then_some(value)
}

/// `None` if the value is missing or has another size than expected.
fn sysctl_by_name<T: Plain>(name: &CStr) -> Option<T> {
    // SAFETY: `Plain` allows any bytes, including zero.
    let mut value: T = unsafe { zeroed() };
    let mut size = size_of::<T>();
    // SAFETY: the name ends with a zero byte, and `size` limits what is written to `value`.
    let status = unsafe {
        libc::sysctlbyname(name.as_ptr(), (&raw mut value).cast(), &mut size, null_mut(), 0)
    };
    (status == 0 && size == size_of::<T>()).then_some(value)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn what_has_moved_never_becomes_less() {
        let backend = Backend::new();
        let (before, after) = (backend.swap().unwrap(), backend.swap().unwrap());
        assert!(after.moved >= before.moved);
    }

    #[test]
    fn used_memory_leaves_out_caches() {
        // Recorded with `vm_stat` on an 8 GB Mac with 16 KB pages.
        // SAFETY: the struct is made of integers, for which zero is valid.
        let mut stats: libc::vm_statistics64 = unsafe { zeroed() };
        stats.free_count = 5_052;
        stats.active_count = 70_323;
        stats.inactive_count = 64_405;
        stats.wire_count = 137_561;
        stats.purgeable_count = 4;
        stats.external_page_count = 55_273;
        stats.internal_page_count = 84_882;
        stats.compressor_page_count = 204_834;
        assert_eq!(used_pages(&stats), 427_273);
    }

    #[test]
    fn unknown_pressure_levels_are_not_guessed() {
        assert_eq!(pressure(1), Some(MemoryPressure::Normal));
        assert_eq!(pressure(2), Some(MemoryPressure::Warning));
        assert_eq!(pressure(4), Some(MemoryPressure::Critical));
        assert_eq!(pressure(0), None);
        assert_eq!(pressure(3), None);
    }

    #[test]
    fn only_hardware_interfaces_count() {
        for name in ["en0", "en12", "pdp_ip0"] {
            assert!(is_hardware(name.as_bytes()), "{name}");
        }
        for name in ["lo0", "utun4", "bridge0", "awdl0", "llw0", "ap1", "anpi0", "enc0", "en", ""] {
            assert!(!is_hardware(name.as_bytes()), "{name}");
        }
    }

    #[test]
    fn a_missing_value_is_none() {
        assert_eq!(sysctl_by_name::<u64>(c"hw.no_such_value"), None);
        // The value exists, but it is not four bytes long.
        assert_eq!(sysctl_by_name::<libc::c_int>(c"kern.osrelease"), None);
    }
}
