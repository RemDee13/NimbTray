//! Uses a finished program on Linux as a person would: presses, types, and looks at which windows
//! are there. It takes the mouse and the keyboard for some minutes.
//!
//! `cargo run -p nimb-shell --example linux_trial -- nimbtray FOLDER` leaves pictures of the screen
//! in the folder, and fails if something did not go as it should. It needs `xdotool`, `xwininfo`,
//! `xterm`, and `import` for the pictures. `TRIAL_PICTURE` is another command for a picture, for a
//! compositor whose windows X11 does not see. `TRIAL_SHORT` leaves out the pictures of all pages.
//! `TRIAL_WTYPE` is for a compositor that keeps from X11 who has the keyboard. There nobody asks
//! X11 about it, and `wtype` presses Escape through the compositor.

#[cfg(target_os = "linux")]
fn main() {
    let mut arguments = std::env::args_os().skip(1).map(std::path::PathBuf::from);
    let (Some(program), Some(folder)) = (arguments.next(), arguments.next()) else {
        eprintln!("linux_trial PROGRAM FOLDER");
        std::process::exit(2);
    };
    let failed = trial::run(&program, &folder).expect("the trial can begin");
    if failed > 0 {
        eprintln!("{failed} did not go as they should");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("only for Linux");
}

#[cfg(target_os = "linux")]
mod trial {
    use std::{
        collections::BTreeSet,
        env, fs, io,
        path::{Path, PathBuf},
        process::{Child, Command, ExitStatus, Stdio},
        thread::sleep,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    type Point = (i32, i32);

    const CLASS: &str = "io.github.remdee13.nimbtray";

    /// A window that can be seen, and its place on the display.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Seen {
        number: u32,
        left: i32,
        top: i32,
        width: i32,
        height: i32,
    }

    impl Seen {
        fn at(&self, x: i32, y: i32) -> Point {
            (self.left + x, self.top + y)
        }

        fn middle(&self) -> i32 {
            self.left + self.width / 2
        }
    }

    fn wait(milliseconds: u64) {
        sleep(Duration::from_millis(milliseconds));
    }

    /// What a command says, or nothing if it fails.
    fn said(program: &str, arguments: &[&str]) -> String {
        let output = Command::new(program).args(arguments).stderr(Stdio::null()).output();
        let output = output.map(|output| output.stdout).unwrap_or_default();
        String::from_utf8_lossy(&output).into_owned()
    }

    fn hand(arguments: &[&str]) {
        let done = Command::new("xdotool").args(arguments).status();
        if !done.is_ok_and(|status| status.success()) {
            println!("         xdotool {arguments:?} has failed");
        }
    }

    fn move_to((x, y): Point) {
        hand(&["mousemove", &x.to_string(), &y.to_string()]);
    }

    fn press(place: Point) {
        move_to(place);
        wait(60);
        hand(&["click", "1"]);
    }

    /// Whether the compositor gives the keys to a window, and X11 does not know it.
    fn asks_compositor() -> bool {
        env::var_os("TRIAL_WTYPE").is_some()
    }

    fn key(name: &str) {
        hand(&["key", name]);
    }

    fn type_text(text: &str) {
        hand(&["type", "--delay", "30", text]);
    }

    fn escape() {
        if !asks_compositor() {
            return key("Escape");
        }
        // It brings a keyboard of its own, and the compositor needs a moment to learn of it. Only
        // Escape is right: X11 goes on with the letters of the keyboard before.
        let done = Command::new("wtype").args(["-s", "800", "-k", "Escape"]).status();
        if !done.is_ok_and(|status| status.success()) {
            println!("         wtype has failed");
        }
    }

    /// Who gets the keys.
    fn focused() -> Option<u32> {
        said("xdotool", &["getwindowfocus"]).trim().parse().ok()
    }

    fn place_of(number: u32) -> Option<Seen> {
        let text = said("xwininfo", &["-id", &number.to_string()]);
        let value = |name: &str| {
            let line = text.lines().find_map(|line| line.trim().strip_prefix(name))?;
            line.trim().parse().ok()
        };
        Some(Seen {
            number,
            left: value("Absolute upper-left X:")?,
            top: value("Absolute upper-left Y:")?,
            width: value("Width:")?,
            height: value("Height:")?,
        })
    }

    const SETTINGS: &str = r#"version = 1
language = "LANGUAGE"
[search.files]
choice = "on"
asked = true
"#;

    const PAGES: [&str; 13] = [
        "home",
        "limits",
        "system",
        "timer",
        "clipboard",
        "shelf",
        "notes",
        "calendar",
        "calculator",
        "world",
        "sound",
        "load",
        "speed",
    ];

    const SETTINGS_PAGES: [&str; 29] = [
        "general",
        "appearance",
        "panel",
        "quick",
        "capsule",
        "bar",
        "notices",
        "search",
        "files",
        "translation",
        "shortcuts",
        "permissions",
        "awake",
        "sound",
        "music",
        "system",
        "cleaning",
        "presenting",
        "limits",
        "timer",
        "wheel",
        "emoji",
        "clipboard",
        "shelf",
        "notes",
        "world",
        "calendar",
        "calculator",
        "about",
    ];

    struct Trial<'a> {
        path: &'a Path,
        folder: PathBuf,
        program: Option<Child>,
        /// A window of somebody else, which a person would press to get rid of the panel.
        other: Option<Child>,
        display: Point,
        failed: usize,
        pictures: usize,
    }

    impl Drop for Trial<'_> {
        fn drop(&mut self) {
            self.stop();
            if let Some(mut other) = self.other.take() {
                let _ = other.kill();
                let _ = other.wait();
            }
        }
    }

    pub fn run(path: &Path, folder: &Path) -> io::Result<usize> {
        let size = said("xdotool", &["getdisplaygeometry"]);
        let mut size = size.split_whitespace().map_while(|number| number.parse().ok());
        let (Some(width), Some(height)) = (size.next(), size.next()) else {
            return Err(io::Error::other("there is no display"));
        };
        println!("display {width}x{height}");
        let mut trial = Trial {
            path,
            folder: std::path::absolute(folder)?,
            program: None,
            other: None,
            display: (width, height),
            failed: 0,
            pictures: 0,
        };
        // It covers the left half, and the lower right corner stays free.
        let other = Command::new("xterm").args(["-geometry", "80x24+40+160"]).spawn();
        trial.other = other.map_err(|error| println!("no other window: {error}")).ok();
        wait(1500);
        trial.start("english", &[])?;
        if !trial.begin() {
            return Ok(trial.failed);
        }
        trial.panel();
        trial.idle();
        trial.typing()?;
        trial.search()?;
        trial.timer()?;
        trial.settings()?;
        trial.bar()?;
        if env::var_os("TRIAL_SHORT").is_none() {
            trial.look_around()?;
        }
        Ok(trial.failed)
    }

    impl Trial<'_> {
        fn data(&self, language: &str) -> PathBuf {
            self.folder.join("data").join(language)
        }

        fn start(&mut self, language: &str, arguments: &[&str]) -> io::Result<()> {
            self.stop();
            let data = self.data(language);
            fs::create_dir_all(&data)?;
            fs::write(data.join("settings.toml"), SETTINGS.replace("LANGUAGE", language))?;
            let mut program = Command::new(self.path);
            program.arg("--allow-multiple").arg("--data-dir").arg(&data).args(arguments);
            self.program = Some(program.spawn()?);
            Ok(())
        }

        /// The status of a program that has ended by itself, which it never should.
        fn ended(&mut self) -> Option<ExitStatus> {
            self.program.as_mut()?.try_wait().ok()?
        }

        fn stop(&mut self) {
            if let Some(mut program) = self.program.take() {
                // It may have ended by itself.
                let _ = program.kill();
                let _ = program.wait();
            }
        }

        /// Waits for something that should happen soon.
        fn soon(&self, seconds: u64, is_so: impl Fn(&Self) -> bool) -> bool {
            let begun = Instant::now();
            while !is_so(self) {
                if begun.elapsed() > Duration::from_secs(seconds) {
                    return false;
                }
                wait(100);
            }
            true
        }

        /// All windows of the program that can be seen, the upper one first.
        fn windows(&self) -> Vec<Seen> {
            let found = said("xdotool", &["search", "--onlyvisible", "--class", CLASS]);
            let mut found: Vec<_> = found
                .lines()
                .filter_map(|line| place_of(line.trim().parse().ok()?))
                .filter(|seen| seen.width > 16)
                .collect();
            found.sort_by_key(|seen| (seen.top, seen.width));
            found
        }

        /// The small window at the upper edge. It changes its size with what it shows.
        fn island(&self) -> Option<Seen> {
            self.windows().first().copied()
        }

        /// The largest window beside the island.
        fn open(&self) -> Option<Seen> {
            self.windows().into_iter().skip(1).max_by_key(|seen| seen.height)
        }

        fn has_keyboard(&self, window: Option<Seen>) -> bool {
            window.is_some_and(|seen| focused() == Some(seen.number))
        }

        fn check_keyboard(&mut self, what: &str, window: Option<Seen>) {
            if asks_compositor() {
                println!("skip   {what}: only what somebody types shows it here");
            } else {
                let has = self.has_keyboard(window);
                self.check(what, has);
            }
        }

        fn check(&mut self, what: &str, is_right: bool) -> bool {
            println!("{} {what}", if is_right { "ok    " } else { "FAILED" });
            println!("         keyboard {:?}", focused());
            for seen in self.windows() {
                println!("         {seen:?}");
            }
            if let Some(status) = self.ended() {
                println!("         the program has ended, {status}");
            }
            self.failed += usize::from(!is_right);
            is_right
        }

        fn begin(&mut self) -> bool {
            let is_there = self.soon(40, |trial| trial.island().is_some());
            // Everything else begins a moment after the first window.
            wait(4000);
            self.picture("start");
            if !self.check("the island is there", is_there) {
                return false;
            }
            let Some(island) = self.island() else { return false };
            self.check("it is at the upper edge", island.top < 60);
            let aside = (island.middle() - self.display.0 / 2).abs();
            self.check("it is in the middle", aside <= 2);
            let is_quiet = !self.has_keyboard(Some(island));
            self.check("it does not take the keyboard", is_quiet);
            true
        }

        fn press_island(&self) {
            if let Some(island) = self.island() {
                press(island.at(island.width / 2, 10));
            }
        }

        fn press_outside(&self) {
            press((80, 260));
            wait(1200);
        }

        fn panel(&mut self) {
            for round in 1..=2 {
                self.press_outside();
                let before = focused();
                self.press_island();
                wait(1200);
                self.picture("panel");
                let open = self.open();
                if self.check(
                    &format!("{round}: a press on the island opens the panel"),
                    open.is_some(),
                ) && let Some(panel) = open
                {
                    self.check_keyboard(&format!("{round}: the panel has the keyboard"), open);
                    let aside = (panel.middle() - self.display.0 / 2).abs();
                    self.check(&format!("{round}: it is in the middle"), aside <= 2);
                    let below = self.island().map(|island| panel.top - island.top);
                    let is_below = below.is_some_and(|below| (20..50).contains(&below));
                    self.check(&format!("{round}: it is right below the island"), is_below);
                    // The empty edges, so that nothing else happens.
                    press(panel.at(14, panel.height - 8));
                    wait(700);
                    let stays = self.open().is_some();
                    self.check(&format!("{round}: it stays after a press into it"), stays);
                }
                self.press_outside();
                let away = self.open().is_none();
                self.check(&format!("{round}: a press outside closes it"), away);
                let back = focused() == before;
                self.check(&format!("{round}: the other window has the keyboard again"), back);
            }

            self.press_island();
            wait(1200);
            escape();
            wait(1200);
            let away = self.open().is_none();
            self.check("Escape closes it", away);

            self.press_island();
            wait(1200);
            // Nothing is there, so no window gets the keyboard instead.
            press((self.display.0 - 20, self.display.1 - 20));
            wait(1200);
            let away = self.open().is_none();
            self.check("a press on the empty desktop closes it", away);
            self.picture("closed");
            if !away {
                key("Escape");
                wait(1000);
            }
        }

        /// What it costs while nobody uses it. Only numbers, because the build for tests is slower.
        fn idle(&mut self) {
            let Some(number) = self.program.as_ref().map(Child::id) else { return };
            let ticks = || {
                let text = fs::read_to_string(format!("/proc/{number}/stat")).unwrap_or_default();
                let after = text.rsplit_once(')').map(|(_, after)| after.to_owned());
                let words = after.unwrap_or_default();
                let words = words.split_whitespace().skip(11).take(2);
                words.filter_map(|word| word.parse::<u64>().ok()).sum::<u64>()
            };
            move_to((self.display.0 / 2, self.display.1 - 90));
            wait(3000);
            let before = ticks();
            wait(20_000);
            println!("idle: {} hundredths of a second in 20 seconds", ticks() - before);
            let memory = fs::read_to_string(format!("/proc/{number}/smaps_rollup"));
            for line in memory.unwrap_or_default().lines() {
                if line.starts_with("Pss:") || line.starts_with("Private_Dirty:") {
                    println!("idle: {line}");
                }
            }
            // What the packages have to bring along.
            let maps = fs::read_to_string(format!("/proc/{number}/maps")).unwrap_or_default();
            let files = maps.lines().filter_map(|line| line.split_whitespace().nth(5));
            let names = files.filter_map(|path| Path::new(path).file_name()?.to_str());
            let libraries: BTreeSet<_> = names.filter(|name| name.contains(".so")).collect();
            println!("idle: libraries {libraries:?}");
            let threads = fs::read_dir(format!("/proc/{number}/task"));
            for thread in threads.into_iter().flatten().flatten() {
                let name = fs::read_to_string(thread.path().join("comm")).unwrap_or_default();
                println!("idle: thread {}", name.trim());
            }
        }

        fn typing(&mut self) -> io::Result<()> {
            const NOTE: &str = "written by the trial";

            self.start("english", &["--open", "--page", "notes"])?;
            self.soon(40, |trial| trial.open().is_some());
            wait(3000);
            if let Some(panel) = self.open() {
                // It has come without a press, so somebody else has the keyboard until this one.
                press(panel.at(80, 79));
                wait(1000);
                type_text(NOTE);
                wait(4000);
            }
            self.picture("notes");
            let kept = holds(&self.data("english"), NOTE);
            self.check("a note is typed and kept", kept);

            self.start("english", &["--open", "--page", "calculator"])?;
            self.soon(40, |trial| trial.open().is_some());
            wait(3000);
            if let Some(panel) = self.open() {
                press(panel.at(panel.width / 2, 86));
                wait(500);
            }
            type_text("12*12+6");
            wait(1000);
            self.picture("calculator");
            let open = self.open().is_some();
            self.check("the calculator stays open while somebody types", open);
            Ok(())
        }

        fn search(&mut self) -> io::Result<()> {
            let started = self.folder.join("started by the search");
            let own = env::var_os("XDG_DATA_HOME").map(PathBuf::from);
            let own = own.or_else(|| Some(env::home_dir()?.join(".local/share")));
            let apps = own.unwrap_or_default().join("applications");
            fs::create_dir_all(&apps)?;
            let text = format!(
                "[Desktop Entry]\nType=Application\nName=Trial program\n\
                 Name[ru]=Пробная программа\nExec=touch \"{}\" %U\n",
                started.display()
            );
            let entry = apps.join("nimbtray-trial.desktop");
            fs::write(&entry, text)?;

            self.start("english", &["--search"])?;
            self.soon(40, |trial| trial.open().is_some());
            wait(3000);
            self.picture("search");
            let open = self.open();
            let is_line = |seen: Seen| seen.width > 600 && (50..80).contains(&seen.height);
            self.check("the search is one line", open.is_some_and(is_line));
            self.check_keyboard("the search has the keyboard", open);
            type_text("trial");
            wait(3000);
            self.picture("search");
            let has_rows = |seen: Seen| seen.width > 600 && seen.height > 120;
            let open = self.open();
            self.check("it grows with what it finds", open.is_some_and(has_rows));
            type_text(" program");
            wait(2000);
            self.picture("search");
            key("Return");
            let has_run = self.soon(5, |_| started.exists());
            self.check("Return starts the application", has_run);
            fs::remove_file(entry)?;
            let away = self.soon(5, |trial| trial.open().is_none());
            self.check("the search goes away after that", away);

            self.start("english", &["--search"])?;
            self.soon(40, |trial| trial.open().is_some());
            wait(3000);
            type_text("trial notes");
            wait(4000);
            self.picture("search");
            key("ctrl+Return");
            // Nobody answers the question here, but the bus has heard it.
            let asked = self.folder.join("bus.txt");
            let is_asked = self.soon(5, |_| {
                let text = fs::read_to_string(&asked).unwrap_or_default();
                text.contains("ShowItems") && text.contains("trial%20notes.txt")
            });
            self.check("a file manager is asked to show a file", is_asked);
            let opened = self.folder.join("opened.txt");
            let has_opened = self.soon(5, |_| {
                let text = fs::read_to_string(&opened).unwrap_or_default();
                text.lines().any(|line| Path::new(line).is_dir())
            });
            self.check("without one the folder opens", has_opened);
            Ok(())
        }

        /// A timer that was running when the program ended, so that nobody has to wait a minute.
        fn timer(&mut self) -> io::Result<()> {
            self.stop();
            let data = self.data("english");
            fs::create_dir_all(&data)?;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let end = now + Duration::from_secs(20);
            fs::write(data.join("timer"), format!("running timer {} 60000\n", end.as_millis()))?;
            self.start("english", &[])?;
            self.soon(15, |trial| trial.island().is_some());
            wait(3000);
            self.picture("timer");
            let rang = self.soon(30, |trial| trial.windows().len() > 1);
            let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let late = at.as_secs_f64() - end.as_secs_f64();
            println!("         {late:.1} s after the end");
            wait(1200);
            self.picture("timer");
            self.check("the timer rings at its end", rang && (-0.5..4.0).contains(&late));
            let whole = self.open().is_some_and(|seen| seen.width > 250 && seen.height > 40);
            self.check("its banner is whole", whole);
            let island = self.island();
            let is_quiet = !self.windows().iter().any(|seen| self.has_keyboard(Some(*seen)));
            self.check("its banner does not take the keyboard", island.is_some() && is_quiet);
            self.stop();
            // The next part begins without it.
            let _ = fs::remove_file(data.join("timer"));
            Ok(())
        }

        fn settings(&mut self) -> io::Result<()> {
            self.start("english", &["--settings", "general"])?;
            let open = self.soon(40, |trial| trial.open().is_some());
            wait(3000);
            self.picture("settings");
            self.check("the settings open", open);
            self.check_keyboard("the settings have the keyboard", self.open());
            self.press_outside();
            let stays = self.open().is_some();
            self.check("they stay after a press on another window", stays);
            Ok(())
        }

        /// A bar of the desktop comes and goes, and the island makes room for it.
        fn bar(&mut self) -> io::Result<()> {
            let Ok(bar) = env::var("TRIAL_BAR") else { return Ok(()) };
            self.start("english", &[])?;
            self.soon(40, |trial| trial.island().is_some());
            wait(4000);
            let free = self.island().map(|island| island.top);
            let mut bar = Command::new("sh").args(["-c", &format!("exec {bar}")]).spawn()?;
            let moved = self.soon(10, |trial| {
                trial.island().is_some_and(|island| Some(island.top) > free && island.top > 15)
            });
            wait(1000);
            self.picture("bar");
            self.check("the island goes below a bar", moved);
            bar.kill()?;
            bar.wait()?;
            let back = self.soon(10, |trial| trial.island().map(|island| island.top) == free);
            self.check("it goes back to the edge without one", back && free.is_some());
            Ok(())
        }

        /// Pictures of everything, in the longer language.
        fn look_around(&mut self) -> io::Result<()> {
            move_to((self.display.0 / 8, self.display.1 - 30));
            let pages = PAGES.map(|page| (vec!["--open", "--page", page], page));
            let settings = SETTINGS_PAGES.map(|page| (vec!["--settings", page], page));
            for (arguments, page) in pages.into_iter().chain(settings) {
                self.start("russian", &arguments)?;
                self.soon(8, |trial| trial.open().is_some());
                wait(2000);
                self.picture(&format!("{}-{page}", arguments[0].trim_start_matches('-')));
                let open = self.open().is_some();
                self.check(&format!("{arguments:?} opens a window"), open);
            }
            self.stop();
            Ok(())
        }

        fn picture(&mut self, name: &str) {
            self.pictures += 1;
            let path = self.folder.join(format!("{:02}-{name}.png", self.pictures));
            let own = env::var("TRIAL_PICTURE");
            let command = own.as_deref().unwrap_or("import -window root \"$1\"");
            let words = ["20", "sh", "-c", command, "sh"];
            let done = Command::new("timeout").args(words).arg(path).status();
            if !done.is_ok_and(|status| status.success()) {
                println!("         no picture of {name}");
            }
        }
    }

    /// Whether a file in this folder has this text.
    fn holds(folder: &Path, text: &str) -> bool {
        let inside = fs::read_dir(folder).into_iter().flatten().flatten();
        inside.map(|entry| entry.path()).any(|path| {
            if path.is_dir() {
                holds(&path, text)
            } else {
                fs::read_to_string(path).is_ok_and(|inside| inside.contains(text))
            }
        })
    }
}
