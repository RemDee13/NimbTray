//! The wheel around the pointer. Its window exists only while it is open.

use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::{
    layout::Rect,
    settings::Settings,
    shortcut::Shortcut,
    tiling::Layouts,
    wheel::{Button, Item, around},
};
use nimb_media::Command;
use nimb_shell::{Event, FingerWatch};
use nimb_ui::{
    Media, PageKind, PickerTab, SettingsPage, Wheel as Window, WheelItem, WheelKind, WheelWords,
    WindowPlace,
};
use slint::{ComponentHandle, Image, ModelRc, PlatformError, SharedString, Timer, TimerMode};

use crate::{
    controller::{Controller, colour, later},
    gallery::number,
    layouts,
    modules::report,
    picker::Place,
    quick,
    signs::Signs,
};

/// Pixels of the icon of a file.
const ICON_SIDE: u32 = 72;
/// Slightly longer than the fading in wheel.slint.
const HIDE_DELAY: Duration = Duration::from_millis(150);
/// The application in front needs a moment to get the keyboard back.
pub const KEYBOARD_DELAY: Duration = Duration::from_millis(60);
/// So often it is asked whether the keys of the shortcut are still held, for two seconds at most.
const HOLDS: u32 = 33;
/// Opens the window of the system with all emoji, where the own one cannot draw them.
pub const EMOJI: &str = if cfg!(windows) { "cmd+." } else { "ctrl+cmd+Space" };

#[derive(Default)]
pub struct Wheel {
    window: RefCell<Option<Window>>,
    /// The buttons of the open wheel, without those that do nothing now.
    buttons: RefCell<Vec<Button>>,
    /// The folder that is open or about to be, as its place among them.
    folder: Cell<Option<usize>>,
    phrases: RefCell<Vec<String>>,
    /// The middle of the open window.
    middle: Cell<Option<Place>>,
    enabled: Cell<bool>,
    wants_fingers: Cell<bool>,
    fingers: RefCell<Option<FingerWatch>>,
    hide: Timer,
}

/// What happens when the wheel is gone.
enum After {
    Nothing,
    Type(String),
    Press(Shortcut),
}

impl Wheel {
    pub fn is_open(&self) -> bool {
        self.window.borrow().is_some()
    }

    /// Starts to feel for fingers, or stops.
    pub fn apply(&self, controller: &Rc<Controller>, settings: &Settings) {
        self.enabled.set(settings.modules.wheel && AVAILABLE);
        self.wants_fingers.set(self.enabled.get() && settings.wheel.four_fingers);
        if !self.enabled.get() {
            self.close(controller, After::Nothing);
        }
        self.follow_fingers(controller);
    }

    /// Call it again when the permission may have been given.
    pub fn follow_fingers(&self, controller: &Rc<Controller>) {
        let works = self.fingers.borrow().as_ref().is_some_and(FingerWatch::works);
        if !self.wants_fingers.get() || !works {
            self.fingers.take();
        }
        if self.wants_fingers.get() && self.fingers.borrow().is_none() {
            let weak = Rc::downgrade(controller);
            let watch = FingerWatch::new(move || {
                later(&weak, |controller| controller.wheel().toggle(controller, false));
            });
            self.fingers.replace(watch);
        }
    }

    /// `by_keys`: the hand is on the keyboard, so the arrows have to work.
    pub fn toggle(&self, controller: &Rc<Controller>, by_keys: bool) {
        if self.is_open() {
            self.close(controller, After::Nothing);
        } else {
            self.open(controller, by_keys);
        }
    }

    pub fn open(&self, controller: &Rc<Controller>, by_keys: bool) {
        if !self.is_open() && self.enabled.get() {
            report("open the radial menu", self.show(controller, by_keys));
        }
    }

    /// The quick texts alone, for whoever has not come through the wheel.
    pub fn show_phrases(&self, controller: &Rc<Controller>) {
        self.open(controller, false);
        if let Some(wheel) = &*self.window.borrow() {
            wheel.set_listing(true);
        }
    }

