//! Which applications run. The kernel tells a program without rights nothing when another one
//! starts or ends, so whoever wants to know has to look again and again.

use std::{
    collections::HashSet,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};

use slint::{Timer, TimerMode};

use super::{linux_apps, linux_kwin, linux_sway, linux_x11};

/// Nothing waits for it that is faster than the display or the computer going to sleep.
const LOOK_EVERY: Duration = Duration::from_secs(10);

pub const FOLLOWS_APPS: bool = true;

/// Calls back every ten seconds while it lives, whether something has changed or not.
pub struct AppWatch(#[allow(dead_code, reason = "stops when it is dropped")] Timer);

impl AppWatch {
    pub fn new(on_change: impl Fn() + 'static) -> Self {
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, LOOK_EVERY, on_change);
        Self(timer)
    }
}

/// The name of its entry without the ending, by which desktops know an application. A program
/// without an entry has only the name of its file.
pub fn bundle_id(app: &Path) -> Option<String> {
    let is_entry = app.extension().is_some_and(|ending| ending == "desktop");
    let name = if is_entry { app.file_stem() } else { app.file_name() };
    name?.to_str().map(str::to_owned)
}

/// Those of the applications that are open.
pub fn open_among(ids: &[String]) -> Vec<String> {
    if ids.is_empty() {
        return Vec::new();
    }
    let mut running = HashSet::new();
    for process in own_processes() {
        running.extend(unit_of(process));
        running.extend(names_of(process));
    }
    let is_open = |id: &&String| {
        running.contains(*id)
            || linux_apps::app_path(id)
                .and_then(|app| linux_apps::program_of(&app))
                .is_some_and(|program| running.contains(&program))
    };
    ids.iter().filter(is_open).cloned().collect()
}

/// Where the applications are that are open. On Wayland nobody tells which of them have windows.
pub fn running_programs() -> Vec<PathBuf> {
    let processes = if linux_x11::is_on_wayland() {
        own_processes()
    } else {
        linux_x11::processes_with_windows()
    };
    let apps: HashSet<_> = processes.into_iter().filter_map(app_of_process).collect();
    apps.into_iter().collect()
}

/// The process whose window the user looks at, if somebody tells.
pub fn front_process() -> Option<u32> {
    if linux_kwin::is_there() {
        return linux_kwin::front_process();
    }
    linux_sway::front_process().or_else(linux_x11::front_process)
}

/// Whether anybody does. GNOME under Wayland keeps it to itself.
pub fn knows_front() -> bool {
    !linux_x11::is_on_wayland() || linux_sway::is_there() || linux_kwin::is_there()
}

/// Where the application is that has the keyboard, if somebody tells.
pub fn front_app() -> Option<PathBuf> {
    front_process().and_then(app_of_process)
}

/// The application behind a sound, and whether it shows web pages. The names are those that the
/// program gives itself, the best one first. What a terminal has started is not the terminal.
pub fn app_of_sound(process: Option<u32>, names: &[&str]) -> Option<(PathBuf, bool)> {
    let named = |name: &str| {
        let name = name.rsplit('/').next().filter(|name| !name.is_empty())?;
        linux_apps::app_path(name).or_else(|| linux_apps::app_of(name))
    };
    let by_file =
        || process.and_then(|process| names_of(process).iter().find_map(|name| named(name)));
    let by_unit = || {
        let app = linux_apps::app_path(&unit_of(process?)?)?;
        (!linux_apps::has_kind(&app, "TerminalEmulator")).then_some(app)
    };
    let program = || fs::read_link(format!("/proc/{}/exe", process?)).ok();
    let app = names.iter().find_map(|name| named(name)).or_else(by_file).or_else(by_unit);
    let app = app.or_else(program)?;
    let browses = linux_apps::has_kind(&app, "WebBrowser");
    Some((app, browses))
}

