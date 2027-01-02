//! CPU, memory, disk, network and temperature readings.
//!
//! The crate starts no timer, and a thread only to ask disks in the network. Create a [`Sampler`] when the panel opens, call
//! [`Sampler::sample`] or [`Sampler::sample_load`] every 1 to 2 seconds while the numbers are
//! visible, and drop it when the panel closes.

mod disks;
mod history;
pub mod holder;
#[cfg(any(windows, all(test, target_os = "macos")))]
mod icu;
#[cfg(any(windows, target_os = "linux", all(test, target_os = "macos")))]
mod icu_names;
#[cfg(windows)]
#[path = "windows_languages.rs"]
mod languages;
pub mod own;
pub mod programs;
mod rates;
pub mod speed;
pub mod zones;

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod backend;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod backend;
#[cfg(windows)]
#[path = "windows.rs"]
mod backend;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
#[path = "other.rs"]
mod backend;

use backend::Backend;
pub use disks::{Disk, DiskKind, Disks, free_space};
pub use history::History;
#[cfg(any(windows, target_os = "linux"))]
pub use icu_names::language_name;
#[cfg(windows)]
pub use languages::languages_of;
use nimb_core::support::Support;
pub use rates::MAX_INTERVAL;
use rates::{Rates, Reading};

/// One set of readings. A field is `None` when the value is not known, never a made-up zero.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    /// `None` in the first sample and after a pause longer than [`MAX_INTERVAL`].
    pub cpu: Option<CpuUse>,
    pub memory: Option<MemoryUse>,
    pub disk: Option<DiskUse>,
    /// `None` in the first sample and after a pause longer than [`MAX_INTERVAL`].
    pub network: Option<NetworkRate>,
    pub temperatures: Temperatures,
}

/// Share of time spent working since the previous sample, from 0.0 to 1.0.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CpuUse {
    /// Average over all cores.
    pub total: f32,
    /// One value per logical core, in system order. Empty if only the total is known.
    pub cores: Vec<f32>,
}

/// Physical memory, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryUse {
    /// Memory that cannot be reclaimed at once. File caches are not included.
    pub used: u64,
    pub total: u64,
    pub pressure: Option<MemoryPressure>,
}

/// Memory that did not fit, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swap {
    /// What is on the disk now.
    pub used: u64,
    /// Everything that has gone there and come back since the computer was started.
    pub moved: u64,
}

/// How hard the system has to work to find free memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemoryPressure {
    Normal,
    Warning,
    Critical,
}

/// One disk, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskUse {
    pub used: u64,
    pub total: u64,
}

/// Bytes per second over all hardware network interfaces. Loopback, bridges and VPN tunnels are
/// left out, because their traffic either stays on the machine or is already counted.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NetworkRate {
    pub received: f64,
    pub sent: f64,
}

/// Degrees Celsius at the hottest point that is followed. Best effort, see [`Sampler::support`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Temperatures {
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
}

/// A group of readings that is supported or missing as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Cpu,
    Memory,
    Disk,
    Network,
    CpuTemperature,
    GpuTemperature,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::Cpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
        Self::CpuTemperature,
        Self::GpuTemperature,
    ];
}

/// Takes readings when asked. It holds a few system handles and the previous counters, and
/// releases them when dropped.
pub struct Sampler {
    backend: Backend,
    rates: Rates,
}

impl Sampler {
    /// Opens the system handles. Groups that cannot be read stay `None` in every snapshot.
    pub fn new() -> Self {
        Self { backend: Backend::new(), rates: Rates::new(Backend::TICK_BITS) }
    }

    /// One reading by itself. The rates of the samples do not notice it.
    pub fn memory(&self) -> Option<MemoryUse> {
        self.backend.memory()
    }

    /// `None` where the system does not tell.
    pub fn swap(&self) -> Option<Swap> {
        self.backend.swap()
    }

    /// The disk of the system. For the others see [`Disks`].
    pub fn disk(&self) -> Option<DiskUse> {
        self.backend.disk()
    }

    pub fn temperatures(&self) -> Temperatures {
        self.backend.temperatures()
    }

    /// Only the processor and the memory. The next [`Sampler::sample`] has no network rate,
    /// because nobody counted in between.
    pub fn sample_load(&mut self) -> Snapshot {
        let reading = Reading { at: self.backend.now(), cpu: self.backend.cpu(), links: None };
        let (cpu, _) = self.rates.update(reading);
        Snapshot { cpu, memory: self.backend.memory(), ..Snapshot::default() }
    }

    /// The processor, the memory and the network, without the slower disk and sensors.
    pub fn sample_brief(&mut self) -> Snapshot {
        let reading = Reading {
            at: self.backend.now(),
            cpu: self.backend.cpu(),
            links: self.backend.links(),
        };
        let (cpu, network) = self.rates.update(reading);
        Snapshot { cpu, memory: self.backend.memory(), network, ..Snapshot::default() }
    }