    fn show(&self, controller: &Rc<Controller>, by_keys: bool) -> Result<(), PlatformError> {
        let Some((screen, x, y)) = nimb_shell::pointer(controller.rest().window()) else {
            return Ok(());
        };
        let sample = controller.shows_samples();
        let settings = controller.settings();
        let buttons = running(&settings.wheel.items, &settings);
        let most = buttons.iter().map(|button| button.inside().len());
        let most = most.max().unwrap_or(0).max(buttons.len());
        let phrases: Vec<_> =
            settings.wheel.phrases.iter().filter(|text| !text.trim().is_empty()).collect();
        let wheel = Window::new()?;
        let theme = controller.theme();
        controller.dress(&wheel.global());
        wheel.set_fades_itself(!nimb_shell::FADES_WINDOWS);
        wheel.set_awake(controller.modules().awake.is_wanted());
        let line = |text: &&String| SharedString::from(text.replace('\n', " "));
        wheel.set_phrases(ModelRc::from(&*phrases.iter().map(line).collect::<Vec<_>>()));
        connect(controller, &wheel);
        // One more for the middle.
        let bubbles = if theme.is_glass() { most + 1 } else { 0 };
        nimb_shell::set_bubbles(wheel.window(), bubbles, theme.is_dark());
        wheel.set_most(number(most));
        self.buttons.replace(buttons);
        self.folder.set(None);
        self.fill(controller, &wheel);
        let side = f64::from(wheel.get_side());
        let mut place = around((x, y), side, (screen.width, screen.height), screen.top_inset);
        self.middle.set(Some((screen, place.x + side / 2.0, place.y + side / 2.0)));
        if sample {
            // Beside the screen, where it is in nobody's way. One point of it has to be visible.
            place.x = screen.width - 1.0;
        }
        self.phrases.replace(phrases.into_iter().cloned().collect());
        nimb_shell::place_on(wheel.window(), &screen, place);
        nimb_ui::settle(wheel.window());
        nimb_shell::set_opacity(wheel.window(), 0.0);
        nimb_shell::prepare_banner(wheel.window());
        wheel.show()?;
        if !sample {
            nimb_shell::once_there(&wheel, move |wheel| {
                nimb_shell::watch_presses(wheel.window(), true);
                if by_keys {
                    nimb_shell::take_keyboard(wheel.window());
                }
            });
        }
        wheel.set_open(true);
        self.window.replace(Some(wheel));
        self.follow(controller);
        Ok(())
    }

    /// Gives the window the buttons of the wheel or of the folder.
    fn fill(&self, controller: &Controller, wheel: &Window) {
        let buttons = self.buttons.borrow();
        let folder = self.folder.get().and_then(|at| buttons.get(at));
        let shown = folder.map_or(&**buttons, Button::inside);
        let settings = controller.settings();
        let look = |button| look(button, controller.signs(), &settings.layouts);
        let looks: Vec<_> = shown.iter().map(look).collect();
        wheel.set_items(ModelRc::from(&*looks));
        wheel.set_inside(folder.is_some());
        let name = folder.map(look);
        wheel.set_folder(
            name.map(|item| wheel.global::<WheelWords>().invoke_name(item)).unwrap_or_default(),
        );
        wheel.set_musical(folder.is_some() && shown.iter().any(|one| one.item.is_music()));
        // The glass of a drop that is gone would stay.
        let nothing = Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
        for index in shown.len()..usize::try_from(wheel.get_most()).unwrap_or(0) {
            nimb_shell::move_bubble(wheel.window(), index, nothing, 0.0);
        }
    }

    /// What plays now, for the folder with the buttons for music.
    pub fn follow(&self, controller: &Controller) {
        let Some(wheel) = &*self.window.borrow() else { return };
        let media = controller.panel().global::<Media>();
        let plays = media.get_available();
        wheel.set_plays(plays && media.get_playing());
        wheel.set_controllable(plays && media.get_controllable());
        wheel.set_track(if plays { media.get_title() } else { SharedString::default() });
        wheel.set_artist(if plays { media.get_artist() } else { SharedString::default() });
    }

    /// The window for emoji grows out of the middle while the drops go.
    fn go_on_with(&self, controller: &Rc<Controller>, tab: PickerTab) {
        self.close(controller, After::Nothing);
        if let Some(place) = self.middle.get() {
            controller.picker().open(controller, place, tab);
        }
    }

