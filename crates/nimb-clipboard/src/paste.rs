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

/// What was on the clipboard before [`lend`], if it could be kept.
pub struct Lent(Option<platform::Kept>);

/// Like [`put`], but only for a moment: [`Lent::give_back`] brings back what was there before.
///
/// Nothing is kept where reading the clipboard would make the system ask the user, or where that
/// takes too long.
pub fn lend(board: &Board, content: &Content) -> Result<Lent> {
    let kept = platform::keep(board);
    platform::write(board, content)?;
    Ok(Lent(kept.map(|kept| kept.replaced(board))))
}

impl Lent {
    /// Does nothing if something else was copied meanwhile. False if nothing was kept.
    pub fn give_back(self, board: &Board) -> Result<bool> {
        self.0.map_or(Ok(false), |kept| platform::bring_back(board, kept))
    }
}

/// Replaces the clipboard with the text alone. Files become one path per line.
pub fn put_plain(board: &Board, content: &Content) -> Result<()> {
    let text = content.plain_text().ok_or(Error::NoPlainText)?;
    platform::write(board, &Content::text(text))
}
