use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use nimb_core::files;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{CGDisplayIsBuiltin, CGError, CGGetOnlineDisplayList};
use objc2_io_kit::{
    IOObjectRelease, IORegistryEntryCreateCFProperty, IOServiceGetMatchingService,
    IOServiceMatching, kIOMainPortDefault,
};

use super::ARGUMENT;

const RULES: &str = "/private/etc/sudoers.d";
const SUDO: &str = "/usr/bin/sudo";
const PMSET: &str = "/usr/bin/pmset";
/// Names the process that holds the setting, also after a crash of both.
const LOCK: &str = "sleep.lock";
/// The app sends one of these when the computer may sleep again. Without them the app has just
/// ended, and the next version may be about to start.
const SLEEP: u8 = b's';
const LEAVE: u8 = b'l';
/// So long the next version may need to start. It then goes on with the setting, without a gap in
/// which a closed lid would count.
const GRACE: Duration = Duration::from_secs(30);
const HELD: u8 = b'1';
const NOT_HELD: u8 = b'0';
/// The system takes the setting over a moment after the command.
const PATIENCE: Duration = Duration::from_secs(3);
const TRIES: u32 = 3;

/// The computer has a lid.
pub fn is_portable() -> bool {
    property("AppleClamshellState").is_some()
}

/// An earlier run has ended without taking the setting back. While another copy of the app holds
/// it, nothing is left over.
pub fn is_left_over(folder: &Path) -> bool {
    File::open(folder.join(LOCK)).is_ok_and(|file| {
        file.metadata().is_ok_and(|file| file.len() > 0) && file.try_lock().is_ok()
    })
}

/// Everybody has a rule of their own, because it names the user.
fn rule() -> PathBuf {
    Path::new(RULES).join(format!("nimbtray-{}", user()))
}

fn user() -> u32 {
    // SAFETY: a plain system call that cannot fail.
    unsafe { libc::getuid() }
}

/// Exactly these two commands with exactly these arguments, and nothing else.
fn permission(user: u32) -> String {
    format!("#{user} ALL = (root) NOPASSWD: {PMSET} -a disablesleep 1, {PMSET} -a disablesleep 0")
}

/// What an administrator has to run once. The rule is checked before it counts: `sudo` skips
/// names with a dot, and a broken rule would lock everybody out of it.
pub fn permission_script() -> String {
    let (rule, permission) = (rule(), permission(user()));
    let rule = rule.display();
    format!(
        "set -e; /bin/mkdir -p {RULES}; t=$(/usr/bin/mktemp {rule}.XXXXXX); \
         trap '/bin/rm -f \"$t\"' EXIT; /usr/bin/printf '%s\\n' '{permission}' > \"$t\"; \
         /usr/sbin/visudo -cqf \"$t\"; /usr/sbin/chown root:wheel \"$t\"; \
         /bin/chmod 0440 \"$t\"; /bin/mv -f \"$t\" {rule}"
    )
}

/// The user has given the permission, and nobody has taken it back.
pub fn is_allowed() -> bool {
    rule().exists()
}

/// Takes the permission back. `held` is whether the computer is kept awake at this moment: without
/// the rule the setting could not be taken back later, so this does it as well.
pub fn removal_script(held: bool) -> String {
    let sleeps = if held { format!("{PMSET} -a disablesleep 0; ") } else { String::new() };
    format!("set -e; {sleeps}/bin/rm -f {}", rule().display())
}

/// A property of the part of the system that decides about sleep.
fn property(name: &'static str) -> Option<bool> {
    // SAFETY: the name is a C string, and the call takes over the dictionary.
    let service = unsafe {
        let matching = IOServiceMatching(c"IOPMrootDomain".as_ptr());
        IOServiceGetMatchingService(
            kIOMainPortDefault,
            matching.map(|found| {
                let found: &CFDictionary = &found;
                found.into()
            }),
        )
    };
    if service == 0 {
        return None;
    }
    let name = CFString::from_static_str(name);
    // SAFETY: the service is valid until it is released below.
    let value = unsafe { IORegistryEntryCreateCFProperty(service, Some(&name), None, 0) };
    IOObjectRelease(service);
    Some(value?.downcast_ref::<CFBoolean>()?.as_bool())
}

/// The computer stays awake with the lid closed while this lives.
pub struct Hold(Option<Child>);

