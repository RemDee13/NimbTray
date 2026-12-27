use crate::{
    Board, Content, Error, Result,
    paste::Taken,
    watcher::{Access, Options, Sink},
};
use nimb_core::support::Support;

const REASON: &str = "clipboard access on this system";

pub struct Watcher;

impl Watcher {
    pub fn start(_options: Options, _sink: Sink) -> Result<Self> {
        Err(Error::Unsupported(REASON))
    }
}

/// There is no such permission here.
pub fn access() -> Access {
    Access::Allowed
}

pub fn request_access() {}

pub fn support() -> Support {
    Support::Unavailable("Not implemented for this system yet".into())
}

/// Not implemented yet, so what was copied before is lost.
pub struct Kept;

impl Kept {
    pub fn replaced(self, _board: &Board) -> Self {
        self
    }
}

pub fn count(_board: &Board) -> i64 {
    0
}

pub fn keep(_board: &Board) -> Option<Kept> {
    None
}

pub fn bring_back(_board: &Board, _kept: Kept) -> Result<bool> {
    Ok(false)
}

pub fn take(_board: &Board) -> Result<Taken> {
    Err(Error::Unsupported(REASON))
}

pub fn write(_board: &Board, _content: &Content) -> Result<()> {
    Err(Error::Unsupported(REASON))
}
