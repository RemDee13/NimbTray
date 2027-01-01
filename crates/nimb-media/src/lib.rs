//! Now playing information and transport controls.
//!
//! [`MediaService::start`] subscribes to the system and calls back on every change. Nothing is
//! polled: between events all threads sleep. Dropping the service releases everything it holds.

// Systems without an implementation do not use the shared logic yet.
#![cfg_attr(not(any(target_os = "linux", target_os = "macos", windows)), allow(dead_code))]

#[cfg(target_os = "linux")]
mod mpris;
mod publish;
mod state;
#[cfg(any(windows, test))]
mod timeline;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
#[path = "unsupported.rs"]
mod platform;

use std::time::Duration;
use std::{fmt, io};

use nimb_core::support::Support;

pub use state::{Artwork, MediaState};

/// A transport command for the application that is playing now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    PlayPause,
    Next,
    Previous,
    /// Jump to a position counted from the start of the track.
    Seek(Duration),
}

#[derive(Debug)]
pub enum MediaError {
    /// This system cannot provide media control. The text is a short English explanation.
    Unavailable(String),
    /// There is no player to receive the command.
    NothingPlaying,
    Io(io::Error),
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(reason) => f.write_str(reason),
            Self::NothingPlaying => f.write_str("Nothing is playing"),
            Self::Io(error) => write!(f, "Media control failed: {error}"),
        }
    }
}

impl std::error::Error for MediaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for MediaError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Checks the requirements without starting anything.
pub fn support() -> Support {
    platform::support()
}

/// A live subscription to the system's media session.
pub struct MediaService {
    platform: platform::Service,
}

impl MediaService {
    /// Subscribes and returns at once. `on_change` runs on a background thread, first with the
    /// current state and then after every change. `None` means that nothing is playing.
    pub fn start(
        on_change: impl Fn(Option<MediaState>) + Send + 'static,
    ) -> Result<Self, MediaError> {
        Ok(Self { platform: platform::Service::start(on_change)? })
    }

    /// Hands the command to the system. The result shows up as a state change, if the player
    /// supports the command.
    pub fn send(&self, command: Command) -> Result<(), MediaError> {
        self.platform.send(command)
    }

    /// What works right now. It can change while the service runs, so check it again after
    /// `on_change` reports `None`.
    pub fn support(&self) -> Support {
        self.platform.support()
    }
}
