//! Updates a trial build of NimbTray on Windows, with a server inside this program.
//!
//! - `windows_update all FOLDER` goes through every case by itself. It removes programs and settings,
//!   so it runs only on a machine of GitHub that is thrown away afterwards.
//! - Without an argument it leads a tester through two updates and writes down what has happened.
//!   Everything stays inside the folder of this program.
//!
//! `.github/workflows/windows-trial.yml` builds what both need. The address of the server and the
//! key are in `NIMBTRAY_TRIAL_UPDATES`, which has to be set while this is compiled too.

#[cfg(windows)]
fn main() {
    let mut arguments = std::env::args_os().skip(1);
    let result = match (arguments.next(), arguments.next()) {
        (None, _) => trial::lead(),
        (Some(task), Some(folder)) if task == "all" => trial::all(folder.as_ref()),
        _ => Err("windows_update [all FOLDER]".into()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("only for Windows");
}

#[cfg(windows)]
mod trial {
    use std::{
        env,
        error::Error,
        ffi::OsStr,
        fs::{self, OpenOptions},
        io::{self, BufRead, BufReader, Write},
        net::{Shutdown, TcpListener, TcpStream},
        os::windows::fs::OpenOptionsExt,
        path::{Component, Path, PathBuf},
        process::{Child, Command, Stdio},
        sync::{Arc, Mutex, PoisonError},
        thread::{self, sleep},
        time::{Duration, Instant, SystemTime},
    };

    type Result<T> = std::result::Result<T, Box<dyn Error>>;
    type Case<'a> = (&'a str, &'a dyn Fn() -> Result<()>);

    /// As the program under trial knows it.
    const TRIAL: Option<&str> = option_env!("NIMBTRAY_TRIAL_UPDATES");
    const PROGRAM: &str = "NimbTray.exe";
    const WORKSHOP: &str = ".NimbTray-update";
    const ENTRY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{F6EFE258-3B12-4E30-AF13-D189EC30CA89}_is1";
    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const QUIETLY: [&str; 3] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"];
    const PAUSE: Duration = Duration::from_millis(250);
    /// For a download from the same computer, two starts and a minute without a sign.
    const PATIENCE: Duration = Duration::from_secs(120);
    /// What a person may need until both buttons are pressed.
    const PERSON: Duration = Duration::from_secs(15 * 60);

    /// Plays GitHub for one trial build.
    #[derive(Default)]
    struct Server {
        /// The release that it shows now.
        folder: Arc<Mutex<PathBuf>>,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Server {
        fn start() -> Result<Self> {
            let address = TRIAL.and_then(|trial| trial.split(' ').next());
            let address = address.and_then(|address| address.strip_prefix("http://"));
            let listener = TcpListener::bind(address.ok_or("NIMBTRAY_TRIAL_UPDATES is not set")?)?;
            let server = Self::default();
            let (folder, asked) = (server.folder.clone(), server.asked.clone());
            thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let folder = folder.lock().unwrap_or_else(PoisonError::into_inner).clone();
                    if let Err(error) = answer(stream, &folder, &asked) {
                        eprintln!("the server could not answer: {error}");
                    }
                }
            });
            Ok(server)
        }

        /// From now on this release is the newest one.
        fn show(&self, folder: PathBuf) {
            *self.folder.lock().unwrap_or_else(PoisonError::into_inner) = folder;
            self.asked.lock().unwrap_or_else(PoisonError::into_inner).clear();
        }

        /// The paths that were asked for since then.
        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap_or_else(PoisonError::into_inner).clone()
        }

        fn was_asked_for(&self, end: &str) -> bool {
            self.asked().iter().any(|path| path.ends_with(end))
        }
    }

    fn answer(mut stream: TcpStream, folder: &Path, asked: &Mutex<Vec<String>>) -> io::Result<()> {
        let mut lines = BufReader::new(stream.try_clone()?).lines();
        let first = lines.next().ok_or(io::ErrorKind::UnexpectedEof)??;
        for line in lines {
            if line?.is_empty() {
                break;
            }
        }
        let path = first.split(' ').nth(1).unwrap_or_default().trim_start_matches('/').to_owned();
        let mut parts = Path::new(&path).components();
        let is_inside = parts.all(|part| matches!(part, Component::Normal(_)));
        let file = folder.join(&path);
        asked.lock().unwrap_or_else(PoisonError::into_inner).push(path);
        match fs::read(file) {
            Ok(bytes) if is_inside => {
                let size = bytes.len();
                let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length:";
                write!(stream, "{head} {size}\r\n\r\n")?;
                stream.write_all(&bytes)?;
            }
            _ => stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")?,
        }
        // The other side hangs up first. Otherwise Windows may drop the end of the answer.
        stream.shutdown(Shutdown::Write)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let _ = io::copy(&mut stream, &mut io::sink());
        Ok(())
    }

    /// One copy of NimbTray with data of its own.
    struct Copy {
        program: PathBuf,
        data: PathBuf,
    }

    impl Copy {
        /// Puts the files of `old` into a new folder.
        fn unpack(old: &Path, folder: &Path, data: PathBuf) -> Result<Self> {
            fs::create_dir_all(folder)?;
            fs::create_dir_all(&data)?;
            for entry in fs::read_dir(old)? {
                let entry = entry?;
                fs::copy(entry.path(), folder.join(entry.file_name()))?;
            }
            Ok(Self { program: folder.join(PROGRAM), data })
        }

        fn start(&self, arguments: &[&str]) -> Result<Child> {
            let mut command = Command::new(&self.program);
            Ok(command.arg("--data-dir").arg(&self.data).args(arguments).spawn()?)
        }

        fn version(&self) -> Option<String> {
            version(&self.program)
        }

        fn workshop(&self) -> PathBuf {
            self.program.with_file_name(WORKSHOP)
        }

        fn text(&self, name: &str) -> String {
            fs::read_to_string(self.data.join(name)).unwrap_or_default()
        }

        /// Windows lets nobody write into a program that is running.
        fn is_running(&self) -> bool {
            self.program.exists() && OpenOptions::new().write(true).open(&self.program).is_err()
        }

        fn has_failed(&self, version: &str) -> bool {
            self.text("updates.toml").contains(&format!("failed = \"{version}\""))
        }

        /// Everything that a finished update has to leave behind, also a failed one.
        fn expect(&self, version: &str) -> Result<()> {
            until("the right version is there", || self.version().as_deref() == Some(version))?;
            until("it is running", || self.is_running())?;
            until("nothing is left over", || !self.workshop().exists())?;
            sleep(Duration::from_secs(5));
            check("it keeps running", self.is_running())
        }
    }

    fn version(program: &Path) -> Option<String> {
        let output = Command::new(program).arg("--version").stdin(Stdio::null()).output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        text.trim().strip_prefix("NimbTray ").map(str::to_owned)
    }

    fn check(what: &str, holds: bool) -> Result<()> {
        if holds { Ok(()) } else { Err(format!("not true: {what}").into()) }
    }

    fn until(what: &str, holds: impl FnMut() -> bool) -> Result<()> {
        check(what, within(PATIENCE, holds))
    }

    fn within(patience: Duration, mut holds: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + patience;
        loop {
            if holds() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            sleep(PAUSE);
        }
    }

    fn until_ended(child: &mut Child) -> Result<()> {
        until("the old version ends", || matches!(child.try_wait(), Ok(Some(_))))
    }

    fn run(program: impl AsRef<OsStr>, arguments: &[&str]) -> Result<String> {
        let program = program.as_ref();
        let output = Command::new(program).args(arguments).stdin(Stdio::null()).output()?;
        if !output.status.success() {
            return Err(format!("{} ended with {}", program.display(), output.status).into());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    struct Trial {
        server: Server,
        /// The folder with the old version, its installer and the releases.
        folder: PathBuf,
        /// For the copies, with a space and letters of another alphabet in its path.
        place: PathBuf,
        old: String,
        new: String,
    }

    impl Trial {
        /// A fresh copy of the old version, while the server shows `release`.
        fn copy(&self, name: &str, release: &str) -> Result<Copy> {
            self.server.show(self.folder.join(release));
            let folder = self.place.join(name);
            let data = folder.join("data");
            Copy::unpack(&self.folder.join("old"), &folder.join("Мои программы"), data)
        }

        fn unpacked(&self) -> Result<()> {
            let copy = self.copy("unpacked", "good")?;
            until_ended(&mut copy.start(&["--update"])?)?;
            copy.expect(&self.new)?;
            let text = fs::read_to_string(copy.program.with_file_name("LICENSE.txt"))?;
            check("the texts are new as well", text.contains(&format!("trial {}", self.new)))?;
            check("nothing has failed", !copy.text("updates.toml").contains("failed"))
        }

        /// The installed program updates by itself, and for Windows it stays the same one.
        fn installed(&self) -> Result<()> {
            self.server.show(self.folder.join("good"));
            run(self.folder.join("setup.exe"), &QUIETLY)?;
            let home = |name: &str| env::var_os(name).map(PathBuf::from).ok_or("no home folder");
            let (local, roaming) = (home("LOCALAPPDATA")?, home("APPDATA")?);
            let program = local.join("Programs").join("NimbTray").join(PROGRAM);
            let copy = Copy { program, data: roaming.join("NimbTray") };
            let shortcut = roaming.join(r"Microsoft\Windows\Start Menu\Programs\NimbTray.lnk");
            check("the installer has worked", shortcut.exists())?;
            let listed =
                || run("reg", &["query", ENTRY, "/v", "DisplayVersion"]).unwrap_or_default();
            check("the old version is in the list", listed().trim().ends_with(&self.old))?;
            let start = format!("\"{}\"", copy.program.display());
            run("reg", &["add", RUN, "/v", "NimbTray", "/t", "REG_SZ", "/d", &start, "/f"])?;

            // As if the check of today had found it, so that nobody has to press anything.
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_secs();
            let list = self.folder.join("good/releases/latest/download/update.toml");
            let list = fs::read_to_string(list)?;
            fs::create_dir_all(&copy.data)?;
            let state = format!("checked = {now}\nmanifest = '''\n{list}'''\n");
            fs::write(copy.data.join("updates.toml"), state)?;
            let settings = "[updates]\ncheck = true\ninstall = true\n";
            fs::write(copy.data.join("settings.toml"), settings)?;
            until_ended(&mut Command::new(&copy.program).spawn()?)?;
            copy.expect(&self.new)?;
            until("the new version is in the list", || listed().trim().ends_with(&self.new))?;
            check("the shortcut is still there", shortcut.exists())?;
            let starts = run("reg", &["query", RUN, "/v", "NimbTray"])?;
            check("it starts with the system as before", starts.contains(&start))?;
            check("the settings are kept", copy.text("settings.toml").contains("install = true"))?;

            run(copy.program.with_file_name("unins000.exe"), &QUIETLY)?;
            until("the program can be removed", || !copy.program.exists())?;
            until("its entry is gone", || listed().is_empty())
        }

        fn broken(&self, release: &str) -> Result<()> {
            let copy = self.copy(release, release)?;
            until_ended(&mut copy.start(&["--update"])?)?;
            copy.expect(&self.old)?;
            check("the version is remembered", copy.has_failed(&self.new))?;
            check("Windows has not blocked it", !copy.text("updates.toml").contains("blocked"))
        }

        /// Another program lets everybody read the file, but not move it.
        fn held(&self) -> Result<()> {
            const FILE_SHARE_READ: u32 = 1;
            let copy = self.copy("held", "good")?;
            let mut only_reading = OpenOptions::new();
            let hold = only_reading.read(true).share_mode(FILE_SHARE_READ).open(&copy.program)?;
            until_ended(&mut copy.start(&["--update"])?)?;
            until("the version is remembered", || copy.has_failed(&self.new))?;
            drop(hold);
            copy.expect(&self.old)
        }

        /// What is not ours is not even unpacked.
        fn refused(&self, release: &str, last: &str) -> Result<()> {
            let copy = self.copy(release, release)?;
            let mut child = copy.start(&["--update"])?;
            until("the server was asked", || self.server.was_asked_for(last))?;
            sleep(Duration::from_secs(10));
            check("the old version goes on", child.try_wait()?.is_none())?;
            let has_package = self.server.was_asked_for(".zip");
            check("nothing else was asked for", has_package == last.ends_with(".zip"))?;
            check("nothing is left over", !copy.workshop().exists())?;
            check("the old version is there", copy.version().as_ref() == Some(&self.old))
        }

        /// Nobody but an administrator may change the folder.
        fn forbidden(&self) -> Result<()> {
            let copy = self.copy("forbidden", "good")?;
            let folder = copy.program.parent().ok_or("no folder")?.to_string_lossy().into_owned();
            let user = env::var("USERNAME")?;
            run("icacls", &[&folder, "/deny", &format!("{user}:(OI)(CI)(WD,AD,DE,DC)")])?;
            let mut child = copy.start(&["--update"])?;
            let asked = until("the server was asked", || self.server.was_asked_for(".minisig"));
            sleep(Duration::from_secs(10));
            let goes_on = child.try_wait()?.is_none();
            run("icacls", &[&folder, "/remove:d", &user])?;
            asked?;
            check("the old version goes on", goes_on)?;
            check("nothing was downloaded", !self.server.was_asked_for(".zip"))
        }

        /// The power was gone before the new version could remove the old one.
        fn leftovers(&self) -> Result<()> {
            let copy = self.copy("leftovers", "good")?;
            fs::create_dir(copy.workshop())?;
            fs::copy(&copy.program, copy.workshop().join("NimbTray.old.exe"))?;
            copy.start(&[])?;
            until("nothing is left over", || !copy.workshop().exists())?;
            check("it keeps running", copy.is_running())
        }
    }

    pub fn all(folder: &Path) -> Result<()> {
        if env::var_os("GITHUB_ACTIONS").is_none() {
            return Err("this removes programs and settings, so it runs only on GitHub".into());
        }
        // Not inside the folder for temporary files, because there NimbTray leaves itself alone.
        let place = env::temp_dir().with_file_name("Пробы NimbTray");
        let folder = std::path::absolute(folder)?;
        let old = version(&folder.join("old").join(PROGRAM)).ok_or("the old one does not run")?;
        let new = version(&folder.join("new").join(PROGRAM)).ok_or("the new one does not run")?;
        let trial = Trial { server: Server::start()?, folder, place, old, new };
        println!("From {} to {}", trial.old, trial.new);
        let cases: [Case<'_>; 9] = [
            ("an unpacked copy updates", &|| trial.unpacked()),
            ("an installed copy updates by itself", &|| trial.installed()),
            ("a version that ends", &|| trial.broken("ends")),
            ("a version that hangs", &|| trial.broken("hangs")),
            ("a file that cannot be replaced", &|| trial.held()),
            ("a list with another signature", &|| trial.refused("stranger", ".minisig")),
            ("a damaged package", &|| trial.refused("damaged", ".zip")),
            ("a folder of the administrator", &|| trial.forbidden()),
            ("leftovers after a power cut", &|| trial.leftovers()),
        ];
        let mut failed = 0;
        for (name, case) in cases {
            let begun = Instant::now();
            let result = case();
            let seconds = begun.elapsed().as_secs();
            // Fails when none is running.
            let _ = run("taskkill", &["/F", "/IM", PROGRAM]);
            sleep(Duration::from_secs(1));
            match result {
                Ok(()) => println!("ok      {name}, {seconds} s"),
                Err(error) => {
                    failed += 1;
                    println!("FAILED  {name}, {seconds} s: {error}");
                    println!("        asked for: {:?}", trial.server.asked());
                }
            }
        }
        if failed > 0 { Err(format!("{failed} cases have failed").into()) } else { Ok(()) }
    }

    /// 0 is off, 1 is on, 2 is watching.
    fn app_control() -> Option<String> {
        const POLICY: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\CI\Policy";
        let answer =
            run("reg", &["query", POLICY, "/v", "VerifiedAndReputablePolicyState"]).ok()?;
        answer.split_whitespace().last().map(str::to_owned)
    }

    /// Two updates with a person in front of the screen.
    pub fn lead() -> Result<()> {
        let texts: Vec<&str> = include_str!("windows_update.ru.txt").lines().collect();
        let say = |line: usize| println!("{}\n", texts.get(line).copied().unwrap_or_default());
        let program = env::current_exe()?;
        let folder = program.parent().ok_or("no folder")?;
        let server = Server::start()?;
        let system = run("cmd", &["/c", "ver"])?;
        let mut report = format!("{}\nSmart App Control: {:?}\n", system.trim(), app_control());
        for (part, release) in ["good", "ends"].into_iter().enumerate() {
            let place = folder.join(format!("part-{}", part + 1));
            if place.exists() {
                fs::remove_dir_all(&place)?;
            }
            let (old, data) = (folder.join("old"), place.join("data"));
            let copy = Copy::unpack(&old, &place.join("NimbTray"), data)?;
            server.show(folder.join(release));
            say(part * 2);
            say(part * 2 + 1);
            let before = copy.version();
            let mut child = copy.start(&["--settings", "general"])?;
            let ended = within(PERSON, || matches!(child.try_wait(), Ok(Some(_))));
            let since = Instant::now();
            if !ended {
                say(6);
            }
            let runs = ended && within(PATIENCE, || copy.is_running());
            let clean = within(Duration::from_secs(40), || !copy.workshop().exists());
            report += &format!(
                "\n== {release}\nbefore {before:?}, after {:?}\nthe old version has ended: {ended}\n\
                 running: {runs}, clean: {clean}, {} s later\nasked for: {:?}\n\
                 -- updates.toml\n{}\n-- log\n{}\n",
                copy.version(),
                since.elapsed().as_secs(),
                server.asked(),
                copy.text("updates.toml"),
                copy.text("nimbtray.log"),
            );
            // After each part, because a tester may stop after the first one.
            fs::write(folder.join("report.txt"), &report)?;
            say(4);
            within(PERSON, || !copy.is_running());
        }
        say(5);
        // Otherwise the window is gone before anybody has read it.
        let _ = io::stdin().read_line(&mut String::new());
        Ok(())
    }
}
