//! What a Linux desktop says about itself over D-Bus: whether it is dark, whether it shows icons of
//! programs, what its portal can do, and whether the screen is locked. And what other programs ask
//! this one to do.
//!
//! One thread for each of the two buses sleeps until something changes.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use zbus::{
    Message,
    blocking::{Connection, MessageIterator, connection::Builder},
    message::Type,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

use super::{
    linux_kde, linux_kwin,
    linux_portal::{self, SHORTCUTS},
    linux_x11::{self, CLASS},
};
use crate::{Event, icon_theme};

/// A service that hangs must not hang this program with it.
const PATIENCE: Duration = Duration::from_secs(2);
/// The first window waits this long for the colours, so that it does not change them at once.
const FIRST_LOOK: Duration = Duration::from_millis(200);

const BUS: &str = "org.freedesktop.DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Whoever has this name collects the icons of programs for the bar.
const ICONS: &str = "org.kde.StatusNotifierWatcher";

pub const PORTAL: &str = "org.freedesktop.portal.Desktop";
pub const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
pub const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
/// Presses keys for the user.
pub const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const SCHEME: &str = "color-scheme";

/// Under this name the program takes orders from its own command, in the way that is usual for
/// programs on a Linux desktop.
const OWN_PATH: &str = "/io/github/remdee13/nimbtray";
const APPLICATION: &str = "org.freedesktop.Application";
const ACT: &str = "ActivateAction";

const LOGIN: &str = "org.freedesktop.login1";
const SESSION: &str = "org.freedesktop.login1.Session";

/// Nobody has said it.
const UNKNOWN: u8 = 0;
const DARK: u8 = 1;
const LIGHT: u8 = 2;

static COLOURS: AtomicU8 = AtomicU8::new(UNKNOWN);
static SHOWS_ICONS: AtomicBool = AtomicBool::new(false);
static HAS_CHOOSER: AtomicBool = AtomicBool::new(false);
static HAS_SHORTCUTS: AtomicBool = AtomicBool::new(false);
static HAS_REMOTE: AtomicBool = AtomicBool::new(false);
static BUS_OF_SESSION: OnceLock<Connection> = OnceLock::new();
/// What this program listens to on that bus.
static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ICON_THEME: Mutex<Option<String>> = Mutex::new(None);
static LOCKED: AtomicBool = AtomicBool::new(false);

type OnAct = dyn Fn(&str);

thread_local! {
    static ON_ACT: RefCell<Option<Rc<OnAct>>> = const { RefCell::new(None) };
    static ON_ICONS: RefCell<Vec<Rc<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    static ON_LOCK: RefCell<Vec<Weak<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

/// Begins to follow the desktop. Everything below works only after this.
pub fn start() {
    static STARTED: AtomicBool = AtomicBool::new(false);

    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let (ready, is_ready) = mpsc::channel();
    let work = move || {
        if let Err(error) = follow_session(ready) {
            nimb_core::log_error!("cannot follow the desktop: {error}");
        }
    };
    if let Err(error) = thread::Builder::new().name("desktop".into()).spawn(work) {
        nimb_core::log_error!("cannot follow the desktop: {error}");
        return;
    }
    // Late is not wrong: the change is told then.
    let _ = is_ready.recv_timeout(FIRST_LOOK);
}

/// Whether the desktop wants dark windows. Not known to every desktop, see [`has_scheme`].
pub fn is_dark() -> bool {
    COLOURS.load(Ordering::Relaxed) == DARK
}

/// Whether the desktop says what it wants.
pub fn has_scheme() -> bool {
    COLOURS.load(Ordering::Relaxed) != UNKNOWN
}

/// Whether somebody shows the icons of programs.
pub fn shows_icons() -> bool {
    SHOWS_ICONS.load(Ordering::Relaxed)
}

/// Calls back when [`shows_icons`] has changed.
pub fn on_icons(callback: impl Fn() + 'static) {
    ON_ICONS.with_borrow_mut(|all| all.push(Rc::new(callback)));
}

/// Whether the portal has a window for choosing files.
pub fn has_chooser() -> bool {
    HAS_CHOOSER.load(Ordering::Relaxed)
}

/// Whether the portal gives out keys. Hyprland has the portal, but leaves it to the user to write
/// them down.
pub fn has_shortcuts() -> bool {
    HAS_SHORTCUTS.load(Ordering::Relaxed) && !is_desktop("Hyprland")
}

/// Whether the portal presses keys for the user.
pub fn has_remote() -> bool {
    HAS_REMOTE.load(Ordering::Relaxed)
}

/// The connection that everything here uses, if there is a bus.
pub fn session() -> Option<&'static Connection> {
    const LOOK: Duration = Duration::from_millis(5);

    start();
    let end = Instant::now() + FIRST_LOOK;
    while BUS_OF_SESSION.get().is_none() && Instant::now() < end {
        thread::sleep(LOOK);
    }
    BUS_OF_SESSION.get()
}

