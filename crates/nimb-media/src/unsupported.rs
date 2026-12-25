//! Systems without an implementation yet.

use nimb_core::support::Support;

use crate::{Command, MediaError, MediaState};

const REASON: &str = "Media control is not available on this system yet";

pub fn support() -> Support {
    Support::Unavailable(REASON.into())
}

pub struct Service;

impl Service {
    pub fn start(_: impl Fn(Option<MediaState>) + Send + 'static) -> Result<Self, MediaError> {
        Err(MediaError::Unavailable(REASON.into()))
    }

    pub fn send(&self, _: Command) -> Result<(), MediaError> {
        Err(MediaError::Unavailable(REASON.into()))
    }

    pub fn support(&self) -> Support {
        support()
    }
}
