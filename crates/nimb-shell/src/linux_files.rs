//! The windows of a Linux desktop for choosing a file.
//!
//! The portal shows the one of the running desktop. Where nobody does that for it, two small
//! programs can, and many systems bring one of them along. The user may take a long time, so each
//! question gets a short-lived thread, and the answer comes back to the thread of the interface.

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};

use zbus::{
    Message,
    blocking::{Connection, MessageIterator},
    message::Type,
    zvariant::{OwnedValue, Value},
};

use super::{
    linux_apps,
    linux_desk::{self, CHOOSER, PORTAL, PORTAL_PATH},
    linux_x11,
};

/// The portal gives the same answer when somebody closes the window and when it has crashed. Nobody
/// closes a window so soon.
const AT_ONCE: Duration = Duration::from_secs(1);

type OnChosen = Box<dyn Fn(Vec<PathBuf>)>;

thread_local! {
    /// Whoever asked last. An earlier window that is still open answers to nobody.
    static ASKED: RefCell<(u64, Option<OnChosen>)> = const { RefCell::new((0, None)) };
}

/// What the window is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    File,
    Files,
    Folder,
    /// Of a new file with this name.
    Place(String),
}

/// A program that shows such a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Helper {
    Zenity,
    KDialog,
}

impl Helper {
    /// The one that looks like the rest of the desktop comes first.
    fn find() -> Option<Self> {
        let both = [Self::Zenity, Self::KDialog];
        let is_there = |helper: &Self| linux_apps::find(helper.name()).is_some();
        if linux_desk::is_desktop("KDE") {
            both.into_iter().rev().find(is_there)
        } else {
            both.into_iter().find(is_there)
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Zenity => "zenity",
            Self::KDialog => "kdialog",
        }
    }

    fn arguments(self, wish: &Wish, folder: &Path) -> Vec<OsString> {
        let inside = |name: &str| folder.join(name).into_os_string();
        match self {
            Self::Zenity => {
                let (kind, place): (&[&str], _) = match wish {
                    Wish::File => (&[], inside("")),
                    Wish::Files => (&["--multiple", "--separator=\n"], inside("")),
                    Wish::Folder => (&["--directory"], inside("")),
                    Wish::Place(name) => (&["--save"], inside(name)),
                };
                let mut all = vec!["--file-selection".into(), "--title=NimbTray".into()];
                all.extend(kind.iter().map(OsString::from));
                let mut start = OsString::from("--filename=");
                start.push(place);
                all.push(start);
                all
            }
            Self::KDialog => {
                let (kind, place, more): (_, _, &[&str]) = match wish {
                    Wish::File => ("--getopenfilename", inside(""), &[]),
                    Wish::Files => {
                        ("--getopenfilename", inside(""), &["--multiple", "--separate-output"])
                    }
                    Wish::Folder => ("--getexistingdirectory", inside(""), &[]),
                    Wish::Place(name) => ("--getsavefilename", inside(name), &[]),
                };
                let mut all = vec!["--title".into(), "NimbTray".into(), kind.into(), place];
                all.extend(more.iter().map(OsString::from));
                all
            }
        }
    }

    fn ask(self, wish: &Wish, folder: &Path) -> Vec<PathBuf> {
        let mut command = Command::new(self.name());
        command.args(self.arguments(wish, folder)).stdin(Stdio::null()).stderr(Stdio::null());
        match command.output() {
            Ok(answer) if answer.status.success() => lines(&answer.stdout),
            // The user has closed the window.
            Ok(_) => Vec::new(),
            Err(error) => {
                nimb_core::log_error!("cannot open the window for files: {error}");
                Vec::new()
            }
        }
    }
}

fn lines(answer: &[u8]) -> Vec<PathBuf> {
    let lines = answer.split(|byte| *byte == b'\n').filter(|line| line.starts_with(b"/"));
    lines.map(|line| PathBuf::from(OsStr::from_bytes(line))).collect()
}

/// Whether anybody can show such a window here.
pub fn is_there() -> bool {
    linux_desk::has_chooser() || Helper::find().is_some()
}

