//! Puts processes together into the programs that the user knows.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use super::{Id, Process};

/// Services of the system. The user can do nothing about them, and must not.
const SYSTEM: [&str; 5] = ["/System/", "/usr/libexec/", "/usr/sbin/", "/sbin/", "/Library/Apple/"];
/// But these are programs like all others.
const PROGRAMS: [&str; 4] = [
    "/System/Applications/",
    "/System/Cryptexes/App/",
    "/usr/libexec/gnome-terminal",
    "/usr/libexec/webkit",
];
/// On Linux the system lies between the programs, so its parts are known by name. Without them
/// nobody would see or hear anything, or a window would hang.
const DESKTOP: [&str; 56] = [
    "Hyprland",
    "Xorg",
    "Xwayland",
    "at-spi2-registryd",
    "cinnamon",
    "cinnamon-session-binary",
    "cosmic-comp",
    "cosmic-panel",
    "cosmic-session",
    "dbus-broker",
    "dbus-broker-launch",
    "dbus-daemon",
    "dconf-service",
    "fcitx5",
    "gnome-keyring-daemon",
    "gnome-session-binary",
    "gnome-session-service",
    "gnome-shell",
    "gvfsd",
    "i3",
    "i3bar",
    "i3lock",
    "ibus-daemon",
    "kded5",
    "kded6",
    "ksmserver",
    "kwin_wayland",
    "kwin_wayland_wrapper",
    "kwin_x11",
    "labwc",
    "lxqt-panel",
    "lxqt-session",
    "marco",
    "mate-panel",
    "mate-session",
    "muffin",
    "mutter",
    "niri",
    "openbox",
    "picom",
    "pipewire",
    "pipewire-pulse",
    "plasmashell",
    "polkitd",
    "pulseaudio",
    "river",
    "startplasma-wayland",
    "startplasma-x11",
    "sway",
    "swaybar",
    "swaylock",
    "systemd",
    "wireplumber",
    "xfce4-panel",
    "xfce4-session",
    "xfwm4",
];
/// They only start others.
const SHELLS: [&str; 16] = [
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "cmd",
    "powershell",
    "pwsh",
    "conhost",
    "script",
    "time",
    "timeout",
    "lockf",
    "caffeinate",
    "bwrap",
    "flatpak",
];
pub const CLAUDE_CODE: &str = "Claude Code";

/// What the user knows as one program, and what belongs to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Program {
    /// Stays the same after a restart: the folder of an application, or the name of a tool.
    /// Empty for the services of the system.
    pub key: String,
    pub name: String,
    pub application: Option<PathBuf>,
    pub members: Vec<Id>,
    /// Those of them that a pause would break.
    pub in_terminal: Vec<Id>,
    /// Those that are in the background and did not choose it.
    pub eased: Vec<Id>,
    /// Of the whole processor, from 0 to 1.
    pub share: f32,
    /// Bytes.
    pub memory: u64,
    /// How many times it was started, besides what it started itself.
    pub times: usize,
    /// The program that has started it, if it is always the same one.
    pub from: String,
    /// All of it works in the background by its own choice.
    pub modest: bool,
    /// NimbTray itself.
    pub own: bool,
    /// Only for Claude Code, where each of them belongs to another piece of work.
    pub sessions: Vec<Session>,
}

/// One start of a program, with everything that belongs to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Session {
    pub id: Id,
    pub share: f32,
    pub memory: u64,
}

impl Program {
    pub fn is_system(&self) -> bool {
        self.key.is_empty()
    }

    /// The user may have written the name, or the path that the file chooser gives.
    pub fn is_called(&self, name: &str) -> bool {
        !self.is_system() && (self.key == name || self.name.eq_ignore_ascii_case(name))
    }
}

