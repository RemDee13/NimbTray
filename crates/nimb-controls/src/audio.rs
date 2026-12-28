//! Master volume, mute, the default output device, who is playing, and the microphones.

use std::path::PathBuf;

use nimb_core::support::Support;

use crate::{Result, unit};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "audio/no_microphone.rs"]
mod microphone;
#[cfg(not(target_os = "macos"))]
#[path = "audio/no_sources.rs"]
mod sources;
#[cfg(not(any(target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos::{self as backend, microphone, sources};
#[cfg(not(any(target_os = "macos", windows)))]
use unsupported as backend;
#[cfg(windows)]
use windows::{self as backend, microphone};

/// Identifies a device across restarts, so it can be stored in settings.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeviceId(String);

impl DeviceId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDevice {
    pub id: DeviceId,
    /// The name the system shows to the user.
    pub name: String,
}

/// Volume and mute of the current output device. A field is `None` when the
/// device has no such control, which is common for HDMI and some USB devices.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Level {
    /// From 0.0 to 1.0, on the scale of the system's own slider.
    pub volume: Option<f32>,
    pub muted: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Volume or mute changed, or another device with another level became current.
    Level(Level),
    /// Another device became the output. `None` when there is no device left.
    Output(Option<OutputDevice>),
    /// A device appeared or disappeared.
    Outputs(Vec<OutputDevice>),
}

/// Volume and mute.
pub fn support() -> Support {
    backend::support()
}

/// Switching to another output device.
pub fn switch_support() -> Support {
    backend::switch_support()
}

/// Controls the current output device and follows the system when it changes.
pub struct AudioControl(backend::Backend);

impl AudioControl {
    /// See the crate documentation for the rules of `on_change`.
    pub fn new(on_change: impl Fn(Change) + Send + Sync + 'static) -> Result<Self> {
        backend::Backend::new(Box::new(on_change)).map(Self)
    }

    pub fn level(&self) -> Result<Level> {
        self.0.level()
    }

    /// Values outside 0.0..=1.0 are limited to that range.
    pub fn set_volume(&self, volume: f32) -> Result<()> {
        self.0.set_volume(unit(volume)?)
    }

    pub fn set_muted(&self, muted: bool) -> Result<()> {
        self.0.set_muted(muted)
    }

    /// `None` when the computer has no output device.
    pub fn output(&self) -> Result<Option<OutputDevice>> {
        self.0.output()
    }

    pub fn outputs(&self) -> Result<Vec<OutputDevice>> {
        self.0.outputs()
    }

    pub fn set_output(&self, id: &DeviceId) -> Result<()> {
        self.0.set_output(id)
    }
}

/// All microphones of the computer together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Microphones {
    /// At least one of them hears something.
    On,
    Off,
    /// All others are off, but this one has no switch, and a program listens to it. Also where
    /// there is no other one.
    OnlyLeft(String),
    /// There is none.
    Missing,
}

pub fn microphone_support() -> Support {
    microphone::support()
}

/// Turns the microphones off and on. They stay as they are when it is dropped.
pub struct Microphone(microphone::Backend);

impl Microphone {
    /// `on_change` comes only while they are off: another application has turned one on, or a new
    /// one was plugged in and is off by now. See the crate documentation for its rules.
    pub fn new(on_change: impl Fn(Microphones) + Send + Sync + 'static) -> Self {
        Self(microphone::Backend::new(Box::new(on_change)))
    }

    /// Takes over from another run of the program that has turned them off, see [`Self::kept`].
    pub fn resume(kept: &str, on_change: impl Fn(Microphones) + Send + Sync + 'static) -> Self {
        Self(microphone::Backend::resume(kept, Box::new(on_change)))
    }

    pub fn state(&self) -> Result<Microphones> {
        self.0.state()
    }

    /// One that cannot be changed does not keep the others from it, and is the error afterwards.
    pub fn turn(&self, on: bool) -> Result<Microphones> {
        self.0.turn(on)
    }

    /// What has to be known to turn them on again as they were, in one line.
    pub fn kept(&self) -> String {
        self.0.kept()
    }
}

/// The microphone that the system uses now.
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    /// The name the system shows to the user.
    pub name: String,
    /// How sensitive it is, from 0.0 to 1.0. `None` where that cannot be changed.
    pub level: Option<f32>,
}

/// `None` without a microphone, and where it is not implemented.
pub fn input() -> Option<Input> {
    #[cfg(target_os = "macos")]
    return microphone::input_now();
    #[cfg(not(target_os = "macos"))]
    None
}

/// Values outside 0.0..=1.0 are limited to that range.
pub fn set_input_level(level: f32) -> Result<()> {
    let level = unit(level)?;
    #[cfg(target_os = "macos")]
    return microphone::set_input_level(level);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = level;
        Err(crate::Error::unavailable("The microphone cannot be adjusted on this system yet"))
    }
}

/// An application that is playing sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The application itself, not the helper that plays for it.
    pub app: PathBuf,
    /// Identifier of the process that plays. It begins with that of the application. Can be empty.
    pub id: String,
}

/// Following the sound of other applications.
pub fn sources_support() -> Support {
    sources::support()
}

/// Tells which applications are playing sound, also those that never say what they play.
pub struct SourceMonitor(#[allow(dead_code)] sources::Backend);

impl SourceMonitor {
    /// The latest application is the last one. See the crate documentation for the rules of
    /// `on_change`.
    pub fn new(on_change: impl Fn(Vec<Source>) + Send + Sync + 'static) -> Result<Self> {
        sources::Backend::new(Box::new(on_change)).map(Self)
    }
}
