//! The settings of the wheel and of the shortcuts.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use nimb_core::{
    link,
    look::{Colour, colour_wheel},
    settings::{KeyAction, Settings as Stored},
    wheel::{Aim, Button, COLOURS, Item, MOST_ITEMS, Sign, aim},
};
use nimb_shell::{KeyRecorder, Recorded};
use nimb_ui::{ShortcutOf, WheelAim, WheelItem, WheelKind, WheelOptions};
use slint::{
    Color, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, VecModel,
};

use crate::{
    choices::{Choices, edit},
    controller::{Controller, colour},
    gallery::number,
    signs::Signs,
    wheel::{AVAILABLE, kind, look},
};

const APPLICATIONS: &str = "/Applications";
/// How close to the middle of a folder a button has to be held to go into it.
const NEAR_FOLDER: f64 = 26.0;
/// Points of the circle to choose a colour from, and of the small one on the button for it. The
/// same as in wheel-options.slint.
const COLOUR_WHEEL: f32 = 136.0;
const RAINBOW: f32 = 22.0;
/// Of the folder that begins with the buttons for music.
const MUSIC: &str = "music-notes";

/// A button that was removed, and where it was.
type Removed = Rc<Cell<Option<(Option<usize>, usize, Button)>>>;

pub fn connect(controller: &Rc<Controller>, window: &impl Choices) {
    connect_shortcuts(controller, window);
    let options = window.wheel_options();
    options.set_available(AVAILABLE);
    options.set_fingers_available(nimb_shell::FEELS_FINGERS);
    options.set_chooses_files(nimb_shell::CHOOSES_FILES);
    options.set_phrases(ModelRc::new(VecModel::<SharedString>::default()));
    let weak = Rc::downgrade(controller);
    let change = |apply: fn(&mut Stored, bool)| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| apply(settings, on))
    };
    options.on_set_enabled(change(|settings, on| settings.modules.wheel = on));
    options.on_set_four_fingers(change(|settings, on| settings.wheel.four_fingers = on));
    options.on_allow({
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.allow_keys();
            }
        }
    });
    connect_buttons(controller, window);
    let index = |index: i32| usize::try_from(index).unwrap_or(usize::MAX);
    options.on_add_phrase({
        let weak = weak.clone();
        move |text| edit(&weak, |settings| settings.wheel.phrases.push(text.into()))
    });
    options.on_change_phrase({
        let weak = weak.clone();
        move |at, text| {
            edit(&weak, |settings| {
                if let Some(phrase) = settings.wheel.phrases.get_mut(index(at)) {
                    *phrase = text.into();
                }
            });
        }
    });
    options.on_remove_phrase(move |at| {
        let weak = weak.clone();
        // Later, because the row is still handling the press.
        Timer::single_shot(std::time::Duration::ZERO, move || {
            edit(&weak, |settings| {
                if index(at) < settings.wheel.phrases.len() {
                    settings.wheel.phrases.remove(index(at));
                }
            });
        });
    });
}

/// The folder that a window shows, or the wheel itself.
fn folder(options: &WheelOptions) -> Option<usize> {
    usize::try_from(options.get_folder()).ok()
}

