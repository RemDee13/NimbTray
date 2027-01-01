//! What the user can choose about the clipboard, the shelf, the notes and the AI limits.

use std::{
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::{
    screen_text::LANGUAGES,
    settings::{OnPress, Settings as Stored},
};
use nimb_limits::{Problem, Service};
use nimb_ui::{ProgramState, ServiceKind, Settings, WorkOptions};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer};

use crate::{
    choices::{APPLICATIONS, edit, number},
    controller::Controller,
    quick::{lines, lines_index},
};

const NOTES_FILE: &str = "NimbTray notes.txt";

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<WorkOptions>();
    page.set_chooses_apps(nimb_shell::chooses_files());
    page.set_knows_source(nimb_clipboard::watcher::knows_source());
    page.set_pastes_available(nimb_shell::types());
    page.set_drags_out(nimb_shell::DRAGS_OUT);
    let weak = Rc::downgrade(controller);
    let change = |field: fn(&mut Stored) -> &mut u32| {
        let weak = weak.clone();
        move |number: i32| {
            if let Ok(number) = number.try_into() {
                edit(&weak, |settings| *field(settings) = number);
            }
        }
    };
    page.on_pick_most_entries(change(|settings| &mut settings.clipboard.max_entries));
    page.on_pick_shelf_days(change(|settings| &mut settings.shelf.keep_days));
    page.on_pick_refresh(change(|settings| &mut settings.limits.refresh));
    page.on_pick_warn_below(change(|settings| &mut settings.limits.warn_below));
    let change = |field: fn(&mut Stored) -> &mut bool| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| *field(settings) = on)
    };
    page.on_set_pictures(change(|settings| &mut settings.clipboard.pictures));
    page.on_set_files(change(|settings| &mut settings.clipboard.files));
    page.on_set_remove_dragged(change(|settings| &mut settings.shelf.remove_dragged));
    page.on_set_open_on_drag(change(|settings| &mut settings.shelf.open_on_drag));
    page.on_set_ask_before_clearing(change(|settings| &mut settings.shelf.ask_before_clearing));
    page.on_set_copy_links(change(|settings| &mut settings.shelf.copy_links));
    page.on_set_large_notes(change(|settings| &mut settings.notes.large_text));
    page.on_set_notes_list(change(|settings| &mut settings.notes.open_list));
    page.set_reads_available(nimb_shell::READS_TEXT);
    page.on_set_reads(change(|settings| &mut settings.modules.screen_text));
    page.on_pick_lines({
        let weak = weak.clone();
        move |index| edit(&weak, |settings| settings.screen_text.lines = lines(index))
    });
    let names = LANGUAGES.map(|(_, name)| SharedString::from(name));
    page.set_languages(ModelRc::from(&names[..]));
    page.on_pick_language({
        let weak = weak.clone();
        // The first line leaves it to the system.
        move |index| {
            let chosen = index.checked_sub(1).and_then(|index| usize::try_from(index).ok());
            let chosen = chosen.and_then(|index| LANGUAGES.get(index));
            edit(&weak, |settings| {
                settings.screen_text.language = chosen.map(|(code, _)| (*code).to_owned());
            });
        }
    });
    page.on_set_pastes({
        let weak = weak.clone();
        move |pastes| {
            edit(&weak, |settings| {
                settings.clipboard.on_press = if pastes { OnPress::Paste } else { OnPress::Copy };
            });
        }
    });
    connect_apps(&page, &weak);
    connect_files(&page, &weak);
}

fn connect_apps(page: &WorkOptions, weak: &Weak<Controller>) {
    page.on_choose_app({
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            nimb_shell::choose_file(Path::new(APPLICATIONS), move |path| {
                if let Some(id) = app_id(&path) {
                    exclude(&weak, id);
                }
            });
        }
    });
    page.on_type_app({
        let weak = weak.clone();
        move |name| {
            let weak = weak.clone();
            // Later, because the row is still handling the key.
            Timer::single_shot(Duration::ZERO, move || {
                let name = name.trim();
                if !name.is_empty() {
                    exclude(&weak, name.to_owned());
                }
            });
        }
    });
    page.on_delete_entries({
        let weak = weak.clone();
        move |index| {
            let weak = weak.clone();
            // Later, because the line changes under the press.
            Timer::single_shot(Duration::ZERO, move || {
                let Some(controller) = weak.upgrade() else { return };
                let apps = controller.settings().clipboard.excluded_apps.clone();
                if let Some(app) = usize::try_from(index).ok().and_then(|index| apps.get(index)) {
                    controller.modules().clips.delete_from(app);
                }
            });
        }
    });
    let remove = weak.clone();
    page.on_remove_app(move |index| {
        let weak = remove.clone();
        Timer::single_shot(Duration::ZERO, move || {
            edit(&weak, |settings| {
                let apps = &mut settings.clipboard.excluded_apps;
                if let Some(index) = usize::try_from(index).ok().filter(|index| *index < apps.len())
                {
                    apps.remove(index);
                }
            });
        });
    });
}

