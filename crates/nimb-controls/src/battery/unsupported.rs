use nimb_core::support::Support;

use super::Status;
use crate::{Callback, Error, Result};

const REASON: &str = "Battery status is not implemented for this system yet";

pub(super) fn support() -> Support {
    Support::Unavailable(REASON.into())
}

pub(super) fn status() -> Result<Status> {
    Err(Error::unavailable(REASON))
}

pub(super) enum Backend {}

impl Backend {
    pub(super) fn new(_on_change: Callback<Status>) -> Result<Self> {
        Err(Error::unavailable(REASON))
    }
}
