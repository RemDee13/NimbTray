//! This program itself: the file that the user has, and how to start it once more.
//!
//! On Linux it can run from an AppImage. That is one file with an image of a disk in it, which is
//! mounted for a single start. So there the path of the program says nothing to others, and it is
//! gone when the program ends.

use std::{env, io, path::PathBuf, process::Command};

#[cfg(target_os = "linux")]
pub use imp::begin;

/// The file that starts this program from outside, also tomorrow.
pub fn program() -> io::Result<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(file) = image() {
        return Ok(file);
    }
    env::current_exe().map(in_its_place)
}

/// The AppImage that this program runs from.
pub fn image() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    return imp::image();
    #[cfg(not(target_os = "linux"))]
    None
}

/// This program once more, as a helper of this one.
pub fn again() -> io::Result<Command> {
    #[cfg(target_os = "linux")]
    return Ok(imp::again());
    #[cfg(not(target_os = "linux"))]
    env::current_exe().map(Command::new)
}

/// Linux says so when a package manager has replaced the program while it runs. The new one is at
/// the same place.
fn in_its_place(program: PathBuf) -> PathBuf {
    match program.to_str().and_then(|path| path.strip_suffix(" (deleted)")) {
        Some(path) if cfg!(target_os = "linux") && !program.exists() => path.into(),
        _ => program,
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::{
        env,
        ffi::{CStr, CString, c_int},
        fs,
        os::unix::{ffi::OsStrExt, process::CommandExt},
        path::{Path, PathBuf},
        process::Command,
        sync::OnceLock,
    };

    /// The file, and what keeps its image mounted.
    static IMAGE: OnceLock<(PathBuf, Vec<c_int>)> = OnceLock::new();
    /// What the image tells the program in it.
    const TOLD: [&str; 4] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD"];
    /// What a window needs and not every distribution has. The last of each line is what the
    /// window asks for, and the others are what that one needs.
    const LIBRARIES: [&[&CStr]; 4] = [
        &[c"libXrender.so.1", c"libXfixes.so.3", c"libXcursor.so.1"],
        &[c"libXext.so.6", c"libXi.so.6"],
        &[c"libxkbcommon.so.0"],
        &[c"libxcb-xkb.so.1", c"libxkbcommon-x11.so.0"],
    ];

    /// Call it first of all, when there is no other thread yet.
    pub fn begin() {
        let told = |name| env::var_os(name).map(PathBuf::from);
        let (Some(file), Some(folder)) = (told("APPIMAGE"), told("APPDIR")) else { return };
        let is_inside = |program: PathBuf| {
            fs::canonicalize(&folder).is_ok_and(|folder| program.starts_with(folder))
        };
        // Otherwise a terminal that is an AppImage has started us, and this is about its own file.
        if !file.is_file() || !env::current_exe().is_ok_and(is_inside) {
            return;
        }
        for name in TOLD {
            // Other programs must not hear it. One that updates itself would replace our file.
            // SAFETY: this is the only thread.
            unsafe { env::remove_var(name) };
        }
        let _ = IMAGE.set((file, keep_to_ourselves()));
        lend_libraries(&folder.join("usr/lib"));
    }

    pub fn image() -> Option<PathBuf> {
        IMAGE.get().map(|(file, _)| file.clone())
    }

    /// By a path that leads to this very program, also when its file has been replaced.
    pub fn again() -> Command {
        let mut command = Command::new("/proc/self/exe");
        command.arg0("nimbtray");
        if let Some((_, open)) = IMAGE.get().filter(|(_, open)| !open.is_empty()) {
            let keep = move || {
                for file in open {
                    // SAFETY: a plain system call that is allowed between the two steps of a start.
                    unsafe { libc::fcntl(*file, libc::F_SETFD, 0) };
                }
                Ok(())
            };
            // A helper that outlives us needs the image as well.
            // SAFETY: `keep` allocates nothing and only makes system calls.
            unsafe { command.pre_exec(keep) };
        }
        command
    }

    /// The image stays mounted as long as somebody has these files open. Every program that we
    /// start would take them along, and with them the old version after an update.
    fn keep_to_ourselves() -> Vec<c_int> {
        let Ok(open) = fs::read_dir("/proc/self/fd") else { return Vec::new() };
        let open = open.flatten().filter_map(|file| file.file_name().to_str()?.parse().ok());
        // The list itself is one of them, and closed by the time it is looked at.
        let open: Vec<c_int> = open.filter(|file| *file > libc::STDERR_FILENO).collect();
        let is_ours = |file: &c_int| {
            // SAFETY: a plain system call, which fails for a file that is closed.
            unsafe { libc::fcntl(*file, libc::F_SETFD, libc::FD_CLOEXEC) == 0 }
        };
        open.into_iter().filter(is_ours).collect()
    }

    /// Opens our copy of a library that the system does not have. Whoever asks for it by its name
    /// gets this one afterwards.
    fn lend_libraries(folder: &Path) {
        let open = |name: &CStr| {
            // SAFETY: the name ends with a zero. Libraries of a window system do nothing when they
            // are opened.
            !unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY) }.is_null()
        };
        for names in LIBRARIES {
            if names.last().is_some_and(|name| open(name)) {
                continue;
            }
            for name in names.iter().filter(|name| !open(name)) {
                let ours = folder.as_os_str().as_bytes().iter().chain(b"/").chain(name.to_bytes());
                let is_there =
                    CString::new(ours.copied().collect::<Vec<_>>()).is_ok_and(|name| open(&name));
                if !is_there {
                    nimb_core::log_error!("{} is missing", name.to_string_lossy());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_program_is_found_at_its_place() {
        let gone = PathBuf::from("/usr/bin/nimb-nothing (deleted)");
        let place =
            if cfg!(target_os = "linux") { "/usr/bin/nimb-nothing".into() } else { gone.clone() };
        assert_eq!(in_its_place(gone), place);
        assert_eq!(in_its_place("/usr/bin/nimb".into()), PathBuf::from("/usr/bin/nimb"));
        assert_eq!(program().ok(), env::current_exe().ok());
    }

    #[test]
    fn a_helper_is_this_program() {
        let answer = again().and_then(|mut helper| helper.args(["--list", "own::"]).output());
        let answer = answer.map(|answer| String::from_utf8_lossy(&answer.stdout).into_owned());
        assert!(answer.is_ok_and(|names| names.contains("a_helper_is_this_program")));
    }
}
