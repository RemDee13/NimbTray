use nimb_core::support::Support;

use super::Source;
use crate::{Callback, Error, Result};

const REASON: &str = "Following the sound of applications is not implemented for this system yet";

pub(super) fn support() -> Support {
    Support::Unavailable(REASON.into())
}

pub(super) enum Backend {}

impl Backend {
    pub(super) fn new(_on_change: Callback<Vec<Source>>) -> Result<Self> {
        Err(Error::unavailable(REASON))
    }
}
