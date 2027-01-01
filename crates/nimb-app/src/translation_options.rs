//! What the user can choose about translations, and the languages that can be downloaded.

use std::rc::{Rc, Weak};

use nimb_core::{
    search::translate::{Browser, english_name, of_system},
    settings::Settings as Stored,
};
use nimb_translate::{Trouble, has_system};
use nimb_ui::{LanguageLine, LanguageState, Settings, SettingsPage, TranslationOptions};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    choices::edit,
    controller::{Controller, later, spoken},
    languages::{Languages, Way, megabytes},
    quick::follow,
    search::translator::{home, listed, name},
    search_options::one_of,
};

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<TranslationOptions>();
    let translators = Browser::READY.iter().filter_map(Browser::name).map(SharedString::from);
    page.set_translators(ModelRc::new(translators.collect::<VecModel<_>>()));
    page.set_inserts_available(nimb_shell::types());
    page.set_languages(ModelRc::new(VecModel::<SharedString>::default()));
    page.set_here(ModelRc::new(VecModel::<LanguageLine>::default()));
    page.set_away(ModelRc::new(VecModel::<LanguageLine>::default()));

    let weak = Rc::downgrade(controller);
    page.on_set_enabled({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.search.translate.on = on)
    });
    page.on_set_inserts({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.search.translate.inserts = on)
    });
    page.on_pick_language({
        let weak = weak.clone();
        move |index| {
            edit(&weak, |settings| {
                let all = listed(home(spoken(settings.language)));
                // Above them stands the one that was used last.
                let language = usize::try_from(index - 1).ok().and_then(|index| all.get(index));
                settings.search.translate.to = language.map(|(code, _)| (*code).to_owned());
            });
        }
    });
    page.on_pick_translator({
        let weak = weak.clone();
        move |index| {
            if let Some(browser) = one_of(&Browser::READY, index) {
                edit(&weak, |settings| settings.search.translate.browser = browser);
            }
        }
    });
    page.on_type_translator({
        let weak = weak.clone();
        move |address| type_translator(&weak, address.trim())
    });
    connect_languages(&page, &weak, window);
}

/// False if a browser could not open the address. An empty one brings back the ready ones.
fn type_translator(weak: &Weak<Controller>, address: &str) -> bool {
    if !address.is_empty() && !Browser::takes(address) {
        return false;
    }
    edit(weak, |settings| {
        let browser = &mut settings.search.translate.browser;
        if !address.is_empty() {
            *browser = Browser::Own(address.to_owned());
        } else if matches!(browser, Browser::Own(_)) {
            *browser = Browser::default();
        }
    });
    true
}

fn connect_languages(page: &TranslationOptions, weak: &Weak<Controller>, window: &Settings) {
    page.on_begin({
        let weak = weak.clone();
        // Later, because the page is not finished yet.
        move || {
            later(&weak, |controller| {
                controller.languages().begin(controller);
                controller.show_languages();
            });
        }
    });
    page.on_find({
        let (weak, window) = (weak.clone(), window.as_weak());
        move || {
            if let (Some(controller), Some(window)) = (weak.upgrade(), window.upgrade()) {
                show_languages(&controller, &window);
            }
        }
    });
    let act = |action: fn(&Rc<Controller>, &Languages, &'static str)| {
        let weak = weak.clone();
        move |code: SharedString| {
            let Some(language) = nimb_translate::find(&code) else { return };
            later(&weak, move |this| action(this, this.languages(), language.code));
        }
    };
    page.on_get(act(|controller, languages, code| languages.get(controller, &[code], "")));
    page.on_stop(act(|controller, languages, code| languages.stop(controller, &[code])));
    page.on_remove(act(|controller, languages, code| languages.remove(controller, code)));
    page.on_open_system(|| {
        if !nimb_shell::open_languages() {
            nimb_core::log_error!("cannot open the settings of the system");
        }
    });
    page.on_open_storage(|| {
        if !nimb_shell::open_storage() {
            nimb_core::log_error!("cannot open the settings of the system");
        }
    });
}

