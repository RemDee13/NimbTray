//! Keys that work everywhere, and what the program puts into others.

use std::{fs::File, io::Write};

use nimb_core::shortcut::Shortcut;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_pointer::ButtonState, wl_registry::WlRegistry},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Pointers,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
};

use super::{
    computer::{Helper, holds as holds_awake},
    *,
};

const COPIED: &str = "copied somewhere else";
const PHRASE: &str = "Привет, 🎉 déjà vu";
/// The program that the computer has to stay awake for.
const KEEPS_AWAKE: &str = "trial-app";
/// The wheel is a square, and its buttons stand in a circle around the middle.
const WHEEL: i32 = 340;
const PICKER: (i32, i32) = (344, 390);
/// The first of the texts in the wheel.
const FIRST_TEXT: Point = (WHEEL / 2, 151);

const KEYS: &str = r#"[modules]
clipboard = true
[clipboard]
on-press = "paste"
[shortcuts]
clipboard = "ctrl+alt+C"
[wheel]
shortcut = "ctrl+alt+W"
items = ["phrases", "emoji", "stickers", "timer", "awake", "panel"]
phrases = ["Привет, 🎉 déjà vu"]
[picker]
shortcut = "ctrl+alt+E"
"#;

/// Presses keys and moves the pointer where the desktop itself hears of it, and not only X11.
enum Hands {
    X11,
    Sway(Mouse),
    /// See `.github/linux-desk.py`.
    Helper(Helper),
}

impl Hands {
    fn press(&mut self, keys: &str) {
        let Ok(keys) = keys.parse::<Shortcut>() else {
            println!("         {keys} are no keys");
            return;
        };
        let held =
            [(keys.control, 29), (keys.option, 56), (keys.shift, 42), (keys.command, 125_u16)];
        let codes = held.iter().filter(|(on, _)| *on).map(|(_, code)| *code);
        let codes: Vec<_> = codes.chain([keys.key.linux]).collect();
        match self {
            // The codes begin later there. By their places, whatever letters they have now.
            Self::X11 => {
                let codes: Vec<_> = codes.iter().map(|code| (code + 8).to_string()).collect();
                hand(&["key", &codes.join("+")]);
            }
            Self::Sway(_) => _ = nimb_shell::press_keys(&keys),
            Self::Helper(helper) => {
                let codes: Vec<_> = codes.iter().map(u16::to_string).collect();
                helper.tell(&format!("keys {}", codes.join(" ")));
            }
        }
        wait(300);
    }

    fn point(&mut self, (x, y): Point) {
        match self {
            Self::X11 => move_to((x, y)),
            Self::Sway(mouse) => mouse.point(x, y),
            Self::Helper(helper) => helper.tell(&format!("point {x} {y}")),
        }
        wait(300);
    }

    /// With the button of the mouse.
    fn click(&mut self, place: Point) {
        self.point(place);
        match self {
            Self::X11 => hand(&["click", "1"]),
            Self::Sway(mouse) => mouse.click(),
            Self::Helper(helper) => helper.tell("click"),
        }
        wait(300);
    }

    /// For a window of X11 that has the keyboard.
    fn enter(&mut self) {
        const RETURN: u16 = 28;

        match self {
            Self::X11 | Self::Sway(_) => key("Return"),
            Self::Helper(helper) => helper.tell(&format!("keys {RETURN}")),
        }
    }
}

/// A computer without a mouse and a keyboard tells no program about them. So there is a mouse as
/// long as this lives, and a keyboard that nobody uses.
struct Mouse {
    queue: EventQueue<Nothing>,
    pointer: Pointer,
    keyboard: Child,
}

struct Nothing;

macro_rules! silent {
    ($($kind:ty, $about:ty);*) => {
        $(impl Dispatch<$kind, $about> for Nothing {
            fn event(
                _: &mut Self,
                _: &$kind,
                _: <$kind as Proxy>::Event,
                _: &$about,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        })*
    };
}

silent!(WlRegistry, GlobalListContents; Pointers, (); Pointer, ());

impl Mouse {
    fn new() -> io::Result<Self> {
        let connection = Connection::connect_to_env().map_err(io::Error::other)?;
        let (globals, queue) =
            registry_queue_init::<Nothing>(&connection).map_err(io::Error::other)?;
        let handle = queue.handle();
        let pointers: Pointers = globals.bind(&handle, 1..=1, ()).map_err(io::Error::other)?;
        let pointer = pointers.create_virtual_pointer(None, &handle, ());
        let keyboard = Command::new("wtype").args(["-s", "1500000"]).spawn()?;
        let mut mouse = Self { queue, pointer, keyboard };
        mouse.point(800, 900);
        Ok(mouse)
    }

    fn point(&mut self, x: i32, y: i32) {
        const SIZE: (u32, u32) = (1600, 1000);

        self.pointer.motion_absolute(0, x.unsigned_abs(), y.unsigned_abs(), SIZE.0, SIZE.1);
        self.pointer.frame();
        if let Err(error) = self.queue.roundtrip(&mut Nothing) {
            println!("         the mouse does not move: {error}");
        }
    }
}

impl Mouse {
    fn click(&mut self) {
        const LEFT: u32 = 0x110;

        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.pointer.button(0, LEFT, state);
            self.pointer.frame();
            let _ = self.queue.roundtrip(&mut Nothing);
            wait(60);
        }
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        let _ = self.keyboard.kill();
        let _ = self.keyboard.wait();
    }
}

