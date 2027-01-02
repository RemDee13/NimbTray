//! Applications, files and folders on Linux, where the desktops agreed on files and services for
//! them.

use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsStr,
    fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, OnceLock, PoisonError},
    thread,
};

use super::linux_desk;
use crate::{
    Program,
    desktop_entry::{self, Entry},
};

/// Folders in folders are rare, and a link can lead back.
const DEPTH: usize = 4;

/// Terminals and what comes before the command in them. The first ones start the terminal that the
/// user has chosen.
const TERMINALS: [(&str, &[&str]); 10] = [
    ("xdg-terminal-exec", &[]),
    ("x-terminal-emulator", &["-e"]),
    ("konsole", &["-e"]),
    ("ptyxis", &["--"]),
    ("gnome-terminal", &["--"]),
    ("xfce4-terminal", &["-x"]),
    ("kitty", &[]),
    ("foot", &[]),
    ("alacritty", &["-e"]),
    ("xterm", &["-e"]),
];

/// The language and the country of the user, such as `ru_RU.UTF-8`.
pub fn locale() -> Option<String> {
    let set = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set)
}

/// Where the files are that everybody can read. The own ones of the user come first and win.
pub fn data_folders() -> Vec<PathBuf> {
    let set = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
    let own = set("XDG_DATA_HOME").map(PathBuf::from);
    let own = own.or_else(|| Some(env::home_dir()?.join(".local/share")));
    let all = set("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut folders: Vec<PathBuf> = own.into_iter().chain(env::split_paths(&all)).collect();
    folders.retain(|folder| folder.is_absolute());
    folders
}

/// Where applications leave their files.
fn folders() -> Vec<PathBuf> {
    data_folders().into_iter().map(|folder| folder.join("applications")).collect()
}

/// Every application that the user can open. Call it on a thread of its own, because it reads
/// some hundred files.
pub fn programs() -> Vec<Program> {
    files()
        .into_iter()
        .filter_map(|path| {
            let entry = read(&path)?;
            let is_there = entry.needs.as_deref().is_none_or(|program| find(program).is_some());
            is_there.then_some(Program { path, name: entry.name })
        })
        .collect()
}

/// The files of all applications, each name once.
fn files() -> Vec<PathBuf> {
    let (mut known, mut files) = (HashSet::new(), Vec::new());
    for folder in folders() {
        collect(&folder, "", DEPTH, &mut known, &mut files);
    }
    files
}

/// The application that starts a program of this name. What is installed later is not known before
/// the next start of this one.
pub fn app_of(program: &str) -> Option<PathBuf> {
    static APPS: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();

    let apps = APPS.get_or_init(|| {
        let mut apps = HashMap::new();
        for file in files() {
            let program = read(&file)
                .and_then(|entry| desktop_entry::program(&entry.command).map(str::to_owned));
            if let Some(program) = program.filter(|program| !runs_others(program)) {
                apps.entry(program).or_insert(file);
            }
        }
        apps
    });
    apps.get(program).cloned()
}

/// Such a program is not the application, and many of them start with the same one.
fn runs_others(program: &str) -> bool {
    const ALL: [&str; 8] = ["electron", "java", "node", "perl", "python", "ruby", "bash", "sh"];
    let name = program.trim_end_matches(|letter: char| letter.is_ascii_digit() || letter == '.');
    ALL.contains(&name)
}

/// The name of the program that an application starts.
pub fn program_of(app: &Path) -> Option<String> {
    desktop_entry::program(&read(app)?.command).map(str::to_owned)
}

/// Whether a process is a terminal, where other keys paste.
pub fn is_terminal(process: u32) -> bool {
    /// Those whose window belongs to another program than the one that the user starts.
    const OTHERS: [&str; 3] = ["gnome-terminal-server", "wezterm-gui", "kgx"];

    let Ok(path) = fs::read_link(format!("/proc/{process}/exe")) else { return false };
    let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
    OTHERS.contains(&name) || app_of(name).is_some_and(|app| has_kind(&app, "TerminalEmulator"))
}

/// Whether the entry of an application says that it is one of these.
pub fn has_kind(app: &Path, wanted: &str) -> bool {
    let is_entry = app.extension().is_some_and(|ending| ending == "desktop");
    let text = is_entry.then(|| fs::read_to_string(app).ok()).flatten().unwrap_or_default();
    let kinds = text.lines().filter_map(|line| line.strip_prefix("Categories="));
    kinds.flat_map(|kinds| kinds.split(';')).any(|kind| kind == wanted)
}

/// Opens the page about the sound in the settings of the desktop, or the mixer that most of the
/// others use.
pub fn open_sound_settings() -> bool {
    const PAGES: [(&str, &str, &[&str]); 4] = [
        ("GNOME", "gnome-control-center", &["sound"]),
        ("KDE", "systemsettings", &["kcm_pulseaudio"]),
        ("X-Cinnamon", "cinnamon-settings", &["sound"]),
        ("MATE", "mate-volume-control", &[]),
    ];
    const MIXERS: [&str; 3] = ["pavucontrol", "pwvucontrol", "pavucontrol-qt"];

    let own = PAGES.iter().filter(|(desktop, ..)| linux_desk::is_desktop(desktop));
    let own = own.map(|(_, program, page)| (*program, *page));
    let mut all = own.chain(MIXERS.map(|mixer| (mixer, &[][..])));
    all.find(|(program, _)| find(program).is_some())
        .is_some_and(|(program, page)| run(Command::new(program).args(page)))
}

/// The application with this name, as others write it: that of its file without the ending.
pub fn app_path(id: &str) -> Option<PathBuf> {
    if id.contains('/') {
        return Some(PathBuf::from(id)).filter(|path| path.is_file());
    }
    let name = format!("{}.desktop", id.strip_suffix(".desktop").unwrap_or(id));
    folders().into_iter().map(|folder| folder.join(&name)).find(|path| path.is_file())
}

/// What an application is called in the language of the user.
pub fn app_name(app: &Path) -> Option<String> {
    let is_one = app.extension().is_some_and(|ending| ending == "desktop");
    is_one.then(|| read(app)).flatten().map(|entry| entry.name)
}

pub fn icon_name(app: &Path) -> Option<String> {
    read(app)?.icon
}

/// An entry hides another one of the same name that comes later, also if it is a hidden one.
fn collect(
    folder: &Path,
    before: &str,
    depth: usize,
    known: &mut HashSet<String>,
    files: &mut Vec<PathBuf>,
) {
    let Ok(inside) = fs::read_dir(folder) else { return };
    for path in inside.flatten().map(|entry| entry.path()) {
        let Some(name) = path.file_name().and_then(OsStr::to_str) else { continue };
        let id = format!("{before}{name}");
        if path.extension().is_some_and(|ending| ending == "desktop") {
            if known.insert(id) {
                files.push(path);
            }
        } else if depth > 0 && path.is_dir() {
            collect(&path, &format!("{id}-"), depth - 1, known, files);
        }
    }
}

fn read(path: &Path) -> Option<Entry> {
    let text = fs::read_to_string(path).ok()?;
    let languages = desktop_entry::languages(&locale().unwrap_or_default());
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let desktops: Vec<&str> = desktops.split(':').filter(|name| !name.is_empty()).collect();
    desktop_entry::read(&text, path, &languages, &desktops)
}

/// Where a program is that a command names.
pub fn find(program: &str) -> Option<PathBuf> {
    let runs = |path: &Path| {
        fs::metadata(path)
            .is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        return Some(PathBuf::from(program)).filter(|path| runs(path));
    }
    let places = env::var_os("PATH")?;
    env::split_paths(&places).map(|folder| folder.join(program)).find(|path| runs(path))
}

/// Opens a file, a folder or an address with what the user has chosen for it. An application is
/// started, but only one of those that are installed: a file from somewhere else that says it is
/// one could run anything.
pub fn open(what: &OsStr) -> bool {
    let path = Path::new(what);
    if is_installed(path, &folders()) {
        start(path)
    } else {
        run(Command::new("xdg-open").arg(what))
    }
}

fn is_installed(path: &Path, folders: &[PathBuf]) -> bool {
    // A way up leads out of the folder again.
    let goes_up = path.components().any(|part| part == Component::ParentDir);
    path.extension().is_some_and(|ending| ending == "desktop")
        && !goes_up
        && folders.iter().any(|folder| path.starts_with(folder))
}

fn start(file: &Path) -> bool {
    let Some(entry) = read(file) else { return false };
    let mut words = entry.command;
    if entry.in_terminal {
        let terminal = TERMINALS.iter().find(|(name, _)| find(name).is_some());
        let Some((name, before)) = terminal else { return false };
        let before = std::iter::once(name).chain(*before).map(|word| (*word).to_owned());
        words.splice(0..0, before);
    }
    let folder = entry.folder.filter(|folder| folder.is_dir()).or_else(env::home_dir);
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]);
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    run(&mut command)
}

