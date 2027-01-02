//! Which program is in front on KDE under Wayland. Its window manager tells that only to scripts
//! that run inside of it, so a small one does nothing but pass it on.

use std::{
    env, fs,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Sender},
    },
    time::Duration,
};

use zbus::{Message, blocking::Connection};

use super::{linux_desk, linux_x11};

pub const SERVICE: &str = "org.kde.KWin";
const PATH: &str = "/Scripting";
const INTERFACE: &str = "org.kde.kwin.Scripting";
/// KWin knows the script by it, so that there is never a second one.
const NAME: &str = "nimbtray-front";
/// What the script calls here.
pub const TELLS: &str = "io.github.remdee13.nimbtray.Front";
/// KWin answers after it has read the script, and the script tells at once.
const FIRST: Duration = Duration::from_millis(300);
const NOBODY: u32 = 0;

/// Older versions have other names for the same. Numbers would arrive in one of several forms.
const SCRIPT: &str = r#"
function tell(window) {
    callDBus("@service", "/front", "@tells", "Front", String(window ? window.pid : 0));
}
(workspace.windowActivated || workspace.clientActivated).connect(tell);
tell(workspace.activeWindow || workspace.activeClient);
"#;

static FRONT: AtomicU32 = AtomicU32::new(NOBODY);
static WAITS: Mutex<Option<Sender<()>>> = Mutex::new(None);

/// Whether this is the desktop that has to be asked in this way.
pub fn is_there() -> bool {
    linux_x11::is_on_wayland() && linux_desk::is_desktop("KDE")
}

/// The process whose window the user looks at. While a window of this program has the keyboard, it
/// is the one before. The first question starts the script, and waits for it a little.
pub fn front_process() -> Option<u32> {
    static STARTED: Mutex<bool> = Mutex::new(false);

    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if !*started && let Some(connection) = linux_desk::session() {
        *started = true;
        let (told, is_told) = mpsc::channel();
        *WAITS.lock().unwrap_or_else(PoisonError::into_inner) = Some(told);
        match start(connection) {
            Ok(()) => _ = is_told.recv_timeout(FIRST),
            Err(error) => nimb_core::log_error!("KWin does not tell who is in front: {error}"),
        }
    }
    Some(FRONT.load(Ordering::Relaxed)).filter(|process| *process != NOBODY)
}

/// The window manager has started again, and the script has ended with the one before.
pub fn again() {
    if FRONT.swap(NOBODY, Ordering::Relaxed) != NOBODY
        && let Some(connection) = linux_desk::session()
        && let Err(error) = start(connection)
    {
        nimb_core::log_error!("KWin does not tell who is in front: {error}");
    }
}

fn start(connection: &Connection) -> zbus::Result<()> {
    let nobody = || zbus::Error::Failure("there is no place for the script".into());
    let own = connection.unique_name().ok_or_else(nobody)?;
    let script = SCRIPT.replace("@service", own.as_str()).replace("@tells", TELLS);
    let folder = env::var_os("XDG_RUNTIME_DIR").ok_or_else(nobody)?;
    let file = std::path::Path::new(&folder).join(format!("{NAME}-{}.js", std::process::id()));
    fs::write(&file, script).map_err(|error| zbus::Error::Failure(error.to_string()))?;
    let call = |method: &str, about: &[&str]| -> zbus::Result<Message> {
        let (service, interface) = (Some(SERVICE), Some(INTERFACE));
        match about {
            [] => connection.call_method(service, PATH, interface, method, &()),
            [one] => connection.call_method(service, PATH, interface, method, one),
            [one, two, ..] => connection.call_method(service, PATH, interface, method, &(one, two)),
        }
    };
    let text = file.to_string_lossy();
    // One from an earlier run tells somebody who has gone.
    let _ = call("unloadScript", &[NAME]);
    let done = call("loadScript", &[&text, NAME]).and_then(|answer| {
        let number: i32 = answer.body().deserialize()?;
        // Its place has another name in every version.
        let places = [format!("/Scripting/Script{number}"), format!("/{number}")];
        let run = |place: &String| {
            let interface = Some("org.kde.kwin.Script");
            connection.call_method(Some(SERVICE), place.as_str(), interface, "run", &())
        };
        run(&places[0]).or_else(|_| run(&places[1])).map(drop)
    });
    let _ = fs::remove_file(&file);
    done?;
    linux_desk::listen_once(&linux_desk::life_of(SERVICE))
}

/// The script has said something.
pub fn told(message: &Message) -> Option<()> {
    let process: String = message.body().deserialize().ok()?;
    let process: u32 = process.parse().ok()?;
    if process != std::process::id() {
        FRONT.store(process, Ordering::Relaxed);
    }
    if let Some(waits) = WAITS.lock().unwrap_or_else(PoisonError::into_inner).take() {
        // Nobody waits any more if it took too long.
        let _ = waits.send(());
    }
    Some(())
}