impl Hold {
    /// Starts `program`, which has to call [`keep`]. `told` hears once on another thread whether
    /// it works.
    pub fn new(
        program: &Path,
        folder: &Path,
        told: impl FnOnce(bool) + Send + 'static,
    ) -> io::Result<Self> {
        let mut child = Command::new(program)
            .arg(ARGUMENT)
            .arg(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // What ends the group of the app must not end the one that cleans up after it.
            .process_group(0)
            .spawn()?;
        let output = child.stdout.take();
        thread::Builder::new().name("lid".into()).stack_size(64 * 1024).spawn(move || {
            let mut answer = [NOT_HELD];
            let heard = output.is_some_and(|mut output| output.read_exact(&mut answer).is_ok());
            told(heard && answer == [HELD]);
        })?;
        Ok(Self(Some(child)))
    }

    /// The user or a rule has ended it, so a computer with its lid closed goes to sleep now.
    pub fn end(self) {
        self.tell(SLEEP);
    }

    /// The system ends the app and decides itself what comes next.
    pub fn leave(self) {
        self.tell(LEAVE);
    }

    fn tell(mut self, what: u8) {
        if let Some(input) = self.0.as_mut().and_then(|child| child.stdin.as_mut()) {
            // If it is gone already, there is nobody to tell.
            let _ = input.write_all(&[what]);
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            // It ends by itself when nobody can write to it any more.
            drop(child.stdin.take());
            // Takes note of its end, which may need a second.
            let _ = thread::Builder::new().stack_size(64 * 1024).spawn(move || child.wait());
        }
    }
}

/// The whole life of the second process. `folder` holds its lock.
pub fn keep(folder: &Path) -> io::Result<()> {
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: no handler of ours runs. A signal to all processes with our name ends the app,
        // and then this one has work to do.
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
    files::ensure_private_dir(folder)?;
    let keeper = Keeper {
        sudo: SUDO.into(),
        pmset: PMSET.into(),
        grace: GRACE,
        look: property,
        has_other_display,
    };
    keeper.keep(&folder.join(LOCK), io::stdin(), io::stdout())
}

/// With one of them a computer with its lid closed is in use.
fn has_other_display() -> bool {
    let mut displays = [0; 8];
    let mut count = 0;
    // SAFETY: the array has room for as many displays as the call is told.
    let code =
        unsafe { CGGetOnlineDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count) };
    code == CGError::Success
        && displays.iter().take(count as usize).any(|display| !CGDisplayIsBuiltin(*display))
}

/// Everything that touches the system is replaced in tests.
struct Keeper<Look> {
    sudo: PathBuf,
    pmset: PathBuf,
    grace: Duration,
    look: Look,
    has_other_display: fn() -> bool,
}

