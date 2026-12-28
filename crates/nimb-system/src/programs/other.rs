//! Nothing is known here yet.

use std::{io, time::Duration};

use super::Process;

#[derive(Default)]
pub struct Programs;

impl Programs {
    pub fn look(&mut self) -> Vec<Process> {
        Vec::new()
    }
}

pub fn ease(_: u32, _: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn pause(_: u32, _: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn worked(_: u32) -> Option<Duration> {
    None
}

pub fn started(_: u32) -> Option<u64> {
    None
}
