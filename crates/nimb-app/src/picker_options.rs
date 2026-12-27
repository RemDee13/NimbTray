//! The page about the window for emoji.

use std::rc::Rc;

use nimb_core::{
    emoji::{List, Tone},
    settings::Settings as Stored,
};
use nimb_shell::EmojiFont;
use nimb_ui::{PickerOptions, Settings};
use slint::{ComponentHandle, Image, ModelRc};

use crate::{choices::edit, controller::Controller};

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
    let shown = window.as_weak();
    options.on_forget_recent(move || {
        if let (Some(controller), Some(window)) = (weak.upgrade(), shown.upgrade()) {
            controller.picker().forget_recent();
            show_state(&controller, &window);
        }
    });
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
}

/// What changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &Settings) {
    window.global::<PickerOptions>().set_has_recent(controller.picker().has_recent());
}
