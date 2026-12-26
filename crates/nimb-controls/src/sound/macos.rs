//! An alert sound of the audio services. Another process of the system plays it, so no audio
//! thread stays in ours. It also flashes the screen if the user has asked for that.

use std::{ffi::c_void, ptr, sync::OnceLock};

use objc2_core_foundation::CFURL;

use crate::{Error, Result};

const FILE: &str = "/System/Library/Sounds/Glass.aiff";

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioServicesCreateSystemSoundID(file: &CFURL, id: *mut u32) -> i32;
    /// The second argument is an optional block for the end of the sound.
    fn AudioServicesPlayAlertSoundWithCompletion(id: u32, completion: *const c_void);
}

pub(super) fn play() -> Result<()> {
    // Loaded once, and small enough to stay.
    static SOUND: OnceLock<Result<u32>> = OnceLock::new();
    let id = SOUND.get_or_init(load).clone()?;
    // SAFETY: the sound was loaded and is never released. No block is allowed.
    unsafe { AudioServicesPlayAlertSoundWithCompletion(id, ptr::null()) };
    Ok(())
}

fn load() -> Result<u32> {
    let file = CFURL::from_file_path(FILE);
    let file = file.ok_or_else(|| Error::unavailable("The path of the sound is not valid"))?;
    let mut id = 0;
    // SAFETY: the address and `id` outlive the call.
    let code = unsafe { AudioServicesCreateSystemSoundID(&file, &mut id) };
    if code != 0 {
        return Err(Error::Os { call: "AudioServicesCreateSystemSoundID", code });
    }
    Ok(id)
}