/// Hears such signals from now on. They come to [`told`].
pub fn listen_once(rule: &str) -> zbus::Result<()> {
    let Some(connection) = session() else { return Ok(()) };
    let mut heard = HEARD.lock().unwrap_or_else(PoisonError::into_inner);
    if !heard.iter().any(|known| known == rule) {
        listen(connection, rule)?;
        heard.push(rule.to_owned());
    }
    Ok(())
}

/// Calls back when the command of this program asks for something, see [`ask_running`].
pub fn on_act(callback: impl Fn(&str) + 'static) {
    ON_ACT.set(Some(Rc::new(callback)));
}

/// Asks the running program to do something. False if there is none.
pub fn ask_running(action: &str) -> bool {
    let ask = || -> zbus::Result<()> {
        let connection = Builder::session()?.method_timeout(PATIENCE).build()?;
        let about = (action, Vec::<Value<'_>>::new(), HashMap::<&str, Value<'_>>::new());
        connection.call_method(Some(CLASS), OWN_PATH, Some(APPLICATION), ACT, &about)?;
        Ok(())
    };
    ask().is_ok()
}

/// Whether the bar with the icons is dark also while the windows are light.
pub fn has_dark_bar() -> bool {
    /// Their bars take the colours of the windows.
    const SAME: [&str; 3] = ["KDE", "LXQt", "MATE"];

    is_dark() || !SAME.into_iter().any(is_desktop)
}

/// Whether this is the running desktop.
pub fn is_desktop(name: &str) -> bool {
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    desktops.split(':').any(|known| known.eq_ignore_ascii_case(name))
}

/// The icons that the user has chosen.
pub fn icon_theme() -> Option<String> {
    let home = std::env::home_dir();
    let read = |file: &str| std::fs::read_to_string(home.as_ref()?.join(".config").join(file)).ok();
    let value = |file: &str, group: &str, key: &str| {
        let name = icon_theme::value(&read(file)?, group, key)?.to_owned();
        Some(name).filter(|name| !name.is_empty())
    };
    if is_desktop("KDE") {
        let own = value("kdeglobals", "Icons", "Theme");
        return own.or_else(|| Some(if is_dark() { "breeze-dark" } else { "breeze" }.to_owned()));
    }
    let told = ICON_THEME.lock().unwrap_or_else(PoisonError::into_inner).clone();
    told.or_else(|| value("gtk-3.0/settings.ini", "Settings", "gtk-icon-theme-name"))
}

fn listen(connection: &Connection, rule: &str) -> zbus::Result<()> {
    connection.call_method(Some(BUS), "/", Some(BUS), "AddMatch", &rule)?;
    Ok(())
}

/// The rule for the start and the end of a service.
pub fn life_of(service: &str) -> String {
    format!("type='signal',sender='{BUS}',member='NameOwnerChanged',arg0='{service}'")
}

/// A value of the settings that the portal hands on. The old question puts it into another one.
fn setting(connection: &Connection, group: &str, key: &str) -> Option<OwnedValue> {
    let ask = |question: &str| {
        let about = (group, key);
        let answer =
            connection.call_method(Some(PORTAL), PORTAL_PATH, Some(SETTINGS), question, &about);
        answer.ok()?.body().deserialize::<OwnedValue>().ok()
    };
    ask("ReadOne").or_else(|| ask("Read"))
}

/// What is inside of values in values.
pub fn inner<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    if let Value::Value(inside) = value { inner(inside) } else { value }
}

fn colours(value: &Value<'_>) -> u8 {
    match inner(value) {
        Value::U32(1) => DARK,
        // Also where the user has no wish: then windows are light.
        Value::U32(_) => LIGHT,
        _ => UNKNOWN,
    }
}

fn follow_session(ready: Sender<()>) -> zbus::Result<()> {
    let connection = Builder::session()?.method_timeout(PATIENCE).build()?;
    // Before the rules, so that nothing is missed.
    let messages = MessageIterator::from(&connection);
    introduce(&connection);
    let _ = BUS_OF_SESSION.set(connection.clone());
    listen(
        &connection,
        &format!(
            "type='signal',interface='{SETTINGS}',member='SettingChanged',arg0='{APPEARANCE}'"
        ),
    )?;
    listen(&connection, &life_of(ICONS))?;
    listen(&connection, &life_of(PORTAL))?;
    let answer = connection.call_method(Some(BUS), "/", Some(BUS), "NameHasOwner", &ICONS)?;
    set_icons(answer.body().deserialize()?);
    if let Some(value) = setting(&connection, APPEARANCE, SCHEME) {
        set_colours(colours(&value));
    }
    // Nobody waits any more if it took too long.
    let _ = ready.send(());
    ask_portal(&connection);
    for message in messages {
        let message = message?;
        // A signal that says something else is none of ours.
        let _ = told(&connection, &message);
    }
    Ok(())
}