/// One line for each program, without an order. `own` is the number of this process.
pub fn programs(processes: &[Process], shares: &HashMap<Id, f32>, own: u32) -> Vec<Program> {
    let mut groups = Groups {
        by_number: processes.iter().map(|process| (process.id.number, process)).collect(),
        known: HashMap::new(),
        own,
    };
    let mut programs: Vec<Program> = Vec::new();
    let mut places: HashMap<Group, usize> = HashMap::new();
    let mut origins: HashMap<usize, HashSet<Group>> = HashMap::new();
    for process in processes {
        let group = groups.of(process, 0);
        let place = *places.entry(group.clone()).or_insert_with(|| {
            programs.push(Program { modest: true, ..group.program() });
            programs.len() - 1
        });
        let program = &mut programs[place];
        program.members.push(process.id);
        if process.terminal {
            program.in_terminal.push(process.id);
        }
        if process.eased {
            program.eased.push(process.id);
        }
        program.share += shares.get(&process.id).copied().unwrap_or_default();
        program.memory += process.memory;
        program.modest &= process.modest;
        program.own |= process.id.number == own;
        if group == Group::Tool(CLAUDE_CODE.into()) {
            let first = groups.first(process);
            let share = shares.get(&process.id).copied().unwrap_or_default();
            match program.sessions.iter_mut().find(|session| session.id == first) {
                Some(session) => {
                    session.share += share;
                    session.memory += process.memory;
                }
                None => program.sessions.push(Session { id: first, share, memory: process.memory }),
            }
        }
        let origin = groups.origin(process);
        if origin.as_ref() != Some(&group) {
            program.times += 1;
            if let Some(origin) = origin {
                origins.entry(place).or_default().insert(origin);
            }
        }
    }
    for (place, origins) in origins {
        let mut origins = origins.into_iter();
        if let (Some(origin), None) = (origins.next(), origins.next()) {
            programs[place].from = origin.program().name;
        }
    }
    programs
}

/// A session and everything that it has started, parents first. Without it a build would go on
/// with nobody to wait for it. An application that was started from there belongs to the user.
pub fn session_tree(processes: &[Process], session: Id, own: u32) -> Vec<Id> {
    let mut groups = Groups {
        by_number: processes.iter().map(|process| (process.id.number, process)).collect(),
        known: HashMap::new(),
        own,
    };
    let mut tree = Vec::new();
    if processes.iter().any(|process| process.id == session) {
        tree.push(session);
    }
    let mut next = 0;
    while let Some(parent) = tree.get(next).copied() {
        next += 1;
        for process in processes {
            // The parent of an older one is somebody else, who had the same number.
            let is_child = process.parent == parent.number
                && process.id.started >= parent.started
                && process.id.number != own
                && !tree.contains(&process.id);
            if is_child && !matches!(groups.of(process, 0), Group::Application(_)) {
                tree.push(process.id);
            }
        }
    }
    tree
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Group {
    System,
    Application(PathBuf),
    Tool(String),
}

impl Group {
    fn program(&self) -> Program {
        match self {
            Self::System => Program::default(),
            Self::Application(folder) => Program {
                key: folder.to_string_lossy().into_owned(),
                name: stem(folder),
                application: Some(folder.clone()),
                ..Program::default()
            },
            Self::Tool(name) => {
                Program { key: name.clone(), name: name.clone(), ..Program::default() }
            }
        }
    }
}

struct Groups<'a> {
    by_number: HashMap<u32, &'a Process>,
    known: HashMap<Id, Group>,
    own: u32,
}

