//! The settings of the notifications that other applications send.

use std::{
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::{
    messages::{AppRule, Messages, Show, Sound, Words},
    settings::{Hover, Settings as Stored},
};
use nimb_ui::{AppMessages, MessageOptions, MessagesPart};
use slint::{Model, ModelRc, SharedString, Timer};

use crate::{
    choices::{Choices, edit, number},
    controller::Controller,
};

/// The order in the interface.
const WORDS: [Words; 3] = [Words::All, Words::Name, Words::Nothing];
const SOUNDS: [Sound; 3] = [Sound::System, Sound::Own, Sound::Silent];
const SHOWS: [Show; 3] = [Show::Banner, Show::List, Show::Nothing];
const HOVERS: [Hover; 2] = [Hover::Work, Hover::Messages];

pub fn connect(controller: &Rc<Controller>, window: &impl Choices) {
    let page = window.message_options();
    page.set_available(nimb_shell::CATCHES_MESSAGES);
    let tunes: Vec<SharedString> = nimb_shell::tunes().into_iter().map(Into::into).collect();
    page.set_tunes(ModelRc::from(&*tunes));
    let weak = Rc::downgrade(controller);
    let change = |apply: fn(&mut Stored, bool)| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| apply(settings, on))
    };
    page.on_set_on(change(|settings, on| settings.messages.on = on));
    page.on_set_count(change(|settings, on| settings.messages.count = on));
    page.on_set_limits(change(|settings, on| settings.messages.limits = on));
    let change = |apply: fn(&mut Stored, usize)| {
        let weak = weak.clone();
        move |index: i32| {
            if let Ok(index) = index.try_into() {
                edit(&weak, |settings| apply(settings, index));
            }
        }
    };
    page.on_pick_words(change(|settings, index| {
        settings.messages.words = WORDS.get(index).copied().unwrap_or_default();
    }));
    page.on_pick_sound(change(|settings, index| {
        settings.messages.sound = SOUNDS.get(index).copied().unwrap_or_default();
    }));
    page.on_pick_hover(change(|settings, index| {
        settings.island.hover = HOVERS.get(index).copied().unwrap_or_default();
    }));
    page.on_pick_lines(change(|settings, lines| settings.messages.lines = lines as u32));
    page.on_pick_keep(change(|settings, hours| settings.messages.keep = hours as u32));
    page.on_pick_rows(change(|settings, rows| settings.messages.rows = rows as u32));
    page.on_turn({
        let weak = weak.clone();
        move |on| {
            if let Some(controller) = weak.upgrade() {
                controller.turn_all_notices(on);
            }
        }
    });
    page.on_allow({
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.allow_keys();
            }
        }
    });
    connect_tunes(&weak, window);
    connect_app(&weak, window);
}

fn connect_tunes(weak: &Weak<Controller>, window: &impl Choices) {
    let page = window.message_options();
    page.on_pick_tune({
        let weak = weak.clone();
        move |tune| edit(&weak, |settings| settings.messages.tune = tune.into())
    });
    page.on_choose_tune({
        let weak = weak.clone();
        move || choose(&weak, |messages, _, tune| messages.tune = tune, String::new())
    });
    let (shown, stored) = (window.as_weak(), weak.clone());
    page.on_play(move |tune| {
        let (Some(window), Some(controller)) = (shown.upgrade(), stored.upgrade()) else { return };
        let page = window.message_options();
        let tune = if tune.is_empty() {
            // A file. Its path is only in the settings.
            let settings = controller.settings();
            let own = (page.get_part() == MessagesPart::App)
                .then(|| settings.messages.rule(&page.get_app().name).tune)
                .flatten();
            own.unwrap_or_else(|| settings.messages.tune.clone())
        } else {
            tune.into()
        };
        nimb_shell::play_tune(&tune, page.get_volume() as f32 / 100.0);
    });
    let shown = window.as_weak();
    page.on_move_volume(move |volume| {
        if let Some(window) = shown.upgrade() {
            window.message_options().set_volume(volume.clamp(0, 100));
        }
    });
    let (shown, weak) = (window.as_weak(), weak.clone());
    page.on_keep_volume(move || {
        let Some(window) = shown.upgrade() else { return };
        let volume = window.message_options().get_volume();
        edit(&weak, |settings| settings.messages.volume = volume.try_into().unwrap_or_default());
        // The user wants to hear how loud it is now.
        if let Some(controller) = weak.upgrade() {
            let tune = controller.settings().messages.tune.clone();
            nimb_shell::play_tune(&tune, volume as f32 / 100.0);
        }
    });
}