/// Tells the bus and the portal who this is. The portal listens to that only before the first
/// question, and only if there is a file about this program among the others of the desktop.
fn introduce(connection: &Connection) {
    /// Another one that runs already keeps the name.
    const DO_NOT_WAIT: u32 = 4;

    let _ = connection.call_method(Some(BUS), "/", Some(BUS), "RequestName", &(CLASS, DO_NOT_WAIT));
    let registry = Some("org.freedesktop.host.portal.Registry");
    let about = (CLASS, HashMap::<&str, Value<'_>>::new());
    // Older portals do not ask.
    let _ = connection.call_method(Some(PORTAL), PORTAL_PATH, registry, "Register", &about);
}

/// What nobody waits for at the start.
fn ask_portal(connection: &Connection) {
    let icons = setting(connection, "org.gnome.desktop.interface", "icon-theme");
    if let Some(Value::Str(name)) = icons.as_ref().map(|value| inner(value)) {
        let name = Some(name.to_string()).filter(|name| !name.is_empty());
        *ICON_THEME.lock().unwrap_or_else(PoisonError::into_inner) = name;
    }
    // Without somebody who shows the window the portal does not offer it at all.
    let has = |interface: &str| {
        let about = (interface, "version");
        connection.call_method(Some(PORTAL), PORTAL_PATH, Some(PROPERTIES), "Get", &about).is_ok()
    };
    HAS_CHOOSER.store(has(CHOOSER), Ordering::Relaxed);
    HAS_SHORTCUTS.store(has(SHORTCUTS), Ordering::Relaxed);
    HAS_REMOTE.store(has(REMOTE), Ordering::Relaxed);
    linux_portal::again();
}

fn told(connection: &Connection, message: &Message) -> Option<()> {
    match message.message_type() {
        Type::Signal => {}
        Type::MethodCall => return asked(connection, message),
        _ => return None,
    }
    let (header, body) = (message.header(), message.body());
    match header.member()?.as_str() {
        "SettingChanged" => {
            let (group, key, value) = body.deserialize::<(String, String, OwnedValue)>().ok()?;
            if group == APPEARANCE && key == SCHEME {
                set_colours(colours(&value));
            }
        }
        "NameOwnerChanged" => {
            let (name, _, owner) = body.deserialize::<(String, String, String)>().ok()?;
            if name == ICONS {
                set_icons(!owner.is_empty());
            } else if name == linux_kde::SERVICE && !owner.is_empty() {
                linux_kde::again();
            } else if name == linux_kwin::SERVICE && !owner.is_empty() {
                linux_kwin::again();
            } else if name == PORTAL && !owner.is_empty() {
                // At a login it may come later than this program, and it can start again.
                if let Some(value) = setting(connection, APPEARANCE, SCHEME) {
                    set_colours(colours(&value));
                }
                introduce(connection);
                ask_portal(connection);
            }
        }
        "globalShortcutPressed" => return linux_kde::told(message),
        what @ ("Activated" | "Deactivated") if header.interface()?.as_str() == SHORTCUTS => {
            return linux_portal::told(message, what == "Activated");
        }
        _ => {}
    }
    Some(())
}

/// Another program asks for something. Only the command of this one and the script inside the window
/// manager have a reason to.
fn asked(connection: &Connection, message: &Message) -> Option<()> {
    let (header, body) = (message.header(), message.body());
    if header.interface().is_some_and(|name| name.as_str() == linux_kwin::TELLS) {
        linux_kwin::told(message);
        return connection.reply(&header, &()).ok();
    }
    let is_known = header.interface().is_some_and(|name| name.as_str() == APPLICATION)
        && header.member().is_some_and(|name| name.as_str() == ACT);
    if !is_known {
        let error = "org.freedesktop.DBus.Error.UnknownMethod";
        return connection.reply_error(&header, error, &"there is no such thing").ok();
    }
    let (name, _, _): (String, Vec<OwnedValue>, HashMap<String, OwnedValue>) =
        body.deserialize().ok()?;
    connection.reply(&header, &()).ok()?;
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(callback) = ON_ACT.with_borrow(Clone::clone) {
            callback(&name);
        }
    });
    Some(())
}

fn set_colours(colours: u8) {
    if COLOURS.swap(colours, Ordering::Relaxed) != colours {
        // Fails only when the event loop has ended.
        let _ = slint::invoke_from_event_loop(|| linux_x11::tell_all(&Event::Appearance));
    }
}