/// Starts a program that lives on without this one. What has ended since the last time goes from
/// the list of the system, which keeps it until somebody asks.
fn run(command: &mut Command) -> bool {
    static STARTED: Mutex<Vec<Child>> = Mutex::new(Vec::new());

    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    started.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    match command.spawn() {
        Ok(child) => {
            started.push(child);
            true
        }
        Err(error) => {
            nimb_core::log_error!("cannot start a program: {error}");
            false
        }
    }
}

/// Opens the folder with this file chosen in it. Every file manager of a large desktop offers
/// this. Without one the folder opens, and nothing is chosen.
pub fn show_file(path: &Path) -> bool {
    let Ok(path) = std::path::absolute(path) else { return false };
    if !path.exists() {
        return false;
    }
    // The answer can take seconds, if the file manager has to start first.
    let work = move || {
        if let Err(error) = show(&path) {
            nimb_core::log_error!("no file manager shows a file: {error}");
            if let Some(folder) = path.parent() {
                open(folder.as_os_str());
            }
        }
    };
    thread::Builder::new().name("show a file".into()).spawn(work).is_ok()
}

fn show(path: &Path) -> zbus::Result<()> {
    let files = [address(path)];
    zbus::blocking::Connection::session()?.call_method(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        Some("org.freedesktop.FileManager1"),
        "ShowItems",
        &(&files[..], ""),
    )?;
    Ok(())
}

