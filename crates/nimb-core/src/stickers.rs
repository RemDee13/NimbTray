//! Sets of stickers. Each one is a folder with pictures, so the user can also arrange them in the
//! file manager.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Component, Path, PathBuf},
};

use crate::files;

/// What the system can draw.
const KINDS: [&str; 10] =
    ["png", "gif", "webp", "jpg", "jpeg", "heic", "heif", "avif", "tiff", "bmp"];
/// Larger files are no stickers.
const LARGEST: u64 = 20 * 1024 * 1024;
const LONGEST_NAME: usize = 40;

/// By its name, without looking into the file.
pub fn is_picture(path: &Path) -> bool {
    kind(path).is_some_and(|kind| KINDS.contains(&&*kind))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    pub name: String,
    /// The names of the files, as the file manager sorts them.
    pub files: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Stickers {
    folder: PathBuf,
}

impl Stickers {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// Exists only after something was put there.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// All sets, also the empty ones. Without the folder there are none.
    pub fn sets(&self) -> Vec<Set> {
        let mut sets: Vec<_> = names(&self.folder, Path::is_dir)
            .into_iter()
            .map(|name| Set { files: names(&self.folder.join(&name), is_sticker), name })
            .collect();
        sets.sort_by_cached_key(|set| set.name.to_lowercase());
        sets
    }

    /// `key` is what [`Stickers::add`] has returned. Nothing outside of the sets has one.
    pub fn path(&self, key: &str) -> Option<PathBuf> {
        let (set, file) = key.split_once('/')?;
        let path = self.folder.join(plain(set)?).join(plain(file)?);
        path.is_file().then_some(path)
    }

    /// Returns the name that it got, because there may be such a set already.
    pub fn add_set(&self, wanted: &str) -> io::Result<String> {
        let name = free(&self.folder, &cleaned(wanted), "");
        files::create_private_dir(&self.folder.join(&name))?;
        Ok(name)
    }

    pub fn rename_set(&self, old: &str, wanted: &str) -> io::Result<String> {
        let old = plain(old).ok_or(io::ErrorKind::InvalidInput)?;
        let wanted = cleaned(wanted);
        // Another spelling of the same name is the same folder on many disks.
        let name = if wanted.to_lowercase() == old.to_lowercase() {
            wanted
        } else {
            free(&self.folder, &wanted, "")
        };
        fs::rename(self.folder.join(old), self.folder.join(&name))?;
        Ok(name)
    }

    /// Copies a picture into a set, or a folder with pictures. Returns the keys of the new ones.
    pub fn add(&self, set: &str, from: &Path) -> io::Result<Vec<String>> {
        let set = plain(set).ok_or(io::ErrorKind::InvalidInput)?;
        let pictures = if from.is_dir() {
            names(from, is_sticker).into_iter().map(|name| from.join(name)).collect()
        } else if is_sticker(from) {
            vec![from.to_owned()]
        } else {
            return Err(io::ErrorKind::Unsupported.into());
        };
        let folder = self.folder.join(set);
        files::create_private_dir(&folder)?;
        let copy = |path: PathBuf| {
            let name = free_file(&folder, &path);
            files::write_atomic(&folder.join(&name), &fs::read(&path)?)?;
            Ok(format!("{set}/{name}"))
        };
        pictures.into_iter().map(copy).collect()
    }

    pub fn move_to(&self, key: &str, set: &str) -> io::Result<String> {
        let path = self.path(key).ok_or(io::ErrorKind::NotFound)?;
        let folder = self.folder.join(plain(set).ok_or(io::ErrorKind::InvalidInput)?);
        let name = free_file(&folder, &path);
        fs::rename(path, folder.join(&name))?;
        Ok(format!("{set}/{name}"))
    }
}

/// Whether it moves. Such a file has to stay as it is.
pub fn is_moving(path: &Path) -> bool {
    kind(path).is_some_and(|kind| kind == "gif")
}

fn kind(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_lowercase())
}

fn is_sticker(path: &Path) -> bool {
    is_picture(path) && path.metadata().is_ok_and(|data| data.is_file() && data.len() <= LARGEST)
}

/// The visible names in a folder, sorted.
fn names(folder: &Path, wanted: fn(&Path) -> bool) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let entries = entries.flatten().filter(|entry| wanted(&entry.path()));
    let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
    let mut names: Vec<_> = names.filter(|name| !name.starts_with('.')).collect();
    names.sort_by_cached_key(|name| name.to_lowercase());
    names
}