fn is_on_wayland() -> bool {
    env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "wayland")
}

/// As another program would do it.
fn copy(text: &str) {
    let command = if is_on_wayland() {
        "timeout 10 wl-copy -- \"$1\""
    } else {
        "printf %s \"$1\" | xclip -selection clipboard"
    };
    // It stays there for as long as the text is on the clipboard, and keeps the output open.
    let words = ["-c", command, "sh", text];
    let done = Command::new("sh").args(words).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if !done.is_ok_and(|status| status.success()) {
        println!("         nobody copies {text}");
    }
    wait(1500);
}

fn copied() -> String {
    if is_on_wayland() {
        said("timeout", &["5", "wl-paste", "--no-newline"])
    } else {
        said("timeout", &["5", "xclip", "-o", "-selection", "clipboard"])
    }
}

/// Everything that is in the field of the other program now.
fn text_in(field: &Helper) -> String {
    let lines = field.lines();
    let last = lines.lines().rev().find_map(|line| line.strip_prefix("text "));
    last.unwrap_or_default().to_owned()
}

impl Trial<'_> {
    pub(super) fn keys(&mut self) -> io::Result<()> {
        let Some(desk) = env::var_os("TRIAL_DESK").map(PathBuf::from) else { return Ok(()) };
        let mut hands = match env::var("XDG_CURRENT_DESKTOP").as_deref() {
            Ok("sway") => Hands::Sway(Mouse::new()?),
            Ok(name @ ("KDE" | "GNOME")) => {
                let helper = self.help(&desk, "hands", &[Path::new(name)])?;
                let is_ready = self.soon(20, |_| helper.says("ready"));
                self.check("there are hands for this desktop", is_ready);
                Hands::Helper(helper)
            }
            _ => Hands::X11,
        };
        // The dialog with a single shortcut, from the start of the whole trial.
        self.agree(&mut hands, (1000, 432));
        self.stickers()?;
        let field = self.help(&desk, "field", &[])?;
        let is_there = self.soon(10, |_| field.says("focus"));
        self.check("there is another program to type into", is_there);

        self.start_with("english", KEYS, &[])?;
        self.soon(40, |trial| trial.island().is_some());
        wait(5000);
        self.agree(&mut hands, (1000, 350));
        self.history(&mut hands, &field);
        self.wheel(&mut hands, &field);
        self.emoji(&mut hands, &field);
        self.sticker(&mut hands, &field);
        self.command();
        if matches!(hands, Hands::X11) {
            self.other_letters(&mut hands, &field)?;
        }
        drop(field);
        self.shelf(&mut hands)?;
        self.awake_with()?;
        for page in ["shortcuts", "wheel", "emoji", "clipboard", "awake"] {
            self.start_with("russian", KEYS, &["--settings", page])?;
            self.soon(8, |trial| trial.open().is_some());
            wait(2000);
            self.picture(&format!("keys-settings-{page}"));
        }
        self.stop();
        Ok(())
    }

    /// GNOME asks before it gives keys to a program.
    fn agree(&mut self, hands: &mut Hands, add: Point) {
        if is_on_gnome() {
            wait(3000);
            self.picture("question-keys");
            hands.click(add);
            wait(1500);
            self.picture("answer-keys");
        }
    }

    /// It also asks before the first paste.
    fn agree_to_paste(&mut self, hands: &mut Hands) {
        const ALLOW: Point = (1048, 371);
        const SHARE: Point = (1082, 289);

        if is_on_gnome() {
            wait(2500);
            self.picture("question-paste");
            hands.click(ALLOW);
            wait(700);
            self.picture("answer-paste");
            hands.click(SHARE);
        }
    }

    fn history(&mut self, hands: &mut Hands, field: &Helper) {
        println!("         keyboard {:?}", focused());
        copy(COPIED);
        println!("         keyboard {:?}", focused());
        hands.press("ctrl+alt+C");
        let came = self.soon(5, |trial| trial.open().is_some());
        wait(1200);
        self.picture("keys-history");
        self.check("keys open the history over another program", came);
        // The newest entry. The field for the search has the keyboard.
        hands.enter();
        self.agree_to_paste(hands);
        let pasted = self.soon(15, |_| text_in(field).ends_with(COPIED));
        self.picture("keys-pasted");
        println!("         the field has {}", text_in(field));
        self.check("an entry goes into the other program", pasted);
        wait(1500);
    }

    fn square(&self, size: (i32, i32)) -> Option<Seen> {
        self.windows().into_iter().find(|seen| (seen.width, seen.height) == size)
    }

    fn open_wheel(&mut self, hands: &mut Hands, place: Point) -> Option<Seen> {
        hands.point(place);
        hands.press("ctrl+alt+W");
        self.soon(5, |trial| trial.square((WHEEL, WHEEL)).is_some());
        wait(700);
        self.square((WHEEL, WHEEL))
    }

    fn wheel(&mut self, hands: &mut Hands, field: &Helper) {
        const PLACE: Point = (1100, 480);

        let before = copied();
        let wheel = self.open_wheel(hands, PLACE);
        self.picture("wheel");
        self.check("keys open the radial menu", wheel.is_some());
        let Some(wheel) = wheel else { return };
        let (right, down) = (wheel.middle() - PLACE.0, wheel.top + wheel.height / 2 - PLACE.1);
        println!("         {right} to the right and {down} below the pointer");
        self.check("it is around the pointer", right.abs() <= 3 && down.abs() <= 3);
        hands.click(wheel.at(WHEEL / 2, 70));
        wait(900);
        self.picture("wheel-texts");
        hands.click(wheel.at(FIRST_TEXT.0, FIRST_TEXT.1));
        let typed = self.soon(15, |_| text_in(field).ends_with(PHRASE));
        self.picture("wheel-typed");
        println!("         the field has {}", text_in(field));
        self.check("a quick text goes into the other program", typed);
        wait(2000);
        let after = copied();
        println!("         on the clipboard: {before:?}, and then {after:?}");
        self.check("the clipboard has what it had", before == after && !after.is_empty());
    }

    fn emoji(&mut self, hands: &mut Hands, field: &Helper) {
        let before = text_in(field);
        hands.press("ctrl+alt+E");
        let came = self.soon(5, |trial| trial.square(PICKER).is_some());
        wait(1500);
        self.picture("emoji");
        self.check("keys open the emoji", came);
        // The first one. The field for the search has the keyboard.
        hands.enter();
        let is_new = |text: &str| {
            let new = text.strip_prefix(&before);
            new.is_some_and(|new| new.chars().next().is_some_and(|first| u32::from(first) > 0x2000))
        };
        let typed = self.soon(15, |_| is_new(&text_in(field)));
        println!("         the field has {}", text_in(field));
        self.check("an emoji goes into the other program", typed);
        wait(1500);
    }

    /// A moving picture and one that stands still.
    fn stickers(&self) -> io::Result<()> {
        let set = self.data("english").join("stickers/Trial");
        fs::create_dir_all(&set)?;
        let moving = ["-size", "120x120", "-delay", "30", "xc:red", "xc:lime", "-loop", "0"];
        Command::new("convert").args(moving).arg(set.join("moving.gif")).status()?;
        let still = ["-size", "120x120", "radial-gradient:yellow-blue"];
        Command::new("convert").args(still).arg(set.join("still.png")).status()?;
        Ok(())
    }

    fn sticker(&mut self, hands: &mut Hands, field: &Helper) {
        let Some(wheel) = self.open_wheel(hands, (1000, 500)) else { return };
        hands.click(wheel.at(257, 220));
        let came = self.soon(5, |trial| trial.square(PICKER).is_some());
        wait(1500);
        self.picture("stickers");
        wait(300);
        self.picture("stickers-later");
        self.check("the radial menu opens the stickers", came);
        if let Some(picker) = self.square(PICKER) {
            hands.click(picker.at(60, 100));
        }
        let pasted = self.soon(15, |_| field.says("picture"));
        self.check("a sticker goes into the other program", pasted);
        wait(1500);
    }

    /// For the settings of a desktop that gives keys only to commands.
    fn command(&mut self) {
        let act = |what: &str| {
            let done = Command::new(self.path).args(["--act", what]).status();
            done.is_ok_and(|status| status.success())
        };
        let is_done = act("wheel");
        let came = self.soon(5, |trial| trial.square((WHEEL, WHEEL)).is_some());
        let is_wrong = !act("nothing");
        act("wheel");
        let gone = self.soon(5, |trial| trial.square((WHEEL, WHEEL)).is_none());
        self.check("a command opens the radial menu", is_done && came);
        self.check("the same command closes it", gone);
        self.check("a wrong command says so", is_wrong);
    }

    /// The keys keep their places when the keyboard has the letters of another language.
    fn other_letters(&mut self, hands: &mut Hands, field: &Helper) -> io::Result<()> {
        const NOTE: &str = "pasted with other letters";

        said("setxkbmap", &["ru,us"]);
        wait(1000);
        hands.press("ctrl+alt+C");
        let came = self.soon(5, |trial| trial.open().is_some());
        self.check("the keys work with Russian letters", came);
        self.press_outside();
        // That was a press into another window.
        said("xdotool", &["search", "--name", "Trial field", "windowactivate", "--sync"]);
        wait(700);
        let before = text_in(field);
        if let Some(wheel) = self.open_wheel(hands, (1100, 480)) {
            hands.click(wheel.at(WHEEL / 2, 70));
            wait(900);
            hands.click(wheel.at(FIRST_TEXT.0, FIRST_TEXT.1));
        }
        let typed = self.soon(15, |_| text_in(field) == format!("{before}{PHRASE}"));
        println!("         the field has {}", text_in(field));
        self.check("a quick text is the same with Russian letters", typed);

        copy(NOTE);
        self.start("english", &["--open", "--page", "notes"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(3000);
        if let Some(panel) = self.open() {
            hands.click(panel.at(80, 79));
            wait(1000);
            hands.press("ctrl+V");
            wait(4000);
        }
        self.picture("other-letters");
        let kept = super::holds(&self.data("english"), NOTE);
        self.check("Ctrl+V works in the panel with Russian letters", kept);
        said("setxkbmap", &["us"]);
        wait(1000);
        Ok(())
    }

    fn shelf(&mut self, hands: &mut Hands) -> io::Result<()> {
        const TEXT: &str = "a text for the shelf";

        copy(TEXT);
        self.start("english", &["--open", "--page", "shelf"])?;
        self.soon(40, |trial| trial.open().is_some());
        wait(3000);
        if let Some(panel) = self.open() {
            // The empty edge, so that nothing else happens.
            let mouse = || println!("         mouse {}", said("xdotool", &["getmouselocation"]));
            println!("         {panel:?}");
            self.picture("keys-shelf-open");
            mouse();
            hands.point(panel.at(14, panel.height - 8));
            mouse();
            println!("         {}", said("swaymsg", &["-t", "get_tree"]));
            hands.click(panel.at(14, panel.height - 8));
            mouse();
            wait(1000);
        }
        hands.press("ctrl+V");
        let put = self.soon(5, |trial| super::holds(&trial.data("english"), TEXT));
        wait(700);
        self.picture("keys-shelf");
        println!("         on the clipboard: {:?}", copied());
        self.check("Ctrl+V puts something on the shelf", put);
        Ok(())
    }

    fn awake_with(&mut self) -> io::Result<()> {
        let program = env::temp_dir().join(KEEPS_AWAKE);
        // Some tools are one program that looks at its own name, and this one is not.
        fs::copy("/usr/bin/xdotool", &program)?;
        let Some(home) = env::home_dir() else { return Ok(()) };
        let entries = home.join(".local/share/applications");
        fs::create_dir_all(&entries)?;
        let mut entry = File::create(entries.join("org.trial.App.desktop"))?;
        let command = program.display();
        write!(entry, "[Desktop Entry]\nType=Application\nName=Trial app\nExec={command} %U\n")?;
        drop(entry);
        self.start_with("english", "[awake]\nwith-apps = [\"org.trial.App\"]\n", &[])?;
        self.soon(40, |trial| trial.island().is_some());
        wait(5000);
        self.check("the computer may sleep without the application", !holds_awake("sleep"));
        let mut app = Command::new(&program).args(["sleep", "300"]).spawn()?;
        let held = self.soon(20, |_| holds_awake("sleep"));
        self.picture("awake-with-app");
        self.check("it stays awake while the application is open", held);
        app.kill()?;
        app.wait()?;
        let free = self.soon(20, |_| !holds_awake("sleep"));
        self.check("it may sleep again when the application has ended", free);
        fs::remove_file(&program)
    }
}