    /// Everything. The first call also looks for temperature sensors, which takes about 2 ms on
    /// an M2, and up to 20 ms on a Mac whose controller does not report the hottest CPU point
    /// itself.
    pub fn sample(&mut self) -> Snapshot {
        Snapshot {
            disk: self.backend.disk(),
            temperatures: self.backend.temperatures(),
            ..self.sample_brief()
        }
    }

    /// Only these groups, for somebody who measures all day. A rate needs its group in the sample
    /// before as well.
    pub fn sample_only(&mut self, wanted: &[Group]) -> Snapshot {
        let wants = |group| wanted.contains(&group);
        let (cpu, network) = if wants(Group::Cpu) || wants(Group::Network) {
            let reading = Reading {
                at: self.backend.now(),
                cpu: wants(Group::Cpu).then(|| self.backend.cpu()).flatten(),
                links: wants(Group::Network).then(|| self.backend.links()).flatten(),
            };
            self.rates.update(reading)
        } else {
            (None, None)
        };
        let temperatures = match (wants(Group::CpuTemperature), wants(Group::GpuTemperature)) {
            (false, false) => Temperatures::default(),
            (true, false) => Temperatures { cpu: self.backend.cpu_temperature(), gpu: None },
            (cpu, _) => {
                let both = self.backend.temperatures();
                Temperatures { cpu: both.cpu.filter(|_| cpu), ..both }
            }
        };
        Snapshot {
            cpu,
            memory: wants(Group::Memory).then(|| self.backend.memory()).flatten(),
            disk: wants(Group::Disk).then(|| self.backend.disk()).flatten(),
            network,
            temperatures,
        }
    }

    /// Whether a group can be read on this machine. The answer does not change over time.
    pub fn support(&self, group: Group) -> Support {
        self.backend.support(group)
    }
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_sample_has_no_rates() {
        let snapshot = Sampler::new().sample();
        assert_eq!(snapshot.cpu, None);
        assert_eq!(snapshot.network, None);
    }

    #[test]
    fn the_load_alone_has_nothing_else() {
        let mut sampler = Sampler::new();
        sampler.sample();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let load = sampler.sample_load();
        assert_eq!(load.cpu.is_some(), sampler.support(Group::Cpu).is_available());
        assert_eq!(load.memory.is_some(), sampler.support(Group::Memory).is_available());
        let rest = Snapshot { cpu: None, memory: None, ..load };
        assert_eq!(rest, Snapshot::default());
        // The counters of the network were not read, so there is nothing to compare with.
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(sampler.sample().network, None);
    }

    #[test]
    fn a_brief_sample_has_the_network_and_no_disk() {
        let mut sampler = Sampler::new();
        assert_eq!(sampler.sample_brief().network, None);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let brief = sampler.sample_brief();
        assert_eq!(brief.network.is_some(), sampler.support(Group::Network).is_available());
        assert_eq!((brief.disk, brief.temperatures), (None, Temperatures::default()));
    }

    #[test]
    fn nothing_is_read_that_nobody_wants() {
        let mut sampler = Sampler::new();
        assert_eq!(sampler.sample_only(&[]), Snapshot::default());
        let wanted = [Group::Cpu, Group::Disk, Group::CpuTemperature];
        assert_eq!(sampler.sample_only(&wanted).cpu, None, "the first one");
        std::thread::sleep(std::time::Duration::from_millis(100));
        let some = sampler.sample_only(&wanted);
        assert_eq!(some.cpu.is_some(), sampler.support(Group::Cpu).is_available());
        assert_eq!(some.disk.is_some(), sampler.support(Group::Disk).is_available());
        assert_eq!((some.memory, some.network, some.temperatures.gpu), (None, None, None));
        // Nobody counted the network in between.
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(sampler.sample_only(&[Group::Network]).network, None);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let network = sampler.sample_only(&[Group::Network]);
        assert_eq!(network.network.is_some(), sampler.support(Group::Network).is_available());
        assert_eq!(network.cpu, None);
    }

    #[test]
    fn readings_match_the_reported_support() {
        let mut sampler = Sampler::new();
        sampler.sample();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let snapshot = sampler.sample();
        let supported = |group| sampler.support(group).is_available();

        assert_eq!(snapshot.cpu.is_some(), supported(Group::Cpu));
        assert_eq!(snapshot.memory.is_some(), supported(Group::Memory));
        assert_eq!(snapshot.disk.is_some(), supported(Group::Disk));
        assert_eq!(snapshot.network.is_some(), supported(Group::Network));
        // A sensor may be switched off for a while, so a supported one may still be missing.
        let Temperatures { cpu, gpu } = snapshot.temperatures;
        assert!(cpu.is_none() || supported(Group::CpuTemperature));
        assert!(gpu.is_none() || supported(Group::GpuTemperature));
    }
}
