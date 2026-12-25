use nimb_core::support::Support;

use crate::{Callback, Error, Result};

const REASON: &str = "Brightness control is not implemented for this system yet";

pub(super) fn support() -> Support {
    Support::Unavailable(REASON.into())
}

/// Has no values, so none of its methods can be reached.
pub(super) enum Backend {}

impl Backend {
    pub(super) fn new(_on_change: Callback<f32>) -> Result<Self> {
        Err(Error::unavailable(REASON))
    }

    pub(super) fn level(&self) -> Result<f32> {
        match *self {}
    }

    pub(super) fn set_level(&self, _level: f32) -> Result<()> {
        match *self {}
    }

    pub(super) fn reports_changes(&self) -> bool {
        match *self {}
    }
}
