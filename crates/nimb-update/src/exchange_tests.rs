//! The replacing with small files in a folder of its own. Where a program has to run, a script
//! plays its part, so these tests need a system that starts scripts. On Windows the trial in
//! `.github/workflows/windows-trial.yml` does the same with real programs.

use super::*;

const NAME: &str = "NimbTray-9.0.0-windows-x64";
const VERSION: Version = Version(9, 0, 0);
const QUICK: Patience =
    Patience { file: Duration::from_millis(300), start: Duration::from_millis(1500) };

/// An installed old version, with a space and letters of another alphabet in its path.
struct Place {
    root: PathBuf,
}

impl Place {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("nimb-exchange-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let place = Self { root };
        fs::create_dir_all(place.data()).unwrap();
        fs::create_dir_all(place.program().parent().unwrap()).unwrap();
        fs::write(place.program(), "old").unwrap();
        fs::write(place.text(), "old text").unwrap();
        place
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn program(&self) -> PathBuf {
        self.root.join("Мои программы").join(PROGRAM)
    }

    fn text(&self) -> PathBuf {
        self.program().with_file_name("LICENSE.txt")
    }

    fn workshop(&self) -> PathBuf {
        workshop(&self.program()).unwrap()
    }

    /// What `prepare` leaves behind, without the download and the look at the new version.
    fn prepared(&self, program: &str) -> Prepared {
        let fresh = self.workshop().join(NEW).join(NAME);
        fs::create_dir_all(&fresh).unwrap();
        fs::write(fresh.join(PROGRAM), program).unwrap();
        fs::write(fresh.join("LICENSE.txt"), "new text").unwrap();
        Prepared {
            data: self.data(),
            program: self.program(),
            workshop: self.workshop(),
            fresh,
            version: VERSION,
            form: Form::Archive,
            patience: QUICK,
            keep: false,
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn the_programs_trade_places_and_back() {
    let place = Place::new("swap");
    let prepared = place.prepared("new");
    assert_eq!(prepared.version(), VERSION);
    prepared.go_back().unwrap();
    assert_eq!(read(&place.program()), "old", "nothing to take back");
    prepared.swap().unwrap();
    assert_eq!(read(&place.program()), "new");
    assert_eq!(read(&prepared.old()), "old");
    prepared.go_back().unwrap();
    assert_eq!(read(&place.program()), "old");
    drop(prepared);
    assert!(!place.workshop().exists());
}

#[test]
fn an_appimage_takes_the_place_in_one_step() {
    let place = Place::new("image");
    let mut prepared = place.prepared("new");
    prepared.form = Form::Image;
    prepared.swap().unwrap();
    assert_eq!(read(&place.program()), "new");
    assert_eq!(read(&prepared.old()), "old");
    prepared.go_back().unwrap();
    assert_eq!(read(&place.program()), "old");
    assert!(!prepared.old().exists());

    // The download is the program itself, and may be started like the old one.
    let archive = place.workshop().join(DOWNLOAD);
    fs::write(&archive, "downloaded").unwrap();
    prepared.fresh = place.workshop().join("other");
    prepared.unpack(&archive, NAME).unwrap();
    let fresh = prepared.fresh.join(PROGRAM);
    assert_eq!(read(&fresh), "downloaded");
    let rights = |path: &Path| fs::metadata(path).unwrap().permissions();
    assert_eq!(rights(&fresh), rights(&place.program()));
}

#[test]
fn the_old_program_comes_back_when_the_new_one_has_vanished() {
    let place = Place::new("vanished");
    let prepared = place.prepared("new");
    prepared.swap().unwrap();
    fs::remove_file(place.program()).unwrap();
    prepared.go_back().unwrap();
    assert_eq!(read(&place.program()), "old");

    // Or before the two have traded places.
    let prepared = place.prepared("new");
    fs::remove_file(prepared.fresh.join(PROGRAM)).unwrap();
    let error = prepared.swap().unwrap_err();
    assert_eq!(problem(Form::Archive, &error), Problem::Blocked);
    assert_eq!(read(&place.program()), "old");
}

#[test]
fn leftovers_go_unless_a_new_version_is_on_its_way() {
    let place = Place::new("leftovers");
    let updates = Updates::new(place.data());
    remove_leftovers(&updates, &place.program());
    let mut prepared = place.prepared("new");
    prepared.keep = true;
    drop(prepared);
    *updates.in_use.lock().unwrap() = true;
    remove_leftovers(&updates, &place.program());
    assert!(place.workshop().exists());
    *updates.in_use.lock().unwrap() = false;
    remove_leftovers(&updates, &place.program());
    assert!(!place.workshop().exists());
    assert_eq!(read(&place.program()), "old");
}

#[test]
fn a_file_with_our_name_is_not_removed() {
    let place = Place::new("foreign");
    fs::write(place.workshop(), "somebody else's").unwrap();
    assert!(clean(&place.workshop()).is_err());
    assert_eq!(read(&place.workshop()), "somebody else's");
}

#[test]
fn whoever_holds_a_file_is_waited_for() {
    let mut tries = 0;
    let action = || {
        tries += 1;
        if tries < 3 { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(()) }
    };
    patiently(Duration::from_secs(10), action).unwrap();
    assert_eq!(tries, 3);
    // What is not there will not come.
    let begun = Instant::now();
    assert!(patiently(Duration::from_secs(10), || Err(io::ErrorKind::NotFound.into())).is_err());
    assert!(begun.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_refusal_of_windows_is_told_apart() {
    for code in BLOCKED {
        let expected = if cfg!(windows) { Problem::Blocked } else { Problem::NotInstalled };
        let error = io::Error::from_raw_os_error(code);
        assert_eq!(problem(Form::Archive, &error), expected, "{code}");
    }
    for kind in [io::ErrorKind::TimedOut, io::ErrorKind::StorageFull] {
        assert_eq!(problem(Form::Archive, &kind.into()), Problem::NotInstalled);
    }
    assert_eq!(problem(Form::Image, &io::ErrorKind::NotFound.into()), Problem::NotInstalled);
}

#[test]
fn the_archive_is_unpacked_through_the_input() {
    let place = Place::new("archive");
    let source = place.root.join("source");
    fs::create_dir_all(source.join(NAME)).unwrap();
    for (name, text) in [(PROGRAM, "packed"), ("LICENSE.txt", "new text")] {
        fs::write(source.join(NAME).join(name), text).unwrap();
    }
    fs::create_dir_all(place.workshop()).unwrap();
    let archive = place.workshop().join(DOWNLOAD);
    // As `cargo xtask package` makes it.
    let mut pack = Command::new(tar().unwrap());
    pack.args(["-a", "-c", "-f", DOWNLOAD, NAME]).current_dir(&source);
    tool::answer(&mut pack).unwrap();
    fs::rename(source.join(DOWNLOAD), &archive).unwrap();

    let mut prepared = place.prepared("other");
    fs::remove_dir_all(place.workshop().join(NEW)).unwrap();
    prepared.fresh = place.workshop().join(NEW);
    prepared.unpack(&archive, NAME).unwrap();
    assert_eq!(read(&prepared.fresh.join(PROGRAM)), "packed");
    assert_eq!(read(&prepared.fresh.join("LICENSE.txt")), "new text");
    assert!(!archive.exists());

    fs::write(&archive, "no archive").unwrap();
    prepared.fresh = place.workshop().join("broken");
    assert_eq!(prepared.unpack(&archive, NAME), Err(Problem::NotInstalled));
}

#[cfg(unix)]
mod with_scripts {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    impl Place {
        fn log(&self) -> PathBuf {
            self.root.join("log")
        }

        fn state(&self) -> (Option<String>, bool) {
            let state = State::load(&self.data());
            (state.failed, state.blocked)
        }

        /// A program that writes down how it was started, and then does `then`.
        fn script(&self, name: &str, then: &str) -> String {
            format!(
                "#!/bin/sh\n[ \"$1\" = --version ] && {{ echo 'NimbTray 9.0.0'; exit; }}\n\
                 echo \"{name} $*\" >> '{}'\n{then}\n",
                self.log().display()
            )
        }

        fn sign(&self, word: &str) -> String {
            format!("echo \"$$ {word}\" > '{}/update-handover'", self.data().display())
        }

        fn started(&self, program: &str) -> Prepared {
            fs::write(self.program(), self.script("old", "")).unwrap();
            allow(&self.program());
            let prepared = self.prepared(program);
            allow(&prepared.fresh.join(PROGRAM));
            prepared
        }

        /// The starts so far, as soon as there are so many.
        fn starts(&self, count: usize) -> Vec<String> {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let log = fs::read_to_string(self.log()).unwrap_or_default();
                let starts: Vec<_> = log.lines().map(str::to_owned).collect();
                if starts.len() >= count || Instant::now() > deadline {
                    return starts;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    }

    fn allow(program: &Path) {
        fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn patient(mut prepared: Prepared) -> Prepared {
        // A busy computer may need a while to start a script.
        prepared.patience.start = Duration::from_secs(30);
        prepared
    }

    #[test]
    fn a_version_that_runs_stays() {
        let place = Place::new("runs");
        let new = place.script("new", &place.sign("running"));
        let prepared = patient(place.started(&new));
        prepared.inspect().unwrap();
        prepared.install(&["--open".into()]);
        assert_eq!(place.starts(1), ["new --open --after-update"]);
        assert_eq!(read(&place.program()), new);
        assert_eq!(read(&place.text()), "new text");
        assert_eq!(place.state(), (None, false));
        assert_eq!(handover::read(&place.data()), None);
        // The old program still runs from there, and the new one removes it.
        assert!(place.workshop().join(OLD).exists());
        remove_leftovers(&Updates::new(place.data()), &place.program());
        assert!(!place.workshop().exists());
    }

    #[test]
    fn a_version_that_ends_makes_room_for_the_old_one() {
        let place = Place::new("ends");
        let new = place.script("new", &format!("{}; exit 1", place.sign("started")));
        patient(place.started(&new)).install(&["--open".into()]);
        assert_eq!(place.starts(2), ["new --open --after-update", "old --open"]);
        assert_eq!(read(&place.program()), place.script("old", ""));
        assert_eq!(read(&place.text()), "old text");
        assert_eq!(place.state(), (Some("9.0.0".into()), false));
        assert!(!place.workshop().exists());
    }

    #[test]
    fn a_version_that_hangs_is_stopped() {
        let place = Place::new("hangs");
        let new = place.script("new", &format!("{}; exec sleep 60", place.sign("started")));
        let begun = Instant::now();
        place.started(&new).install(&[]);
        assert!(begun.elapsed() < Duration::from_secs(40));
        assert_eq!(place.starts(2).last().unwrap().trim(), "old");
        assert_eq!(read(&place.program()), place.script("old", ""));
        assert_eq!(place.state(), (Some("9.0.0".into()), false));
    }

    #[test]
    fn an_appimage_goes_the_same_way() {
        let place = Place::new("image-runs");
        let new = place.script("new", &place.sign("running"));
        let mut prepared = patient(place.started(&new));
        prepared.form = Form::Image;
        prepared.install(&[]);
        assert_eq!(place.starts(1), ["new --after-update"]);
        assert_eq!(read(&place.program()), new);
        assert_eq!(read(&place.text()), "old text", "whatever lies beside it is not ours");
        remove_leftovers(&Updates::new(place.data()), &place.program());
        assert!(!place.workshop().exists());

        let place = Place::new("image-ends");
        let mut prepared = patient(place.started("#!/bin/sh\nexit 1\n"));
        prepared.form = Form::Image;
        prepared.install(&[]);
        assert_eq!(place.starts(1), ["old "]);
        assert_eq!(read(&place.program()), place.script("old", ""));
        assert!(!place.workshop().exists());
    }

    #[test]
    fn whatever_the_new_version_has_started_is_stopped_too() {
        let place = Place::new("group");
        let inner = place.root.join("inner");
        let then = format!("sleep 60 & echo $! > '{}'; wait", inner.display());
        place.started(&place.script("new", &then)).install(&[]);
        let inner: i32 = read(&inner).trim().parse().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        // SAFETY: a plain system call that only asks whether there is such a process.
        while unsafe { libc::kill(inner, 0) } == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: the same.
        assert_ne!(unsafe { libc::kill(inner, 0) }, 0);
    }

    #[test]
    fn a_program_that_vanishes_before_its_start_counts_as_blocked() {
        let place = Place::new("taken");
        let prepared = place.started("");
        fs::remove_file(prepared.fresh.join(PROGRAM)).unwrap();
        assert_eq!(prepared.inspect(), Err(Problem::Blocked));
        prepared.install(&[]);
        assert_eq!(place.starts(1), ["old "]);
        assert_eq!(place.state(), (Some("9.0.0".into()), true));
    }

    #[test]
    fn where_nothing_may_be_changed_the_old_version_goes_on() {
        let place = Place::new("read-only");
        let new = place.script("new", &place.sign("running"));
        let prepared = place.started(&new);
        let folder = place.program().parent().unwrap().to_owned();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        prepared.install(&[]);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(place.starts(1), ["old "]);
        assert_eq!(place.state(), (Some("9.0.0".into()), false));
    }

    #[test]
    fn another_version_than_promised_is_refused() {
        let place = Place::new("mistake");
        let new = place.script("new", "").replace("9.0.0", "8.0.0");
        assert_eq!(place.started(&new).inspect(), Err(Problem::NotInstalled));
        let fails = "#!/bin/sh\nexit 3\n";
        assert_eq!(place.started(fails).inspect(), Err(Problem::NotInstalled));
        assert_eq!(read(&place.program()), place.script("old", ""));
    }
}