fn address(path: &Path) -> String {
    use std::{fmt::Write, os::unix::ffi::OsStrExt};

    let mut address = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                address.push(char::from(*byte));
            }
            // Writing into a text cannot fail.
            _ => _ = write!(address, "%{byte:02X}"),
        }
    }
    address
}

/// The system, the desktop and how it draws, for the log.
pub fn system_version() -> String {
    let text = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = desktop_entry::system_name(&text).unwrap_or("Linux").to_owned();
    let set = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let about = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"].into_iter().filter_map(set);
    std::iter::once(name).chain(about).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_path_becomes_an_address() {
        assert_eq!(address(Path::new("/home/me/a-b_c.txt")), "file:///home/me/a-b_c.txt");
        assert_eq!(address(Path::new("/tmp/мой файл#1")), {
            "file:///tmp/%D0%BC%D0%BE%D0%B9%20%D1%84%D0%B0%D0%B9%D0%BB%231"
        });
    }

    #[test]
    fn the_first_file_of_a_name_wins() {
        let folder = env::temp_dir().join(format!("nimbtray-apps-{}", std::process::id()));
        let (own, all) = (folder.join("own"), folder.join("all"));
        fs::create_dir_all(own.join("kde")).unwrap();
        fs::create_dir_all(&all).unwrap();
        for path in [own.join("a.desktop"), own.join("kde/b.desktop"), own.join("notes.txt")] {
            fs::write(path, "").unwrap();
        }
        for name in ["a.desktop", "kde-b.desktop", "c.desktop"] {
            fs::write(all.join(name), "").unwrap();
        }
        let (mut known, mut files) = (HashSet::new(), Vec::new());
        collect(&own, "", DEPTH, &mut known, &mut files);
        collect(&all, "", DEPTH, &mut known, &mut files);
        files.sort();
        let wanted = [all.join("c.desktop"), own.join("a.desktop"), own.join("kde/b.desktop")];
        assert_eq!(files, wanted);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_installed_applications_are_started() {
        let folders = [PathBuf::from("/usr/share/applications")];
        let is_one = |path: &str| is_installed(Path::new(path), &folders);
        assert!(is_one("/usr/share/applications/a.desktop"));
        assert!(is_one("/usr/share/applications/kde/a.desktop"));
        assert!(!is_one("/usr/share/applications/a.txt"));
        assert!(!is_one("/home/me/Downloads/a.desktop"));
        assert!(!is_one("/usr/share/applications/../../../tmp/a.desktop"));
    }

    #[test]
    fn programs_are_found_by_their_names() {
        assert!(find("sh").is_some());
        assert!(find("/bin/sh").is_some());
        assert_eq!(find("no-such-program-here"), None);
        assert_eq!(find("/etc/hostname"), None);
    }

    #[test]
    fn an_application_is_known_by_a_path_or_a_name() {
        assert_eq!(app_path("/etc/hostname"), Some("/etc/hostname".into()));
        assert_eq!(app_path("/etc"), None);
        assert_eq!(app_path("no-such-application-here"), None);
        assert_eq!(app_name(Path::new("/etc/hostname")), None);
    }
}
