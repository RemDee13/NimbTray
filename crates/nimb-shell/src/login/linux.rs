//! A file in the `autostart` folder of the user, as the desktops agreed on.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use super::AtLogin;

const FILE: &str = "autostart/io.github.remdee13.nimbtray.desktop";

pub fn is_available() -> bool {
    file().is_some() && env::current_exe().is_ok()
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
        fs::write(&file, entry(&env::current_exe()?))
    } else {
        fs::remove_file(&file).or_else(|error| {
            if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) }
        })
    }
}

/// The switch here is the only one.
pub fn open_list() {}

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
    let command = command.replace('\\', r"\\");
    format!("[Desktop Entry]\nType=Application\nName=NimbTray\nExec=\"{command}\"\n")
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
    }
}
