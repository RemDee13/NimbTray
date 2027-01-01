//! Readings from `/proc` and `/sys`. The kernel makes these files up while they are read, so
//! nothing has to run for them.

mod sensors;
pub(crate) mod volumes;

use std::{cell::OnceCell, fs, path::Path, time::Duration};

use nimb_core::support::Support;

use crate::rates::{CpuTicks, Link, Ticks};
use crate::{DiskUse, Group, MemoryPressure, MemoryUse, Swap, Temperatures};
use sensors::Sensors;

/// Percent of the last ten seconds.
const SOMEBODY_WAITS: f32 = 10.0;
const EVERYBODY_WAITS: f32 = 10.0;

pub(crate) struct Backend {
    /// Looking for them takes longer than reading them.
    sensors: OnceCell<Sensors>,
}

impl Backend {
    pub const TICK_BITS: u32 = 64;

    pub fn new() -> Self {
        Self { sensors: OnceCell::new() }
    }

    pub fn now(&self) -> Duration {
        since_boot()
    }

    pub fn cpu(&self) -> Option<CpuTicks> {
        cpu_ticks(&fs::read_to_string("/proc/stat").ok()?)
    }

    pub fn links(&self) -> Option<Vec<Link>> {
        let text = fs::read_to_string("/proc/net/dev").ok()?;
        let links = counters(&text).filter_map(|(name, received, sent)| {
            let about = Path::new("/sys/class/net").join(name);
            // What only exists in the kernel, such as a bridge or a tunnel, has no device.
            if !about.join("device").exists() {
                return None;
            }
            // Another one that is plugged in later gets another number.
            let id = fs::read_to_string(about.join("ifindex")).ok()?.trim().parse().ok()?;
            Some(Link { id, received, sent })
        });
        Some(links.collect())
    }

    pub fn memory(&self) -> Option<MemoryUse> {
        let text = fs::read_to_string("/proc/meminfo").ok()?;
        let (total, available) = (bytes(&text, "MemTotal")?, bytes(&text, "MemAvailable")?);
        let waits = fs::read_to_string("/proc/pressure/memory").ok();
        let pressure = waits.as_deref().and_then(pressure);
        Some(MemoryUse {
            used: total.saturating_sub(available),
            total,
            // Some kernels are built without it.
            pressure: pressure.or_else(|| Some(pressure_of(available as f32 / total as f32))),
        })
    }

    pub fn swap(&self) -> Option<Swap> {
        let text = fs::read_to_string("/proc/meminfo").ok()?;
        let used = bytes(&text, "SwapTotal")?.saturating_sub(bytes(&text, "SwapFree")?);
        let text = fs::read_to_string("/proc/vmstat").ok()?;
        let pages = |name| value(&text, name, ' ')?.parse::<u64>().ok();
        let pages = pages("pswpin")?.saturating_add(pages("pswpout")?);
        Some(Swap { used, moved: pages.saturating_mul(page_size()) })
    }

    pub fn disk(&self) -> Option<DiskUse> {
        volumes::system_room()
    }

    pub fn temperatures(&self) -> Temperatures {
        let sensors = self.sensors();
        Temperatures { cpu: sensors.cpu(), gpu: sensors.gpu() }
    }

    pub fn cpu_temperature(&self) -> Option<f32> {
        self.sensors().cpu()
    }

    pub fn support(&self, group: Group) -> Support {
        let (is_there, reason) = match group {
            Group::Cpu => (self.cpu().is_some(), "The kernel does not tell it"),
            Group::Memory => (self.memory().is_some(), "The kernel does not tell it"),
            Group::Disk => (self.disk().is_some(), "The disk of the system cannot be read"),
            Group::Network => (self.links().is_some(), "The kernel does not tell it"),
            Group::CpuTemperature => (self.sensors().has_cpu(), "No driver knows this sensor"),
            Group::GpuTemperature => (self.sensors().has_gpu(), "No driver knows this sensor"),
        };
        if is_there { Support::Full } else { Support::Unavailable(reason.into()) }
    }

    fn sensors(&self) -> &Sensors {
        self.sensors.get_or_init(|| Sensors::find(Path::new("/sys/class/hwmon")))
    }
}

/// It goes on while the computer sleeps.
pub(crate) fn since_boot() -> Duration {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the struct is the one that the call fills in. Every kernel has this clock.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) };
    Duration::new(time.tv_sec.cast_unsigned(), time.tv_nsec as u32)
}

pub(crate) fn page_size() -> u64 {
    // SAFETY: a plain call that only returns a number.
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    u64::try_from(size).unwrap_or(4096)
}

/// What stands behind a name at the beginning of a line.
fn value<'a>(text: &'a str, name: &str, end: char) -> Option<&'a str> {
    let rest = |line: &'a str| line.strip_prefix(name)?.strip_prefix(end);
    text.lines().find_map(rest).map(str::trim)
}

