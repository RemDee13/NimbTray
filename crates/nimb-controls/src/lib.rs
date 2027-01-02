//! Volume, output device, brightness, battery, keep awake, an alarm and a short sound.
//!
//! Every module has a `support()` function and a handle. Creating a handle
//! subscribes to system events, dropping it removes the subscriptions, and
//! nothing is polled in between. Without a handle a module costs nothing. Only a Linux without a
//! server for its sound is asked again from time to time, until there is one.
//!
//! # Change callbacks
//!
//! - They run on a background thread, so send the value to your own thread and
//!   return quickly.
//! - They receive the new value. Do not call the handle that owns the callback:
//!   on Windows that returns [`Error::Reentrant`].
//! - They fire for changes made through the handle as well as by the system.
//! - A callback that is already running when its handle is dropped may finish
//!   after the drop. No new one starts.

// The library build still checks everything outside the tests.
#![cfg_attr(test, allow(clippy::unwrap_used))]

pub mod alarm;
pub mod alerts;
pub mod audio;
pub mod awake;
pub mod battery;
pub mod brightness;
pub mod display;
pub mod lid;
pub mod sound;
pub mod switches;

#[cfg(target_os = "linux")]
mod bus;
#[cfg(windows)]
mod com;
mod error;
#[cfg(target_os = "linux")]
mod logind;
#[cfg(any(target_os = "macos", windows, test))]
mod registry;
#[cfg(any(windows, test))]
mod worker;

pub use error::{Error, Result};

/// Receives a new value on a background thread.
type Callback<T> = Box<dyn Fn(T) + Send + Sync>;

/// Limits a level to 0.0..=1.0. A value that is not a number is an error.
fn unit(value: f32) -> Result<f32> {
    if value.is_nan() {
        return Err(Error::InvalidValue);
    }
    Ok(value.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Handles can be created on one thread and used on another, on every system.
    #[test]
    fn handles_are_thread_safe() {
        fn check<T: Send + Sync>() {}
        check::<audio::AudioControl>();
        check::<audio::SourceMonitor>();
        check::<audio::ProgramMixer>();
        check::<audio::Microphone>();
        check::<brightness::Brightness>();
        check::<battery::PowerMonitor>();
        check::<awake::KeepAwake>();
        check::<alarm::Alarm>();
    }

    #[test]
    fn levels_stay_in_range() {
        assert_eq!(unit(0.4), Ok(0.4));
        assert_eq!(unit(-3.0), Ok(0.0));
        assert_eq!(unit(f32::INFINITY), Ok(1.0));
        assert_eq!(unit(f32::NAN), Err(Error::InvalidValue));
    }
}
