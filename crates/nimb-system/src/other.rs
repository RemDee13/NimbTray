//! Stub for systems without an implementation yet.

use std::time::Duration;

use nimb_core::support::Support;

use crate::rates::{CpuTicks, Link};
use crate::{DiskUse, Group, MemoryUse, Temperatures};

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

    pub fn disk(&self) -> Option<DiskUse> {
        None
    }

    pub fn temperatures(&self) -> Temperatures {
        Temperatures::default()
    }

    pub fn support(&self, _group: Group) -> Support {
        Support::Unavailable("System readings are not implemented on this system yet".into())
    }
}
