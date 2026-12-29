//! Nothing is known here yet.

use std::{io, path::PathBuf, time::Duration};

use super::{Id, Process};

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

pub fn end(_: Id, _: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn folder(_: u32) -> Option<PathBuf> {
    None
}

pub fn worked(_: u32) -> Option<Duration> {
    None
}

pub fn started(_: u32) -> Option<u64> {
    None
}
