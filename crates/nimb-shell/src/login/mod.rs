//! Starting NimbTray when the user signs in. The system keeps the answer, and the user can change
//! it there as well, so NimbTray never stores a copy of it.

use std::io;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod imp;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod imp;
#[cfg(windows)]
#[path = "windows.rs"]
mod imp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtLogin {
    Off,
    On,
    /// NimbTray is on the list, but the user has switched it off in the system settings.
    Blocked,
}

/// Whether this copy is in a place where the system can find it again.
pub fn can_start_at_login() -> bool {
    imp::is_available()
}

pub fn at_login() -> AtLogin {
    imp::state()
}

pub fn start_at_login(on: bool) -> io::Result<()> {
    imp::set(on)
}

/// Names this program in the entry again, if the one that is named there has gone.
#[cfg(target_os = "linux")]
pub fn mend_login() -> io::Result<()> {
    imp::mend()
}

/// Opens the list of the system, for `AtLogin::Blocked`.
pub fn open_login_items() {
    imp::open_list();
}
