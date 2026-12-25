use nimb_core::support::Support;

use super::Scope;
use crate::{Error, Result};

const REASON: &str = "Keep awake is not implemented for this system yet";

pub(super) fn support() -> Support {
    Support::Unavailable(REASON.into())
}

pub(super) enum Backend {}

impl Backend {
    pub(super) fn new(_scope: Scope) -> Result<Self> {
        Err(Error::unavailable(REASON))
    }
}