fn connect_files(page: &WorkOptions, weak: &Weak<Controller>) {
    page.on_choose_program({
        let weak = weak.clone();
        move |service| {
            let weak = weak.clone();
            nimb_shell::choose_program(move |path| {
                let Some(path) = path.to_str().map(str::to_owned) else { return };
                edit(&weak, |settings| {
                    let limits = &mut settings.limits;
                    *match service {
                        ServiceKind::Claude => &mut limits.claude_program,
                        ServiceKind::ChatGpt => &mut limits.codex_program,
                        ServiceKind::Gemini => &mut limits.antigravity_program,
                    } = path;
                });
            });
        }
    });
    page.on_save_notes({
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            nimb_shell::save_file(NOTES_FILE, move |path| {
                if let Some(controller) = weak.upgrade() {
                    controller.modules().notes.save_all(&path);
                }
            });
        }
    });
    let on = |action: fn(&Controller)| {
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(controller) = weak.upgrade() {
                    action(&controller);
                }
            });
        }
    };
    page.on_open_notes(on(|controller| controller.modules().notes.open_folder()));
    page.on_clear_shelf(on(|controller| controller.modules().shelf.clear()));
}

fn exclude(controller: &Weak<Controller>, id: String) {
    edit(controller, |settings| {
        let apps = &mut settings.clipboard.excluded_apps;
        if !apps.iter().any(|app| app.eq_ignore_ascii_case(&id)) {
            apps.push(id);
        }
    });
}

/// In the form that the clipboard reports: a bundle identifier on macOS, the name of the
/// executable file on Windows.
pub fn app_id(path: &Path) -> Option<String> {
    if cfg!(target_os = "macos") {
        nimb_shell::bundle_id(path)
    } else if cfg!(target_os = "linux") {
        // An application is known there by the file about it, without the ending.
        path.file_stem()?.to_str().map(str::to_owned)
    } else {
        path.file_name()?.to_str().map(str::to_owned)
    }
}

/// The same form for a program that has copied something, known by the name of its file.
pub fn app_of(program: &str) -> Option<String> {
    app_id(&nimb_shell::app_of(program)?)
}

/// What changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &Settings) {
    let (page, modules) = (window.global::<WorkOptions>(), controller.modules());
    let count = |count: usize| count.try_into().unwrap_or(i32::MAX);
    page.set_shelf_length(count(modules.shelf.count()));
    page.set_notes_length(count(modules.notes.count()));
    let settings = controller.settings();
    let apps = settings.clipboard.excluded_apps.iter();
    let lengths: Vec<_> = apps.map(|app| count(modules.clips.count_from(app))).collect();
    if !page.get_excluded_lengths().iter().eq(lengths.iter().copied()) {
        page.set_excluded_lengths(ModelRc::from(&*lengths));
    }
    let statuses = modules.limits.statuses();
    let state = |service: Service| {
        let status = statuses.iter().find(|status| status.service == service);
        match status {
            Some(status) if status.problem == Some(Problem::NotInstalled) => ProgramState::Missing,
            Some(status) if status.reading.is_some() || status.problem.is_some() => {
                ProgramState::Found
            }
            _ => ProgramState::Unknown,
        }
    };
    page.set_claude_program(state(Service::Claude));
    page.set_chat_gpt_program(state(Service::ChatGpt));
    page.set_gemini_program(state(Service::Gemini));
}

pub fn show(window: &Settings, settings: &Stored) {
    let page = window.global::<WorkOptions>();
    let clipboard = &settings.clipboard;
    page.set_most_entries(number(clipboard.max_entries));
    page.set_pictures(clipboard.pictures);
    page.set_files(clipboard.files);
    page.set_pastes(clipboard.on_press == OnPress::Paste);
    let name = |id: &String| -> SharedString {
        nimb_shell::app_name(id).unwrap_or_else(|| id.clone()).into()
    };
    let apps: Vec<_> = clipboard.excluded_apps.iter().map(name).collect();
    page.set_excluded(ModelRc::from(&*apps));
    page.set_reads(settings.modules.screen_text);
    page.set_lines(lines_index(settings.screen_text.lines));
    let chosen = settings.screen_text.language();
    let chosen = LANGUAGES.iter().position(|(code, _)| Some(*code) == chosen);
    page.set_language(chosen.map_or(0, |index| number(index as u32 + 1)));
    page.set_shelf_days(number(settings.shelf.keep_days));
    page.set_remove_dragged(settings.shelf.remove_dragged);
    page.set_open_on_drag(settings.shelf.open_on_drag);
    page.set_ask_before_clearing(settings.shelf.ask_before_clearing);
    page.set_copy_links(settings.shelf.copy_links);
    page.set_large_notes(settings.notes.large_text);
    page.set_notes_list(settings.notes.open_list);
    page.set_refresh(number(settings.limits.refresh));
    page.set_warn_below(number(settings.limits.warn_below));
}
