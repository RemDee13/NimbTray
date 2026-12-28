//! Looks for what the search window cannot know by itself.
//!
//! Everything here waits for an answer, so call it on a thread of its own.

mod base;
pub mod finder;
pub mod look;
#[cfg(target_os = "macos")]
mod macos;
pub mod names;
pub mod seen;
#[cfg(any(windows, test))]
mod sql;
pub mod text;
pub mod web;
#[cfg(windows)]
mod windows;
