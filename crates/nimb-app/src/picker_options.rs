//! The page about the window for emoji, GIFs, pictures and stickers.

use std::rc::Rc;

use nimb_core::{
    emoji::{List, Tone},
    settings::Settings as Stored,
    stickers::{Set, Stickers},
};
use nimb_pictures::Service;
use nimb_shell::EmojiFont;
use nimb_ui::{PickerOptions, Settings, StickerSet};
use slint::{ComponentHandle, Image, ModelRc, SharedString};

use crate::{choices::edit, controller::Controller, gallery::number, modules::report};

/// Shows the tones.
const HAND: &str = "👋";
/// Points of a hand.
const SIDE: f32 = 22.0;

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let options = window.global::<PickerOptions>();
    options.set_available(nimb_shell::DRAWS_EMOJI);
    let side = (SIDE * window.window().scale_factor()).round() as u32;
    options.set_tones(ModelRc::from(&*hands(side)));
    let weak = Rc::downgrade(controller);
    options.on_set_close_after({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.picker.close_after = on)
    });
    options.on_pick_tone({
        let weak = weak.clone();
        move |index| {
            if let Some(tone) = usize::try_from(index).ok().and_then(|at| Tone::ALL.get(at)) {
                edit(&weak, |settings| settings.picker.tone = *tone);
            }
        }
    });
    options.on_set_gifs({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.picker.gifs = on)
    });
    options.on_set_photos({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.picker.photos = on)
    });
    options.on_set_family({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.picker.family = on)
    });
    options.on_get_gifs_key(|| open_key_page(Service::Giphy));
    options.on_get_photos_key(|| open_key_page(Service::Pexels));
    // What is in files of its own, and not in the settings.
    let act = {
        let (weak, shown) = (weak, window.as_weak());
        move |action: &dyn Fn(&Controller)| {
            if let (Some(controller), Some(window)) = (weak.upgrade(), shown.upgrade()) {
                action(&controller);
                show_state(&controller, &window);
            }
        }
    };
    options.on_forget_recent({
        let act = act.clone();
        move || act(&|controller| controller.picker().forget_recent())
    });
    options.on_type_gifs_key({
        let act = act.clone();
        move |key| act(&|controller| controller.picker().keys().write(Service::Giphy, &key))
    });
    options.on_type_photos_key({
        let act = act.clone();
        move |key| act(&|controller| controller.picker().keys().write(Service::Pexels, &key))
    });
    options.on_add_set({
        let (act, shown) = (act.clone(), window.as_weak());
        move || {
            let Some(name) =
                shown.upgrade().map(|window| window.global::<PickerOptions>().invoke_first_name())
            else {
                return;
            };
            act(&|controller| {
                if let Some(stickers) = controller.picker().stickers() {
                    report("make a set", stickers.add_set(&name));
                }
            });
        }
    });
    options.on_rename_set({
        let act = act.clone();
        move |index, name| {
            act(&|controller| {
                if let Some((stickers, set)) = set(controller, index) {
                    report("rename the set", stickers.rename_set(&set, &name));
                }
            });
        }
    });
    options.on_remove_set({
        let act = act.clone();
        move |index| {
            act(&|controller| {
                if let Some((stickers, set)) = set(controller, index)
                    && !nimb_shell::throw_away(&stickers.folder().join(set))
                {
                    nimb_core::log_error!("cannot move the set to the trash");
                }
            });
        }
    });
    options.on_open_sets(move || {
        act(&|controller| {
            let stickers = controller.picker().stickers();
            if stickers.is_some_and(|stickers| !nimb_shell::open_file(stickers.folder())) {
                nimb_core::log_error!("cannot open the folder with the stickers");
            }
        });
    });
}

fn open_key_page(service: Service) {
    if !nimb_shell::open_link(service.key_page()) {
        nimb_core::log_error!("cannot open a web page");
    }
}

fn set(controller: &Controller, index: i32) -> Option<(Stickers, String)> {
    let stickers = controller.picker().stickers()?;
    let sets = stickers.sets();
    let name = sets.get(usize::try_from(index).ok()?)?.name.clone();
    Some((stickers, name))
}

/// Enough of a key to tell it from another one.
fn end(key: Option<String>) -> SharedString {
    let key = key.unwrap_or_default();
    let last = key.char_indices().rev().nth(3).map_or(0, |(at, _)| at);
    key[last..].into()
}

fn hands(side: u32) -> Vec<Image> {
    let Some(font) = EmojiFont::open() else { return Vec::new() };
    let list = List::read(u16::MAX);
    let Some(hand) = list.find(HAND).map(|at| list.emoji[at]) else { return Vec::new() };
    let drawn = Tone::ALL.iter().filter_map(|tone| font.draw(&hand.with(*tone), side));
    drawn.map(Image::from_rgba8_premultiplied).collect()
}

pub fn show(window: &Settings, settings: &Stored) {
    let options = window.global::<PickerOptions>();
    options.set_close_after(settings.picker.close_after);
    let tone = Tone::ALL.iter().position(|tone| *tone == settings.picker.tone);
    options.set_tone(tone.and_then(|at| at.try_into().ok()).unwrap_or(0));
    options.set_gifs(settings.picker.gifs);
    options.set_photos(settings.picker.photos);
    options.set_family(settings.picker.family);
}

/// What changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &Settings) {
    let (options, picker) = (window.global::<PickerOptions>(), controller.picker());
    options.set_has_recent(picker.has_recent());
    options.set_gifs_key(end(picker.keys().read(Service::Giphy)));
    options.set_photos_key(end(picker.keys().read(Service::Pexels)));
    let sets = picker.stickers().map(|stickers| stickers.sets()).unwrap_or_default();
    let set = |set: Set| StickerSet { name: set.name.into(), count: number(set.files.len()) };
    options.set_sets(ModelRc::from(&*sets.into_iter().map(set).collect::<Vec<_>>()));
}