fn connect_buttons(controller: &Rc<Controller>, window: &impl Choices) {
    let options = window.wheel_options();
    let removed = Removed::default();
    let change = {
        let (weak, window) = (Rc::downgrade(controller), window.as_weak());
        // The change comes with the folder that the window shows.
        move |apply: &dyn Fn(&mut nimb_core::wheel::Wheel, Option<usize>)| {
            if let Some(window) = window.upgrade() {
                let folder = folder(&window.wheel_options());
                edit(&weak, |settings| apply(&mut settings.wheel, folder));
            }
        }
    };
    let add = {
        let change = change.clone();
        move |button: Button| {
            change(&|wheel, folder| {
                wheel.add(folder, button.clone());
            });
        }
    };
    options.on_add({
        let add = add.clone();
        move |wanted: WheelKind| {
            if let Some(item) = Item::PLAIN.into_iter().find(|item| kind(item) == wanted) {
                add(item.into());
            }
        }
    });
    options.on_add_folder({
        let add = add.clone();
        move |name, music| {
            let inside = if music { Item::MUSIC.map(Button::from).to_vec() } else { Vec::new() };
            let name = (!name.is_empty()).then(|| name.into());
            let sign = music.then(|| Sign::Icon(MUSIC.into()));
            add(Button { name, sign, ..Item::Folder(inside).into() });
        }
    });
    options.on_add_address({
        let add = add.clone();
        move |text| match address(&text) {
            Some(item) => {
                add(item.into());
                true
            }
            None => false,
        }
    });
    options.on_choose_file(move || {
        let add = add.clone();
        nimb_shell::choose_file(Path::new(APPLICATIONS), move |path| add(Item::Open(path).into()));
    });
    let index = |index: i32| usize::try_from(index).unwrap_or(usize::MAX);
    options.on_open_folder({
        let (weak, window) = (Rc::downgrade(controller), window.as_weak());
        move |folder| {
            if let (Some(controller), Some(window)) = (weak.upgrade(), window.upgrade()) {
                window.wheel_options().set_folder(folder);
                show_buttons(&window.wheel_options(), &controller.settings(), controller.signs());
            }
        }
    });
    options.on_aim({
        let window = window.as_weak();
        move |from, to, x, y, ring| {
            let nothing = WheelAim { place: to, folder: -1 };
            let Some(window) = window.upgrade() else { return nothing };
            let items = window.wheel_options().get_items();
            let folders: Vec<_> = items.iter().map(|item| item.kind == WheelKind::Folder).collect();
            let place = (f64::from(x), f64::from(y));
            match aim(&folders, index(from), index(to), place, ring.into(), NEAR_FOLDER) {
                Aim::Place(place) => WheelAim { place: number(place), folder: -1 },
                Aim::Folder(folder) => WheelAim { place: to, folder: number(folder) },
            }
        }
    });
    options.on_move({
        let change = change.clone();
        move |from, to| change(&|wheel, folder| wheel.move_to(folder, index(from), index(to)))
    });
    options.on_move_into({
        let change = change.clone();
        move |from, into| {
            change(&|wheel, _| {
                wheel.move_into(index(from), index(into));
            });
        }
    });
    options.on_move_out({
        let change = change.clone();
        move |from| {
            change(&|wheel, folder| {
                if let Some(folder) = folder {
                    wheel.move_out(folder, index(from));
                }
            });
        }
    });
    options.on_rename({
        let change = change.clone();
        move |at, name| {
            change(&|wheel, folder| {
                let buttons = wheel.buttons_mut(folder);
                if let Some(button) = buttons.and_then(|buttons| buttons.get_mut(index(at))) {
                    button.name = (!name.trim().is_empty()).then(|| name.to_string());
                }
            });
        }
    });
    connect_colours(&options, {
        let change = change.clone();
        move |at, colour| {
            change(&|wheel, folder| {
                let buttons = wheel.buttons_mut(folder);
                if let Some(button) = buttons.and_then(|buttons| buttons.get_mut(index(at))) {
                    button.colour = colour;
                }
            });
        }
    });
    options.on_want_wheel({
        let window = window.as_weak();
        move |wanted| {
            let Some(window) = window.upgrade() else { return };
            let scale = window.window().scale_factor();
            let picture = wanted.then(|| colour_picture(COLOUR_WHEEL * scale));
            window.wheel_options().set_wheel(picture.unwrap_or_default());
        }
    });
    options.on_remove({
        let (removed, window) = (removed.clone(), window.as_weak());
        let change = change.clone();
        move |at| {
            let Some(window) = window.upgrade() else { return };
            window.wheel_options().set_restorable(true);
            change(&|wheel, folder| {
                let button = wheel.remove(folder, index(at));
                removed.set(button.map(|button| (folder, index(at), button)));
            });
        }
    });
    options.on_restore({
        let (weak, window) = (Rc::downgrade(controller), window.as_weak());
        move || {
            let (Some(window), Some(controller)) = (window.upgrade(), weak.upgrade()) else {
                return;
            };
            window.wheel_options().set_restorable(false);
            let Some((folder, at, button)) = removed.take() else { return };
            // The folder may be gone meanwhile, and then the wheel itself takes it.
            let there = folder.filter(|folder| {
                controller
                    .settings()
                    .wheel
                    .items
                    .get(*folder)
                    .is_some_and(|one| one.item.is_folder())
            });
            window.wheel_options().set_folder(there.map_or(-1, number));
            edit(&weak, |settings| {
                let wheel = &mut settings.wheel;
                if wheel.add(there, button.clone()) {
                    let last = wheel.buttons(there).len() - 1;
                    wheel.move_to(there, last, at.min(last));
                }
            });
        }
    });
}