    /// The drops go back into the middle, and those of the folder or of the wheel come out.
    fn go_to(&self, folder: Option<usize>) {
        self.folder.set(folder);
        if let Some(wheel) = &*self.window.borrow() {
            wheel.invoke_turn();
        }
    }

    pub fn hide(&self) {
        // Hiding a window that is already hidden is harmless.
        let _ = self.window.take().map(|wheel| wheel.hide());
    }

    fn close(&self, controller: &Rc<Controller>, after: After) {
        let Some(wheel) = &*self.window.borrow() else { return };
        // It is closing already, and what was picked must not be forgotten.
        if self.hide.running() {
            return;
        }
        nimb_shell::watch_presses(wheel.window(), false);
        wheel.set_open(false);
        let weak = Rc::downgrade(controller);
        let after = Cell::new(after);
        self.hide.start(TimerMode::SingleShot, controller.takes(HIDE_DELAY), move || {
            let Some(controller) = weak.upgrade() else { return };
            controller.wheel().hide();
            let run: Box<dyn FnOnce() -> bool> = match after.replace(After::Nothing) {
                After::Nothing => return,
                After::Type(text) => Box::new(move || nimb_shell::type_text(&text)),
                After::Press(keys) => Box::new(move || nimb_shell::press_keys(&keys)),
            };
            type_soon(&weak, run);
        });
    }

    fn pick(&self, controller: &Rc<Controller>, index: usize) {
        // The second half of a double press.
        if self.hide.running() {
            return;
        }
        let item = {
            let buttons = self.buttons.borrow();
            let folder = self.folder.get().and_then(|at| buttons.get(at));
            folder.map_or(&**buttons, Button::inside).get(index).map(|button| button.item.clone())
        };
        let Some(item) = item else { return };
        let page = match &item {
            Item::Folder(_) => return self.go_to(Some(index)),
            // The wheel stays, because one press is often followed by another.
            Item::PlayPause => return controller.modules().control_playback(Command::PlayPause),
            Item::PreviousTrack => return controller.modules().control_playback(Command::Previous),
            Item::NextTrack => return controller.modules().control_playback(Command::Next),
            Item::Quieter => return controller.modules().step_volume(false),
            Item::Louder => return controller.modules().step_volume(true),
            Item::Phrases => {
                if let Some(wheel) = &*self.window.borrow() {
                    wheel.set_listing(true);
                }
                return;
            }
            Item::Emoji if nimb_shell::DRAWS_EMOJI => {
                return self.go_on_with(controller, PickerTab::Emoji);
            }
            Item::Gifs => return self.go_on_with(controller, PickerTab::Gifs),
            Item::Photos => return self.go_on_with(controller, PickerTab::Photos),
            Item::Stickers => return self.go_on_with(controller, PickerTab::Stickers),
            Item::Emoji => {
                let keys = EMOJI.parse().map_or(After::Nothing, After::Press);
                return self.close(controller, keys);
            }
            Item::Keys(keys) => return self.close(controller, After::Press(*keys)),
            _ => page(&item),
        };
        self.close(controller, After::Nothing);
        match item {
            _ if page.is_some() => page.into_iter().for_each(|page| controller.open_page(page)),
            Item::Awake => controller.modules().awake.toggle(),
            Item::Settings => controller.open_settings(None),
            Item::Open(_) | Item::Link(_) => open(&item),
            _ => quick::press(controller, &item),
        }
    }

    fn pick_phrase(&self, controller: &Rc<Controller>, index: usize) {
        if self.hide.running() {
            return;
        }
        if let Some(text) = self.phrases.borrow().get(index) {
            self.close(controller, After::Type(text.clone()));
        }
    }
}

/// A file, an application or a web page.
pub fn open(item: &Item) {
    match item {
        Item::Open(path) if !nimb_shell::open_file(path) => {
            nimb_core::log_error!("cannot open a file of the radial menu");
        }
        Item::Link(link) if !nimb_shell::open_link(link) => {
            nimb_core::log_error!("cannot open a web page")
        }
        _ => {}
    }
}

/// `run` needs the keyboard to be back in the application in front, and no key held.
pub fn type_soon(controller: &Weak<Controller>, run: impl FnOnce() -> bool + 'static) {
    type_after(controller.clone(), HOLDS, run);
}