impl<Look: Fn(&'static str) -> Option<bool>> Keeper<Look> {
    fn keep(&self, lock: &Path, mut input: impl Read, mut output: impl Write) -> io::Result<()> {
        let name = std::process::id().to_string();
        let path = lock;
        let mut lock = files::ensure_private_file(path)?;
        // The one before may still be taking the setting back.
        lock.lock()?;
        let ours = lock.metadata()?.len() > 0;
        // Somebody who never lets this computer sleep keeps that.
        let ours = ours || !self.is_held();
        if ours {
            forget(&mut lock)?;
            lock.write_all(name.as_bytes())?;
            lock.sync_all()?;
            if !self.set(true) {
                // Refused, so there is nothing to take back.
                forget(&mut lock)?;
                return output.write_all(&[NOT_HELD]).and_then(|()| output.flush());
            }
            self.wait_for(true);
        }
        let answer = if self.is_held() { HELD } else { NOT_HELD };
        // The app may be gone already.
        let _ = output.write_all(&[answer]).and_then(|()| output.flush());
        drop(output);

        let mut told = Vec::new();
        let _ = input.read_to_end(&mut told);
        if !ours {
            return Ok(());
        }
        if told.is_empty() {
            // The next one takes the lock and goes on.
            lock.unlock()?;
            thread::sleep(self.grace);
            let is_mine = || fs::read_to_string(path).is_ok_and(|text| text == name);
            if lock.try_lock().is_err() || !is_mine() {
                return Ok(());
            }
        }
        for _ in 0..TRIES {
            // Somebody may have taken it back already, together with the permission to do it.
            if (!self.is_held() || self.set(false)) && self.wait_for(false) {
                forget(&mut lock)?;
                break;
            }
        }
        // The lid was closed before, so nothing else would put the computer to sleep now.
        let may_sleep = !told.contains(&LEAVE) && !self.is_held();
        if may_sleep && self.is("AppleClamshellState") && !(self.has_other_display)() {
            Command::new(&self.pmset).arg("sleepnow").stdout(Stdio::null()).status()?;
        }
        Ok(())
    }

    fn is(&self, name: &'static str) -> bool {
        (self.look)(name) == Some(true)
    }

    fn is_held(&self) -> bool {
        self.is("SleepDisabled")
    }

    /// False if the system has refused.
    fn set(&self, on: bool) -> bool {
        let value = if on { "1" } else { "0" };
        let status = Command::new(&self.sudo)
            .arg("-n")
            .arg(&self.pmset)
            .args(["-a", "disablesleep", value])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status();
        match status {
            Ok(status) if status.success() => return true,
            Ok(status) => nimb_core::log_error!("pmset disablesleep {value} has failed: {status}"),
            Err(error) => nimb_core::log_error!("cannot run sudo: {error}"),
        }
        false
    }

    /// True once the system says so itself.
    fn wait_for(&self, on: bool) -> bool {
        let deadline = Instant::now() + PATIENCE;
        while self.is_held() != on {
            if Instant::now() > deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
        true
    }
}

fn forget(lock: &mut File) -> io::Result<()> {
    lock.set_len(0)?;
    lock.rewind()
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, io::Cursor, os::unix::fs::PermissionsExt};

    use super::*;

    /// A folder with a `sudo` that writes the setting into a file and a `pmset` that notes that
    /// the computer went to sleep.
    struct Fake(PathBuf);

    impl Fake {
        fn new(name: &str, sudo: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("nimb-lid-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            let program = |name: &str, script: &str| {
                let path = folder.join(name);
                fs::write(&path, format!("#!/bin/sh\ncd '{}'\n{script}\n", folder.display()))
                    .unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            };
            program("sudo", sudo);
            program("pmset", "echo \"$1\" >> slept");
            Self(folder)
        }

        fn is(&self, name: &str) -> bool {
            fs::read_to_string(self.0.join(name)).is_ok_and(|text| text.trim() == "1")
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.0.join(name), text).unwrap();
        }

        /// Returns the answer to the app.
        fn keep(&self, told: impl Read, other_display: fn() -> bool) -> Vec<u8> {
            let mut answer = Vec::new();
            let keeper = Keeper {
                sudo: self.0.join("sudo"),
                pmset: self.0.join("pmset"),
                grace: Duration::from_millis(50),
                look: |name| Some(self.is(name)),
                has_other_display: other_display,
            };
            keeper.keep(&self.0.join(LOCK), told, &mut answer).unwrap();
            answer
        }

        /// The lock names a process.
        fn has_name(&self) -> bool {
            fs::metadata(self.0.join(LOCK)).is_ok_and(|file| file.len() > 0)
        }

        fn slept(&self) -> bool {
            self.0.join("slept").exists()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const WORKS: &str = "[ \"$1 $3 $4\" = \"-n -a disablesleep\" ] && echo \"$5\" > SleepDisabled";
    const NONE: fn() -> bool = || false;

    /// Looks at the setting at the moment when the app ends.
    struct Told<'a>(&'a Fake, &'a Cell<bool>, Cursor<Vec<u8>>);

    impl Read for Told<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            assert!(!is_left_over(&self.0.0), "somebody still holds it");
            self.1.set(self.0.is("SleepDisabled") && self.0.has_name());
            self.2.read(buffer)
        }
    }

    #[test]
    fn the_setting_lasts_as_long_as_the_app() {
        // By the user, by the system, and by a crash.
        for told in [&b"s"[..], b"l", b""] {
            let fake = Fake::new("lasts", WORKS);
            let held = Cell::new(false);
            let answer = fake.keep(Told(&fake, &held, Cursor::new(told.to_vec())), NONE);
            assert_eq!(answer, [HELD]);
            assert!(held.get(), "while the app runs");
            assert!(!fake.is("SleepDisabled") && !fake.has_name());
            assert!(!fake.slept(), "the lid is open");
        }
    }

    #[test]
    fn a_closed_lid_counts_again_at_once() {
        let slept = |told: &[u8], other_display| {
            let fake = Fake::new("closed", WORKS);
            fake.write("AppleClamshellState", "1");
            fake.keep(told, other_display);
            assert!(!fake.is("SleepDisabled"));
            fake.slept()
        };
        assert!(slept(b"s", NONE) && slept(b"", NONE));
        assert!(!slept(b"l", NONE), "the system is shutting down");
        assert!(!slept(b"s", || true), "it is in use with another display");
    }

    #[test]
    fn without_the_permission_it_says_so() {
        let fake = Fake::new("refused", "exit 1");
        assert_eq!(fake.keep(&b"s"[..], NONE), [NOT_HELD]);
        assert!(!fake.is("SleepDisabled") && !fake.slept() && !fake.has_name());
    }

    #[test]
    fn the_permission_can_be_taken_back_while_it_is_used() {
        struct Farewell<'a>(&'a Fake);
        impl Read for Farewell<'_> {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                // What the script does: the setting goes, and then nobody may set it.
                self.0.write("SleepDisabled", "0");
                self.0.write("sudo", "#!/bin/sh\nexit 1\n");
                Ok(0)
            }
        }
        let fake = Fake::new("farewell", WORKS);
        assert_eq!(fake.keep(Farewell(&fake), NONE), [HELD]);
        assert!(!fake.is("SleepDisabled") && !fake.has_name(), "nothing is left over");
        for held in [true, false] {
            let script = removal_script(held);
            assert_eq!(script.contains("disablesleep 0"), held);
            let checked = Command::new("/bin/sh").args(["-n", "-c", &script]).status();
            assert!(checked.unwrap().success());
        }
    }

    #[test]
    fn a_setting_of_somebody_else_stays() {
        let fake = Fake::new("else", WORKS);
        fake.write("SleepDisabled", "1");
        assert_eq!(fake.keep(&b"s"[..], NONE), [HELD]);
        assert!(fake.is("SleepDisabled"));
        // But one that we have left behind goes.
        fake.write(LOCK, "1");
        // A program that another test starts at this moment has the lock too, until it runs.
        let deadline = Instant::now() + PATIENCE;
        while !is_left_over(&fake.0) {
            assert!(Instant::now() < deadline, "nobody holds it any more");
            thread::yield_now();
        }
        assert_eq!(fake.keep(&b"s"[..], NONE), [HELD]);
        assert!(!fake.is("SleepDisabled") && !is_left_over(&fake.0));
    }

    #[test]
    fn the_next_version_goes_on_without_a_gap() {
        let fake = Fake::new("next", "echo \"$5\" >> commands; echo \"$5\" > SleepDisabled");
        // The next one starts while the one before waits.
        struct Next;
        impl Read for Next {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Ok(0)
            }
        }
        thread::scope(|scope| {
            scope.spawn(|| fake.keep(Next, NONE));
            thread::sleep(Duration::from_millis(1));
            let lock = files::ensure_private_file(&fake.0.join(LOCK)).unwrap();
            while !is_left_over(&fake.0) {
                thread::yield_now();
            }
            lock.lock().unwrap();
            fake.write(LOCK, "next");
            // Even if it is gone by the time the first one looks.
            lock.unlock().unwrap();
            thread::sleep(Duration::from_millis(200));
            assert!(fake.is("SleepDisabled") && is_left_over(&fake.0));
        });
        assert_eq!(fs::read_to_string(fake.0.join("commands")).unwrap(), "1\n");
    }

    #[test]
    fn the_permission_covers_two_commands() {
        assert_eq!(
            permission(501),
            "#501 ALL = (root) NOPASSWD: /usr/bin/pmset -a disablesleep 1, \
             /usr/bin/pmset -a disablesleep 0"
        );
        let file = std::env::temp_dir().join(format!("nimb-rule-{}", std::process::id()));
        fs::write(&file, permission(501) + "\n").unwrap();
        let checked = Command::new("/usr/sbin/visudo").arg("-cqf").arg(&file).status().unwrap();
        fs::remove_file(&file).unwrap();
        assert!(checked.success());
        let script = Command::new("/bin/sh").args(["-n", "-c", &permission_script()]).status();
        assert!(script.unwrap().success());
    }
}