/// The page of one application.
fn connect_app(weak: &Weak<Controller>, window: &impl Choices) {
    let page = window.message_options();
    page.on_open_app({
        let (shown, weak) = (window.as_weak(), weak.clone());
        move |name| {
            let (Some(window), Some(controller)) = (shown.upgrade(), weak.upgrade()) else {
                return;
            };
            let app = app(&controller, &controller.settings().messages.rule(&name));
            let page = window.message_options();
            page.set_app(app);
            page.set_part(MessagesPart::App);
        }
    });
    let change = |apply: fn(&mut AppRule, i32)| {
        let (shown, weak) = (window.as_weak(), weak.clone());
        move |value: i32| {
            let Some(window) = shown.upgrade() else { return };
            let name = window.message_options().get_app().name;
            edit(&weak, |settings| settings.messages.change(&name, |rule| apply(rule, value)));
        }
    };
    page.on_pick_app_show(change(|rule, index| rule.show = at(&SHOWS, index).unwrap_or_default()));
    page.on_pick_app_words(change(|rule, index| rule.words = at(&WORDS, index)));
    page.on_pick_app_stay(change(|rule, seconds| rule.stay = seconds.try_into().ok()));
    let urgent = change(|rule, on| rule.urgent = on != 0);
    page.on_set_app_urgent(move |on| urgent(on.into()));
    let follow = change(|rule, _| rule.tune = None);
    page.on_follow_app_tune(move || follow(0));
    page.on_pick_app_tune({
        let (shown, weak) = (window.as_weak(), weak.clone());
        move |tune| {
            let Some(window) = shown.upgrade() else { return };
            let name = window.message_options().get_app().name;
            let tune = Some(String::from(tune));
            edit(&weak, |settings| settings.messages.change(&name, |rule| rule.tune = tune));
        }
    });
    page.on_choose_app_tune({
        let (shown, weak) = (window.as_weak(), weak.clone());
        move || {
            let Some(window) = shown.upgrade() else { return };
            let name = window.message_options().get_app().name;
            let keep = |messages: &mut Messages, app: &str, tune| {
                messages.change(app, |rule| rule.tune = Some(tune));
            };
            choose(&weak, keep, name.into());
        }
    });
    let (shown, weak) = (window.as_weak(), weak.clone());
    page.on_forget_app(move || {
        let (shown, weak) = (shown.clone(), weak.clone());
        // Later, because the page goes away with the button that is still handling the press.
        Timer::single_shot(Duration::ZERO, move || {
            let Some(window) = shown.upgrade() else { return };
            let page = window.message_options();
            let name = page.get_app().name;
            page.set_part(MessagesPart::All);
            edit(&weak, |settings| settings.messages.apps.retain(|rule| rule.name != *name));
        });
    });
}

/// Lets the user choose a file with a sound, which is heard at once.
fn choose(weak: &Weak<Controller>, keep: fn(&mut Messages, &str, String), app: String) {
    let folder = std::env::home_dir().unwrap_or_default();
    let weak = weak.clone();
    nimb_shell::choose_file(&folder, move |path| {
        let (Some(path), Some(controller)) = (path.to_str(), weak.upgrade()) else { return };
        let volume = controller.settings().messages.volume;
        // Otherwise it is no sound that the system can play.
        if nimb_shell::play_tune(path, volume as f32 / 100.0) {
            controller.edit_settings(|settings| keep(&mut settings.messages, &app, path.into()));
        }
    });
}

fn at<T: Copy>(all: &[T], index: i32) -> Option<T> {
    all.get(usize::try_from(index).ok()?).copied()
}

fn place<T: PartialEq>(all: &[T], one: &T) -> i32 {
    let index = all.iter().position(|known| known == one);
    index.and_then(|index| index.try_into().ok()).unwrap_or_default()
}

/// The name of a sound of the system, or that of a file.
fn split(tune: &str) -> (SharedString, SharedString) {
    let path = Path::new(tune);
    if path.is_absolute() {
        let name = path.file_name().unwrap_or(path.as_os_str());
        (SharedString::new(), name.to_string_lossy().as_ref().into())
    } else {
        (tune.into(), SharedString::new())
    }
}

fn app(controller: &Controller, rule: &AppRule) -> AppMessages {
    let (tune, file) = split(rule.tune.as_deref().unwrap_or_default());
    let icon = |program: &PathBuf| controller.modules().messages.icon(program);
    AppMessages {
        name: (&rule.name).into(),
        picture: rule.program.as_ref().map(icon).unwrap_or_default(),
        show: place(&SHOWS, &rule.show),
        words: rule.words.map_or(-1, |words| place(&WORDS, &words)),
        stay: rule.stay.map_or(-1, number),
        tuned: rule.tune.is_some(),
        tune,
        file,
        urgent: rule.urgent,
    }
}

pub fn show(controller: &Controller, window: &impl Choices, settings: &Stored) {
    let (page, messages) = (window.message_options(), &settings.messages);
    page.set_on(messages.on);
    page.set_words(place(&WORDS, &messages.words));
    page.set_lines(number(messages.lines));
    page.set_sound(place(&SOUNDS, &messages.sound));
    let (tune, file) = split(&messages.tune);
    page.set_tune(tune);
    page.set_file(file);
    page.set_volume(number(messages.volume));
    page.set_keep(number(messages.keep));
    page.set_count(messages.count);
    page.set_hover(place(&HOVERS, &settings.island.hover));
    page.set_limits(messages.limits);
    page.set_rows(number(messages.rows));
    let apps: Vec<_> = messages.apps.iter().map(|rule| app(controller, rule)).collect();
    let open = page.get_app().name;
    if let Some(app) = apps.iter().find(|app| app.name == open) {
        page.set_app(app.clone());
    }
    // A new list would drop the row that the user is about to press.
    if !page.get_apps().iter().eq(apps.iter().cloned()) {
        page.set_apps(ModelRc::from(&*apps));
    }
}

/// What the system permits.
pub fn show_access(page: &MessageOptions, allowed: bool) {
    page.set_allowed(allowed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_is_of_the_system_or_a_file() {
        assert_eq!(split("Glass"), ("Glass".into(), SharedString::new()));
        assert_eq!(split(""), (SharedString::new(), SharedString::new()));
        let file = std::env::temp_dir().join("bell.wav");
        assert_eq!(split(&file.to_string_lossy()), (SharedString::new(), "bell.wav".into()));
    }

    #[test]
    fn the_interface_knows_every_choice() {
        assert_eq!(at(&WORDS, -1), None);
        for (index, words) in WORDS.iter().enumerate() {
            assert_eq!(at(&WORDS, place(&WORDS, words)), Some(WORDS[index]));
        }
    }
}
