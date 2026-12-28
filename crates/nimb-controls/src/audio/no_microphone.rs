use nimb_core::support::Support;

use super::Microphones;
use crate::{Callback, Error, Result};

const REASON: &str = "Turning the microphones off is not implemented for this system yet";

pub(super) fn support() -> Support {
    Support::Unavailable(REASON.into())
}

pub(super) struct Backend;

impl Backend {
    pub(super) fn new(_on_change: Callback<Microphones>) -> Self {
        Self
    }

    pub(super) fn resume(_kept: &str, on_change: Callback<Microphones>) -> Self {
        Self::new(on_change)
    }

    pub(super) fn kept(&self) -> String {
        String::new()
    }

    pub(super) fn state(&self) -> Result<Microphones> {
        Err(Error::unavailable(REASON))
    }

    pub(super) fn turn(&self, _on: bool) -> Result<Microphones> {
        Err(Error::unavailable(REASON))
    }
}
