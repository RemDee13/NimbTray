//! The keys of Sway. It lets every program add some over its socket, and tells when they are
//! pressed. The configuration of the user stays as it is.

use std::{
    fs,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
    thread,
    time::Duration,
};

use nimb_core::shortcut::Shortcut;

use super::linux_keys;

/// A message begins with it.
const SIGN: &[u8] = b"i3-ipc";
const COMMAND: u32 = 0;
const SUBSCRIBE: u32 = 2;
const TREE: u32 = 4;
const CONFIGURATION: u32 = 9;

/// A compositor that hangs must not hang this program with it.
const PATIENCE: Duration = Duration::from_secs(1);
/// Far more than any answer that is asked for here.
const MOST: u32 = 16 * 1024 * 1024;

/// What Sway does with the keys: nothing, but it says so to everybody who listens.
const ACTION: &str = "nop nimbtray ";

/// The keys as Sway writes them, with their numbers.
static BOUND: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

fn bound() -> std::sync::MutexGuard<'static, Vec<(String, u32)>> {
    BOUND.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether Sway runs here.
pub fn is_there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| open().is_ok())
}

fn open() -> io::Result<UnixStream> {
    let path = std::env::var_os("SWAYSOCK").ok_or(io::ErrorKind::NotFound)?;
    let socket = UnixStream::connect(path)?;
    socket.set_read_timeout(Some(PATIENCE))?;
    socket.set_write_timeout(Some(PATIENCE))?;
    Ok(socket)
}

fn send(socket: &mut UnixStream, kind: u32, text: &str) -> io::Result<()> {
    let length = u32::try_from(text.len()).map_err(io::Error::other)?;
    let mut message = SIGN.to_vec();
    message.extend(length.to_ne_bytes());
    message.extend(kind.to_ne_bytes());
    message.extend(text.as_bytes());
    socket.write_all(&message)
}