/// `store` gives the button at this place its colour, or takes it away.
fn connect_colours(options: &WheelOptions, store: impl Fn(i32, Option<Colour>) + 'static) {
    options.set_colours(ModelRc::from(COLOURS.map(colour)));
    // Small, so it is sharp enough on every display.
    options.set_rainbow(colour_picture(RAINBOW * 2.0));
    options.on_written(|shown| stored_colour(shown).to_string().into());
    let store = Rc::new(store);
    options.on_set_colour({
        let store = store.clone();
        move |at, wanted| store(at, Some(stored_colour(wanted)))
    });
    options.on_clear_colour({
        let store = store.clone();
        move |at| store(at, None)
    });
    options.on_type_colour(move |at, text| {
        let wanted = text.parse().ok();
        // Without any text it is the usual one again.
        let known = wanted.is_some() || text.trim().is_empty();
        if known {
            store(at, wanted);
        }
        known
    });
}

fn stored_colour(colour: Color) -> Colour {
    Colour([colour.red(), colour.green(), colour.blue()])
}

/// All colours in a circle that is so many pixels wide.
fn colour_picture(side: f32) -> Image {
    let side = side.round().max(1.0) as u32;
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    pixels.make_mut_bytes().copy_from_slice(&colour_wheel(side as usize));
    Image::from_rgba8_premultiplied(pixels)
}

/// A page, also without its beginning, or something that exists on this computer.
fn address(text: &str) -> Option<Item> {
    let text = text.trim();
    if link::is_web(text) {
        return Some(Item::Link(text.to_owned()));
    }
    // As Windows copies a path.
    let path = PathBuf::from(text.trim_matches('"'));
    if path.is_absolute() {
        return path.exists().then_some(Item::Open(path));
    }
    let page = format!("https://{text}");
    (text.contains('.') && link::is_web(&page)).then_some(Item::Link(page))
}

/// What the keys of a row do. Those of the wheel's items are pressed, not waited for.
fn key_action(of: ShortcutOf) -> Option<KeyAction> {
    Some(match of {
        ShortcutOf::Panel => KeyAction::Panel,
        ShortcutOf::Wheel => KeyAction::Wheel,
        ShortcutOf::Picker => KeyAction::Picker,
        ShortcutOf::Awake => KeyAction::Awake,
        ShortcutOf::Timer => KeyAction::Timer,
        ShortcutOf::Clipboard => KeyAction::Clipboard,
        ShortcutOf::Note => KeyAction::Note,
        ShortcutOf::Microphone => KeyAction::Microphone,
        ShortcutOf::Nothing | ShortcutOf::Item => return None,
    })
}

fn connect_shortcuts(controller: &Rc<Controller>, window: &impl Choices) {
    let shortcuts = window.shortcuts();
    shortcuts.set_available(nimb_shell::HAS_SHORTCUTS);
    shortcuts.set_microphone_available(nimb_controls::audio::microphone_support().is_available());
    let recorder = Rc::new(RefCell::new(None));
    let store = {
        let (weak, window) = (Rc::downgrade(controller), window.as_weak());
        move |of: ShortcutOf, recorded: Recorded| {
            let keys = match recorded {
                Recorded::Keys(keys) => Some(keys),
                Recorded::Cleared => None,
                Recorded::Cancelled => return,
            };
            let folder = window.upgrade().and_then(|window| folder(&window.wheel_options()));
            edit(&weak, |settings| match of {
                ShortcutOf::Item => {
                    if let Some(keys) = keys {
                        settings.wheel.add(folder, Item::Keys(keys).into());
                    }
                }
                _ => {
                    if let Some(action) = key_action(of) {
                        settings.set_keys(action, keys);
                    }
                }
            });
        }
    };
    shortcuts.on_clear({
        let store = store.clone();
        move |of| store(of, Recorded::Cleared)
    });
    let (window, weak) = (window.as_weak(), Rc::downgrade(controller));
    shortcuts.on_record(move |of| {
        let (Some(shown), Some(controller)) = (window.upgrade(), weak.upgrade()) else { return };
        let shortcuts = shown.shortcuts();
        // A second press ends it.
        let of = if shortcuts.get_recording() == of { ShortcutOf::Nothing } else { of };
        shortcuts.set_recording(of);
        controller.pause_shortcuts(of != ShortcutOf::Nothing);
        if of == ShortcutOf::Nothing {
            recorder.take();
            return;
        }
        let (window, weak, store) = (window.clone(), weak.clone(), store.clone());
        let slot = Rc::downgrade(&recorder);
        recorder.replace(Some(KeyRecorder::new(move |recorded| {
            let (window, weak, store) = (window.clone(), weak.clone(), store.clone());
            let slot = slot.clone();
            // Later, because the recorder must not end inside its own call.
            Timer::single_shot(std::time::Duration::ZERO, move || {
                if slot.upgrade().and_then(|slot| slot.take()).is_none() {
                    return;
                }
                if let Some(window) = window.upgrade() {
                    window.shortcuts().set_recording(ShortcutOf::Nothing);
                }
                store(of, recorded);
                if let Some(controller) = weak.upgrade() {
                    controller.pause_shortcuts(false);
                }
            });
        })));
    });
}

