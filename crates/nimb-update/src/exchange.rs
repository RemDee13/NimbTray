//! Replaces the program where it is one file, and puts the old one back if the new one does not run.
//!
//! Windows lets nobody overwrite or delete a running program, but it may be renamed. So the old
//! one moves into our own folder beside it, and the new one takes its name. No installer runs:
//! the package holds one program and a few texts. An AppImage on Linux has no texts beside it, and
//! there the new file takes the place of the old one in one step. Nearly everything here works on
//! every system, so that it can be tested anywhere.

use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::PoisonError,
    thread,
    time::{Duration, Instant},
};

use nimb_core::{files, version::Version};

use crate::{Problem, Release, Updates, handover, package::not_installed, state::State, tool};

/// Beside the program, because only inside one disk a file moves in one step. The installer knows
/// this name as well, see `packaging/windows/nimbtray.iss`.
const WORKSHOP: &str = ".NimbTray-update";
const DOWNLOAD: &str = "update.zip";
const NEW: &str = "new";
const PROGRAM: &str = "NimbTray.exe";
const OLD: &str = "NimbTray.old.exe";
const FAILED: &str = "NimbTray.failed.exe";

/// What we get for this system.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// For Windows, with the program and a few texts.
    Archive,
    /// The program itself, an AppImage for Linux.
    Image,
}

const FORM: Form = if cfg!(target_os = "linux") { Form::Image } else { Form::Archive };

/// What Windows answers instead of starting a program that it does not trust: a virus was found, a
/// file with a virus was removed, a damaged signature, a rule of the administrator, Smart App
/// Control.
const BLOCKED: [i32; 5] = [225, 226, 577, 1260, 4551];

/// How long things may take. Tests do not wait that long.
#[derive(Clone, Copy)]
struct Patience {
    /// An antivirus program may look into a file for some seconds, and nobody can move it then.
    file: Duration,
    /// It also holds the first start of a new program until it has looked at it.
    start: Duration,
}

const PATIENCE: Patience =
    Patience { file: Duration::from_secs(10), start: Duration::from_secs(60) };
/// The old version ends within a moment after the sign of the new one.
const LEFTOVERS: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(100);

/// A new version that has been checked and waits beside the old one.
pub struct Prepared {
    /// The data folder.
    data: PathBuf,
    program: PathBuf,
    workshop: PathBuf,
    /// The folder with the files of the new version.
    fresh: PathBuf,
    version: Version,
    form: Form,
    patience: Patience,
    /// The old program is in the workshop and still needed, or still running.
    keep: bool,
}

/// Downloads and checks `release`. The running `program` stays as it is.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn prepare(
    updates: &Updates,
    release: &Release,
    program: &Path,
) -> Result<Prepared, Problem> {
    let workshop = workshop(program).ok_or(Problem::NotInstalled)?;
    // Whoever removes leftovers has to stop now.
    *updates.in_use.lock().unwrap_or_else(PoisonError::into_inner) = true;
    patiently(PATIENCE.file, || clean(&workshop)).map_err(not_installed)?;
    files::create_private_dir(&workshop).map_err(not_installed)?;
    hide(&workshop);
    // Dropping it removes everything again if something goes wrong.
    let mut prepared = Prepared {
        data: updates.folder.clone(),
        program: program.to_owned(),
        fresh: workshop.join(NEW),
        workshop,
        version: release.version,
        form: FORM,
        patience: PATIENCE,
        keep: false,
    };
    let archive = prepared.workshop.join(DOWNLOAD);
    let name = updates.download(release, &archive)?;
    prepared.unpack(&archive, name)?;
    prepared.inspect().inspect_err(|problem| {
        if *problem == Problem::Blocked {
            // Otherwise it would be downloaded again every day.
            prepared.remember_failure(*problem);
        }
    })?;
    Ok(prepared)
}

impl Prepared {
    pub fn version(&self) -> Version {
        self.version
    }

    fn unpack(&mut self, archive: &Path, name: &str) -> Result<(), Problem> {
        files::create_private_dir(&self.fresh).map_err(not_installed)?;
        if self.form == Form::Image {
            // Whoever may start the old one may start the new one.
            let take = fs::metadata(&self.program)
                .and_then(|old| fs::set_permissions(archive, old.permissions()))
                .and_then(|()| fs::rename(archive, self.fresh.join(PROGRAM)));
            return take.map_err(not_installed);
        }
        let input = File::open(archive).map_err(not_installed)?;
        // Through its input and its folder, because this tool cannot read every name of a user in
        // its arguments.
        let mut tar = Command::new(tar().ok_or(Problem::NotInstalled)?);
        tar.args(["-x", "-f", "-"]).current_dir(&self.fresh).stdin(input);
        tool::answer(without_window(&mut tar)).map_err(not_installed)?;
        // A leftover would only take up space.
        let _ = fs::remove_file(archive);
        self.fresh.push(name);
        Ok(())
    }

