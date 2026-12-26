//! The `Run` key of the user. Task Manager shows it and keeps its own switch beside it.

use std::{env, ffi::c_void, io, os::windows::ffi::OsStrExt};

use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::{
            HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
            RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
        },
    },
    core::{PCWSTR, w},
};

use super::AtLogin;

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const TASK_MANAGER: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
/// The installer removes the value of this name, see `packaging/windows/nimbtray.iss`.
const NAME: PCWSTR = w!("NimbTray");
/// Longer than any path that Windows starts from this key.
const LONGEST: usize = 1024;

pub fn is_available() -> bool {
    command().is_some()
}

/// This program in quotes, as it stands in the registry with its final zero.
fn command() -> Option<Vec<u16>> {
    let program = env::current_exe().ok()?;
    let quote = u16::from(b'"');
    let mut command = vec![quote];
    command.extend(program.as_os_str().encode_wide());
    command.extend([quote, 0]);
    (command.len() <= LONGEST).then_some(command)
}

pub fn state() -> AtLogin {
    // Another copy may have been there before. Then this one does not start.
    let started = read(RUN, RRF_RT_REG_SZ).is_some_and(|bytes| {
        let words = bytes.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair));
        command().is_some_and(|command| words.eq(command))
    });
    // The first byte is odd when the user has switched it off there.
    let refused = || {
        read(TASK_MANAGER, RRF_RT_REG_BINARY)
            .and_then(|bytes| bytes.first().copied())
            .is_some_and(|first| first & 1 == 1)
    };
    if started && !refused() { AtLogin::On } else { AtLogin::Off }
}

pub fn set(on: bool) -> io::Result<()> {
    if on {
        let command = command().ok_or(io::ErrorKind::InvalidFilename)?;
        let size = u32::try_from(size_of_val(command.as_slice())).map_err(io::Error::other)?;
        // SAFETY: the pointer and the size belong to `command`, which outlives the call.
        check(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                size,
            )
        })?;
        // The user has just switched it on, so an older refusal does not count any more.
        delete(TASK_MANAGER)
    } else {
        delete(RUN)
    }
}

/// Task Manager needs no visit: the switch here undoes a refusal there.
pub fn open_list() {}

fn read(key: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let mut bytes = vec![0; LONGEST * 2];
    let mut size = u32::try_from(bytes.len()).ok()?;
    let data = bytes.as_mut_ptr().cast::<c_void>();
    // SAFETY: `size` is the length of the buffer, and the system writes no more than that.
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, NAME, kind, None, Some(data), Some(&mut size))
    };
    bytes.truncate(size as usize);
    (result == ERROR_SUCCESS).then_some(bytes)
}

fn delete(key: PCWSTR) -> io::Result<()> {
    // SAFETY: only constant strings are passed.
    let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME) };
    if result == ERROR_FILE_NOT_FOUND { Ok(()) } else { check(result) }
}

fn check(result: WIN32_ERROR) -> io::Result<()> {
    result.ok().map_err(io::Error::other)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Changes the registry of the user who runs it, so it is meant for a build server.
    #[test]
    #[ignore = "writes to the registry"]
    fn the_switch_reaches_the_registry_and_back() {
        assert_eq!(state(), AtLogin::Off);
        set(true).unwrap();
        assert_eq!(state(), AtLogin::On);
        let refused = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        // SAFETY: the pointer and the size belong to `refused`.
        let result = unsafe {
            let kind = windows::Win32::System::Registry::REG_BINARY.0;
            let data = Some(refused.as_ptr().cast());
            RegSetKeyValueW(HKEY_CURRENT_USER, TASK_MANAGER, NAME, kind, data, 12)
        };
        check(result).unwrap();
        assert_eq!(state(), AtLogin::Off);
        set(true).unwrap();
        assert_eq!(state(), AtLogin::On);
        set(false).unwrap();
        assert_eq!(state(), AtLogin::Off);
        set(false).unwrap();
    }
}
