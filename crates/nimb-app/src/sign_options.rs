//! Choosing the icon of a button, on the settings page about the wheel.

use std::{
    cell::RefCell,
    path::Path,
    rc::{Rc, Weak},
};

use nimb_core::{
    emoji::{self, List},
    icons::{self, Icon},
    settings::Settings as Stored,
    tiles::Tiles,
    wheel::{Button, Sign},
};
use nimb_shell::EmojiFont;
use nimb_ui::{Settings as Window, SignOptions, SignTab, WheelOptions};
use slint::ComponentHandle;

use crate::{
    choices::edit,
    controller::Controller,
    gallery::{Entry, Gallery, Painter, number},
};

const PICTURES: &str = "/System/Library/Desktop Pictures";
/// Points of the picture in a tile.
const PICTURE: f32 = 26.0;
/// About 7 MB.
const MOST_PICTURES: usize = 640;
/// At most this much of the list can be seen at once.
const SEEN: f32 = 320.0;
/// Icons are larger than emoji, because they have no colours to tell them apart.
const ICONS: (usize, f32) = (7, 324.0 / 7.0);
const EMOJI: (usize, f32) = (8, 324.0 / 8.0);

/// It exists while somebody chooses, and so do the lists and the pictures.
struct Open {
    /// Which button of which folder.
    folder: Option<usize>,
    index: usize,
    now: Option<Sign>,
    russian: bool,
    icons: Vec<Icon>,
    emoji: List,
    gallery: Gallery,
    painter: Painter,
}

type Slot = Rc<RefCell<Option<Open>>>;

pub fn connect(controller: &Rc<Controller>, window: &Window) {
    let options = window.global::<SignOptions>();
    options.set_chooses_files(nimb_shell::chooses_files() && nimb_shell::READS_PICTURES);
    let slot = Slot::default();
    let (weak, shown) = (Rc::downgrade(controller), window.as_weak());
    options.on_start({
        let slot = slot.clone();
        move |index| {
            let (Some(controller), Some(window)) = (weak.upgrade(), shown.upgrade()) else {
                return;
            };
            let folder = usize::try_from(window.global::<WheelOptions>().get_folder()).ok();
            let Ok(index) = usize::try_from(index) else { return };
            let now = {
                let settings = controller.settings();
                let button = settings.wheel.buttons(folder).get(index);
                button.and_then(|button| button.sign.clone())
            };
            let open = Open::new(&controller, &window, (folder, index), now);
            slot.replace(Some(open));
            change(&slot, &window, Open::start);
        }
    });
    let on = |action: fn(&mut Open, &Window)| {
        let (slot, shown) = (slot.clone(), window.as_weak());
        move || {
            if let Some(window) = shown.upgrade() {
                change(&slot, &window, action);
            }
        }
    };
    options.on_searched(on(Open::search));
    options.on_scrolled(on(Open::fill));
    options.on_arrived(on(|open, window| {
        if open.gallery.take(&open.painter) {
            open.fill(window);
        }
    }));
    options.on_pick_tab({
        let (slot, shown) = (slot.clone(), window.as_weak());
        move |tab| {
            let Some(window) = shown.upgrade() else { return };
            window.global::<SignOptions>().set_tab(tab);
            change(&slot, &window, |open, window| {
                window.global::<SignOptions>().set_query("".into());
                open.search(window);
            });
        }
    });
    options.on_step({
        let (slot, shown) = (slot.clone(), window.as_weak());
        move |right, down| {
            let Some(window) = shown.upgrade() else { return };
            if let Some(open) = &mut *slot.borrow_mut() {
                open.step(&window, right, down);
            }
        }
    });
    let choose = Choose { weak: Rc::downgrade(controller), window: window.as_weak(), slot };
    options.on_picked({
        let choose = choose.clone();
        move |index| {
            let sign = {
                let open = choose.slot.borrow();
                let Some(open) = &*open else { return };
                let Ok(index) = usize::try_from(index) else { return };
                let Some(key) = open.gallery.key(index) else { return };
                let is_icon = choose.window.upgrade().is_some_and(|window| {
                    window.global::<SignOptions>().get_tab() == SignTab::Icons
                });
                if is_icon { Sign::Icon(key) } else { Sign::Emoji(key) }
            };
            choose.put(Some(sign));
        }
    });
    options.on_reset({
        let choose = choose.clone();
        move || choose.put(None)
    });
    options.on_choose_file(move || {
        let choose = choose.clone();
        let own = std::env::home_dir().map(|home| home.join("Pictures"));
        let folder = own.unwrap_or_else(|| PICTURES.into());
        nimb_shell::choose_file(Path::new(&folder), move |path| {
            let sign = choose.weak.upgrade().and_then(|controller| controller.signs().keep(&path));
            // What is no picture changes nothing.
            if sign.is_some() {
                choose.put(sign);
            }
        });
    });
}

/// What is needed to give a button its new sign.
#[derive(Clone)]
struct Choose {
    weak: Weak<Controller>,
    window: slint::Weak<Window>,
    slot: Slot,
}

