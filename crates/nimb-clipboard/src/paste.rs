//! Puts history entries back on the clipboard.
//!
//! What is written here carries a mark that makes [`crate::watcher`] skip it. Sending the paste
//! keystroke to another app is not part of this crate.
//!
//! On macOS both functions must be called on the main thread.

use crate::{Board, Content, Error, Result, platform};

/// Replaces the clipboard with the contents, formatting included.
pub fn put(board: &Board, content: &Content) -> Result<()> {
    platform::write(board, content)
}

/// Replaces the clipboard with the text alone. Files become one path per line.
pub fn put_plain(board: &Board, content: &Content) -> Result<()> {
    let text = content.plain_text().ok_or(Error::NoPlainText)?;
    platform::write(board, &Content::text(text))
}