pub fn show(controller: &Controller, window: &Settings, settings: &Stored) {
    let page = window.global::<TranslationOptions>();
    let rules = &settings.search.translate;
    let place = |place: Option<usize>| place.and_then(|place| place.try_into().ok()).unwrap_or(-1);
    page.set_enabled(rules.on);
    page.set_inserts(rules.inserts);
    page.set_translator(place(Browser::READY.iter().position(|one| *one == rules.browser)));
    page.set_own_translator(match &rules.browser {
        Browser::Own(form) => form.into(),
        _ => SharedString::default(),
    });
    let languages = listed(home(spoken(settings.language)));
    let chosen = |to: &String| languages.iter().position(|(code, _)| code == to);
    page.set_language(place(rules.to.as_ref().and_then(chosen)) + 1);
    let names = languages.into_iter().map(|(_, name)| name.into()).collect();
    follow(&page.get_languages(), names);
    show_languages(controller, window);
}

/// Which languages are here, and how far the others are.
pub fn show_languages(controller: &Controller, window: &Settings) {
    if window.get_page() != SettingsPage::Translation {
        return;
    }
    let page = window.global::<TranslationOptions>();
    let (languages, shown_in) =
        (controller.languages(), home(spoken(controller.settings().language)));
    let count = |count: usize| count.try_into().unwrap_or(i32::MAX);
    let of_system = of_system().filter(|code| has_system() && languages.is_ready(code)).count();
    page.set_of_system(count(of_system));

    let installed = languages.installed();
    let here = installed.iter().map(|one| {
        let line = line(languages, &one.code, one.size, shown_in);
        LanguageLine { old: one.is_old, ..line }
    });
    follow(&page.get_here(), sorted(here.collect()));
    page.set_here_size(megabytes(installed.iter().map(|one| one.size).sum()));

    let query = page.get_query().trim().to_lowercase();
    let fits = |line: &LanguageLine| {
        let english = english_name(&line.code).unwrap_or_default();
        [&*line.name, &english].iter().any(|name| name.to_lowercase().contains(&query))
    };
    let away = nimb_translate::languages().iter().filter(|one| !languages.is_ready(one.code));
    let away = away.map(|one| line(languages, one.code, one.download(), shown_in));
    follow(&page.get_away(), sorted(away.filter(fits).collect()));
}

fn sorted(mut lines: Vec<LanguageLine>) -> Vec<LanguageLine> {
    lines.sort_by_key(|line| line.name.to_lowercase());
    lines
}

fn line(languages: &Languages, code: &str, bytes: u64, shown_in: &str) -> LanguageLine {
    let line = LanguageLine {
        code: code.into(),
        name: name(code, shown_in).into(),
        size: megabytes(bytes),
        ..LanguageLine::default()
    };
    let seen = |bytes: u64| (bytes / 1_000_000).try_into().unwrap_or(i32::MAX);
    match languages.way(&[code]) {
        Way::Rests | Way::Stopped(Trouble::Stopped) => line,
        Way::Waits => LanguageLine { state: LanguageState::Waiting, ..line },
        Way::Comes { bytes, total } => LanguageLine {
            state: LanguageState::Loading,
            size: megabytes(total),
            seen: seen(bytes),
            share: bytes as f32 / total.max(1) as f32,
            ..line
        },
        Way::Stopped(Trouble::Offline) => LanguageLine { state: LanguageState::CutOff, ..line },
        Way::Stopped(Trouble::Failed) => LanguageLine { state: LanguageState::NotLoaded, ..line },
        Way::Stopped(Trouble::NoRoom { needed, free }) => LanguageLine {
            state: LanguageState::NoRoom,
            size: megabytes(needed),
            seen: seen(free),
            ..line
        },
    }
}
