//! Clipboard history, notes and shelf storage.
//!
//! No interface and no paths of its own: the caller passes the data folder in. Nothing here
//! logs, and the `Debug` output of every type that holds user data shows only its kind and size.
//!
//! | Module | Resources while unused |
//! |---|---|
//! | [`history`] | none until [`history::HistoryStore`] is opened |
//! | [`watcher`] | none until [`watcher::Watcher`] is started, none after it is dropped |
//! | [`notes`], [`shelf`] | files only, no threads or timers |

#![cfg_attr(test, allow(clippy::unwrap_used))]
// Shared parts of the watcher have no user on systems without a clipboard implementation yet.
#![cfg_attr(not(any(target_os = "macos", target_os = "linux", windows)), allow(dead_code))]

mod content;
mod error;
pub mod history;
mod image;
pub mod notes;
pub mod paste;
mod platform;
pub mod privacy;
pub mod shelf;
#[cfg(test)]
mod testing;
pub mod watcher;

use nimb_core::files;

pub use content::{Board, Content, Kind, Rich, RichKind, SourceApp, Text};
pub use error::{Error, Result};
pub use image::from_premultiplied;