fn set_icons(shown: bool) {
    if SHOWS_ICONS.swap(shown, Ordering::Relaxed) != shown {
        let _ = slint::invoke_from_event_loop(|| {
            // Cloned first, because a callback may add another one.
            for callback in ON_ICONS.with_borrow(Clone::clone) {
                callback();
            }
        });
    }
}

/// Whether the screen is locked, as far as the program that locks it tells the system. Those of
/// GNOME and KDE do. The first question begins to follow it.
pub fn is_locked() -> bool {
    static FOLLOWED: OnceLock<()> = OnceLock::new();

    FOLLOWED.get_or_init(|| {
        if let Err(error) = follow_lock() {
            nimb_core::log_error!("cannot follow the lock of the screen: {error}");
        }
    });
    LOCKED.load(Ordering::Relaxed)
}

fn follow_lock() -> zbus::Result<()> {
    let connection = Builder::system()?.method_timeout(PATIENCE).build()?;
    let messages = MessageIterator::from(&connection);
    // Signals have the real path, and not the short one for the own session.
    let (path, manager) = ("/org/freedesktop/login1", "org.freedesktop.login1.Manager");
    let answer = connection.call_method(Some(LOGIN), path, Some(manager), "GetSession", &"auto")?;
    let session: OwnedObjectPath = answer.body().deserialize()?;
    listen(
        &connection,
        &format!(
            "type='signal',sender='{LOGIN}',path='{}',interface='{PROPERTIES}',\
             member='PropertiesChanged'",
            session.as_str()
        ),
    )?;
    let ask = move |connection: &Connection| -> zbus::Result<bool> {
        let about = (SESSION, "LockedHint");
        let answer = connection.call_method(
            Some(LOGIN),
            session.as_str(),
            Some(PROPERTIES),
            "Get",
            &about,
        )?;
        let value: OwnedValue = answer.body().deserialize()?;
        Ok(matches!(*value, Value::Bool(true)))
    };
    LOCKED.store(ask(&connection)?, Ordering::Relaxed);
    let work = move || {
        for message in messages {
            let Ok(message) = message else { break };
            if message.message_type() != Type::Signal {
                continue;
            }
            let Ok(locked) = ask(&connection) else { continue };
            if LOCKED.swap(locked, Ordering::Relaxed) != locked {
                let _ = slint::invoke_from_event_loop(lock_changed);
            }
        }
    };
    thread::Builder::new().name("lock".into()).spawn(work).map_err(zbus::Error::from)?;
    Ok(())
}

fn lock_changed() {
    // Cloned first, because a callback may begin or end a watch.
    let all: Vec<_> = ON_LOCK.with_borrow_mut(|all| {
        all.retain(|callback| callback.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    });
    for callback in all {
        callback();
    }
}

/// Calls back while it lives.
pub struct LockWatch(#[allow(dead_code, reason = "stops when it is dropped")] Option<Rc<dyn Fn()>>);

impl LockWatch {
    /// Calls back when the screen is locked or unlocked.
    pub fn new(callback: impl Fn() + 'static) -> Self {
        // Otherwise nobody follows it.
        is_locked();
        let callback: Rc<dyn Fn()> = Rc::new(callback);
        ON_LOCK.with_borrow_mut(|all| all.push(Rc::downgrade(&callback)));
        Self(Some(callback))
    }

    /// Never calls back.
    pub fn never() -> Self {
        Self(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wish_of_the_user_is_found_in_values_of_values() {
        let value = |number: u32| Value::Value(Box::new(Value::U32(number)));
        assert_eq!(colours(&Value::U32(1)), DARK);
        assert_eq!(colours(&value(1)), DARK);
        assert_eq!(colours(&value(0)), LIGHT);
        assert_eq!(colours(&Value::U32(2)), LIGHT);
        assert_eq!(colours(&Value::from("dark")), UNKNOWN);
    }

    #[test]
    fn a_watch_ends_when_it_is_dropped() {
        let calls = Rc::new(std::cell::Cell::new(0));
        let add = |watch: &Rc<std::cell::Cell<i32>>| {
            let calls = watch.clone();
            let callback: Rc<dyn Fn()> = Rc::new(move || calls.set(calls.get() + 1));
            ON_LOCK.with_borrow_mut(|all| all.push(Rc::downgrade(&callback)));
            LockWatch(Some(callback))
        };
        let (one, two) = (add(&calls), add(&calls));
        lock_changed();
        assert_eq!(calls.get(), 2);
        drop(one);
        lock_changed();
        assert_eq!(calls.get(), 3);
        drop(two);
        lock_changed();
        assert_eq!(calls.get(), 3);
    }
}