    /// Our signature is the proof. This finds mistakes of a release, and it asks Windows whether
    /// the new program may run at all, as long as nothing has been replaced.
    fn inspect(&self) -> Result<(), Problem> {
        let program = self.fresh.join(PROGRAM);
        // The renames are on the disk before the contents, unless somebody insists.
        let written =
            OpenOptions::new().write(true).open(&program).and_then(|file| file.sync_all());
        let mut trial = Command::new(&program);
        trial.arg("--version").stdin(Stdio::null());
        let answer = written.and_then(|()| tool::answer(without_window(&mut trial)));
        match answer {
            Ok(answer)
                if answer.split_whitespace().last().and_then(Version::parse)
                    == Some(self.version) =>
            {
                Ok(())
            }
            Ok(answer) => {
                nimb_core::log_error!("the new version is refused, it says {answer}");
                Err(Problem::NotInstalled)
            }
            Err(error) => {
                nimb_core::log_error!("the new version does not run: {error}");
                Err(problem(self.form, &error))
            }
        }
    }

    /// Replaces the program and starts the new version. If that one does not say in time that it
    /// runs, the old version comes back.
    ///
    /// The caller has closed its windows and given back its lock, and ends right after this.
    pub fn install(mut self, arguments: &[OsString]) {
        let started = handover::clear(&self.data).and_then(|()| self.swap()).and_then(|()| {
            let mut child = self.start(&self.program, arguments, Some(handover::ARGUMENT))?;
            self.wait(&mut child).inspect_err(|_| stop(&mut child))
        });
        let Err(error) = started else {
            if self.form == Form::Archive {
                self.bring_texts();
            }
            let _ = handover::clear(&self.data);
            // This program is still running from there. The new version removes it.
            self.keep = true;
            return;
        };
        nimb_core::log_error!("version {} is not installed: {error}", self.version);
        // Before the old version starts, because it must not try this one again by itself.
        self.remember_failure(problem(self.form, &error));
        if let Err(error) = handover::clear(&self.data) {
            nimb_core::log_error!("cannot remove the sign of the new version: {error}");
        }
        let place = match self.go_back() {
            Ok(()) => self.program.clone(),
            Err(error) => {
                nimb_core::log_error!("cannot go back to the old version: {error}");
                // It still runs from where it is, and nothing may remove it.
                self.keep = true;
                self.old()
            }
        };
        if let Err(error) = self.start(&place, arguments, None) {
            nimb_core::log_error!("cannot start the old version: {error}");
        }
    }

    fn remember_failure(&self, problem: Problem) {
        let mut state = State::load(&self.data);
        state.failed = Some(self.version.to_string());
        state.blocked = problem == Problem::Blocked;
        if let Err(error) = state.save(&self.data) {
            nimb_core::log_error!("cannot remember the version that did not start: {error}");
        }
    }

    fn old(&self) -> PathBuf {
        self.workshop.join(OLD)
    }

    /// The old program goes into the workshop, and the new one takes its place. After an error,
    /// [`Self::go_back`] puts everything right.
    fn swap(&self) -> io::Result<()> {
        let fresh = self.fresh.join(PROGRAM);
        // It may have waited here for days, and an antivirus program may have taken it since.
        fs::metadata(&fresh)?;
        let old = self.old();
        match self.form {
            Form::Archive => patiently(self.patience.file, || fs::rename(&self.program, &old))?,
            // A second name for the same file, so that there is no moment without a program. Not
            // every disk knows such a thing.
            Form::Image => fs::hard_link(&self.program, &old)
                .or_else(|_| fs::copy(&self.program, &old).map(drop))?,
        }
        patiently(self.patience.file, || fs::rename(&fresh, &self.program))
    }

    /// Puts the old program back, if it is not in its place.
    fn go_back(&self) -> io::Result<()> {
        let old = self.old();
        if !old.try_exists()? {
            return Ok(());
        }
        // Also when it is running or broken. It may be gone as well.
        let away = || match fs::rename(&self.program, self.workshop.join(FAILED)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        };
        if self.form == Form::Archive {
            patiently(self.patience.file, away)?;
        }
        // A copy helps where somebody lets others read the file, but not move it.
        patiently(self.patience.file, || fs::rename(&old, &self.program))
            .or_else(|_| fs::copy(&old, &self.program).map(drop))
    }

