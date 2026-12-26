//! The sound that the user's sound scheme has for information.

use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_SYSTEM};
use windows_core::w;

use crate::{Error, Result};

pub(super) fn play() -> Result<()> {
    let flags = SND_ALIAS | SND_ASYNC | SND_SYSTEM;
    // SAFETY: the name is static, and a name from the scheme needs no module.
    let played = unsafe { PlaySoundW(w!("SystemAsterisk"), None, flags) };
    if played.as_bool() { Ok(()) } else { Err(Error::unavailable("The sound was not played")) }
}
