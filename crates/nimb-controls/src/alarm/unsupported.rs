use std::time::SystemTime;

use crate::{Error, Result};

pub(super) enum Backend {}

impl Backend {
    pub(super) fn new(_at: SystemTime, _ring: Box<dyn Fn() + Send + Sync>) -> Result<Self> {
        Err(Error::unavailable("Alarms are not implemented for this system yet"))
    }
}