impl Groups<'_> {
    fn of(&mut self, process: &Process, depth: u32) -> Group {
        if let Some(group) = self.known.get(&process.id) {
            return group.clone();
        }
        let group = self.find(process, depth);
        self.known.insert(process.id, group.clone());
        group
    }

    fn find(&mut self, process: &Process, depth: u32) -> Group {
        let path = &*process.path;
        if is_claude_code(path) {
            return Group::Tool(CLAUDE_CODE.into());
        }
        if is_system(path) {
            return Group::System;
        }
        let own = || Group::Tool(stem(path));
        let parent = self.by_number.get(&process.parent).copied();
        // A circle cannot happen, but it would be the end of the program.
        let parent = parent.filter(|parent| parent.id != process.id && depth < 64);
        let above = parent.map(|parent| (parent, self.of(parent, depth + 1)));
        let only_starts = is_shell(path);
        // The user has opened it with NimbTray, where nothing else leads a group.
        let is_opened = |parent: &Process| parent.id.number == self.own && process.leads;
        match (above, application(path)) {
            (Some((parent, Group::Tool(_))), None) if is_opened(parent) => own(),
            // A compiler inside of an application is a tool when somebody uses it as one.
            (Some((parent, Group::Tool(name))), _)
                if only_starts || !is_shell(&parent.path) && belongs(&parent.path, path) =>
            {
                Group::Tool(name)
            }
            (Some((parent, _)), Some(_)) if is_shell(&parent.path) => own(),
            (_, Some(folder)) => Group::Application(folder),
            // The shell is nobody's work, what it starts is.
            (Some((_, group @ Group::Application(_))), None) if only_starts => group,
            _ => own(),
        }
    }

    /// The one that has started all of its group above it.
    fn first(&mut self, process: &Process) -> Id {
        let group = self.of(process, 0);
        let mut first = process.id;
        let mut number = process.parent;
        for _ in 0..64 {
            let Some(parent) = self.by_number.get(&number).copied() else { break };
            if parent.id == first || self.of(parent, 0) != group {
                break;
            }
            (first, number) = (parent.id, parent.parent);
        }
        first
    }

    /// The program that has started this one, past the shells in between.
    fn origin(&mut self, process: &Process) -> Option<Group> {
        let mut parent = self.by_number.get(&process.parent).copied()?;
        for _ in 0..64 {
            if !is_shell(&parent.path) {
                return Some(self.of(parent, 0)).filter(|group| *group != Group::System);
            }
            parent = self.by_number.get(&parent.parent).copied()?;
        }
        None
    }
}

/// On Windows one program starts others that have nothing to do with it, such as a game. There
/// only what lies in the same folder belongs together.
fn belongs(parent: &Path, child: &Path) -> bool {
    let (parent, child) = (parent.to_string_lossy(), child.to_string_lossy());
    let Some((folder, _)) = parent.rsplit_once('\\') else { return true };
    child.strip_prefix(folder).is_some_and(|rest| rest.starts_with('\\'))
}

pub(super) fn is_system(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if text.get(1..11).is_some_and(|rest| rest.eq_ignore_ascii_case(":\\windows\\")) {
        return !is_shell(path);
    }
    let within = |folders: &[&str]| folders.iter().any(|folder| text.starts_with(folder));
    within(&SYSTEM) && !within(&PROGRAMS) || cfg!(target_os = "linux") && is_desktop(path)
}

/// Somebody can have a program of his own with one of the names, but not where programs are
/// installed.
fn is_desktop(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let within = |folders: &[&str]| folders.iter().any(|folder| text.starts_with(folder));
    let name = stem(path);
    // NixOS puts a program around each of them.
    let name =
        name.strip_prefix('.').and_then(|name| name.strip_suffix("-wrapped")).unwrap_or(&name);
    let is_known = DESKTOP.contains(&name) || name.starts_with("xdg-desktop-portal");
    within(&["/usr/lib/systemd/"])
        || is_known && within(&["/usr/", "/bin/", "/nix/store/"]) && !within(&["/usr/local/"])
}

/// The outermost one. Helpers have applications of their own deep inside of it.
fn application(path: &Path) -> Option<PathBuf> {
    let folders = path.ancestors().filter(|folder| folder.extension() == Some("app".as_ref()));
    folders.last().map(Path::to_owned)
}

/// The desktop application has a capital letter, and the tool that it brings has a folder of its
/// own. Installed alone, the file has the number of its version for a name.
fn is_claude_code(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if text.contains("/claude/versions/") {
        return true;
    }
    let is_tool = text.contains("claude-code") || text.contains(".local");
    stem(path) == "claude" && (is_tool || application(path).is_none() && !text.contains('\\'))
}

fn is_shell(path: &Path) -> bool {
    let name = stem(path);
    SHELLS.iter().any(|shell| name.eq_ignore_ascii_case(shell))
}

