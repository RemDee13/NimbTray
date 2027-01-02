//! What the computer and the rest of the desktop have to do with the program.

use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
};

use super::*;

/// What a program looks like that has too much to do.
const BUSY: &str = "trial-burner";
/// The quick buttons of the home page, from its left side, and how far they are from its end.
const AWAKE: i32 = 268;
const BUTTONS: i32 = 202;
/// The same for the player, from the upper edge.
const PAUSE: i32 = 568;
const NEXT: i32 = 608;
const PLAYER: i32 = 96;
/// The class of the windows of the portal.
const CHOOSER: &str = "xdg-desktop-portal-gtk";

/// Another program that belongs to the trial, and what it writes.
pub(super) struct Helper {
    child: Child,
    said: PathBuf,
}

impl Helper {
    pub(super) fn lines(&self) -> String {
        fs::read_to_string(&self.said).unwrap_or_default()
    }

    pub(super) fn tell(&mut self, line: &str) {
        let told = self.child.stdin.as_mut().map(|input| writeln!(input, "{line}"));
        if !matches!(told, Some(Ok(()))) {
            println!("         nobody hears {line}");
        }
    }

    pub(super) fn says(&self, word: &str) -> bool {
        self.lines().lines().any(|line| line.split_whitespace().next() == Some(word))
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        println!("         {} said:", self.said.display());
        for line in self.lines().lines() {
            println!("           {line}");
        }
    }
}

/// Whether logind knows that the program forbids this.
pub(super) fn holds(what: &str) -> bool {
    let held = said("systemd-inhibit", &["--list", "--no-legend", "--no-pager"]);
    held.lines().any(|line| line.contains("NimbTray") && line.contains(what))
}

fn holds_text(file: &Path, text: &str) -> bool {
    fs::read_to_string(file).is_ok_and(|inside| inside.contains(text))
}

/// Returns whether logind takes the lid for a closed one, and whether it has done something. In the
/// trial that is only a wish to lock the screen, which nobody fulfils.
fn move_lid(lid: &mut Helper, close: bool) -> io::Result<(bool, bool)> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    if let Some(input) = &mut lid.child.stdin {
        writeln!(input, "{}", if close { "close" } else { "open" })?;
    }
    wait(3000);
    let service = ["org.freedesktop.login1", "/org/freedesktop/login1"];
    let property = ["org.freedesktop.login1.Manager", "LidClosed"];
    let closed = said("busctl", &[&["get-property"], &service[..], &property].concat());
    let since = format!("@{}.{:03}", now.as_secs(), now.subsec_millis());
    let journal = ["journalctl", "--unit", "systemd-logind", "--no-pager", "--since", &since];
    let journal = said("sudo", &journal);
    println!("         lid {}, {}", closed.trim(), journal.trim());
    Ok((closed.contains("true"), journal.contains("Locking")))
}

/// Hundredths of a second that a process has worked.
fn worked(number: u32) -> u64 {
    let text = fs::read_to_string(format!("/proc/{number}/stat")).unwrap_or_default();
    let after = text.rsplit_once(')').map(|(_, after)| after.to_owned()).unwrap_or_default();
    let words = after.split_whitespace().skip(11).take(2);
    words.filter_map(|word| word.parse::<u64>().ok()).sum()
}

fn worked_during(number: u32, milliseconds: u64) -> u64 {
    let before = worked(number);
    wait(milliseconds);
    worked(number) - before
}

/// The processor cores that a process may use.
fn cores_of(number: u32) -> String {
    let text = fs::read_to_string(format!("/proc/{number}/status")).unwrap_or_default();
    let line = text.lines().find_map(|line| line.strip_prefix("Cpus_allowed_list:"));
    line.unwrap_or_default().trim().to_owned()
}

/// Whether the desktop tells which program is in front.
fn knows_front() -> bool {
    !(is_on_gnome() && env::var_os("WAYLAND_DISPLAY").is_some())
}

/// Puts a window in front, as a list of windows does. Sway only marks one that asks for that.
fn bring(window: &str) {
    if env::var_os("SWAYSOCK").is_some() {
        said("swaymsg", &[&format!("[id={window}] focus")]);
    } else {
        said("xdotool", &["windowactivate", window]);
    }
    wait(1500);
    println!("         {window} is in front, the keyboard has {:?}", focused());
}

/// Does not wait for whoever still has the output.
fn first_line(program: &str, arguments: &[&str]) -> String {
    let mut line = String::new();
    let child = Command::new(program).args(arguments).stdout(Stdio::piped()).spawn();
    if let Ok(mut child) = child {
        if let Some(output) = child.stdout.take() {
            let _ = BufReader::new(output).read_line(&mut line);
        }
        let _ = child.wait();
    }
    line
}

