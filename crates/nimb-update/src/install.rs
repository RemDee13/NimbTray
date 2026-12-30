//! Replaces the application on macOS, and puts the old one back if the new one does not run.

use std::{
    ffi::{CString, OsStr, OsString},
    fs::{self, File},
    io::{self, Read},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use nimb_core::{files, version::Version};

use crate::{Problem, Release, Updates, fetch, handover, signature, state::State};

/// Never changes. macOS ties granted permissions to it.
const BUNDLE_ID: &str = "io.github.remdee13.nimbtray";
const PROGRAM: &str = "Contents/MacOS/nimbtray";
/// Beside the application, because only there can the two trade places in one step.
const WORKSHOP: &str = ".NimbTray-update";
const DOWNLOAD: &str = "update.zip";
/// Our release blocker is 30 MB. No signed list should make anybody download more than this.
const LARGEST: u64 = 100_000_000;
/// Enough for a slow connection.
const DOWNLOAD_PATIENCE: Duration = Duration::from_secs(15 * 60);
const TOOL_PATIENCE: Duration = Duration::from_secs(30);
/// How long the new version has to show that it runs.
const START_PATIENCE: Duration = Duration::from_secs(30);

/// A new version that has been checked and waits beside the old one.
pub struct Prepared {
    /// The data folder.
    folder: PathBuf,
    app: PathBuf,
    workshop: PathBuf,
    fresh: PathBuf,
    version: Version,
}

impl Updates {
    /// Downloads and checks `release`. The running application `app` stays as it is.
    pub fn prepare(&self, release: &Release, app: &Path) -> Result<Prepared, Problem> {
        let workshop = app.parent().ok_or(Problem::NotInstalled)?.join(WORKSHOP);
        let mut prepared = Prepared {
            folder: self.folder.clone(),
            app: app.to_owned(),
            fresh: PathBuf::new(),
            workshop,
            version: release.version,
        };
        let archive = self.folder.join(DOWNLOAD);
        let result = self.unpack(release, &archive, &prepared.workshop);
        // A leftover would only take up space.
        let _ = fs::remove_file(&archive);
        // If something went wrong, dropping `prepared` removes what was unpacked.
        prepared.fresh = result?;
        prepared.inspect()?;
        Ok(prepared)
    }

    fn unpack(
        &self,
        release: &Release,
        archive: &Path,
        workshop: &Path,
    ) -> Result<PathBuf, Problem> {
        let package = release.package.as_ref().ok_or(Problem::NotInstalled)?;
        if package.size > LARGEST {
            return Err(Problem::NotVerified);
        }
        let path = format!("releases/download/v{}/{}", release.version, package.file);
        files::remove_if_exists(archive).map_err(not_installed)?;
        let mut file = files::ensure_private_file(archive).map_err(not_installed)?;
        fetch::file(&self.source, &path, package.size, DOWNLOAD_PATIENCE, &mut file)?;
        drop(file);
        let mut file = File::open(archive).map_err(not_installed)?;
        signature::check(&self.source.keys, &package.signature, &mut file)?;

        clean(workshop).map_err(not_installed)?;
        files::create_private_dir(workshop).map_err(not_installed)?;
        let unpack = [OsStr::new("-x"), "-k".as_ref(), archive.as_ref(), workshop.as_ref()];
        answer("/usr/bin/ditto", unpack).ok_or(Problem::NotInstalled)?;
        // The archive has one folder with its own name, and the application is in it.
        let name = package.file.strip_suffix(".zip").unwrap_or(&package.file);
        Ok(workshop.join(name).join("NimbTray.app"))
    }
}

impl Prepared {
    pub fn version(&self) -> Version {
        self.version
    }

    /// Our signature is the proof. This only finds mistakes of a release, such as a damaged
    /// application or an old one under a new name.
    fn inspect(&self) -> Result<(), Problem> {
        let app = self.fresh.as_os_str();
        let plist = self.fresh.join("Contents/Info.plist");
        let identifier = ["-extract", "CFBundleIdentifier", "raw", "-o", "-"].map(OsStr::new);
        let is_whole = answer(
            "/usr/bin/codesign",
            ["--verify", "--deep", "--strict"].map(OsStr::new).into_iter().chain([app]),
        )
        .is_some();
        let is_ours = answer("/usr/bin/plutil", identifier.into_iter().chain([plist.as_os_str()]))
            .is_some_and(|identifier| identifier.trim() == BUNDLE_ID);
        let runs = answer(self.fresh.join(PROGRAM), [OsStr::new("--version")])
            .and_then(|answer| Version::parse(answer.split_whitespace().last()?))
            == Some(self.version);
        if is_whole && is_ours && runs {
            return Ok(());
        }
        nimb_core::log_error!(
            "the new version is refused: whole {is_whole}, ours {is_ours}, runs {runs}"
        );
        Err(Problem::NotInstalled)
    }

    /// Replaces the application and starts the new version. If that one does not say in time that
    /// it runs, the old version comes back.
    ///
    /// The caller has closed its windows and given back its lock, and ends right after this.
    pub fn install(self, arguments: &[OsString]) {
        if let Err(error) = handover::clear(&self.folder).and_then(|()| self.swap()) {
            nimb_core::log_error!("cannot replace the application: {error}");
            self.remember_failure();
            start(&self.app, arguments, None);
            return;
        }
        if start(&self.app, arguments, Some(handover::ARGUMENT)) && self.wait() {
            let _ = handover::clear(&self.folder);
            return;
        }
        nimb_core::log_error!("version {} did not start, going back", self.version);
        self.stop_new();
        self.remember_failure();
        if let Err(error) = handover::clear(&self.folder) {
            nimb_core::log_error!("cannot remove the sign of the new version: {error}");
        }
        if let Err(error) = self.swap() {
            nimb_core::log_error!("cannot go back to the old version: {error}");
            // The old version is still in the workshop, and nothing may remove it.
            std::mem::forget(self);
            return;
        }
        start(&self.app, arguments, None);
    }

    /// Call it before the old version starts, because it must not try this one again by itself.
    fn remember_failure(&self) {
        let mut state = State::load(&self.folder);
        state.failed = Some(self.version.to_string());
        if let Err(error) = state.save(&self.folder) {
            nimb_core::log_error!("cannot remember the version that did not start: {error}");
        }
    }

    /// The two applications trade places. There is no moment without one.
    fn swap(&self) -> io::Result<()> {
        let [fresh, app] =
            [&self.fresh, &self.app].map(|path| CString::new(path.as_os_str().as_bytes()));
        let (fresh, app) = (fresh?, app?);
        // SAFETY: both paths end with a zero and live longer than the call.
        match unsafe { libc::renamex_np(fresh.as_ptr(), app.as_ptr(), libc::RENAME_SWAP) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    fn wait(&self) -> bool {
        let deadline = Instant::now() + START_PATIENCE;
        while Instant::now() < deadline {
            match handover::read(&self.folder) {
                Some((_, true)) => return true,
                Some((process, false)) if program_of(process).is_none() => return false,
                _ => thread::sleep(Duration::from_millis(100)),
            }
        }
        false
    }

    /// Stops the new version if it hangs, and nothing else that may have the same number by now.
    fn stop_new(&self) {
        let Some((process, _)) = handover::read(&self.folder) else { return };
        let program = fs::canonicalize(self.app.join(PROGRAM)).ok();
        if program.is_none() || program_of(process) != program {
            return;
        }
        // SAFETY: a plain system call. It fails only if the process has ended.
        unsafe { libc::kill(process, libc::SIGKILL) };
        // It holds the lock until it is gone.
        let deadline = Instant::now() + Duration::from_secs(5);
        while program_of(process).is_some() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Prepared {
    /// Removes what is left over: the old application after an update, otherwise the new one.
    fn drop(&mut self) {
        if let Err(error) = clean(&self.workshop) {
            nimb_core::log_error!("cannot remove {}: {error}", self.workshop.display());
        }
    }
}

/// Removes our own folder with an earlier attempt. A link with this name is not ours.
fn clean(workshop: &Path) -> io::Result<()> {
    match fs::symlink_metadata(workshop) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(workshop),
        Ok(_) => Err(io::Error::other("this place is taken")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Lets the system start the application, so that it does not count as a part of this one.
fn start(app: &Path, arguments: &[OsString], extra: Option<&str>) -> bool {
    let before = [OsStr::new("-n"), app.as_os_str(), "--args".as_ref()];
    let arguments = arguments.iter().map(OsString::as_os_str).chain(extra.map(OsStr::new));
    answer("/usr/bin/open", before.into_iter().chain(arguments)).is_some()
}

/// The file of a running program, or `None` if there is no such process.
fn program_of(process: i32) -> Option<PathBuf> {
    let mut path = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `path` has room for as many bytes as the call is told.
    let length = unsafe {
        libc::proc_pidpath(process, path.as_mut_ptr().cast(), libc::PROC_PIDPATHINFO_MAXSIZE as u32)
    };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(PathBuf::from(OsStr::from_bytes(path.get(..length)?)))
}

/// Runs a tool and returns what it says, or `None` if it fails or takes too long.
fn answer<'a>(
    program: impl AsRef<OsStr>,
    arguments: impl IntoIterator<Item = &'a OsStr>,
) -> Option<String> {
    let program = program.as_ref();
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| nimb_core::log_error!("cannot run {}: {error}", program.display()))
        .ok()?;
    let deadline = Instant::now() + TOOL_PATIENCE;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => break None,
        }
    };
    if status.is_none() {
        // Fails only when the tool has ended by now.
        let _ = child.kill();
        let _ = child.wait();
    }
    if !status.is_some_and(|status| status.success()) {
        nimb_core::log_error!("{} failed", program.display());
        return None;
    }
    // Every answer is short enough to wait in the pipe until the tool has ended.
    let mut text = String::new();
    child.stdout.take()?.take(4096).read_to_string(&mut text).ok()?;
    Some(text)
}

fn not_installed(error: io::Error) -> Problem {
    nimb_core::log_error!("cannot prepare the update: {error}");
    Problem::NotInstalled
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_swap_is_not_tried_again() {
        let folder = std::env::temp_dir().join(format!("nimb-update-swap-{}", std::process::id()));
        files::create_private_dir(&folder).unwrap();
        let known = State { checked: 7, ..State::default() };
        known.save(&folder).unwrap();
        let version = Version::parse("9.9.9").unwrap();
        // Neither application exists, so they cannot trade places and nothing starts.
        let prepared = Prepared {
            folder: folder.clone(),
            app: folder.join("NimbTray.app"),
            workshop: folder.join(WORKSHOP),
            fresh: folder.join(WORKSHOP).join("NimbTray.app"),
            version,
        };
        prepared.install(&[]);
        assert_eq!(State::load(&folder), State { failed: Some(version.to_string()), ..known });
        fs::remove_dir_all(folder).unwrap();
    }
}