impl Choose {
    fn put(&self, sign: Option<Sign>) {
        let Some((folder, index)) = self.slot.take().map(|open| (open.folder, open.index)) else {
            return;
        };
        edit(&self.weak, |settings: &mut Stored| {
            let buttons = settings.wheel.buttons_mut(folder);
            if let Some(button) = buttons.and_then(|buttons| buttons.get_mut(index)) {
                *button = Button { sign, ..button.clone() };
            }
        });
        if let Some(window) = self.window.upgrade() {
            window.global::<SignOptions>().invoke_closed();
        }
    }
}

fn change(slot: &Slot, window: &Window, action: impl FnOnce(&mut Open, &Window)) {
    // Nobody chooses any more.
    if let Some(open) = &mut *slot.borrow_mut() {
        action(open, window);
    }
}

impl Open {
    fn new(
        controller: &Controller,
        window: &Window,
        (folder, index): (Option<usize>, usize),
        now: Option<Sign>,
    ) -> Self {
        let side = (PICTURE * window.window().scale_factor()).round() as u32;
        let shown = window.as_weak();
        let painter = Painter::of_emoji(side, move || {
            let arrived = |window: Window| window.global::<SignOptions>().invoke_arrived();
            shown.upgrade_in_event_loop(arrived).is_ok()
        });
        let version = EmojiFont::open().and_then(|font| emoji::newest(|text| font.knows(text)));
        Self {
            folder,
            index,
            now,
            russian: controller.speaks_russian(),
            icons: icons::all(),
            emoji: List::read(version.unwrap_or_default()),
            gallery: Gallery::new(MOST_PICTURES),
            painter,
        }
    }

    fn start(&mut self, window: &Window) {
        let options = window.global::<SignOptions>();
        options.set_tiles(self.gallery.model());
        options.set_chosen(self.now.is_some());
        options.set_picture(slint::Image::default());
        options.set_tab(match &self.now {
            None | Some(Sign::Icon(_)) => SignTab::Icons,
            Some(Sign::Emoji(_)) => SignTab::Emoji,
            Some(Sign::File(_)) => {
                let items = window.global::<WheelOptions>().get_items();
                let item = slint::Model::row_data(&items, self.index);
                options.set_picture(item.map(|item| item.picture).unwrap_or_default());
                SignTab::File
            }
        });
        options.set_query("".into());
        self.search(window);
    }

    fn search(&mut self, window: &Window) {
        let options = window.global::<SignOptions>();
        let query = options.get_query();
        let now = self.now.as_ref();
        let (entries, (columns, side)): (Vec<_>, _) = match options.get_tab() {
            SignTab::File => (Vec::new(), ICONS),
            SignTab::Icons => {
                let is_now =
                    |icon: &Icon| matches!(now, Some(Sign::Icon(name)) if name == icon.name);
                let entry = |icon: Icon| Entry {
                    key: icon.name.to_owned(),
                    label: icon.label(self.russian).into(),
                    sign: Some(icon.outline),
                    chosen: is_now(&icon),
                    ..Entry::default()
                };
                (icons::search(&self.icons, &query).into_iter().map(entry).collect(), ICONS)
            }
            SignTab::Emoji => {
                let entry = |at: usize| {
                    let emoji = &self.emoji.emoji[at];
                    Entry {
                        key: emoji.text.to_owned(),
                        label: emoji.name(self.russian).into(),
                        chosen: matches!(now, Some(Sign::Emoji(text)) if text == emoji.text),
                        ..Entry::default()
                    }
                };
                (self.emoji.search(&query).into_iter().map(entry).collect(), EMOJI)
            }
        };
        let tiles = Tiles::grid(&[entries.len()], columns, (side, side), 0.0);
        options.set_content_height(tiles.height);
        options.set_nothing(entries.is_empty());
        options.set_hot(-1);
        options.set_top(0.0);
        self.gallery.show(entries, tiles);
        self.scroll(window, 0.0);
        self.fill(window);
    }

    fn fill(&mut self, window: &Window) {
        let missing = self.gallery.fill(window.global::<SignOptions>().get_top(), SEEN);
        self.painter.ask(missing);
    }

    fn scroll(&self, window: &Window, top: f32) {
        let options = window.global::<SignOptions>();
        options.set_wanted_top(top);
        options.set_wishes(options.get_wishes().wrapping_add(1));
    }

    fn step(&mut self, window: &Window, right: i32, down: i32) {
        let options = window.global::<SignOptions>();
        let Some(index) = self.gallery.step(options.get_hot(), right, down) else {
            // Back to the text.
            return options.set_hot(-1);
        };
        options.set_hot(number(index));
        let place = self.gallery.tiles().places[index];
        let (top, seen) = (options.get_top(), SEEN - place.height);
        if place.y < top {
            self.scroll(window, place.y);
        } else if place.y + place.height > top + seen {
            self.scroll(window, place.y + place.height - seen);
        }
    }
}