fn type_after(weak: Weak<Controller>, times: u32, run: impl FnOnce() -> bool + 'static) {
    Timer::single_shot(KEYBOARD_DELAY, move || {
        if times > 0 && nimb_shell::holds_keys() {
            return type_after(weak, times - 1, run);
        }
        let Some(controller) = weak.upgrade() else { return };
        // A sample must not write into what the user is doing.
        if controller.shows_samples() {
            println!("a sample presses no keys");
        } else if !run() {
            // It needs the permission, and this is the moment when the user knows why.
            controller.allow_keys();
        }
    });
}

/// There is a way to open it on this system.
pub const AVAILABLE: bool = nimb_shell::FEELS_FINGERS || nimb_shell::HAS_SHORTCUTS;

fn connect(controller: &Rc<Controller>, wheel: &Window) {
    let weak = Rc::downgrade(controller);
    let shown = wheel.as_weak();
    wheel.on_moved(move |index, x, y, width, height, radius| {
        if let (Some(wheel), Ok(index)) = (shown.upgrade(), index.try_into()) {
            let rect =
                Rect { x: x.into(), y: y.into(), width: width.into(), height: height.into() };
            nimb_shell::move_bubble(wheel.window(), index, rect, radius.into());
        }
    });
    let shown = wheel.as_weak();
    wheel.on_seen_changed(move |seen| {
        if let Some(wheel) = shown.upgrade() {
            nimb_shell::set_opacity(wheel.window(), seen.into());
        }
    });
    let on = |action: fn(&Wheel, &Rc<Controller>, usize)| {
        let weak = weak.clone();
        move |index: i32| {
            if let Ok(index) = index.try_into() {
                later(&weak, move |controller| {
                    action(controller.wheel(), controller, index);
                });
            }
        }
    };
    wheel.on_picked(on(Wheel::pick));
    wheel.on_picked_phrase(on(Wheel::pick_phrase));
    wheel.on_left({
        let weak = weak.clone();
        move || later(&weak, |controller| controller.wheel().go_to(None))
    });
    wheel.on_turned({
        let (weak, shown) = (weak.clone(), wheel.as_weak());
        // At once, because the drops come out of the middle again after this.
        move || {
            if let (Some(controller), Some(wheel)) = (weak.upgrade(), shown.upgrade()) {
                controller.wheel().fill(&controller, &wheel);
            }
        }
    });
    wheel.on_edit_phrases({
        let weak = weak.clone();
        move || {
            later(&weak, |controller| {
                controller.wheel().close(controller, After::Nothing);
                controller.open_settings(Some(SettingsPage::Wheel));
            });
        }
    });
    let close = move || {
        later(&weak, |controller| controller.wheel().close(controller, After::Nothing));
    };
    wheel.on_dismissed(close.clone());
    nimb_shell::on_event(wheel.window(), move |event| {
        if event == Event::PressedOutside {
            close();
        }
    });
}

/// Those that do something now, also in the folders. A folder without any is left out.
fn running(buttons: &[Button], settings: &Settings) -> Vec<Button> {
    let inside = |button: Button| match button.item {
        Item::Folder(buttons) => {
            Button { item: Item::Folder(running(&buttons, settings)), ..button }
        }
        _ => button,
    };
    let some = buttons.iter().filter(|button| quick::works(&button.item, settings)).cloned();
    let has_something = |button: &Button| !button.item.is_folder() || !button.inside().is_empty();
    some.map(inside).filter(has_something).collect()
}

/// The page of the panel that belongs to it.
pub fn page(item: &Item) -> Option<PageKind> {
    Some(match item {
        Item::Panel => PageKind::Home,
        Item::Limits => PageKind::Limits,
        Item::Timer => PageKind::Timer,
        Item::Clipboard => PageKind::Clipboard,
        Item::Shelf => PageKind::Shelf,
        Item::Notes => PageKind::Notes,
        _ => return None,
    })
}