/// Opens the window in this folder, or where the user was last. Without a choice nobody is called.
pub fn ask(wish: Wish, folder: &Path, on_chosen: impl Fn(Vec<PathBuf>) + 'static) {
    let number = ASKED.with_borrow_mut(|(number, asked)| {
        *number += 1;
        *asked = Some(Box::new(on_chosen));
        *number
    });
    let folder = Some(folder.to_owned()).filter(|folder| folder.is_dir());
    let above = linux_x11::own_front().map(|window| format!("x11:{window:x}")).unwrap_or_default();
    let work = move || {
        let chosen = choose(&wish, folder.as_deref(), &above);
        // Fails only when the event loop has ended.
        let _ = slint::invoke_from_event_loop(move || {
            let on_chosen =
                ASKED.with_borrow_mut(
                    |(latest, asked)| {
                        if *latest == number { asked.take() } else { None }
                    },
                );
            if let Some(on_chosen) = on_chosen.filter(|_| !chosen.is_empty()) {
                on_chosen(chosen);
            }
        });
    };
    if let Err(error) = thread::Builder::new().name("files".into()).spawn(work) {
        nimb_core::log_error!("cannot open the window for files: {error}");
    }
}

fn choose(wish: &Wish, folder: Option<&Path>, above: &str) -> Vec<PathBuf> {
    if linux_desk::has_chooser() {
        match ask_portal(wish, folder, above) {
            Ok(chosen) => return chosen,
            Err(error) => nimb_core::log_error!("the desktop does not let choose a file: {error}"),
        }
    }
    let home = std::env::home_dir().unwrap_or_else(|| "/".into());
    Helper::find().map(|helper| helper.ask(wish, folder.unwrap_or(&home))).unwrap_or_default()
}

fn ask_portal(wish: &Wish, folder: Option<&Path>, above: &str) -> zbus::Result<Vec<PathBuf>> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);

    let connection = Connection::session()?;
    let messages = MessageIterator::from(&connection);
    let token = format!("nimbtray{}", NUMBER.fetch_add(1, Ordering::Relaxed));
    let own = connection.unique_name().map(|name| name.as_str()).unwrap_or_default();
    let own = own.trim_start_matches(':').replace('.', "_");
    // The answer comes there, and its path is known before the question.
    let path = format!("{PORTAL_PATH}/request/{own}/{token}");
    let answers = format!(
        "type='signal',interface='org.freedesktop.portal.Request',member='Response',path='{path}'"
    );
    for rule in [answers, linux_desk::life_of(PORTAL)] {
        let bus = "org.freedesktop.DBus";
        connection.call_method(Some(bus), "/", Some(bus), "AddMatch", &rule)?;
    }
    let mut options: HashMap<&str, Value<'_>> = HashMap::from([("handle_token", token.into())]);
    if let Some(folder) = folder {
        // Paths are bytes with a zero at the end here.
        let bytes: Vec<u8> = folder.as_os_str().as_bytes().iter().copied().chain([0]).collect();
        options.insert("current_folder", bytes.into());
    }
    let question = match wish {
        Wish::File => "OpenFile",
        Wish::Files => {
            options.insert("multiple", true.into());
            "OpenFile"
        }
        Wish::Folder => {
            options.insert("directory", true.into());
            "OpenFile"
        }
        Wish::Place(name) => {
            options.insert("current_name", name.as_str().into());
            "SaveFile"
        }
    };
    let about = (above, "NimbTray", options);
    let asked = Instant::now();
    connection.call_method(Some(PORTAL), PORTAL_PATH, Some(CHOOSER), question, &about)?;
    for message in messages {
        let message = message?;
        if message.message_type() == Type::Signal
            && let Some(answer) = answer_in(&message, asked.elapsed() < AT_ONCE)
        {
            return answer;
        }
    }
    Err(zbus::Error::Failure("the connection has ended".into()))
}