fn bytes(text: &str, name: &str) -> Option<u64> {
    let kilobytes: u64 = value(text, name, ':')?.strip_suffix("kB")?.trim().parse().ok()?;
    kilobytes.checked_mul(1024)
}

fn cpu_ticks(text: &str) -> Option<CpuTicks> {
    let mut ticks = CpuTicks::default();
    for line in text.lines().map_while(|line| line.strip_prefix("cpu")) {
        let (core, numbers) = line.split_once(' ')?;
        let numbers: Vec<u64> = numbers.split_whitespace().map_while(|n| n.parse().ok()).collect();
        // Guests are counted in the time of their user already.
        let [user, nice, system, idle, rest @ ..] = &*numbers else { return None };
        let part = |index: usize| rest.get(index).copied().unwrap_or_default();
        let own = Ticks {
            user: *user,
            // Interrupts of two kinds, and what another computer on the same one has taken.
            system: system + part(1) + part(2) + part(3),
            nice: *nice,
            // Waiting for a disk is not work.
            idle: idle + part(0),
        };
        if core.is_empty() {
            ticks.total = Some(own);
        } else {
            ticks.cores.push(own);
        }
    }
    (ticks.total.is_some() && !ticks.cores.is_empty()).then_some(ticks)
}

/// The name of each network card, and the bytes that it has received and sent.
fn counters(text: &str) -> impl Iterator<Item = (&str, u64, u64)> {
    text.lines().filter_map(|line| {
        let (name, numbers) = line.split_once(':')?;
        let mut numbers = numbers.split_whitespace().map(|number| number.parse().ok());
        Some((name.trim(), numbers.next()??, numbers.nth(7)??))
    })
}

/// How long the programs had to wait for memory.
fn pressure(text: &str) -> Option<MemoryPressure> {
    let share = |name| {
        let (_, rest) = value(text, name, ' ')?.split_once("avg10=")?;
        rest.split_whitespace().next()?.parse::<f32>().ok()
    };
    let (somebody, everybody) = (share("some")?, share("full")?);
    Some(if everybody >= EVERYBODY_WAITS {
        MemoryPressure::Critical
    } else if somebody >= SOMEBODY_WAITS {
        MemoryPressure::Warning
    } else {
        MemoryPressure::Normal
    })
}

fn pressure_of(available: f32) -> MemoryPressure {
    match available {
        ..0.04 => MemoryPressure::Critical,
        ..0.1 => MemoryPressure::Warning,
        _ => MemoryPressure::Normal,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_time_of_each_core_is_read() {
        let text = "cpu  10 1 20 300 40 5 6 7 8 9\ncpu0 4 1 10 150 20 2 3 4 5 6\n\
                    cpu1 6 0 10 150 20 3 3 3 3 3\nintr 123 4 5\nctxt 6\n";
        let ticks = cpu_ticks(text).unwrap();
        assert_eq!(ticks.cores.len(), 2);
        let total = Ticks { user: 10, system: 38, nice: 1, idle: 340 };
        assert_eq!(ticks.total, Some(total));
        assert_eq!(cpu_ticks("intr 1\n"), None);
    }

    #[test]
    fn a_network_card_has_two_counters() {
        let text = "Inter-|   Receive                         |  Transmit\n \
                    face |bytes packets errs drop fifo frame compressed multicast|bytes packets\n\
                    \x20   lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n\
                    wlp2s0:12345678901 2 0 0 0 0 0 0 987 3 0 0 0 0 0 0\n";
        let cards: Vec<_> = counters(text).collect();
        assert_eq!(cards, [("lo", 100, 100), ("wlp2s0", 12_345_678_901, 987)]);
    }

    #[test]
    fn waiting_for_memory_is_pressure() {
        let text = |some: &str, full: &str| {
            format!(
                "some avg10={some} avg60=0.00 avg300=0.00 total=1\n\
                 full avg10={full} avg60=90.00 avg300=0.00 total=1\n"
            )
        };
        assert_eq!(pressure(&text("0.00", "0.00")), Some(MemoryPressure::Normal));
        assert_eq!(pressure(&text("12.50", "3.00")), Some(MemoryPressure::Warning));
        assert_eq!(pressure(&text("60.00", "40.10")), Some(MemoryPressure::Critical));
        assert_eq!(pressure(""), None);
        assert_eq!(pressure_of(0.5), MemoryPressure::Normal);
        assert_eq!(pressure_of(0.01), MemoryPressure::Critical);
    }

    #[test]
    fn this_computer_has_memory() {
        let backend = Backend::new();
        let memory = backend.memory().unwrap();
        assert!(memory.used > 1 << 20 && memory.used < memory.total);
        assert!(backend.swap().is_some());
        assert_eq!(bytes("MemTotal:       16 kB\nMemFree: 1 kB\n", "MemTotal"), Some(16_384));
        assert_eq!(bytes("MemTotalish: 16 kB\n", "MemTotal"), None);
    }
}