pub fn kind(item: &Item) -> WheelKind {
    match item {
        Item::Emoji => WheelKind::Emoji,
        Item::Gifs => WheelKind::Gifs,
        Item::Photos => WheelKind::Photos,
        Item::Stickers => WheelKind::Stickers,
        Item::Phrases => WheelKind::Phrases,
        Item::Panel => WheelKind::Panel,
        Item::Limits => WheelKind::Limits,
        Item::Timer => WheelKind::Timer,
        Item::Clipboard => WheelKind::Clipboard,
        Item::Shelf => WheelKind::Shelf,
        Item::Notes => WheelKind::Notes,
        Item::Awake => WheelKind::Awake,
        Item::Settings => WheelKind::Settings,
        Item::PlayPause => WheelKind::PlayPause,
        Item::PreviousTrack => WheelKind::PreviousTrack,
        Item::NextTrack => WheelKind::NextTrack,
        Item::Quieter => WheelKind::Quieter,
        Item::Louder => WheelKind::Louder,
        Item::Microphone => WheelKind::Microphone,
        Item::SoundOutput => WheelKind::SoundOutput,
        Item::ScreenOff => WheelKind::ScreenOff,
        Item::KeysLight => WheelKind::KeysLight,
        Item::Focus => WheelKind::Focus,
        Item::Dark => WheelKind::Dark,
        Item::Screenshot => WheelKind::Screenshot,
        Item::ScreenText => WheelKind::ScreenText,
        Item::Lock => WheelKind::Lock,
        Item::Cleaning => WheelKind::Cleaning,
        Item::Relief => WheelKind::Relief,
        Item::Presenting => WheelKind::Presenting,
        Item::NightShift => WheelKind::NightShift,
        Item::Window(_) => WheelKind::Window,
        Item::Folder(_) => WheelKind::Folder,
        Item::Open(_) => WheelKind::Open,
        Item::Link(_) => WheelKind::Link,
        Item::Keys(_) => WheelKind::Keys,
    }
}

pub fn look(button: &Button, signs: &Signs, choices: &Layouts) -> WheelItem {
    let item = &button.item;
    let label = match item {
        Item::Open(path) => file_name(path),
        // Without the part that all of them share.
        Item::Link(link) => {
            let address = link.split_once("://").map_or(&**link, |(_, address)| address);
            address.trim_start_matches("www.").trim_end_matches('/').to_owned()
        }
        Item::Keys(keys) => written(keys),
        _ => String::new(),
    };
    let own = signs.look(button.sign.as_ref());
    let has_own = !own.outline.is_empty() || own.picture.size().width > 0;
    let picture = match item {
        Item::Open(path) if !has_own => nimb_shell::file_icon(path, ICON_SIDE),
        _ => None,
    };
    WheelItem {
        kind: kind(item),
        label: label.into(),
        picture: picture.map_or(own.picture, Image::from_rgba8_premultiplied),
        name: button.name.as_deref().unwrap_or_default().into(),
        sign: own.outline.into(),
        tinted: button.colour.is_some(),
        tint: button.colour.map(colour).unwrap_or_default(),
        place: match item {
            Item::Window(place) => layouts::drawn(*place, choices, &layouts::USUAL),
            _ => WindowPlace::default(),
        },
    }
}

pub fn file_name(path: &Path) -> String {
    nimb_shell::bundle_name(path).unwrap_or_else(|| {
        let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
        name.unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
    })
}

/// As the menus of this system write it.
pub fn written(keys: &Shortcut) -> String {
    if cfg!(target_os = "macos") { keys.symbols() } else { keys.words() }
}

#[cfg(test)]
mod tests {
    use nimb_core::settings::Modules;

    use super::*;

    #[test]
    fn a_folder_without_anything_to_do_is_left_out() {
        let folder = |items: &[Item]| {
            Button::from(Item::Folder(items.iter().cloned().map(Button::from).collect()))
        };
        let buttons = [
            Item::Notes.into(),
            folder(&[Item::PlayPause, Item::NextTrack]),
            folder(&[Item::PlayPause, Item::Louder]),
            folder(&[]),
        ];
        let modules = Modules { music: false, notes: true, ..Modules::default() };
        let mut settings = Settings { modules, ..Settings::default() };
        assert_eq!(running(&buttons, &settings), [Item::Notes.into(), folder(&[Item::Louder])]);
        settings.modules.music = true;
        assert_eq!(running(&buttons, &settings), buttons[..3]);
    }
}