/// The name of the file. Only the ends that mean a program are left out: `python3.13` is a name.
fn stem(path: &Path) -> String {
    let text = path.to_string_lossy();
    let name = text.rsplit(['/', '\\']).next().unwrap_or_default();
    let cut = name.len().saturating_sub(4);
    let has_end = |end: &str| name.get(cut..).is_some_and(|last| last.eq_ignore_ascii_case(end));
    let name = if cut > 0 && (has_end(".app") || has_end(".exe")) { &name[..cut] } else { name };
    name.to_owned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{super::tests::process, *};

    fn find<'a>(programs: &'a [Program], name: &str) -> &'a Program {
        programs.iter().find(|program| program.name == name).unwrap()
    }

    fn numbers(program: &Program) -> Vec<u32> {
        program.members.iter().map(|id| id.number).collect()
    }

    #[test]
    fn the_desktop_of_linux_is_not_a_program() {
        for path in [
            "/usr/bin/gnome-shell",
            "/usr/bin/kwin_wayland",
            "/usr/lib/xorg/Xorg",
            "/usr/lib/systemd/systemd",
            "/usr/lib/systemd/systemd-executor",
            "/usr/libexec/xdg-desktop-portal-gtk",
            "/usr/lib/x86_64-linux-gnu/libexec/xdg-desktop-portal-kde",
            "/nix/store/abc-gnome-shell-49.2/bin/.gnome-shell-wrapped",
        ] {
            assert!(is_desktop(Path::new(path)), "{path}");
        }
        assert!(is_system(Path::new("/usr/libexec/gsd-power")));
        for path in [
            "/usr/bin/gnome-calculator",
            "/usr/lib/firefox/firefox",
            "/usr/libexec/gnome-terminal-server",
            "/usr/libexec/webkit2gtk-4.1/WebKitWebProcess",
            "/usr/local/bin/sway",
            "/home/me/bin/river",
            "/opt/google/chrome/chrome",
        ] {
            assert!(!is_desktop(Path::new(path)) && !is_system(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn what_was_opened_with_nimbtray_is_not_a_part_of_it() {
        let opened = process(11, 10, "/usr/lib/firefox/firefox");
        let all = [
            process(10, 1, "/opt/nimbtray/nimbtray"),
            Process { leads: true, ..opened.clone() },
            process(12, 11, "/usr/lib/firefox/firefox"),
            process(13, 10, "/opt/nimbtray/helper"),
        ];
        let programs = programs(&all, &HashMap::new(), 10);
        assert_eq!(numbers(find(&programs, "firefox")), [11, 12]);
        assert_eq!(numbers(find(&programs, "nimbtray")), [10, 13]);
        assert!(!find(&programs, "firefox").own);
    }

    #[test]
    fn a_tool_is_not_called_by_its_version_or_its_starter() {
        let all = [
            process(10, 1, "/Users/me/.local/share/claude/versions/2.1.358"),
            process(11, 10, "/bin/zsh"),
            process(12, 11, "/usr/bin/lockf"),
            process(13, 12, "/Users/me/.cargo/bin/cargo"),
        ];
        let programs = programs(&all, &HashMap::new(), 0);
        assert_eq!(numbers(find(&programs, CLAUDE_CODE)), [10, 11, 12]);
        let cargo = find(&programs, "cargo");
        assert_eq!((numbers(cargo), &*cargo.from), (vec![13], CLAUDE_CODE));
    }

    #[test]
    fn a_build_is_not_hidden_in_the_program_that_has_started_it() {
        let claude = "/Applications/Claude.app/Contents";
        let code = "/Users/me/Library/Application Support/Claude/claude-code/2/claude.app/Contents/MacOS/claude";
        let clang = "/Applications/Xcode.app/Contents/Developer/usr/bin/clang";
        let all = [
            process(10, 1, &format!("{claude}/MacOS/Claude")),
            process(11, 10, &format!("{claude}/Frameworks/Claude Helper.app/Contents/MacOS/H")),
            process(12, 10, &format!("{claude}/Helpers/disclaimer")),
            process(13, 12, code),
            process(14, 12, code),
            // Its servers.
            process(15, 13, "/opt/homebrew/bin/uv"),
            process(16, 15, "/Users/me/python/bin/python3.13"),
            // Its work.
            process(17, 13, "/bin/zsh"),
            process(18, 17, "/Users/me/.cargo/bin/cargo"),
            process(19, 18, "/Users/me/.rustup/bin/rustc"),
            process(20, 19, clang),
            process(21, 17, clang),
            process(30, 1, "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder"),
            process(31, 1, "/usr/libexec/something"),
            process(32, 1, "/System/Applications/Music.app/Contents/MacOS/Music"),
        ];
        let shares = HashMap::from([(all[8].id, 0.1), (all[9].id, 0.3)]);
        let programs = programs(&all, &shares, 32);
        assert_eq!(numbers(find(&programs, "Claude")), [10, 11, 12]);
        let sessions = find(&programs, CLAUDE_CODE);
        assert_eq!(numbers(sessions), [13, 14, 15, 16, 17]);
        assert_eq!((sessions.times, &*sessions.from), (2, "Claude"));
        let first: Vec<_> = sessions.sessions.iter().map(|session| session.id.number).collect();
        assert_eq!(first, [13, 14]);
        let memory: Vec<_> = sessions.sessions.iter().map(|session| session.memory >> 20).collect();
        assert_eq!(memory, [4, 1]);
        let tree = |session: usize, own| {
            let tree = session_tree(&all, all[session].id, own);
            tree.iter().map(|id| id.number).collect::<Vec<_>>()
        };
        assert_eq!(tree(3, 0), [13, 15, 17, 16, 18, 21, 19, 20], "with its build");
        assert_eq!(tree(3, 18), [13, 15, 17, 16, 21], "but never this program");
        assert_eq!(tree(4, 0), [14]);
        assert!(session_tree(&all, Id { number: 13, started: 99 }, 0).is_empty(), "it has ended");
        let cargo = find(&programs, "cargo");
        assert_eq!(numbers(cargo), [18, 19, 20]);
        assert_eq!((cargo.times, &*cargo.from, cargo.share), (1, CLAUDE_CODE, 0.4));
        assert!(cargo.sessions.is_empty());
        assert_eq!(cargo.memory, 3 << 20);
        assert_eq!(find(&programs, "clang").from, CLAUDE_CODE, "used by hand");
        let system = programs.iter().find(|program| program.is_system()).unwrap();
        assert_eq!(numbers(system), [30, 31]);
        let music = find(&programs, "Music");
        assert!(music.own && music.from.is_empty() && !cargo.own);
        assert_eq!(music.key, "/System/Applications/Music.app");
        assert!(music.is_called("music") && music.is_called("/System/Applications/Music.app"));
        assert!(!system.is_called(""));
    }

    #[test]
    fn two_beginnings_have_no_name() {
        let all = [
            process(10, 1, "/Applications/One.app/Contents/MacOS/One"),
            process(11, 1, "/Applications/Two.app/Contents/MacOS/Two"),
            process(12, 10, "/bin/sh"),
            process(13, 12, "/usr/local/bin/make"),
            process(14, 11, "/usr/local/bin/make"),
        ];
        let programs = programs(&all, &HashMap::new(), 0);
        let make = find(&programs, "make");
        assert_eq!((make.times, &*make.from), (2, ""));
        assert_eq!(numbers(find(&programs, "One")), [10, 12], "the shell is nobody's work");
    }

    #[test]
    fn a_game_does_not_belong_to_the_shop() {
        let all = [
            process(10, 1, r"C:\Windows\explorer.exe"),
            process(11, 10, r"C:\Program Files\Shop\Shop.exe"),
            process(12, 11, r"C:\Program Files\Shop\bin\helper.exe"),
            process(13, 11, r"D:\Games\Chess\Chess.exe"),
            process(14, 1, r"C:\WINDOWS\System32\svchost.exe"),
            process(15, 11, r"C:\Windows\System32\cmd.exe"),
        ];
        let programs = programs(&all, &HashMap::new(), 0);
        assert_eq!(numbers(find(&programs, "Shop")), [11, 12, 15]);
        assert_eq!(find(&programs, "Chess").from, "Shop");
        assert_eq!(numbers(programs.iter().find(|one| one.is_system()).unwrap()), [10, 14]);
    }

    #[test]
    fn what_was_said_about_the_background_is_kept() {
        let mut all = [process(1, 0, "/a"), process(2, 1, "/a"), process(3, 0, "/b")];
        all[0].modest = true;
        all[1].terminal = true;
        all[2].modest = true;
        all[2].eased = true;
        let programs = programs(&all, &HashMap::new(), 0);
        let (a, b) = (find(&programs, "a"), find(&programs, "b"));
        assert!(!a.modest && b.modest);
        assert_eq!((a.in_terminal.len(), a.eased.len(), b.eased.len()), (1, 0, 1));
    }
}
