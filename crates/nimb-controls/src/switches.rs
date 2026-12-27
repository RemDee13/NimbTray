//! Functions of the system that are switched with one press: the light under the keys, the dark look,
//! Night Shift, the lock, a picture of the screen and the Focus modes.
//!
//! The first three have no open interface on macOS. They come from private frameworks that are
//! loaded on first use, and one that is missing is not offered to the user. For the others the
//! keys of the system are pressed, which is not the work of this crate.

#[cfg(target_os = "macos")]
mod macos;

/// One of these functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Function {
    KeysLight,
    Dark,
    NightShift,
    Lock,
    Screenshot,
    Focus,
}

impl Function {
    pub const ALL: [Self; 6] =
        [Self::KeysLight, Self::Dark, Self::NightShift, Self::Lock, Self::Screenshot, Self::Focus];
}

/// Whoever carries them out.
pub trait Switches {
    /// Whether it works on this computer. What does not has no button.
    fn has(&self, function: Function) -> bool;
    /// `None` for what is done once and has no state.
    fn is_on(&self, function: Function) -> Option<bool>;
    /// Turns it on or off, or does it once. Returns whether it was done.
    fn press(&self, function: Function) -> bool;
    /// From 0.0 to 1.0, for the light and for Night Shift.
    fn level(&self, _function: Function) -> Option<f32> {
        None
    }
    fn set_level(&self, _function: Function, _level: f32) -> bool {
        false
    }
    /// Whether the system chooses the level by itself. `None` where it cannot.
    fn is_automatic(&self, _function: Function) -> Option<bool> {
        None
    }
    fn set_automatic(&self, _function: Function, _on: bool) -> bool {
        false
    }
}

/// What macOS keeps to itself. Belongs to the main thread.
pub struct System;

#[cfg(not(target_os = "macos"))]
impl Switches for System {
    fn has(&self, _function: Function) -> bool {
        false
    }

    fn is_on(&self, _function: Function) -> Option<bool> {
        None
    }

    fn press(&self, _function: Function) -> bool {
        false
    }
}