/// Shows the buttons of the wheel or of the folder that is open.
fn show_buttons(options: &WheelOptions, settings: &Stored, signs: &Signs) {
    let wheel = &settings.wheel;
    let opened = folder(options).and_then(|folder| wheel.items.get(folder));
    let opened = opened.filter(|button| button.item.is_folder());
    if opened.is_none() {
        options.set_folder(-1);
    }
    options.set_opened(opened.map(|button| look(button, signs)).unwrap_or_default());
    let folder = folder(options);
    let buttons = wheel.buttons(folder);
    let all = |buttons: &mut dyn Iterator<Item = Button>| {
        ModelRc::from(&*buttons.map(|button| look(&button, signs)).collect::<Vec<WheelItem>>())
    };
    options.set_items(all(&mut buttons.iter().cloned()));
    let is_there = |item: &Item| buttons.iter().any(|button| button.item == *item);
    // On the wheel itself the buttons for music are offered together, as a folder.
    let needs_window = |item: &Item| matches!(item, Item::Gifs | Item::Photos | Item::Stickers);
    let offered = |item: &Item| {
        !is_there(item)
            && (folder.is_some() || !item.is_music())
            && (nimb_shell::DRAWS_EMOJI || !needs_window(item))
    };
    options.set_more(all(&mut Item::PLAIN.into_iter().filter(offered).map(Button::from)));
    options.set_full(buttons.len() >= MOST_ITEMS);
    let own: Vec<_> = wheel.own_colours().into_iter().map(colour).collect();
    options.set_own_colours(ModelRc::from(&*own));
}

/// Shows the current choices.
pub fn show(window: &impl Choices, settings: &Stored, signs: &Signs) {
    let options = window.wheel_options();
    options.set_enabled(settings.modules.wheel);
    options.set_four_fingers(settings.wheel.four_fingers);
    show_buttons(&options, settings, signs);
    let phrases = options.get_phrases();
    if let Some(model) = phrases.as_any().downcast_ref::<VecModel<SharedString>>() {
        follow(model, &settings.wheel.phrases);
    }
}

/// Changes only what is different, because the user may be typing in one of the rows.
fn follow(model: &VecModel<SharedString>, wanted: &[String]) {
    while model.row_count() > wanted.len() {
        let same = |at: &usize| model.row_data(*at).as_deref() == wanted.get(*at).map(|t| &**t);
        let gone = (0..wanted.len()).find(|at| !same(at)).unwrap_or(wanted.len());
        model.remove(gone);
    }
    for (index, text) in wanted.iter().enumerate() {
        match model.row_data(index) {
            Some(shown) if shown == *text => {}
            Some(_) => model.set_row_data(index, text.into()),
            None => model.push(text.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_comes_back_as_it_was() {
        for wanted in COLOURS {
            assert_eq!(stored_colour(colour(wanted)), wanted);
        }
        let size = colour_picture(COLOUR_WHEEL * 1.5).size();
        assert_eq!((size.width, size.height), (204, 204));
    }

    #[test]
    fn rows_keep_their_places() {
        let model = VecModel::<SharedString>::default();
        let check = |wanted: &[&str]| {
            let wanted: Vec<_> = wanted.iter().map(ToString::to_string).collect();
            follow(&model, &wanted);
            let shown: Vec<_> = model.iter().map(String::from).collect();
            assert_eq!(shown, wanted);
        };
        check(&["a", "b", "c"]);
        check(&["a", "c"]);
        check(&["a", "changed"]);
        check(&["a", "changed", "new"]);
        check(&[]);
    }

    #[test]
    fn an_address_is_a_page_or_a_path() {
        let page = |text: &str| Some(Item::Link(text.to_owned()));
        assert_eq!(address(" https://example.com/a "), page("https://example.com/a"));
        assert_eq!(address("example.com"), page("https://example.com"));
        for wrong in ["", "word", "file:///etc/hosts", "two words.com", "/not/here"] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
        let folder = std::env::temp_dir();
        let text = folder.to_string_lossy();
        assert_eq!(address(&text), Some(Item::Open(folder.clone())));
        assert_eq!(address(&format!("\"{text}\"")), Some(Item::Open(folder.clone())));
    }
}
