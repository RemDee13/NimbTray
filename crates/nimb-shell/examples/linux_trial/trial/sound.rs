//! The sound of a desktop that has no sound card, and translations.
//!
//! `TRIAL_SOUND` starts the server of the sound with `start`, and ends it with `stop`. It makes two
//! outputs, `first` and `second`, and a microphone. `pactl` tells what has become of them.

use super::*;

/// Plays nothing but silence, under this name.
const PLAYER: &str = "trial-player";
/// The middle of the level at the top of the sound page, and how far the next one is.
const TOP: i32 = 130;
const NEXT: i32 = 56;
/// The same on the home page, from its lower edge, and the line of the microphone.
const HOME: i32 = -266;
const MICROPHONE: i32 = -88;
/// The quick button of the microphone on the home page.
const BUTTON: i32 = 63;
const BUTTONS: i32 = -202;
/// The sign at the beginning of a level, and the device beside it.
const SIGN: i32 = 38;
const DEVICE: i32 = 546;
/// Where a level begins, and the lines of a list below it.
const LEFT: i32 = 16;
const FIRST: i32 = 54;
const ROW: i32 = 40;

/// Another program, which ends with the trial.
struct Playing(Child);

impl Drop for Playing {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn sound(what: &str) -> String {
    let words: Vec<_> = what.split(' ').collect();
    said("pactl", &words)
}

/// The first percentage in what `pactl` says.
fn percent(text: &str) -> Option<i32> {
    text.split_whitespace().find_map(|word| word.strip_suffix('%')?.parse().ok())
}

fn volume_of(output: &str) -> Option<i32> {
    percent(&sound(&format!("get-sink-volume {output}")))
}

/// What `pactl` says about the sound of one program.
fn stream(name: &str) -> String {
    let all = sound("list sink-inputs");
    let mut all = all.split("Sink Input #");
    all.find(|one| one.contains(&format!("\"{name}\""))).unwrap_or_default().to_owned()
}

fn value<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines().find_map(|line| line.trim().strip_prefix(name)).unwrap_or_default().trim()
}

/// The number that `pactl` uses for an output.
fn number_of(output: &str) -> String {
    let all = sound("list short sinks");
    let line = all.lines().find(|line| line.split('\t').nth(1) == Some(output));
    line.and_then(|line| line.split('\t').next()).unwrap_or_default().to_owned()
}

fn is_near(value: Option<i32>, wanted: i32) -> bool {
    value.is_some_and(|value| (value - wanted).abs() <= 3)
}

/// Below zero it is counted from the lower edge.
fn down(panel: Seen, from_top: i32) -> i32 {
    if from_top < 0 { panel.height + from_top } else { from_top }
}

