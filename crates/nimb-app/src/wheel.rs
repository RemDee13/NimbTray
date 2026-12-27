//! The wheel around the pointer. Its window exists only while it is open.

use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::{
    layout::Rect,
    settings::{Modules, Settings},
    shortcut::Shortcut,
    wheel::{Item, around},
};
use nimb_shell::{Event, FingerWatch};
use nimb_ui::{PageKind, SettingsPage, Wheel as Window, WheelItem, WheelKind};
use slint::{ComponentHandle, Image, ModelRc, PlatformError, SharedString, Timer, TimerMode};

use crate::{
    controller::{Controller, later},
    modules::report,
    picker::Place,
};

/// Pixels of the icon of a file.
const ICON_SIDE: u32 = 72;
/// Slightly longer than the fading in wheel.slint.
const HIDE_DELAY: Duration = Duration::from_millis(150);
/// The application in front needs a moment to get the keyboard back.
pub const KEYBOARD_DELAY: Duration = Duration::from_millis(60);
/// Opens the window of the system with all emoji, where the own one cannot draw them.
const EMOJI: &str = if cfg!(windows) { "cmd+." } else { "ctrl+cmd+Space" };

#[derive(Default)]
pub struct Wheel {
    window: RefCell<Option<Window>>,
    /// What the drops and the rows of the open window stand for.
    items: RefCell<Vec<Item>>,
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

    fn show(&self, controller: &Rc<Controller>, by_keys: bool) -> Result<(), PlatformError> {
        let Some((screen, x, y)) = nimb_shell::pointer(controller.rest().window()) else {
            return Ok(());
        };
        let sample = controller.shows_samples();
        let settings = controller.settings();
        let items: Vec<_> =
            settings.wheel.items.iter().filter(|item| runs(item, &settings.modules)).collect();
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
        let bubbles = if theme.is_glass() { items.len() + 1 } else { 0 };
        nimb_shell::set_bubbles(wheel.window(), bubbles, theme.is_dark());
        let shown = items.iter().map(|item| look(item)).collect::<Vec<_>>();
        wheel.set_items(ModelRc::from(&*shown));
        let side = f64::from(wheel.get_side());
        let mut place = around((x, y), side, (screen.width, screen.height), screen.top_inset);
        self.middle.set(Some((screen, place.x + side / 2.0, place.y + side / 2.0)));
        if sample {
            // Beside the screen, where it is in nobody's way. One point of it has to be visible.
            place.x = screen.width - 1.0;
        }
        self.items.replace(items.into_iter().cloned().collect());
        self.phrases.replace(phrases.into_iter().cloned().collect());
        nimb_shell::place_on(wheel.window(), &screen, place);
        nimb_ui::settle(wheel.window());
        nimb_shell::set_opacity(wheel.window(), 0.0);
        nimb_shell::prepare_banner(wheel.window());
        wheel.show()?;
        if !sample {
            nimb_shell::watch_presses(wheel.window(), true);
        }
        if by_keys && !sample {
            nimb_shell::take_keyboard(wheel.window());
        }
        wheel.set_open(true);
        self.window.replace(Some(wheel));
        Ok(())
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
        let Some(item) = self.items.borrow().get(index).cloned() else { return };
        let page = match &item {
            Item::Phrases => {
                if let Some(wheel) = &*self.window.borrow() {
                    wheel.set_listing(true);
                }
                return;
            }
            Item::Emoji if nimb_shell::DRAWS_EMOJI => {
                self.close(controller, After::Nothing);
                // It grows out of the middle while the drops go.
                if let Some(place) = self.middle.get() {
                    controller.picker().open(controller, place);
                }
                return;
            }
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
            Item::Open(path) if !nimb_shell::open_file(&path) => {
                eprintln!("cannot open {}", path.display());
            }
            Item::Link(link) if !nimb_shell::open_link(&link) => {
                eprintln!("cannot open a web page");
            }
            _ => {}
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

/// `run` needs the keyboard to be back in the application in front.
pub fn type_soon(controller: &Weak<Controller>, run: impl FnOnce() -> bool + 'static) {
    let weak = controller.clone();
    Timer::single_shot(KEYBOARD_DELAY, move || {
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

/// A page of a module that is off does not exist.
fn runs(item: &Item, modules: &Modules) -> bool {
    match item {
        Item::Limits => modules.limits,
        Item::Timer => modules.timer,
        Item::Clipboard => modules.clipboard,
        Item::Shelf => modules.shelf,
        Item::Notes => modules.notes,
        Item::Awake => modules.awake,
        _ => true,
    }
}

fn page(item: &Item) -> Option<PageKind> {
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
        Item::Phrases => WheelKind::Phrases,
        Item::Panel => WheelKind::Panel,
        Item::Limits => WheelKind::Limits,
        Item::Timer => WheelKind::Timer,
        Item::Clipboard => WheelKind::Clipboard,
        Item::Shelf => WheelKind::Shelf,
        Item::Notes => WheelKind::Notes,
        Item::Awake => WheelKind::Awake,
        Item::Settings => WheelKind::Settings,
        Item::Open(_) => WheelKind::Open,
        Item::Link(_) => WheelKind::Link,
        Item::Keys(_) => WheelKind::Keys,
    }
}

pub fn look(item: &Item) -> WheelItem {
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
    let picture = match item {
        Item::Open(path) => nimb_shell::file_icon(path, ICON_SIDE),
        _ => None,
    };
    WheelItem {
        kind: kind(item),
        label: label.into(),
        picture: picture.map(Image::from_rgba8_premultiplied).unwrap_or_default(),
    }
}

fn file_name(path: &Path) -> String {
    nimb_shell::bundle_name(path).unwrap_or_else(|| {
        let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
        name.unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
    })
}

/// As the menus of this system write it.
pub fn written(keys: &Shortcut) -> String {
    if cfg!(target_os = "macos") { keys.symbols() } else { keys.words() }
}