fn receive(socket: &mut UnixStream) -> io::Result<String> {
    let mut head = [0; 14];
    socket.read_exact(&mut head)?;
    let length = u32::from_ne_bytes([head[6], head[7], head[8], head[9]]);
    if !head.starts_with(SIGN) || length > MOST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut text = vec![0; length as usize];
    socket.read_exact(&mut text)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

fn ask(kind: u32, text: &str) -> io::Result<String> {
    let mut socket = open()?;
    send(&mut socket, kind, text)?;
    receive(&mut socket)
}

/// Without the blanks of JSON, so that it can be looked through for words.
fn is_done(answer: &str) -> bool {
    !answer.replace(' ', "").contains("\"success\":false")
}

/// By the place on the keyboard, so another layout does not move them.
fn written(keys: &Shortcut) -> String {
    /// The codes of the kernel begin later in the keymaps.
    const FIRST: u16 = 8;

    let held = [
        (keys.control, "Ctrl+"),
        (keys.option, "Mod1+"),
        (keys.shift, "Shift+"),
        (keys.command, "Mod4+"),
    ];
    let mut text: String = held.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
    text.push_str(&(keys.key.linux + FIRST).to_string());
    text
}

fn bind_now(keys: &str, number: u32) -> io::Result<bool> {
    let command = |more: &str| format!("bindcode {more}{keys} {ACTION}{number}");
    // Older versions do not know the first form. There a key that is held acts again and again.
    Ok(is_done(&ask(COMMAND, &command("--no-repeat "))?) || is_done(&ask(COMMAND, &command(""))?))
}

/// False if the user has given the keys to something else.
pub fn bind(keys: &Shortcut, number: u32) -> bool {
    let try_it = || -> io::Result<bool> {
        let answer = ask(CONFIGURATION, "")?;
        let text = string_of(&answer, "config").unwrap_or_default();
        let folder = std::env::home_dir().unwrap_or_default().join(".config/sway");
        let used = used(&text, &|pattern| read(pattern, &folder));
        if used.iter().any(|other| other.is(keys)) {
            return Ok(false);
        }
        listen();
        let written = written(keys);
        let is_bound = bind_now(&written, number)?;
        if is_bound {
            bound().push((written, number));
        }
        Ok(is_bound)
    };
    try_it().unwrap_or_else(|error| {
        nimb_core::log_error!("Sway does not take the keys: {error}");
        false
    })
}

pub fn unbind(number: u32) {
    let keys = {
        let mut bound = bound();
        let at = bound.iter().position(|(_, known)| *known == number);
        at.map(|at| bound.remove(at).0)
    };
    if let Some(keys) = keys {
        // Sway may have ended before this program.
        let _ = ask(COMMAND, &format!("unbindcode {keys}"));
    }
}

/// One thread hears of the keys. It sleeps until something happens.
fn listen() {
    static LISTENS: OnceLock<()> = OnceLock::new();

    LISTENS.get_or_init(|| {
        let begin = || -> io::Result<()> {
            let mut socket = open()?;
            send(&mut socket, SUBSCRIBE, r#"["binding","workspace"]"#)?;
            receive(&mut socket)?;
            socket.set_read_timeout(None)?;
            let work = move || {
                while let Ok(event) = receive(&mut socket) {
                    heard(&event);
                }
            };
            thread::Builder::new().name("sway".into()).stack_size(128 * 1024).spawn(work)?;
            Ok(())
        };
        if let Err(error) = begin() {
            nimb_core::log_error!("cannot listen to Sway: {error}");
        }
    });
}

fn heard(event: &str) {
    if let Some((_, rest)) = event.split_once(ACTION) {
        let digits = rest.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(rest.len());
        if let Ok(number) = rest[..digits].parse() {
            linux_keys::tell(number);
        }
    } else if string_of(event, "change").as_deref() == Some("reload") {
        // Sway has read its configuration again and knows nothing of other keys.
        for (keys, number) in bound().clone() {
            if !bind_now(&keys, number).unwrap_or(false) {
                nimb_core::log_error!("Sway has taken the keys back");
            }
        }
    }
}

/// The process whose window has the keyboard.
pub fn front_process() -> Option<u32> {
    focused(&ask(TREE, "").ok()?)
}

/// Windows have no others inside, so the next process is the one of the window in front.
fn focused(tree: &str) -> Option<u32> {
    let tree = tree.replace(' ', "");
    let (_, rest) = tree.split_once("\"focused\":true")?;
    let (_, rest) = rest.split_once("\"pid\":")?;
    rest[..rest.find(|letter: char| !letter.is_ascii_digit())?].parse().ok()
}

/// A text of this name in an answer, which is JSON.
fn string_of(json: &str, name: &str) -> Option<String> {
    let (_, rest) = json.split_once(&format!("\"{name}\""))?;
    let mut letters = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.chars();
    let mut text = String::new();
    loop {
        match letters.next()? {
            '"' => return Some(text),
            '\\' => text.push(match letters.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'u' => {
                    let code: String = letters.by_ref().take(4).collect();
                    // Halves of a letter are in names only.
                    char::from_u32(u32::from_str_radix(&code, 16).ok()?).unwrap_or('?')
                }
                letter => letter,
            }),
            letter => text.push(letter),
        }
    }
}

/// Keys that have a meaning already.
#[derive(Debug, PartialEq, Eq)]
struct Used {
    /// Control, Alt, Shift and the key of the desktop.
    held: [bool; 4],
    /// A name of X11 in small letters, or a code.
    key: String,
}

impl Used {
    fn read(text: &str) -> Self {
        let mut used = Self { held: [false; 4], key: String::new() };
        for part in text.split('+') {
            match part.to_lowercase().as_str() {
                "ctrl" | "control" => used.held[0] = true,
                "mod1" | "alt" => used.held[1] = true,
                "shift" => used.held[2] = true,
                "mod4" | "super" | "logo" => used.held[3] = true,
                "prior" => used.key = "page_up".into(),
                "next" => used.key = "page_down".into(),
                key => used.key = key.into(),
            }
        }
        used
    }

    fn is(&self, keys: &Shortcut) -> bool {
        let code = written(keys);
        self.held == [keys.control, keys.option, keys.shift, keys.command]
            && (self.key == keys.key.symbol().to_lowercase()
                || code.rsplit('+').next() == Some(&self.key))
    }
}

/// The keys that the user has given to something, outside of the modes that have to be entered.
/// `read` gives the texts of other files.
fn used(text: &str, read: &dyn Fn(&str) -> Vec<String>) -> Vec<Used> {
    let (mut all, mut words) = (Vec::new(), Vec::new());
    collect(text, read, 0, &mut words, &mut all);
    all
}

fn collect(
    text: &str,
    read: &dyn Fn(&str) -> Vec<String>,
    depth: usize,
    words: &mut Vec<(String, String)>,
    all: &mut Vec<Used>,
) {
    /// A file can name itself.
    const DEEPEST: usize = 8;

    // Whether the lines of an open block are about keys.
    let mut blocks: Vec<bool> = Vec::new();
    for line in text.replace("\\\n", " ").lines() {
        let mut line = line.trim().to_owned();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with("set ") {
            for (name, value) in words.iter() {
                line = line.replace(name, value);
            }
        }
        let is_about_keys =
            |line: &str| line.starts_with("bindsym") || line.starts_with("bindcode");
        if line == "}" {
            blocks.pop();
            continue;
        }
        if line.ends_with('{') {
            blocks.push(is_about_keys(&line) && blocks.is_empty());
            continue;
        }
        let keys = if is_about_keys(&line) && blocks.is_empty() {
            line.split_whitespace().skip(1).find(|word| !word.starts_with("--"))
        } else if matches!(blocks[..], [true]) {
            line.split_whitespace().find(|word| !word.starts_with("--"))
        } else {
            None
        };
        all.extend(keys.map(Used::read));
        if let Some(rest) = line.strip_prefix("set ")
            && let Some((name, value)) = rest.trim().split_once(char::is_whitespace)
            && name.starts_with('$')
        {
            words.retain(|(known, _)| known != name);
            words.push((name.to_owned(), value.trim().to_owned()));
            // The name of one can be the beginning of another.
            words.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        }
        if let Some(pattern) = line.strip_prefix("include ").filter(|_| depth < DEEPEST) {
            for text in read(pattern.trim()) {
                collect(&text, read, depth + 1, words, all);
            }
        }
    }
}

/// The files of a pattern such as `/etc/sway/config.d/*`.
fn read(pattern: &str, folder: &Path) -> Vec<String> {
    let home = std::env::home_dir().unwrap_or_default();
    let pattern = pattern.trim_matches(['"', '\'']);
    let path = match pattern.strip_prefix("~/").or_else(|| pattern.strip_prefix("$HOME/")) {
        Some(rest) => home.join(rest),
        None => folder.join(pattern),
    };
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let mut files: Vec<PathBuf> = match (name.split_once('*'), path.parent()) {
        (Some((begin, end)), Some(parent)) => {
            let fits = |path: &PathBuf| {
                let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
                name.starts_with(begin) && name.ends_with(end)
            };
            let entries = fs::read_dir(parent).into_iter().flatten().flatten();
            entries.map(|entry| entry.path()).filter(fits).collect()
        }
        _ => vec![path],
    };
    files.sort();
    files.iter().filter_map(|file| fs::read_to_string(file).ok()).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"
# A comment with bindsym Mod1+x
set $mod Mod4
set $modifier Mod1
bindsym $mod+Return exec foot
bindsym --to-code $mod+Shift+space floating toggle
bindcode --locked Ctrl+38 exec true
bindsym $modifier+d exec \
    something
bindsym --locked {
    XF86AudioMute exec pactl
    $mod+Prior exec up
}
mode "resize" {
    bindsym Left resize shrink width 10px
}
bar {
    bindsym button4 nop
}
include ~/other/*
"#;

    #[test]
    fn the_keys_of_the_user_are_found() {
        let other = |pattern: &str| {
            assert_eq!(pattern, "~/other/*");
            vec!["bindsym $mod+Control+v exec vim\ninclude ~/other/*".to_owned()]
        };
        let used = used(CONFIG, &other);
        let has = |keys: &str| used.iter().any(|used| used.is(&keys.parse().unwrap()));
        for keys in ["cmd+Return", "shift+cmd+Space", "ctrl+A", "alt+D", "cmd+PageUp", "ctrl+cmd+V"]
        {
            assert!(has(keys), "{keys}");
        }
        for keys in ["alt+X", "Left", "ctrl+Return", "cmd+Space", "cmd+D", "alt+A"] {
            assert!(!has(keys), "{keys}");
        }
    }

    #[test]
    fn keys_are_written_for_sway() {
        assert_eq!(written(&"ctrl+alt+Space".parse().unwrap()), "Ctrl+Mod1+65");
        assert_eq!(written(&"shift+cmd+A".parse().unwrap()), "Shift+Mod4+38");
    }

    #[test]
    fn answers_are_understood() {
        assert!(is_done(r#"[ { "success": true } ]"#));
        assert!(!is_done(r#"[ { "success": false, "error": "no" } ]"#));
        let text = string_of(r#"{ "config": "set $a \"b\"\nc\u0041\\" }"#, "config");
        assert_eq!(text.as_deref(), Some("set $a \"b\"\ncA\\"));
        assert_eq!(string_of(r#"{"change":"reload"}"#, "change").as_deref(), Some("reload"));
        assert_eq!(string_of(r#"{"change":1}"#, "change"), None);
        let tree = r#"{ "focused": false, "nodes": [ { "focused": false, "pid": 7 },
            { "focused": true, "nodes": [  ], "pid": 42, "app_id": "foot" } ] }"#;
        assert_eq!(focused(tree), Some(42));
        assert_eq!(focused("{}"), None);
    }
}