impl Trial<'_> {
    pub(super) fn sound(&mut self) -> io::Result<()> {
        // At a login the program may come before the sound.
        self.server("stop");
        self.page("home")?;
        self.picture("no-sound");
        self.server("start");
        wait(4000);
        self.picture("sound");
        self.press_level(HOME, 564, 0.5);
        let volume = volume_of("first");
        println!("         first {volume:?}");
        self.check("the volume comes with the server of the sound", is_near(volume, 50));
        let sign = self.sign_light();
        println!("         the sign of the microphone: {sign}");
        self.check("the microphone comes with it", sign > 0.7);
        sound("set-sink-volume first 30%");
        wait(1200);
        let (before, after) = (self.light_at(HOME, 0.15), self.light_at(HOME, 0.45));
        self.check("a change elsewhere moves the level", before > 0.7 && after < 0.4);
        self.press_outside();
        sound("set-sink-volume first 60%");
        wait(500);
        self.picture("sound-island");
        self.outputs()?;
        self.programs()?;
        self.microphone()?;
        self.restart()?;
        self.bell()
    }

    fn server(&self, what: &str) {
        let Some(server) = env::var_os("TRIAL_SOUND") else { return };
        let done = Command::new(server).arg(what).status();
        let info = sound("info");
        println!("         sound {what}: {done:?}, {}", value(&info, "Server Name:"));
    }

    fn page(&mut self, page: &str) -> io::Result<()> {
        self.start("english", &["--open", "--page", page])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(3000);
        Ok(())
    }

    fn press_panel(&self, across: i32, from_top: i32) {
        if let Some(panel) = self.open() {
            press(panel.at(across, down(panel, from_top)));
            wait(900);
        }
    }

    /// Presses a level that ends at `right`, where it means this part of its width.
    fn press_level(&self, from_top: i32, right: i32, part: f64) {
        self.press_panel(LEFT + (f64::from(right - LEFT) * part) as i32, from_top);
    }

    /// How light the level of the home page is at a part of its width.
    fn light_at(&mut self, from_top: i32, part: f64) -> f64 {
        // Below the words.
        self.lightness(LEFT + (548.0 * part) as i32, from_top, (0, 17), "3x2", "mean")
    }

    /// How light the sign on the button of the microphone is. Without one it is pale.
    fn sign_light(&mut self) -> f64 {
        self.lightness(BUTTON, BUTTONS, (-10, -22), "20x18", "maxima")
    }

    fn lightness(
        &mut self,
        across: i32,
        from_top: i32,
        (right, below): (i32, i32),
        size: &str,
        what: &str,
    ) -> f64 {
        let picture = self.picture("light");
        let Some(panel) = self.open() else { return 0.5 };
        let place = panel.at(across + right, down(panel, from_top) + below);
        let place = format!("{size}+{}+{}", place.0, place.1);
        let picture = picture.to_string_lossy();
        let about = ["-alpha", "off", "-crop", &place, "-colorspace", "Gray"];
        let what = format!("%[fx:{what}]");
        let question = ["-format", &*what, "info:"];
        let light = said("convert", &[&[&*picture], &about[..], &question].concat());
        println!("         light {light} at {place}");
        light.trim().parse().unwrap_or(0.5)
    }

    fn outputs(&mut self) -> io::Result<()> {
        sound("set-default-sink first");
        self.page("sound")?;
        self.picture("sound-page");
        self.press_panel(DEVICE, TOP);
        self.picture("sound-outputs");
        self.press_panel(200, TOP + FIRST + ROW);
        self.picture("sound-second");
        let now = sound("get-default-sink");
        println!("         the output is {}", now.trim());
        self.check("another output is picked", now.trim() == "second");
        sound("set-default-sink first");
        wait(1200);
        self.picture("sound-first");
        Ok(())
    }

    /// An application with an entry, as after an installation.
    fn player(&self) -> io::Result<Playing> {
        let own = env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        let own = own.or_else(|| Some(env::home_dir()?.join(".local/share")));
        let apps = own.unwrap_or_default().join("applications");
        fs::create_dir_all(&apps)?;
        let program = self.folder.join(PLAYER);
        fs::copy("/usr/bin/pacat", &program)?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Trial player\nExec={}\n",
            program.display()
        );
        fs::write(apps.join(format!("{PLAYER}.desktop")), entry)?;
        let mut player = Command::new(program);
        player.args(["--playback", "--raw", "--latency-msec=100", "/dev/zero"]);
        Ok(Playing(player.spawn()?))
    }

    fn programs(&mut self) -> io::Result<()> {
        let line = TOP + NEXT;
        // The page is open already and has to learn of it.
        self.page("sound")?;
        let player = self.player()?;
        wait(3000);
        self.picture("programs");
        println!("{}", stream(PLAYER));
        let before = percent(value(&stream(PLAYER), "Volume:"));
        self.press_level(line, 460, 0.3);
        let after = percent(value(&stream(PLAYER), "Volume:"));
        println!("         the program had {before:?} and has {after:?}");
        self.picture("program-quiet");
        self.check("a program becomes quieter", after.is_some() && after < before);
        self.press_panel(SIGN, line);
        let is_muted = value(&stream(PLAYER), "Mute:") == "yes";
        self.picture("program-muted");
        self.press_panel(SIGN, line);
        let is_heard = value(&stream(PLAYER), "Mute:") == "no";
        self.check("a program is muted and heard again", is_muted && is_heard);

        self.press_panel(DEVICE, line);
        self.picture("program-outputs");
        // Its level is above, then come like everything, the first one and the second one.
        self.press_panel(200, TOP + FIRST + 2 * ROW);
        wait(1000);
        self.picture("program-second");
        let (now, second) = (value(&stream(PLAYER), "Sink:").to_owned(), number_of("second"));
        println!("         the program plays on {now}, the second one is {second}");
        self.check("a program moves to another output", !now.is_empty() && now == second);
        self.press_panel(200, TOP + FIRST);
        wait(1000);
        let comes_back = value(&stream(PLAYER), "Sink:") == number_of("first");
        self.check("it comes back to the output of everything", comes_back);
        // From the panel, as most people do it. The server sends the program after it.
        self.page("sound")?;
        self.press_panel(DEVICE, TOP);
        self.press_panel(200, TOP + FIRST + ROW);
        wait(2000);
        self.picture("everything-second");
        let now = value(&stream(PLAYER), "Sink:").to_owned();
        println!("         {} is the output now, and the program plays on {now}", second);
        self.check("a program goes along with the output of everything", now == second);
        sound("set-default-sink first");
        wait(2000);
        let goes = value(&stream(PLAYER), "Sink:") == number_of("first");
        self.check("it goes along with a change elsewhere", goes);
        drop(player);
        wait(1500);
        self.picture("programs-gone");
        Ok(())
    }

    fn microphone(&mut self) -> io::Result<()> {
        self.page("sound")?;
        self.press_panel(SIGN, MICROPHONE);
        let is_off = sound("get-source-mute microphone").contains("yes");
        self.picture("microphone-off");
        self.press_panel(SIGN, MICROPHONE);
        let is_on = sound("get-source-mute microphone").contains("no");
        self.picture("microphone-on");
        self.check("the microphone goes off and on", is_off && is_on);
        Ok(())
    }

    /// The server can end and come back, as with an update of it.
    fn restart(&mut self) -> io::Result<()> {
        self.page("home")?;
        self.picture("home");
        self.server("stop");
        wait(1500);
        self.picture("server-gone");
        self.server("start");
        wait(5000);
        self.press_level(HOME, 564, 0.25);
        self.picture("server-back");
        let volume = volume_of("first");
        println!("         first {volume:?}");
        self.check("the volume works after a restart of the server", is_near(volume, 25));
        Ok(())
    }

    fn bell(&mut self) -> io::Result<()> {
        self.ring_soon(12)?;
        let is_ringing = |all: &str| all.contains("\"event\"") && all.contains("NimbTray");
        let rings = self.soon(40, |_| is_ringing(&sound("list sink-inputs")));
        println!("{}", sound("list sink-inputs"));
        self.picture("bell");
        self.check("the timer is heard", rings);
        self.stop();
        let _ = fs::remove_file(self.data("english").join("timer"));
        Ok(())
    }

    /// A language comes from the releases of the program, and translates without a server.
    pub(super) fn words(&mut self) -> io::Result<()> {
        self.start("english", &["--search"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(3000);
        type_text("translate good morning into russian");
        wait(3000);
        self.picture("translate");
        key("Return");
        wait(2000);
        self.picture("translate-comes");
        let language = self.data("english").join("languages/ru");
        let has_come = self.soon(90, |_| language.is_dir());
        self.check("the language is downloaded", has_come);
        wait(6000);
        self.picture("translated");
        key("Return");
        wait(1500);
        let copied = said("timeout", &["5", "xclip", "-selection", "clipboard", "-out"]);
        println!("         {copied}");
        let letters = copied.chars().filter(|letter| ('а'..='я').contains(letter)).count();
        self.check("the text is translated", letters > 5);
        self.start("russian", &["--settings", "translation"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(3000);
        self.picture("languages");
        Ok(())
    }
}
