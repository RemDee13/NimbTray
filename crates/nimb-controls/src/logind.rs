//! The service that puts the computer to sleep. Every desktop asks it in the end.

use std::os::fd::OwnedFd;

use crate::{
    Result,
    bus::{get, system, values},
};

pub(crate) const SERVICE: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

/// Forbids something until the answer is dropped, which also happens when the process ends.
/// `what` is a list with colons, see `systemd-inhibit`.
pub(crate) fn inhibit(what: &str, why: &str) -> Result<OwnedFd> {
    let words = (what, "NimbTray", why, "block");
    let answer = system()?.call_method(Some(SERVICE), PATH, Some(MANAGER), "Inhibit", &words)?;
    let lock: zbus::zvariant::OwnedFd = answer.body().deserialize()?;
    Ok(lock.into())
}

pub(crate) fn is_there() -> bool {
    system().and_then(|system| values(&system, SERVICE, PATH, MANAGER)).is_ok()
}

pub(crate) fn is_lid_closed() -> bool {
    let manager = system().and_then(|system| values(&system, SERVICE, PATH, MANAGER));
    manager.is_ok_and(|manager| get(&manager, "LidClosed").unwrap_or(false))
}

/// Puts the computer to sleep, unless somebody forbids it. Asks the user nothing.
pub(crate) fn sleep() -> Result<()> {
    system()?.call_method(Some(SERVICE), PATH, Some(MANAGER), "Suspend", &false)?;
    Ok(())
}
