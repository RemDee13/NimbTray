//! How a new version tells the old one that it runs.
//!
//! **Every later version has to write the same**, because the old version starts it and waits.

use std::{fs, io, path::Path};

use nimb_core::files;

/// The argument with which the old version starts the new one.
pub const ARGUMENT: &str = "--after-update";
const FILE: &str = "update-handover";
const STARTED: &str = "started";
const RUNNING: &str = "running";

/// The first thing that a new version does, so that the old one can stop it.
pub fn begin(folder: &Path) -> io::Result<()> {
    write(folder, STARTED)
}

/// The island is on the screen and the event loop runs. From now on there is no way back, and
/// only from now on may stored files get a new form that the old version cannot read.
pub fn confirm(folder: &Path) -> io::Result<()> {
    write(folder, RUNNING)
}

fn write(folder: &Path, state: &str) -> io::Result<()> {
    files::write_atomic(&folder.join(FILE), format!("{} {state}\n", std::process::id()).as_bytes())
}

/// The process of the new version, and whether it has confirmed that it runs.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub(crate) fn read(folder: &Path) -> Option<(i32, bool)> {
    let text = fs::read_to_string(folder.join(FILE)).ok()?;
    let (process, state) = text.trim().split_once(' ')?;
    let process = process.parse().ok().filter(|process| *process > 1)?;
    Some((process, state == RUNNING))
}

#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub(crate) fn clear(folder: &Path) -> io::Result<()> {
    files::remove_if_exists(&folder.join(FILE))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_old_version_understands_the_new_one() {
        let folder = std::env::temp_dir().join(format!("nimb-handover-{}", std::process::id()));
        files::create_private_dir(&folder).unwrap();
        let process = i32::try_from(std::process::id()).unwrap();
        assert_eq!(read(&folder), None);
        begin(&folder).unwrap();
        assert_eq!(read(&folder), Some((process, false)));
        confirm(&folder).unwrap();
        assert_eq!(read(&folder), Some((process, true)));
        for wrong in ["", "running", "0 running", "-1 running", "1 running", "x running"] {
            fs::write(folder.join(FILE), wrong).unwrap();
            assert_eq!(read(&folder), None, "{wrong}");
        }
        clear(&folder).unwrap();
        clear(&folder).unwrap();
        assert_eq!(read(&folder), None);
        fs::remove_dir_all(folder).unwrap();
    }
}
