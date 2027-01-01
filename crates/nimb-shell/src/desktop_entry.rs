//! What the files of a Linux desktop say. Nothing here asks the system, so that the tests run
//! everywhere.
//!
//! - Applications: <https://specifications.freedesktop.org/desktop-entry/latest/>
//! - Folders of the user: `user-dirs.dirs` of `xdg-user-dirs`

use std::path::{Path, PathBuf};

const GROUP: &str = "[Desktop Entry]";

/// An application that the user can start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// The program and its arguments. Never empty.
    pub command: Vec<String>,
    /// Works only inside a terminal.
    pub in_terminal: bool,
    /// Where it wants to run.
    pub folder: Option<PathBuf>,
    /// The application is there only if this program is.
    pub needs: Option<String>,
    /// The name of its icon in a theme, or a whole path.
    pub icon: Option<String>,
}

/// Reads an entry, or `None` if it is not for the user: a link, a hidden one, or one for other
/// desktops. `languages` are those of [`languages`], `desktops` the names of the running one.
pub fn read(text: &str, file: &Path, languages: &[String], desktops: &[&str]) -> Option<Entry> {
    let lines = text.lines().map(str::trim).skip_while(|line| *line != GROUP).skip(1);
    let lines = lines.take_while(|line| !line.starts_with('['));
    let pairs: Vec<(&str, &str)> = lines
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim_end(), value.trim_start()))
        .collect();
    let value = |key: &str| pairs.iter().find(|(known, _)| *known == key).map(|(_, value)| *value);
    let is_set = |key: &str| value(key) == Some("true");
    let names_this =
        |key: &str| value(key).map(|list| list.split(';').any(|name| desktops.contains(&name)));
    if value("Type") != Some("Application")
        || is_set("NoDisplay")
        || is_set("Hidden")
        || names_this("OnlyShowIn") == Some(false)
        || names_this("NotShowIn") == Some(true)
    {
        return None;
    }
    let own = languages.iter().find_map(|language| value(&format!("Name[{language}]")));
    let name = unescape(own.or_else(|| value("Name"))?);
    let command = command(&unescape(value("Exec")?), &name, file)?;
    let text = |key: &str| value(key).map(unescape).filter(|text| !text.is_empty());
    Some(Entry {
        in_terminal: is_set("Terminal"),
        folder: text("Path").map(PathBuf::from),
        needs: text("TryExec"),
        icon: text("Icon"),
        name,
        command,
    })
}

/// The escapes that every text of such a file can have.
fn unescape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            text.push(letter);
            continue;
        }
        match letters.next() {
            Some('s') => text.push(' '),
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some('\\') => text.push('\\'),
            // Belongs to the command, which has escapes of its own.
            Some(other) => text.extend(['\\', other]),
            None => text.push('\\'),
        }
    }
    text
}

/// Takes a command apart. There are no files to open, so the places for them go.
fn command(line: &str, name: &str, file: &Path) -> Option<Vec<String>> {
    let mut all = Vec::new();
    let mut letters = line.chars().peekable();
    loop {
        while letters.next_if(|letter| letter.is_whitespace()).is_some() {}
        let Some(first) = letters.peek() else { break };
        let quoted = *first == '"';
        if quoted {
            letters.next();
        }
        let mut argument = String::new();
        // An argument that was only a place for a file is none.
        let mut is_there = quoted;
        loop {
            match letters.next() {
                Some('"') if quoted => break,
                Some('\\') if quoted => argument.push(letters.next()?),
                // A quote that never ends.
                None if quoted => return None,
                None => break,
                Some(letter) if !quoted && letter.is_whitespace() => break,
                Some('%') => match letters.next()? {
                    '%' => argument.push('%'),
                    'c' => argument.push_str(name),
                    'k' => argument.push_str(&file.to_string_lossy()),
                    _ => continue,
                },
                Some(letter) => argument.push(letter),
            }
            is_there = true;
        }
        if is_there {
            all.push(argument);
        }
    }
    all.first().is_some_and(|program| !program.is_empty()).then_some(all)
}

/// The program that a command starts in the end, without its folder. Some begin with a program that
/// only prepares the other one.
pub fn program(command: &[String]) -> Option<&str> {
    let (first, rest) = command.split_first()?;
    match file_name(first)? {
        // The last word is the name of the application, which no process has.
        "flatpak" => rest.iter().find_map(|word| file_name(word.strip_prefix("--command=")?)),
        "env" => {
            let mut words =
                rest.iter().filter(|word| !word.contains('=') && !word.starts_with('-'));
            file_name(words.next()?)
        }
        name => Some(name),
    }
}

