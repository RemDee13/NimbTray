//! A file in the `autostart` folder of the user, as the desktops agreed on.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use nimb_system::own::program;

use super::AtLogin;

const FILE: &str = "autostart/io.github.remdee13.nimbtray.desktop";
/// Without this program the desktop passes the entry by, for example after it was removed.
const TEST: &str = "TryExec=";

pub fn is_available() -> bool {
    file().is_some() && program().is_ok()
}

fn file() -> Option<PathBuf> {
    let folder =
        env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    let folder = folder.or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".config")))?;
    Some(folder.join(FILE))
}

pub fn state() -> AtLogin {
    let text = file().and_then(|file| fs::read_to_string(file).ok());
    // Some desktops switch an entry off with this line instead of deleting it.
    let on = text.is_some_and(|text| !text.lines().any(|line| line.trim() == "Hidden=true"));
    if on { AtLogin::On } else { AtLogin::Off }
}

pub fn set(on: bool) -> io::Result<()> {
    let file = file().ok_or(io::ErrorKind::NotFound)?;
    if on {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&file, entry(&program()?))
    } else {
        fs::remove_file(&file).or_else(|error| {
            if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) }
        })
    }
}

/// The switch here is the only one.
pub fn open_list() {}

/// Somebody may have moved the AppImage, or put a new one under another name in its place. The
/// desktop would then look for a program that is not there.
pub fn mend() -> io::Result<()> {
    let Some(file) = file().filter(|_| state() == AtLogin::On) else { return Ok(()) };
    let is_lost = program_in(&fs::read_to_string(&file)?).is_some_and(|old| !old.exists());
    if is_lost { fs::write(&file, entry(&program()?)) } else { Ok(()) }
}

/// What [`entry`] has written. Entries of others stay as they are.
fn program_in(entry: &str) -> Option<PathBuf> {
    let path = entry.lines().find_map(|line| line.strip_prefix(TEST))?;
    Some(path.replace(r"\\", r"\").into())
}

fn entry(program: &Path) -> String {
    let mut command = String::new();
    for letter in program.to_string_lossy().chars() {
        match letter {
            '"' | '`' | '$' | '\\' => command.extend(['\\', letter]),
            '%' => command.push_str("%%"),
            _ => command.push(letter),
        }
    }
    // The file format has escapes of its own, which come before those of the command.
    let plain = |text: &str| text.replace('\\', r"\\");
    let (command, path) = (plain(&command), plain(&program.to_string_lossy()));
    format!("[Desktop Entry]\nType=Application\nName=NimbTray\n{TEST}{path}\nExec=\"{command}\"\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_keeps_its_letters() {
        let line = |path: &str| entry(Path::new(path)).lines().last().map(str::to_owned);
        assert_eq!(line("/opt/nimbtray").as_deref(), Some("Exec=\"/opt/nimbtray\""));
        assert_eq!(line("/a b/100%/n").as_deref(), Some("Exec=\"/a b/100%%/n\""));
        assert_eq!(line("/a$b/n").as_deref(), Some("Exec=\"/a\\\\$b/n\""));
        for path in ["/opt/nimbtray", "/a b/100%/n", r"/a\b/$n", "/Мои программы/n"] {
            assert_eq!(program_in(&entry(Path::new(path))), Some(path.into()), "{path}");
        }
        assert_eq!(program_in("[Desktop Entry]\nExec=/opt/nimbtray\n"), None);
    }
}
