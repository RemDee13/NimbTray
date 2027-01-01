//! logind leaves a closed lid alone while somebody asks for it, without an administrator and
//! without a process of its own: what was asked for ends together with the app.
//!
//! KDE decides about the lid itself and only then asks logind for the sleep. There the request
//! that [`crate::awake`] holds makes it stay awake.

use std::{fs, io, os::fd::OwnedFd, path::Path, thread, time::Duration};

use crate::{bus::connect_session, logind};

const KDE: &str = "org.kde.Solid.PowerManagement";
const KDE_LID: &str = "org.kde.Solid.PowerManagement.Actions.HandleButtonEvents";
const KDE_LID_PATH: &str = "/org/kde/Solid/PowerManagement/Actions/HandleButtonEvents";
/// What KDE calls the sleep among the things that a closed lid can do.
const KDE_SLEEP: i32 = 1;
/// The other request ends at the same moment.
const AFTER_ALL: Duration = Duration::from_millis(500);

/// A closed lid does nothing while this lives.
pub struct Hold(OwnedFd);

impl Hold {
    /// Nobody is asked and no process starts, so neither `_program` nor `_folder` is needed.
    pub fn new(
        _program: &Path,
        _folder: &Path,
        told: impl FnOnce(bool) + Send + 'static,
    ) -> io::Result<Self> {
        let lock = logind::inhibit("handle-lid-switch", "Keep awake is on");
        let lock = lock.map_err(io::Error::other)?;
        told(true);
        Ok(Self(lock))
    }

    /// From now on a closed lid counts again, also one that is closed already. logind looks by
    /// itself. KDE looks only when the lid moves, and a computer in a bag would get hot.
    pub fn end(self) {
        drop(self.0);
        let look = || {
            thread::sleep(AFTER_ALL);
            if logind::is_lid_closed() && kde_wants_sleep() {
                // Somebody else may forbid it, and then that one is right.
                let _ = logind::sleep();
            }
        };
        // Without the thread the lid has to be opened and closed once more.
        let _ = thread::Builder::new().name("lid".into()).spawn(look);
    }

    pub fn leave(self) {}
}

fn kde_wants_sleep() -> bool {
    let Ok(session) = connect_session() else { return false };
    let ask = |what| session.call_method(Some(KDE), KDE_LID_PATH, Some(KDE_LID), what, &());
    // With another display it does nothing.
    let counts = ask("triggersLidAction").and_then(|answer| answer.body().deserialize::<bool>());
    let action = ask("lidAction").and_then(|answer| answer.body().deserialize::<i32>());
    counts.unwrap_or(false) && action.is_ok_and(|action| action == KDE_SLEEP)
}

/// Whether there is a lid, and somebody who can be asked to leave it alone.
pub fn is_portable() -> bool {
    has_lid(Path::new("/sys/class/input")) && logind::is_there()
}

/// The kernel lists what each input device has, and the lid is the first one of the switches.
fn has_lid(folder: &Path) -> bool {
    let Ok(devices) = fs::read_dir(folder) else { return false };
    let switches = devices.flatten().map(|device| device.path().join("capabilities/sw"));
    switches.filter_map(|file| fs::read_to_string(file).ok()).any(|switches| {
        let last = switches.split_whitespace().next_back();
        last.and_then(|word| u64::from_str_radix(word, 16).ok()).is_some_and(|word| word & 1 == 1)
    })
}

pub fn is_left_over(_folder: &Path) -> bool {
    false
}

/// Nothing was given, so there is nothing to take back.
pub fn is_allowed() -> bool {
    false
}

pub fn permission_script() -> String {
    String::new()
}

pub fn removal_script(_held: bool) -> String {
    String::new()
}

pub fn keep(_folder: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lid_is_a_switch_of_the_kernel() {
        let folder = std::env::temp_dir().join(format!("nimbtray-lid-{}", std::process::id()));
        let device = |name: &str, switches: &str| {
            let inside = folder.join(name).join("capabilities");
            fs::create_dir_all(&inside).unwrap();
            fs::write(inside.join("sw"), switches).unwrap();
        };
        assert!(!has_lid(&folder));
        device("input0", "0\n");
        // A jack for headphones.
        device("input1", "4\n");
        assert!(!has_lid(&folder));
        device("input2", "20 1\n");
        assert!(has_lid(&folder));
        fs::remove_dir_all(&folder).unwrap();
    }
}