/// The time as the logs of the AI tools have it.
fn time_now() -> String {
    said("date", &["--utc", "+%Y-%m-%dT%H:%M:%S.000Z"]).trim().to_owned()
}

impl Trial<'_> {
    /// Everything here needs a service of the desktop.
    pub(super) fn desk(&mut self) -> io::Result<()> {
        if let Some(desk) = env::var_os("TRIAL_DESK").map(PathBuf::from) {
            self.icon(&desk)?;
            self.music(&desk)?;
        }
        self.colours()?;
        self.choose()
    }

    /// Everything here needs a service of the system.
    pub(super) fn computer(&mut self) -> io::Result<()> {
        self.awake()?;
        self.work_of_ai()?;
        self.battery()?;
        self.busy()?;
        self.relief()
    }

    pub(super) fn help(&self, desk: &Path, what: &str, arguments: &[&Path]) -> io::Result<Helper> {
        let said = self.folder.join(format!("desk-{what}.txt"));
        let output = File::create(&said)?;
        let errors = output.try_clone()?;
        let mut program = Command::new(desk);
        program.arg(what).args(arguments).stdin(Stdio::piped()).stdout(output).stderr(errors);
        Ok(Helper { child: program.spawn()?, said })
    }

    /// Presses a place of the home page that is counted from its lower edge.
    fn press_button(&self, across: i32) {
        if let Some(panel) = self.open() {
            press(panel.at(across, panel.height - BUTTONS));
            wait(1500);
        }
    }

    fn press_player(&self, across: i32) {
        if let Some(panel) = self.open() {
            press(panel.at(across, PLAYER));
            wait(1500);
        }
    }

    fn icon(&mut self, desk: &Path) -> io::Result<()> {
        self.start("english", &[])?;
        self.soon(40, |trial| trial.island().is_some());
        wait(3000);
        // Programs start before the bar of the desktop at every login.
        let bar = self.help(desk, "bar", &[])?;
        let came = self.soon(10, |_| bar.says("icon") && bar.says("picture"));
        self.check("the icon comes when there is a bar", came);
        let lines = bar.lines();
        let line = lines.lines().find(|line| line.starts_with("icon ")).unwrap_or_default();
        let words: Vec<_> = line.split_whitespace().collect();
        if let [_, owner, path, menu, ..] = words[..] {
            let call = |path: &str, method: &str, words: &[&str]| {
                let call = ["call", "--session", "--dest", owner, "--object-path", path];
                let arguments = [&call[..], &["--method", method], words].concat();
                said("gdbus", &arguments)
            };
            call(path, "org.kde.StatusNotifierItem.Activate", &["10", "10"]);
            let open = self.soon(5, |trial| trial.open().is_some());
            self.check("a press on the icon opens the panel", open);
            self.press_outside();
            let layout = "com.canonical.dbusmenu.GetLayout";
            let entries = call(menu, layout, &["0", "int32 -1", "[]"]);
            println!("         menu {}", entries.trim());
            let all = ["Open NimbTray", "Keep awake", "Settings", "Quit NimbTray"];
            self.check("its menu is whole", all.iter().all(|entry| entries.contains(entry)));
            // Each entry begins with its number.
            let number = entries.split("Settings").next().and_then(|before| {
                let at = before.rfind("<(")?;
                before[at + 2..].split(',').next()
            });
            let number = number.unwrap_or_default().trim_start_matches("int32 ").to_owned();
            let event = "com.canonical.dbusmenu.Event";
            call(menu, event, &[&number, "clicked", "<int32 0>", "0"]);
            let open = self.soon(8, |trial| trial.open().is_some());
            wait(1000);
            self.picture("icon-settings");
            self.check("its menu opens the settings", open);
        }
        drop(bar);
        // The bar of a desktop can end and come back.
        wait(2000);
        let bar = self.help(desk, "bar", &[])?;
        let came = self.soon(10, |_| bar.says("icon"));
        self.check("the icon comes back with the bar", came);
        Ok(())
    }

    fn music(&mut self, desk: &Path) -> io::Result<()> {
        let cover = self.folder.join("cover.png");
        let size = ["-size", "300x300", "gradient:red-yellow"];
        Command::new("convert").args(size).arg(&cover).status()?;
        let player = self.help(desk, "player", &[&cover])?;
        wait(1000);
        self.start("english", &["--open", "--page", "home"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(4000);
        self.picture("music");
        self.press_player(PAUSE);
        let is_paused = player.says("Pause") || player.says("PlayPause");
        self.check("the player pauses", is_paused);
        self.press_player(PAUSE);
        let lines = player.lines();
        let starts = ["Play", "PlayPause"];
        let goes_on = lines.lines().filter(|line| starts.contains(line)).count();
        self.check("the player goes on", goes_on > usize::from(!player.says("Pause")));
        self.press_player(NEXT);
        self.check("the player goes to the next track", player.says("Next"));
        wait(1000);
        self.picture("music-next");
        self.press_outside();
        wait(1000);
        self.picture("music-island");
        Ok(())
    }

    fn colours(&mut self) -> io::Result<()> {
        let wish = |scheme: &str| {
            let about = ["set", "org.gnome.desktop.interface", "color-scheme", scheme];
            said("gsettings", &about);
        };
        wish("prefer-light");
        let more = "[look]\nfollow-system = true\n";
        self.start_with("english", more, &["--settings", "general"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(3000);
        let light = self.light("light");
        self.check("the settings are light with the desktop", light > 0.6);
        wish("prefer-dark");
        wait(2500);
        let dark = self.light("dark");
        self.check("they become dark with the desktop", dark < 0.4);
        wish("prefer-light");
        wait(2500);
        let light = self.light("light");
        self.check("they become light again", light > 0.6);
        wish("default");
        Ok(())
    }

    /// Takes a picture. How light the window is in it, from 0 to 1.
    fn light(&mut self, name: &str) -> f64 {
        let picture = self.picture(name);
        let Some(seen) = self.open() else { return 0.5 };
        let (width, height) = (seen.width - 20, seen.height - 20);
        let place = format!("{width}x{height}+{}+{}", seen.left + 10, seen.top + 10);
        let picture = picture.to_string_lossy();
        // Transparency would count as light.
        let grey = ["-alpha", "off", "-crop", &place, "-colorspace", "Gray"];
        let question = ["-format", "%[fx:mean]", "info:"];
        let light = said("convert", &[&[&*picture], &grey[..], &question].concat());
        println!("         light {light}");
        light.trim().parse().unwrap_or(0.5)
    }

    /// `TRIAL_LID` is there where nobody else answers to a lid.
    fn lid(&self) -> io::Result<Option<Helper>> {
        let Some(desk) = env::var_os("TRIAL_DESK").filter(|_| env::var_os("TRIAL_LID").is_some())
        else {
            return Ok(None);
        };
        let said = self.folder.join("desk-lid.txt");
        let output = File::create(&said)?;
        let errors = output.try_clone()?;
        let mut program = Command::new("sudo");
        program.arg(desk).arg("lid").stdin(Stdio::piped()).stdout(output).stderr(errors);
        let lid = Helper { child: program.spawn()?, said };
        let is_there = self.soon(10, |_| lid.says("lid"));
        // logind needs a moment to find it.
        wait(2000);
        if !is_there {
            println!("skip   the lid: nobody may make one here");
        }
        Ok(is_there.then_some(lid))
    }

    fn awake(&mut self) -> io::Result<()> {
        let mut lid = self.lid()?;
        self.start("english", &["--open", "--page", "home"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(3000);
        self.press_button(AWAKE);
        self.picture("awake");
        let held = self.soon(5, |_| holds("sleep"));
        println!("{}", said("systemd-inhibit", &["--list", "--no-pager"]));
        self.check("the computer stays awake", held);
        if let Some(lid) = &mut lid {
            let told = move_lid(lid, true)?;
            self.check("a closed lid does nothing", told == (true, false));
            move_lid(lid, false)?;
        }
        self.press_button(AWAKE);
        let free = self.soon(5, |_| !holds("sleep"));
        self.check("the computer may sleep again", free);
        if let Some(lid) = &mut lid {
            let told = move_lid(lid, true)?;
            self.check("a closed lid counts again", told == (true, true));
            move_lid(lid, false)?;
        }
        self.press_button(AWAKE);
        let held = self.soon(5, |_| holds("sleep"));
        self.stop();
        let free = self.soon(5, |_| !holds("sleep"));
        self.check("it may sleep when the program has ended", held && free);
        Ok(())
    }

    /// Claude Code writes down what it does, and this is how that looks.
    fn work_of_ai(&mut self) -> io::Result<()> {
        let Some(home) = env::home_dir() else { return Ok(()) };
        let logs = home.join(".claude/projects/-trial");
        fs::create_dir_all(&logs)?;
        // A new conversation is found only after some seconds, so this one is there already.
        let asked = format!(
            r#"{{"parentUuid":null,"isSidechain":false,"promptId":"p","type":"user","message":{{"role":"user","content":"Please"}},"uuid":"u","timestamp":"{}","cwd":"/trial"}}"#,
            time_now()
        );
        let log = logs.join("trial.jsonl");
        fs::write(&log, format!("{asked}\n"))?;
        let mut log = File::options().append(true).open(log)?;
        let mut answer = |id: &str, kind: &str, stop: &str| {
            writeln!(
                log,
                r#"{{"isSidechain":false,"message":{{"model":"claude-opus-5-6","id":"{id}","type":"message","role":"assistant","content":[{{"type":"{kind}"}}],"stop_reason":"{stop}","usage":{{"input_tokens":2,"output_tokens":5}}}},"requestId":"{id}","type":"assistant","timestamp":"{}","cwd":"/trial"}}"#,
                time_now()
            )
        };
        // Otherwise it goes on after the restart.
        self.stop();
        let _ = fs::remove_file(self.data("english").join("keep-awake"));
        let more = "[awake]\nwhile-ai-works = true\n";
        self.start_with("english", more, &[])?;
        self.soon(40, |trial| trial.island().is_some());
        wait(4000);
        let before = holds("sleep");
        answer("first", "tool_use", "tool_use")?;
        let held = self.soon(8, |_| holds("sleep"));
        wait(1500);
        self.picture("ai-works");
        self.check("the computer stays awake while an AI tool works", held && !before);
        answer("second", "text", "end_turn")?;
        wait(5000);
        self.picture("ai-done");
        fs::remove_dir_all(&logs)
    }

    /// Nobody sees a banner on a locked screen, so it waits.
    fn battery(&mut self) -> io::Result<()> {
        let Some(battery) = env::var_os("TRIAL_BATTERY").map(PathBuf::from) else {
            println!("skip   the battery and the lock: the kernel has no battery for tests here");
            return Ok(());
        };
        let set = |name: &str, value: &str| {
            let command = format!("echo {value} | sudo tee {}", battery.join(name).display());
            said("sh", &["-c", &command]);
        };
        let lock = |on: &str| {
            let service = "org.freedesktop.login1";
            let session = "/org/freedesktop/login1/session/auto";
            let about = ["org.freedesktop.login1.Session", "SetLockedHint", "b", on];
            said("busctl", &[&["call", "--system", service, session], &about[..]].concat());
            let about = ["show-session", "auto", "--property", "LockedHint"];
            println!("         {}", said("loginctl", &about).trim());
        };
        set("ac_online", "off");
        set("usb_online", "off");
        set("battery_status", "discharging");
        set("battery_capacity", "50");
        self.start("english", &["--open", "--page", "home"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(4000);
        self.picture("battery");
        self.press_outside();
        let closed = self.open().is_none();
        self.check("a press elsewhere closes what was open at the start", closed);
        lock("true");
        set("battery_capacity", "15");
        wait(6000);
        let waits = self.windows().len() == 1;
        self.picture("locked");
        self.check("no banner comes to a locked screen", waits);
        lock("false");
        let told = self.soon(15, |trial| trial.windows().len() > 1);
        wait(1000);
        self.picture("battery-low");
        self.check("a low battery is told when the screen is unlocked", told);
        set("battery_capacity", "90");
        set("ac_online", "on");
        set("battery_status", "charging");
        Ok(())
    }

    /// The window for choosing a file belongs to the desktop.
    fn choose(&mut self) -> io::Result<()> {
        const CHOSEN: &str = "/usr/bin/xterm";

        self.start("english", &["--settings", "quick"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(3000);
        let Some(settings) = self.open() else { return Ok(()) };
        // The button for easing load is one line of the list, where it can be there at all.
        press(settings.at(689, if knows_front() { 530 } else { 488 }));
        let chooser = || said("xdotool", &["search", "--onlyvisible", "--class", CHOOSER]);
        let came = self.soon(15, |_| !chooser().trim().is_empty());
        wait(2000);
        self.picture("choose");
        self.check("the desktop shows its window for files", came);
        type_text(CHOSEN);
        wait(1500);
        key("Return");
        let data = self.data("english");
        let chosen = self.soon(8, |_| holds_text(&data.join("settings.toml"), CHOSEN));
        wait(1000);
        self.picture("chosen");
        self.check("the chosen program is a quick button", chosen);
        Ok(())
    }

    /// A program that works all the time is listed, and held back if the user wants it.
    fn busy(&mut self) -> io::Result<()> {
        let program = env::temp_dir().join(BUSY);
        fs::copy("/usr/bin/bash", &program)?;
        // What a program starts is a part of it, but what a shell starts is not.
        let command = format!("{} -c 'while :; do :; done' & echo $!", program.display());
        let number = first_line("sh", &["-c", &command]);
        let number = number.trim().parse().map_err(io::Error::other)?;
        let result = self.hold_back(number);
        said("kill", &[&number.to_string()]);
        fs::remove_file(&program)?;
        result
    }

    /// A computer with too much to do holds back what nobody looks at, and never what somebody does.
    fn relief(&mut self) -> io::Result<()> {
        // A terminal under another name, because all windows of one program are in front together.
        let program = env::temp_dir().join(BUSY);
        fs::copy("/usr/bin/xterm", &program)?;
        let work = "for _ in 1 2 3 4; do (while :; do :; done) & done; wait";
        // A shell starts it, as a desktop would. Otherwise it is a part of this program, and so is
        // the one that is tried, which never holds itself back.
        let path = program.to_string_lossy();
        let start = ["-c", "\"$@\" & echo $!", "sh", &*path];
        // Out of the way of the other window.
        let about = ["-geometry", "60x16+900+620", "-e", "bash", "-c", work];
        let number = first_line("sh", &[&start[..], &about].concat());
        let number = number.trim().parse().map_err(io::Error::other)?;
        wait(2500);
        let result = self.ease_in_background(number);
        said("kill", &[&number.to_string()]);
        said("pkill", &["-f", "^bash -c for _ in 1 2 3 4"]);
        fs::remove_file(&program)?;
        result
    }

    fn ease_in_background(&mut self, number: u32) -> io::Result<()> {
        let all = cores_of(number);
        let is_eased = || cores_of(number) != all;
        let window = |about: &[&str]| {
            let found = said("xdotool", &[&["search", "--onlyvisible"], about].concat());
            found.lines().next().map(str::to_owned)
        };
        let busy = window(&["--classname", BUSY]);
        let other = window(&["--classname", "^xterm$"]);
        let (Some(busy), Some(other)) = (busy, other) else {
            self.check("there are two windows", false);
            return Ok(());
        };
        bring(&busy);
        self.start_with("english", "[load]\nrelief = true\nstart = 40\n", &[])?;
        let eased = self.soon(25, |_| is_eased());
        self.picture("relief-front");
        self.check("the program in front keeps its speed", !eased);
        bring(&other);
        // Where nobody tells who is in front, nothing is held back.
        let eased = self.soon(40, |_| is_eased());
        wait(800);
        self.picture("relief-back");
        self.check("behind another window it is held back", eased == knows_front());
        bring(&busy);
        let back = self.soon(15, |_| !is_eased());
        self.check("in front again it has its speed back", back);
        self.stop();
        let back = self.soon(10, |_| !is_eased());
        self.check("it is free without us", back);
        Ok(())
    }

    fn hold_back(&mut self, number: u32) -> io::Result<()> {
        let all = cores_of(number);
        for page in ["system", "load"] {
            self.start("english", &["--open", "--page", page])?;
            self.soon(40, |trial| trial.open().is_some());
            wait(7000);
            self.picture(&format!("busy-{page}"));
        }
        let always =
            |limit: u32| format!("[[load.always]]\nprogram = \"{BUSY}\"\nlimit = {limit}\n");
        let free = worked_during(number, 3000);
        self.start_with("english", &always(5), &["--open", "--page", "load"])?;
        wait(12_000);
        let limited = worked_during(number, 10_000);
        self.picture("limited");
        println!("         {free} in 3 s without a limit, {limited} in 10 s with one");
        // Five of a hundred parts of the whole processor.
        let count = std::thread::available_parallelism()?.get() as u64;
        self.check("a program keeps to its limit", limited < 50 * count * 3 / 2 && limited > 0);
        self.stop();
        wait(3000);
        let again = worked_during(number, 3000);
        println!("         {again} in 3 s afterwards");
        self.check("it is free when the program has ended", again > free * 7 / 10);

        self.start_with("english", &always(0), &[])?;
        let eased = self.soon(20, |_| cores_of(number) != all);
        println!("         cores {all}, eased {}", cores_of(number));
        self.check("a program is eased", eased);
        self.stop();
        let back = self.soon(10, |_| cores_of(number) == all);
        self.check("it gets its cores back", back);
        Ok(())
    }
}
