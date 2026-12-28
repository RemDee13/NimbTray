use nimb_core::support::Support;

use super::{Change, DeviceId, Level, OutputDevice};
use crate::{Callback, Error, Result};

const REASON: &str = "Volume control is not implemented for this system yet";

pub(super) fn support() -> Support {
    Support::Unavailable(REASON.into())
}

pub(super) fn switch_support() -> Support {
    support()
}

/// Has no values, so none of its methods can be reached.
pub(super) enum Backend {}

impl Backend {
    pub(super) fn new(_on_change: Callback<Change>) -> Result<Self> {
        Err(Error::unavailable(REASON))
    }

    pub(super) fn inputs(on_change: Callback<Change>) -> Result<Self> {
        Self::new(on_change)
    }

    pub(super) fn level(&self) -> Result<Level> {
        match *self {}
    }

    pub(super) fn set_volume(&self, _volume: f32) -> Result<()> {
        match *self {}
    }

    pub(super) fn set_muted(&self, _muted: bool) -> Result<()> {
        match *self {}
    }

    pub(super) fn output(&self) -> Result<Option<OutputDevice>> {
        match *self {}
    }

    pub(super) fn outputs(&self) -> Result<Vec<OutputDevice>> {
        match *self {}
    }

    pub(super) fn set_output(&self, _id: &DeviceId) -> Result<()> {
        match *self {}
    }
}