fn app_of_process(process: u32) -> Option<PathBuf> {
    let by_name = || names_of(process).iter().find_map(|name| linux_apps::app_of(name));
    unit_of(process).and_then(|id| linux_apps::app_path(&id)).or_else(by_name)
}

fn own_processes() -> Vec<u32> {
    // SAFETY: a plain system call that cannot fail.
    let user = unsafe { libc::getuid() };
    let entries = fs::read_dir("/proc").into_iter().flatten().flatten();
    let own = entries.filter(|entry| entry.metadata().is_ok_and(|about| about.uid() == user));
    own.filter_map(|entry| entry.file_name().to_str()?.parse().ok()).collect()
}

/// The program, and the script if it is one that runs scripts.
fn names_of(process: u32) -> Vec<String> {
    let name = |path: &str| {
        let path = path.strip_suffix(" (deleted)").unwrap_or(path);
        Path::new(path).file_name()?.to_str().map(str::to_owned)
    };
    let program = fs::read_link(format!("/proc/{process}/exe"));
    let program = program.ok().and_then(|path| name(path.to_str()?));
    let words = fs::read(format!("/proc/{process}/cmdline")).unwrap_or_default();
    let words = words.split(|byte| *byte == 0).take(2).filter_map(|word| str::from_utf8(word).ok());
    // Anything else there is no program but a wish.
    let scripts = words.filter(|word| word.starts_with('/')).filter_map(name);
    program.into_iter().chain(scripts).collect()
}

/// Most desktops start each application as a unit of systemd with its name.
fn unit_of(process: u32) -> Option<String> {
    app_of_unit(fs::read_to_string(format!("/proc/{process}/cgroup")).ok()?.trim_end())
}

/// The form is `app-<desktop>-<application>-<number>.scope` or `app-<application>@<number>.service`,
/// where the desktop can be missing.
fn app_of_unit(group: &str) -> Option<String> {
    let unit = group.split('/').rev().find(|part| {
        part.starts_with("app-") && (part.ends_with(".scope") || part.ends_with(".service"))
    })?;
    let unit = unit.strip_prefix("app-")?;
    let name = if let Some(unit) = unit.strip_suffix(".scope") {
        unit.rsplit_once('-')?.0
    } else {
        let unit = unit.strip_suffix(".service")?;
        unit.split_once('@').map_or(unit, |(name, _)| name)
    };
    // A dash in the name itself is written in another way.
    let name = name.rsplit('-').next()?.replace(r"\x2d", "-");
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_have_the_names_of_applications() {
        let of = |unit: &str| app_of_unit(&format!("0::/user.slice/app.slice/{unit}"));
        let firefox = Some("firefox".to_owned());
        assert_eq!(of("app-gnome-firefox-2143.scope"), firefox);
        assert_eq!(of("app-firefox@0a1b2c.service"), firefox);
        assert_eq!(of("app-firefox-77ab.scope"), firefox);
        assert_eq!(of("app-firefox-77ab.scope/inner"), firefox);
        let chrome = of(r"app-gnome-google\x2dchrome-9.scope");
        assert_eq!(chrome.as_deref(), Some("google-chrome"));
        let player = of("app-flatpak-org.videolan.VLC-300.scope");
        assert_eq!(player.as_deref(), Some("org.videolan.VLC"));
        assert_eq!(of("session-3.scope"), None);
        assert_eq!(of("app-graphical.slice"), None);
    }

    #[test]
    fn an_entry_has_a_short_name() {
        let id = |path: &str| bundle_id(Path::new(path));
        let long = id("/usr/share/applications/org.gnome.Maps.desktop");
        assert_eq!(long.as_deref(), Some("org.gnome.Maps"));
        assert_eq!(id("/opt/tools/render.sh").as_deref(), Some("render.sh"));
    }

    #[test]
    fn this_test_runs() {
        let own = std::process::id();
        assert!(own_processes().contains(&own));
        assert!(!names_of(own).is_empty());
    }
}
