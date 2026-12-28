//! Stub for systems without an implementation yet.

use std::time::Duration;

use nimb_core::support::Support;

use crate::rates::{CpuTicks, Link};
use crate::{DiskUse, Group, MemoryUse, Swap, Temperatures};

pub(crate) mod volumes {
    use std::path::Path;

    use crate::Disk;

    #[derive(Default)]
    pub struct Volumes;

    pub struct Answer;

    impl Answer {
        pub fn fill(&self, _disk: &mut Disk) {}
    }

    pub fn ask(_path: &Path) -> Option<Answer> {
        None
    }

    pub fn free(_folder: &Path) -> Option<u64> {
        None
    }

    impl Volumes {
        pub fn list(&mut self) -> Vec<Disk> {
            Vec::new()
        }
    }
}

pub(crate) struct Backend;

impl Backend {
    pub const TICK_BITS: u32 = 64;

    pub fn new() -> Self {
        Self
    }

    pub fn now(&self) -> Duration {
        Duration::ZERO
    }

    pub fn cpu(&self) -> Option<CpuTicks> {
        None
    }

    pub fn links(&self) -> Option<Vec<Link>> {
        None
    }

    pub fn memory(&self) -> Option<MemoryUse> {
        None
    }

    pub fn swap(&self) -> Option<Swap> {
        None
    }

    pub fn disk(&self) -> Option<DiskUse> {
        None
    }

    pub fn temperatures(&self) -> Temperatures {
        Temperatures::default()
    }

    pub fn cpu_temperature(&self) -> Option<f32> {
        None
    }

    pub fn support(&self, _group: Group) -> Support {
        Support::Unavailable("System readings are not implemented on this system yet".into())
    }
}
