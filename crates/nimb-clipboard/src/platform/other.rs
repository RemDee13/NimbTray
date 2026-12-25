use crate::{
    Board, Content, Error, Result,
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

pub fn write(_board: &Board, _content: &Content) -> Result<()> {
    Err(Error::Unsupported(REASON))
}
