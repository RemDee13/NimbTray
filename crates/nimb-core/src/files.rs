//! Files only the current user can read, replaced in one step.
//!
//! On Unix the access mode is set here. On Windows files inherit the access list of their folder,
//! so the caller must pass a folder under `%LOCALAPPDATA%`, which other users cannot read.

use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

const TEMP_SUFFIX: &str = ".tmp";

/// Creates the folder with its missing parents. Existing folders keep their access mode, see
/// [`ensure_private_dir`].
pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Creates the folder if there is none, and removes other users' access from an existing one.
pub fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    create_private_dir(dir)?;
    // Elsewhere a folder cannot be opened like a file, and there is no access mode to set.
    if cfg!(unix) { restrict(&File::open(dir)?) } else { Ok(()) }
}

/// Creates an empty file if there is none, and removes other users' access from an existing one.
pub fn ensure_private_file(path: &Path) -> io::Result<File> {
    let file = private_options().create(true).truncate(false).open(path)?;
    restrict(&file)?;
    Ok(file)
}

/// Writes a temporary file next to `path` and renames it, so a crash leaves the old or the new
/// contents, never a mix.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = temp_path(path);
    remove_if_exists(&temp)?;
    let result = write_new(&temp, contents).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        // The original error matters more than a leftover, which the next write removes.
        let _ = fs::remove_file(&temp);
    }
    result
}

fn write_new(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = private_options().create_new(true).open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

pub fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Whether `path` is a leftover of an interrupted [`write_atomic`].
pub fn is_temp(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(TEMP_SUFFIX))
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(OsString::from).unwrap_or_default();
    name.push(TEMP_SUFFIX);
    path.with_file_name(name)
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

#[cfg(unix)]
fn restrict(file: &File) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let mode = file.metadata()?.permissions().mode();
    if mode & 0o077 == 0 {
        return Ok(());
    }
    file.set_permissions(fs::Permissions::from_mode(mode & 0o700))
}

#[cfg(not(unix))]
fn restrict(_file: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A folder that disappears with the test.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("nimb-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn replaces_contents_and_leaves_no_temporary_file() {
        let dir = TempDir::new("replace");
        let path = dir.path().join("a.txt");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn stale_temporary_file_does_not_block_writing() {
        let dir = TempDir::new("stale");
        let path = dir.path().join("a.txt");
        fs::write(temp_path(&path), b"half").unwrap();
        assert!(is_temp(&temp_path(&path)));
        write_atomic(&path, b"whole").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"whole");
        assert!(!temp_path(&path).exists());
    }

    #[test]
    fn failed_write_keeps_the_old_file() {
        let dir = TempDir::new("failed");
        // A folder in the way makes the rename fail.
        let path = dir.path().join("taken");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), b"x").unwrap();
        assert!(write_atomic(&path, b"new").is_err());
        assert_eq!(fs::read(path.join("inside")).unwrap(), b"x");
        assert!(!temp_path(&path).exists());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_has_access() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;

        let dir = TempDir::new("owner");
        let nested = dir.path().join("a/b");
        create_private_dir(&nested).unwrap();
        assert_eq!(mode(&nested), 0o700);
        for (before, after) in [(0o755, 0o700), (0o700, 0o700), (0o500, 0o500)] {
            fs::set_permissions(&nested, fs::Permissions::from_mode(before)).unwrap();
            ensure_private_dir(&nested).unwrap();
            assert_eq!(mode(&nested), after);
        }
        fs::set_permissions(&nested, fs::Permissions::from_mode(0o700)).unwrap();
        ensure_private_dir(&dir.path().join("c/d")).unwrap();
        assert_eq!(mode(&dir.path().join("c/d")), 0o700);

        let path = nested.join("file");
        write_atomic(&path, b"x").unwrap();
        assert_eq!(mode(&path), 0o600);

        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        ensure_private_file(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(fs::read(&path).unwrap(), b"x");
    }
}