    fn start(
        &self,
        program: &Path,
        arguments: &[OsString],
        extra: Option<&str>,
    ) -> io::Result<Child> {
        let mut command = Command::new(program);
        command
            .args(arguments)
            .args(extra)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // See `stop`.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.spawn()
    }

    fn wait(&self, child: &mut Child) -> io::Result<()> {
        let deadline = Instant::now() + self.patience.start;
        while Instant::now() < deadline {
            if let Some((_, true)) = handover::read(&self.data) {
                return Ok(());
            }
            if let Some(status) = child.try_wait()? {
                return Err(io::Error::other(format!("it ended with {status}")));
            }
            thread::sleep(PAUSE);
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    /// The licences and whatever else lies beside the program. It runs without them.
    fn bring_texts(&self) {
        let Some(folder) = self.program.parent() else { return };
        let bring = || {
            for entry in fs::read_dir(&self.fresh)? {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    fs::rename(entry.path(), folder.join(entry.file_name()))?;
                }
            }
            Ok::<_, io::Error>(())
        };
        if let Err(error) = bring() {
            nimb_core::log_error!("cannot replace the texts beside the program: {error}");
        }
    }
}

impl Drop for Prepared {
    /// Removes what is left over of a new version that is not installed.
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        if let Err(error) = clean(&self.workshop) {
            nimb_core::log_error!("cannot remove {}: {error}", self.workshop.display());
        }
    }
}

/// Removes what an update has left beside `program`, as soon as the old version has ended. Call it
/// when this version has shown that it runs, and never before.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn remove_leftovers(updates: &Updates, program: &Path) {
    let Some(workshop) = workshop(program).filter(|workshop| workshop.exists()) else { return };
    let deadline = Instant::now() + LEFTOVERS;
    loop {
        let in_use = updates.in_use.lock().unwrap_or_else(PoisonError::into_inner);
        if *in_use {
            // The next version is already on its way there, and it has removed everything.
            return;
        }
        // First, because Windows keeps it until the old version has ended. That one still takes
        // the other files from there.
        let result = files::remove_if_exists(&workshop.join(OLD)).and_then(|()| clean(&workshop));
        drop(in_use);
        match result {
            Ok(()) => return,
            Err(error) if Instant::now() >= deadline => {
                // The next start tries it again.
                nimb_core::log_error!("cannot remove {}: {error}", workshop.display());
                return;
            }
            Err(_) => thread::sleep(PAUSE * 5),
        }
    }
}

fn workshop(program: &Path) -> Option<PathBuf> {
    Some(program.parent()?.join(WORKSHOP))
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

/// Tries again for a while, because other programs look into new files and hold them for a moment.
fn patiently(patience: Duration, mut action: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let deadline = Instant::now() + patience;
    loop {
        match action() {
            Err(error) if error.kind() != io::ErrorKind::NotFound && Instant::now() < deadline => {
                thread::sleep(PAUSE);
            }
            result => return result,
        }
    }
}

/// On Windows, a new program that is missing was there a moment ago: an antivirus program has taken
/// it.
fn problem(form: Form, error: &io::Error) -> Problem {
    let blocked = error.raw_os_error().is_some_and(|code| cfg!(windows) && BLOCKED.contains(&code));
    if blocked || (form == Form::Archive && error.kind() == io::ErrorKind::NotFound) {
        Problem::Blocked
    } else {
        Problem::NotInstalled
    }
}

fn stop(child: &mut Child) {
    // Where an AppImage cannot be mounted, it starts the program in it as a process of its own.
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(child.id()) {
        // SAFETY: a plain system call. We have made this group, and `child` keeps its number until
        // somebody has waited for it.
        unsafe { libc::killpg(group, libc::SIGKILL) };
    }
    // Both fail only when it has already ended.
    let _ = child.kill();
    let _ = child.wait();
}

/// The one of the system by its full path, so that no other program can take its place.
fn tar() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(PathBuf::from(std::env::var_os("SystemRoot")?).join("System32").join("tar.exe"))
    } else {
        Some("/usr/bin/tar".into())
    }
}

/// Otherwise a black window flashes up.
fn without_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    command
}

/// People do not need to see the folder. It works just as well when this fails.
#[cfg_attr(not(windows), allow(unused_variables))]
fn hide(folder: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;

        const FILE_ATTRIBUTE_HIDDEN: u32 = 2;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
        }
        let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `name` ends with a zero and lives longer than the call.
        if unsafe { SetFileAttributesW(name.as_ptr(), FILE_ATTRIBUTE_HIDDEN) } == 0 {
            nimb_core::log_error!("cannot hide the folder: {}", io::Error::last_os_error());
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "exchange_tests.rs"]
mod tests;