/// `name` if it names something directly in a folder.
fn plain(name: &str) -> Option<&str> {
    let mut parts = Path::new(name).components();
    let is_plain = matches!(parts.next(), Some(Component::Normal(part)) if part == name);
    (is_plain && parts.next().is_none()).then_some(name)
}

/// What the user typed, as the name of a folder on every system.
fn cleaned(name: &str) -> String {
    let allowed = |letter: &char| !letter.is_control() && !"/\\:*?\"<>|".contains(*letter);
    let name: String = name.chars().filter(allowed).take(LONGEST_NAME).collect();
    let name = name.trim().trim_matches('.').trim();
    if name.is_empty() { "1".into() } else { name.into() }
}

/// The name, or the name with a number behind it if there is one already.
fn free(folder: &Path, name: &str, ending: &str) -> String {
    let all = std::iter::once(format!("{name}{ending}"))
        .chain((2..).map(|number| format!("{name} {number}{ending}")));
    let mut all = all.skip_while(|name| folder.join(name).exists());
    all.next().unwrap_or_default()
}

fn free_file(folder: &Path, path: &Path) -> String {
    let part = |part: Option<&OsStr>| part.map(|part| part.to_string_lossy().into_owned());
    let ending = part(path.extension()).map(|ending| format!(".{ending}"));
    free(folder, &cleaned(&part(path.file_stem()).unwrap_or_default()), &ending.unwrap_or_default())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("nimb-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, name).unwrap();
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sets(stickers: &Stickers) -> Vec<(String, Vec<String>)> {
        stickers.sets().into_iter().map(|set| (set.name, set.files)).collect()
    }

    fn set(name: &str, files: &[&str]) -> (String, Vec<String>) {
        (name.into(), files.iter().map(|&file| file.into()).collect())
    }

    #[test]
    fn pictures_go_into_sets() {
        let temp = Temp::new("sticker-sets");
        let stickers = Stickers::new(temp.0.join("stickers"));
        assert!(stickers.sets().is_empty() && !stickers.folder().exists());
        assert_eq!(stickers.add_set("Мои").unwrap(), "Мои");
        assert_eq!(stickers.add_set("Мои").unwrap(), "Мои 2");
        assert_eq!(stickers.add_set(" ../a:b ").unwrap(), "ab");
        let cat = temp.file("from/Cat.PNG");
        assert_eq!(stickers.add("Мои", &cat).unwrap(), ["Мои/Cat.PNG"]);
        assert_eq!(stickers.add("Мои", &cat).unwrap(), ["Мои/Cat 2.PNG"]);
        temp.file("from/wave.gif");
        temp.file("from/notes.txt");
        temp.file("from/.hidden.png");
        let all = stickers.add("ab", &temp.0.join("from")).unwrap();
        assert_eq!(all, ["ab/Cat.PNG", "ab/wave.gif"]);
        let nothing = stickers.add("ab", &temp.0.join("from/notes.txt"));
        assert_eq!(nothing.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(stickers.move_to("ab/Cat.PNG", "Мои").unwrap(), "Мои/Cat 3.PNG");
        assert_eq!(
            sets(&stickers),
            [
                set("ab", &["wave.gif"]),
                set("Мои", &["Cat 2.PNG", "Cat 3.PNG", "Cat.PNG"]),
                set("Мои 2", &[]),
            ]
        );
        assert!(cat.exists(), "it was copied");
        assert!(is_moving(&stickers.path("ab/wave.gif").unwrap()));
    }

    #[test]
    fn sets_get_other_names() {
        let temp = Temp::new("sticker-names");
        let stickers = Stickers::new(temp.0.clone());
        for name in ["cats", "work"] {
            stickers.add_set(name).unwrap();
        }
        assert_eq!(stickers.rename_set("cats", "Cats").unwrap(), "Cats");
        assert_eq!(stickers.rename_set("Cats", "work").unwrap(), "work 2");
        assert_eq!(sets(&stickers), [set("work", &[]), set("work 2", &[])]);
        assert_eq!(stickers.rename_set("work", " . ").unwrap(), "1");
    }

    #[test]
    fn nothing_outside_is_reached() {
        let temp = Temp::new("sticker-paths");
        temp.file("secret.png");
        temp.file("stickers/a/b.png");
        let stickers = Stickers::new(temp.0.join("stickers"));
        assert!(stickers.path("a/b.png").is_some());
        for key in ["../secret.png", "a/../../secret.png", "a", "/etc/hosts", "./b.png", "a/"] {
            assert_eq!(stickers.path(key), None, "{key}");
        }
        assert!(stickers.rename_set("..", "x").is_err());
        assert!(stickers.add("../..", &temp.0.join("secret.png")).is_err());
    }
}
