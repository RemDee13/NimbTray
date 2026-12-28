//! PipeWire can do all of it by itself. That comes with the version for Linux.

use nimb_core::support::Support;

use crate::{
    Callback, Error, Result,
    audio::{ProgramChange, ProgramPowers, Wish},
};

const REASON: &str = "The sound of single programs is not available on this system yet";

pub(super) fn support() -> Support {
    Support::Unavailable(REASON.into())
}

pub(super) fn powers() -> ProgramPowers {
    ProgramPowers::default()
}

pub(super) fn carries(_id: &str) -> bool {
    false
}

pub(super) struct Backend;

impl Backend {
    pub(super) fn new(_on_change: Callback<ProgramChange>) -> Result<Self> {
        Err(Error::unavailable(REASON))
    }

    pub(super) fn set(&self, _wishes: Vec<Wish>) {}

    pub(super) fn ask_again(&self) {}
}