fn answer_in(message: &Message, at_once: bool) -> Option<zbus::Result<Vec<PathBuf>>> {
    /// Neither a choice nor the button "Cancel".
    const ENDED: u32 = 2;

    let (header, body) = (message.header(), message.body());
    match header.member()?.as_str() {
        "Response" => {
            let (how, results): (u32, HashMap<String, OwnedValue>) = match body.deserialize() {
                Ok(answer) => answer,
                Err(error) => return Some(Err(error)),
            };
            if how == ENDED && at_once {
                return Some(Err(zbus::Error::Failure("its window has ended at once".into())));
            }
            // Without a choice there are no addresses.
            let Some(Value::Array(addresses)) = results.get("uris").map(|value| &**value) else {
                return Some(Ok(Vec::new()));
            };
            let paths = addresses.iter().filter_map(|address| match address {
                Value::Str(address) => path_of(address),
                _ => None,
            });
            Some(Ok(paths.collect()))
        }
        "NameOwnerChanged" => {
            let (_, _, owner): (String, String, String) = body.deserialize().ok()?;
            owner.is_empty().then(|| Err(zbus::Error::Failure("the portal has ended".into())))
        }
        _ => None,
    }
}

/// The path in an address such as `file:///home/me/a%20b.txt`.
fn path_of(address: &str) -> Option<PathBuf> {
    let rest = address.strip_prefix("file://")?;
    // The name of this computer may be in between.
    let bytes = &rest.as_bytes()[rest.find('/')?..];
    let mut path = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(byte) = bytes.get(at) {
        let hex = bytes.get(at + 1..at + 3).filter(|_| *byte == b'%');
        let hex = hex.and_then(|hex| u8::from_str_radix(str::from_utf8(hex).ok()?, 16).ok());
        path.push(hex.unwrap_or(*byte));
        at += if hex.is_some() { 3 } else { 1 };
    }
    Some(OsString::from_vec(path).into())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_address_becomes_a_path() {
        let path = |address: &str| path_of(address);
        assert_eq!(path("file:///home/me/a%20b.txt"), Some("/home/me/a b.txt".into()));
        assert_eq!(path("file://host/tmp/%D0%BC%D0%B9"), Some("/tmp/мй".into()));
        assert_eq!(path("file:///tmp/100%"), Some("/tmp/100%".into()));
        assert_eq!(path("https://example.org/a"), None);
        assert_eq!(path("file://host"), None);
    }

    #[test]
    fn a_window_that_ends_at_once_was_not_closed_by_the_user() {
        let answer = |how: u32, addresses: Vec<&'static str>| {
            let results = HashMap::from([("uris", Value::from(addresses))]);
            let path = "/org/freedesktop/portal/desktop/request/1_2/nimbtray0";
            let message = Message::signal(path, "org.freedesktop.portal.Request", "Response");
            message.unwrap().build(&(how, results)).unwrap()
        };
        let chosen = answer(0, vec!["file:///a"]);
        assert_eq!(answer_in(&chosen, true).unwrap().unwrap(), [PathBuf::from("/a")]);
        assert!(answer_in(&answer(2, vec![]), true).unwrap().is_err());
        for (how, at_once) in [(2, false), (1, true), (1, false)] {
            let nothing = answer_in(&answer(how, vec![]), at_once).unwrap().unwrap();
            assert!(nothing.is_empty(), "{how} {at_once}");
        }
    }

    #[test]
    fn helpers_are_asked_in_their_own_way() {
        let folder = Path::new("/home/me");
        let asked = |helper: Helper, wish: Wish| {
            let all = helper.arguments(&wish, folder);
            all.iter().map(|one| one.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
        };
        let (zenity, kdialog) = (Helper::Zenity, Helper::KDialog);
        let place = Wish::Place("Notes.txt".into());
        assert_eq!(
            asked(zenity, Wish::File),
            "--file-selection --title=NimbTray --filename=/home/me/"
        );
        assert_eq!(
            asked(zenity, place.clone()),
            "--file-selection --title=NimbTray --save --filename=/home/me/Notes.txt"
        );
        assert_eq!(
            asked(kdialog, Wish::Folder),
            "--title NimbTray --getexistingdirectory /home/me/"
        );
        assert_eq!(asked(kdialog, place), "--title NimbTray --getsavefilename /home/me/Notes.txt");
    }

    #[test]
    fn only_paths_are_taken_from_a_helper() {
        assert_eq!(lines(b"/a b\n/c\n"), [PathBuf::from("/a b"), PathBuf::from("/c")]);
        assert_eq!(lines(b"Gtk-Message: something\n"), Vec::<PathBuf>::new());
        assert_eq!(lines(b""), Vec::<PathBuf>::new());
    }
}