fn file_name(path: &str) -> Option<&str> {
    path.rsplit('/').next().filter(|name| !name.is_empty())
}

/// The names under which a file has its texts for this locale, such as `ru_RU.UTF-8`. The best one
/// comes first.
pub fn languages(locale: &str) -> Vec<String> {
    let (rest, variant) = match locale.split_once('@') {
        Some((rest, variant)) => (rest, Some(variant)),
        None => (locale, None),
    };
    let place = rest.split('.').next().unwrap_or_default();
    let language = place.split('_').next().unwrap_or_default();
    if matches!(language, "" | "C" | "POSIX") {
        return Vec::new();
    }
    let mut all = Vec::new();
    for name in [place, language] {
        if let Some(variant) = variant {
            all.push(format!("{name}@{variant}"));
        }
        all.push(name.to_owned());
    }
    all.dedup();
    all
}

/// A folder of the user by its name in `user-dirs.dirs`, such as `XDG_DESKTOP_DIR`. `None` if the
/// file does not name it. The home folder itself means that the user does not want this one.
pub fn user_folder(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().find_map(|line| {
        line.trim().strip_prefix(key)?.trim_start().strip_prefix('=').map(str::trim)
    })?;
    let value = value.strip_prefix('"')?.strip_suffix('"')?;
    let (below_home, value) = match value.strip_prefix("$HOME") {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => (true, rest),
        _ => (false, value),
    };
    let mut path = String::with_capacity(value.len());
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        path.push(if letter == '\\' { letters.next()? } else { letter });
    }
    if below_home {
        Some(home.join(path.trim_matches('/')).components().collect())
    } else {
        // Not `is_absolute`, which means something else where the tests run on Windows.
        path.starts_with('/').then(|| PathBuf::from(path))
    }
}

