//! Nothing on Linux keeps a computer awake on every desktop, because the desktops decide for
//! themselves when to sleep:
//!
//! - GNOME and its relatives ask only their own session. What it forbids it also tells logind.
//! - KDE asks logind. There "idle" means that the display stays on, and "sleep" that the computer
//!   does not fall asleep.
//! - Everywhere else a program of the user's choice asks logind for the sleep, and "sleep" is what
//!   it gets refused by.

use std::{
    env,
    os::fd::OwnedFd,
    sync::atomic::{AtomicBool, Ordering},
};

use nimb_core::support::Support;
use x11rb::{protocol::screensaver::ConnectionExt, rust_connection::RustConnection};
use zbus::blocking::Connection;

use super::Scope;
use crate::{
    Result,
    bus::{connect_session, is_there},
    logind,
};

const WHY: &str = "Keep awake is on";
/// Of the session of GNOME: no sleep, and no dark display.
const NO_SLEEP: u32 = 4;
const NO_IDLE: u32 = 8;

pub(super) fn support() -> Support {
    static KNOWN: AtomicBool = AtomicBool::new(false);

    if KNOWN.load(Ordering::Relaxed) || logind::is_there() {
        KNOWN.store(true, Ordering::Relaxed);
        return Support::Full;
    }
    Support::Unavailable("The service logind does not answer".into())
}

pub(super) struct Backend {
    _lock: Option<OwnedFd>,
    _session: Option<Request>,
    _display: Option<RustConnection>,
}

impl Backend {
    pub(super) fn new(scope: Scope) -> Result<Self> {
        let gnome = Request::to_gnome(scope);
        let lock = logind::inhibit(locks(scope, gnome.is_some()), WHY);
        let lock = match lock {
            // The session of GNOME does the same.
            Err(_) if gnome.is_some() => None,
            lock => Some(lock?),
        };
        let needs_more = scope == Scope::Display && gnome.is_none();
        Ok(Self {
            _lock: lock,
            _session: gnome.or_else(|| needs_more.then(Request::to_screen_saver)?),
            _display: needs_more.then(hold_display).flatten(),
        })
    }
}

/// What logind has to forbid.
fn locks(scope: Scope, gnome: bool) -> &'static str {
    match (scope, gnome) {
        // Its session forbids the sleep in a way that leaves the command of the user alone.
        (_, true) => "idle",
        (Scope::System, false) => "sleep",
        (Scope::Display, false) => "sleep:idle",
    }
}

/// Something that a service of the session forbids while the connection lives.
struct Request {
    connection: Connection,
    service: &'static str,
    path: &'static str,
    undo: &'static str,
    cookie: u32,
}

impl Request {
    fn to_gnome(scope: Scope) -> Option<Self> {
        let (service, path) = ("org.gnome.SessionManager", "/org/gnome/SessionManager");
        let connection = connect_session().ok().filter(|bus| is_there(bus, service))?;
        let what = match scope {
            Scope::System => NO_SLEEP,
            Scope::Display => NO_SLEEP | NO_IDLE,
        };
        let words = ("nimbtray", 0_u32, WHY, what);
        let answer = connection.call_method(Some(service), path, Some(service), "Inhibit", &words);
        let cookie = answer.ok()?.body().deserialize().ok()?;
        Some(Self { connection, service, path, undo: "Uninhibit", cookie })
    }

    /// What browsers ask while a video plays.
    fn to_screen_saver() -> Option<Self> {
        let (service, path) = ("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver");
        let connection = connect_session().ok().filter(|bus| is_there(bus, service))?;
        let words = ("NimbTray", WHY);
        let answer = connection.call_method(Some(service), path, Some(service), "Inhibit", &words);
        let cookie = answer.ok()?.body().deserialize().ok()?;
        Some(Self { connection, service, path, undo: "UnInhibit", cookie })
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let Self { connection, service, path, undo, cookie } = self;
        // Without an answer the end of the connection says the same.
        let _ = connection.call_method(Some(*service), *path, Some(*service), *undo, cookie);
    }
}

/// X11 turns the display off by itself, and stops that while the connection of the one who has
/// asked lives. Under Wayland this X11 has no say.
fn hold_display() -> Option<RustConnection> {
    if env::var_os("WAYLAND_DISPLAY").is_some() {
        return None;
    }
    let (connection, _) = x11rb::connect(None).ok()?;
    connection.screensaver_query_version(1, 1).ok()?.reply().ok()?;
    connection.screensaver_suspend(1).ok()?.check().ok()?;
    Some(connection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_display_may_turn_off_unless_it_has_to_stay_on() {
        assert_eq!(locks(Scope::System, false), "sleep", "idle would keep the display on in KDE");
        assert_eq!(locks(Scope::Display, false), "sleep:idle");
        assert_eq!(locks(Scope::System, true), "idle", "the command of the user still works");
    }
}
