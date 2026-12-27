//! The settings of the wheel and of the shortcuts.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use nimb_core::{
    link,
    settings::{KeyAction, Settings as Stored},
    wheel::{Item, MOST_ITEMS},
};
use nimb_shell::{KeyRecorder, Recorded};
use nimb_ui::{ShortcutOf, WheelItem};
use slint::{Model, ModelRc, SharedString, Timer, VecModel};

use crate::{
    choices::{Choices, edit},
    controller::Controller,
    wheel::{AVAILABLE, kind, look},
};

const APPLICATIONS: &str = "/Applications";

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
    let add = {
        let weak = weak.clone();
        move |item: Item| {
            edit(&weak, |settings| {
                if settings.wheel.items.len() < MOST_ITEMS {
                    settings.wheel.items.push(item);
                }
            });
        }
    };
    options.on_add({
        let add = add.clone();
        move |wanted| {
            if let Some(item) = Item::PLAIN.into_iter().find(|item| kind(item) == wanted) {
                add(item);
            }
        }
    });
    options.on_add_address({
        let add = add.clone();
        move |text| match address(&text) {
            Some(item) => {
                add(item);
                true
            }
            None => false,
        }
    });
    options.on_choose_file(move || {
        let add = add.clone();
        nimb_shell::choose_file(Path::new(APPLICATIONS), move |path| add(Item::Open(path)));
    });
    let index = |index: i32| usize::try_from(index).unwrap_or(usize::MAX);
    options.on_move({
        let weak = weak.clone();
        move |from, to| {
            edit(&weak, |settings| {
                let items = &mut settings.wheel.items;
                if index(from).max(index(to)) < items.len() {
                    let item = items.remove(index(from));
                    items.insert(index(to), item);
                }
            });
        }
    });
    options.on_remove({
        let weak = weak.clone();
        move |at| {
            edit(&weak, |settings| {
                if index(at) < settings.wheel.items.len() {
                    settings.wheel.items.remove(index(at));
                }
            });
        }
    });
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
        let weak = Rc::downgrade(controller);
        move |of: ShortcutOf, recorded: Recorded| {
            let keys = match recorded {
                Recorded::Keys(keys) => Some(keys),
                Recorded::Cleared => None,
                Recorded::Cancelled => return,
            };
            edit(&weak, |settings| match of {
                ShortcutOf::Item if settings.wheel.items.len() < MOST_ITEMS => {
                    settings.wheel.items.extend(keys.map(Item::Keys));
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

/// Shows the current choices.
pub fn show(window: &impl Choices, settings: &Stored) {
    let options = window.wheel_options();
    options.set_enabled(settings.modules.wheel);
    options.set_four_fingers(settings.wheel.four_fingers);
    let items = &settings.wheel.items;
    let all = |items: &mut dyn Iterator<Item = &Item>| {
        ModelRc::from(&*items.map(look).collect::<Vec<WheelItem>>())
    };
    options.set_items(all(&mut items.iter()));
    options.set_more(all(&mut Item::PLAIN.iter().filter(|item| !items.contains(item))));
    options.set_full(items.len() >= MOST_ITEMS);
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