/// The name of the system for people, from `/etc/os-release`.
pub fn system_name(text: &str) -> Option<&str> {
    let value = text.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="))?;
    Some(value.trim().trim_matches(['"', '\''])).filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/usr/share/applications/files.desktop";

    fn read_here(text: &str, locale: &str) -> Option<Entry> {
        read(text, Path::new(FILE), &languages(locale), &["KDE"])
    }

    fn commands(line: &str) -> Option<Vec<String>> {
        command(line, "Files", Path::new(FILE))
    }

    fn texts(all: &[&str]) -> Vec<String> {
        all.iter().map(|one| (*one).to_owned()).collect()
    }

    #[test]
    fn an_application_has_its_name_in_the_language_of_the_user() {
        let text = "\
# A comment
[Desktop Entry]
Type=Application
Name=Files
Name[ru]=Файлы
Name[pt_BR]=Arquivos
Name[pt]=Ficheiros
Exec=files --new-window %U
Path=/opt/files
TryExec=files
Icon=system-file-manager

[Desktop Action new]
Name=Another name
Exec=other
";
        let entry = read_here(text, "ru_RU.UTF-8");
        let wanted = Entry {
            name: "Файлы".into(),
            command: texts(&["files", "--new-window"]),
            in_terminal: false,
            folder: Some("/opt/files".into()),
            needs: Some("files".into()),
            icon: Some("system-file-manager".into()),
        };
        assert_eq!(entry, Some(wanted));
        let name = |locale: &str| read_here(text, locale).map(|entry| entry.name);
        assert_eq!(name("pt_BR.UTF-8").as_deref(), Some("Arquivos"));
        assert_eq!(name("pt_PT.UTF-8").as_deref(), Some("Ficheiros"));
        assert_eq!(name("de_DE.UTF-8").as_deref(), Some("Files"));
        assert_eq!(name("C.UTF-8").as_deref(), Some("Files"));
    }

    #[test]
    fn what_the_user_should_not_see_is_left_out() {
        let with = |line: &str| {
            let text =
                format!("[Desktop Entry]\nType=Application\nName=Files\nExec=files\n{line}\n");
            read_here(&text, "").is_some()
        };
        assert!(with(""));
        assert!(with("NoDisplay=false"));
        assert!(with("OnlyShowIn=GNOME;KDE;"));
        assert!(with("NotShowIn=GNOME;"));
        assert!(!with("NoDisplay=true"));
        assert!(!with("Hidden=true"));
        assert!(!with("OnlyShowIn=GNOME;"));
        assert!(!with("NotShowIn=KDE"));
        assert_eq!(read_here("[Desktop Entry]\nType=Link\nName=A\nURL=b", ""), None);
        assert_eq!(read_here("[Desktop Entry]\nType=Application\nName=A", ""), None);
        assert_eq!(read_here("Type=Application\nName=A\nExec=a", ""), None);
        assert_eq!(read_here("", ""), None);
    }

    #[test]
    fn a_command_is_taken_apart_as_the_desktops_do_it() {
        assert_eq!(commands("files"), Some(texts(&["files"])));
        assert_eq!(commands("files  --a   %f --b"), Some(texts(&["files", "--a", "--b"])));
        assert_eq!(
            commands(r#""/opt/My files/run" --title=%c "say \"yes\" \$1" """#),
            Some(texts(&["/opt/My files/run", "--title=Files", r#"say "yes" $1"#, ""]))
        );
        assert_eq!(commands("env 100%% %k"), Some(texts(&["env", "100%", FILE])));
        assert_eq!(commands("files \"without an end"), None);
        assert_eq!(commands("files %"), None);
        assert_eq!(commands("%U"), None);
        assert_eq!(commands(""), None);
        // The file has escapes of its own, and they come first.
        let text = r#"[Desktop Entry]
Type=Application
Name=A\sb
Exec="/opt/a\\$b/run" \\s"#;
        let entry = read_here(text, "");
        let entry = entry.as_ref().map(|entry| (entry.name.as_str(), entry.command.as_slice()));
        assert_eq!(entry, Some(("A b", texts(&["/opt/a$b/run", r"\s"]).as_slice())));
    }

    #[test]
    fn a_command_ends_in_a_program() {
        let of = |line: &str| {
            let command = commands(line)?;
            program(&command).map(str::to_owned)
        };
        assert_eq!(of("/usr/bin/files --new %U").as_deref(), Some("files"));
        assert_eq!(of("env A=1 /snap/bin/firefox %u").as_deref(), Some("firefox"));
        let flatpak = "/usr/bin/flatpak run --branch=stable --command=firefox org.mozilla.firefox";
        assert_eq!(of(flatpak).as_deref(), Some("firefox"));
        assert_eq!(of("flatpak run org.mozilla.firefox"), None);
        assert_eq!(program(&[]), None);
    }

    #[test]
    fn a_locale_gives_the_best_name_first() {
        assert_eq!(languages("ru_RU.UTF-8"), texts(&["ru_RU", "ru"]));
        assert_eq!(languages("ru"), texts(&["ru"]));
        assert_eq!(
            languages("sr_RS.UTF-8@latin"),
            texts(&["sr_RS@latin", "sr_RS", "sr@latin", "sr"])
        );
        for none in ["", "C", "C.UTF-8", "POSIX"] {
            assert_eq!(languages(none), Vec::<String>::new());
        }
    }

    #[test]
    fn the_folders_of_the_user_have_names_in_their_language() {
        let text = "\
# This file is written by xdg-user-dirs-update
XDG_DESKTOP_DIR=\"$HOME/Рабочий стол\"
XDG_DOWNLOAD_DIR=\"/media/big/Downloads\"
XDG_TEMPLATES_DIR=\"$HOME/\"
XDG_MUSIC_DIR=\"$HOME/a \\\"b\\\"\"
XDG_VIDEOS_DIR=\"relative\"
";
        let home = Path::new("/home/me");
        let folder = |key: &str| user_folder(text, key, home);
        assert_eq!(folder("XDG_DESKTOP_DIR"), Some("/home/me/Рабочий стол".into()));
        assert_eq!(folder("XDG_DOWNLOAD_DIR"), Some("/media/big/Downloads".into()));
        assert_eq!(folder("XDG_TEMPLATES_DIR").as_deref(), Some(home));
        assert_eq!(folder("XDG_MUSIC_DIR"), Some("/home/me/a \"b\"".into()));
        assert_eq!(folder("XDG_VIDEOS_DIR"), None);
        assert_eq!(folder("XDG_PICTURES_DIR"), None);
    }

    #[test]
    fn the_system_says_its_name() {
        let text = "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 26.04 LTS\"\nID=ubuntu\n";
        assert_eq!(system_name(text), Some("Ubuntu 26.04 LTS"));
        assert_eq!(system_name("PRETTY_NAME=Void"), Some("Void"));
        assert_eq!(system_name("ID=ubuntu"), None);
    }
}
