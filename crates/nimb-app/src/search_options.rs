//! What the user can choose about the search window and about the files that it finds.

use std::{
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    slice, thread,
    time::Duration,
};

use nimb_core::{
    search::{
        Assistant, Choice, Display, Engine, Group, MOST_ROWS, Questions, Search as Rules, When,
        files::Place, is_address, translate::Browser,
    },
    settings::Settings as Stored,
};
use nimb_search::{finder, look};
use nimb_shell::Permission;
use nimb_system::Disks;
use nimb_ui::{OrderLine, SearchDisk, SearchGroup, SearchOptions, SearchPlace, Settings};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};

use crate::{
    choices::{edit, number},
    controller::{Controller, spoken},
    disks::is_system,
    modules::report,
    quick::follow,
    search::translator,
};

const APPLICATIONS: &str = "/Applications";
/// Other programs that open with the keys that are chosen here at first.
const RIVALS: &[&str] = if cfg!(target_os = "macos") {
    &["Raycast", "Alfred", "ChatGPT", "Gemini", "Copilot"]
} else {
    &["Claude"]
};

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<SearchOptions>();
    page.set_alone_available(nimb_shell::KEEPS_KEYS);
    page.set_disk_available(nimb_shell::GUARDS_FOLDERS);
    page.set_chooses_folders(nimb_shell::CHOOSES_FILES);
    page.set_groups(ModelRc::new(VecModel::<OrderLine>::default()));
    page.set_places(ModelRc::new(VecModel::<SearchPlace>::default()));
    let engines = Engine::READY.iter().filter_map(Engine::name).map(SharedString::from);
    page.set_engines(ModelRc::new(engines.collect::<VecModel<_>>()));
    let assistants = Assistant::READY.iter().map(|one| match one.name() {
        Some(name) => name.into(),
        None => page.invoke_nobody(),
    });
    page.set_assistants(ModelRc::new(assistants.collect::<VecModel<_>>()));
    let translators = Browser::READY.iter().filter_map(Browser::name).map(SharedString::from);
    page.set_translators(ModelRc::new(translators.collect::<VecModel<_>>()));
    page.set_inserts_available(nimb_shell::TYPES);
    page.set_languages(ModelRc::new(VecModel::<SharedString>::default()));

    let weak = Rc::downgrade(controller);
    let switch = |apply: fn(&mut Stored, bool)| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| apply(settings, on))
    };
    let rules = |apply: fn(&mut Rules, i32)| {
        let weak = weak.clone();
        move |number| edit(&weak, |settings| apply(&mut settings.search, number))
    };
    page.on_set_enabled(switch(|settings, on| settings.modules.search = on));
    page.on_set_alone(switch(|settings, on| settings.search.alone = on));
    page.on_set_on_main(switch(|settings, on| {
        settings.search.display = if on { Display::Main } else { Display::Pointer };
    }));
    page.on_set_answers(switch(|settings, on| settings.search.answers = on));
    page.on_set_questions(switch(|settings, on| {
        settings.search.questions = if on { Questions::OnPress } else { Questions::Off };
    }));
    page.on_set_at_once(switch(|settings, on| {
        settings.search.questions = if on { Questions::AtOnce } else { Questions::OnPress };
    }));
    page.on_set_remember(switch(|settings, on| settings.search.remember = on));
    page.on_pick_engine(rules(|rules, index| {
        if let Some(engine) = one_of(&Engine::READY, index) {
            rules.engine = engine;
        }
    }));
    page.on_pick_assistant(rules(|rules, index| {
        if let Some(assistant) = one_of(&Assistant::READY, index) {
            rules.assistant = assistant;
        }
    }));
    page.on_type_engine({
        let weak = weak.clone();
        move |address| {
            type_address(&weak, &address, |rules, own| match own {
                Some(own) => rules.engine = Engine::Own(own),
                None if matches!(rules.engine, Engine::Own(_)) => rules.engine = Engine::default(),
                None => {}
            })
        }
    });
    page.on_type_assistant({
        let weak = weak.clone();
        move |address| {
            type_address(&weak, &address, |rules, own| match own {
                Some(own) => rules.assistant = Assistant::Own(own),
                None if matches!(rules.assistant, Assistant::Own(_)) => {
                    rules.assistant = Assistant::default();
                }
                None => {}
            })
        }
    });
    page.on_set_translate(switch(|settings, on| settings.search.translate.on = on));
    page.on_set_inserts(switch(|settings, on| settings.search.translate.inserts = on));
    page.on_pick_language({
        let weak = weak.clone();
        move |index| {
            edit(&weak, |settings| {
                let all = translator::listed(translator::home(spoken(settings.language)));
                // Above them stands the one that was used last.
                let language = usize::try_from(index - 1).ok().and_then(|index| all.get(index));
                settings.search.translate.to = language.map(|(code, _)| (*code).to_owned());
            });
        }
    });
    page.on_pick_translator(rules(|rules, index| {
        if let Some(browser) = one_of(&Browser::READY, index) {
            rules.translate.browser = browser;
        }
    }));
    page.on_type_translator({
        let weak = weak.clone();
        move |address| {
            let address = address.trim();
            if !address.is_empty() && !Browser::takes(address) {
                return false;
            }
            edit(&weak, |settings| {
                let browser = &mut settings.search.translate.browser;
                if !address.is_empty() {
                    *browser = Browser::Own(address.to_owned());
                } else if matches!(browser, Browser::Own(_)) {
                    *browser = Browser::default();
                }
            });
            true
        }
    });
    connect_groups(&page, &weak);
    page.on_forget({
        let (weak, window) = (weak.clone(), window.as_weak());
        move || {
            if let (Some(controller), Some(window)) = (weak.upgrade(), window.upgrade()) {
                controller.search().forget();
                show_state(&controller, &window);
            }
        }
    });
    connect_files(&page, &weak, window);
    connect_looking(&page, &weak);
}

fn one_of<T: Clone>(ready: &[T], index: i32) -> Option<T> {
    usize::try_from(index).ok().and_then(|index| ready.get(index).cloned())
}

/// False if a browser could not open the address. An empty one brings back the ready ones.
fn type_address(
    controller: &Weak<Controller>,
    address: &str,
    keep: impl FnOnce(&mut Rules, Option<String>),
) -> bool {
    let address = address.trim();
    if !address.is_empty() && !is_address(address) {
        return false;
    }
    let own = (!address.is_empty()).then(|| address.to_owned());
    edit(controller, |settings| keep(&mut settings.search, own));
    true
}

fn connect_groups(page: &SearchOptions, weak: &Weak<Controller>) {
    page.on_move_group({
        let weak = weak.clone();
        move |from, to| {
            if let (Ok(from), Ok(to)) = (from.try_into(), to.try_into()) {
                edit(&weak, |settings| settings.search.groups.move_line(from, to));
            }
        }
    });
    let change = |apply: fn(&mut nimb_core::search::GroupLine, i32)| {
        let weak = weak.clone();
        move |index: i32, value: i32| {
            edit(&weak, |settings| {
                let groups = &mut settings.search.groups;
                let line = usize::try_from(index).ok().and_then(|index| groups.iter().nth(index));
                if let Some(line) = line {
                    groups.change(line.group, |line| apply(line, value));
                }
            });
        }
    };
    let show = change(|line, on| line.on = on > 0);
    page.on_set_group(move |index, on| show(index, on.into()));
    page.on_set_group_rows(change(|line, rows| line.rows = rows.try_into().unwrap_or(1)));
}

/// Later, because the line that was pressed goes away with it.
fn later(controller: &Weak<Controller>, change: impl FnOnce(&mut Rules) + 'static) {
    let weak = controller.clone();
    let change = move || edit(&weak, |settings| change(&mut settings.search));
    Timer::single_shot(Duration::ZERO, change);
}

fn connect_files(page: &SearchOptions, weak: &Weak<Controller>, window: &Settings) {
    page.on_set_files({
        let weak = weak.clone();
        move |on| {
            edit(&weak, |settings| {
                settings.search.files.choice = if on { Choice::On } else { Choice::Off };
            });
        }
    });
    page.on_allow_disk(|| {
        if !nimb_shell::open_permission(Permission::WholeDisk) {
            eprintln!("cannot open the settings of the system");
        }
    });
    page.on_allow_folders({
        let (weak, window) = (weak.clone(), window.as_weak());
        move || {
            if let Some(controller) = weak.upgrade() {
                let window = window.clone();
                allow_folders(&controller, move || {
                    let _ = window.upgrade_in_event_loop(|window| {
                        // The system has asked in front of this window.
                        window.global::<SearchOptions>().invoke_look_again();
                    });
                });
            }
        }
    });
    page.on_look_again({
        let (weak, window) = (weak.clone(), window.as_weak());
        move || {
            if let (Some(controller), Some(window)) = (weak.upgrade(), window.upgrade()) {
                show_places(&window.global(), &controller.settings().search);
                controller.looking().count(&controller);
            }
        }
    });
    page.on_add_place({
        let weak = weak.clone();
        move || choose_place(&weak, |rules| Some(&mut rules.files.places))
    });
    page.on_remove_place({
        let weak = weak.clone();
        move |index| later(&weak, move |rules| remove(&mut rules.files.places, index))
    });
    page.on_set_disk({
        let weak = weak.clone();
        move |index, on| {
            let disk = usize::try_from(index).ok().and_then(|index| disks().into_iter().nth(index));
            let Some(disk) = disk.map(Place::Folder) else { return };
            later(&weak, move |rules| {
                let places = &mut rules.files.places;
                places.retain(|place| *place != disk);
                if on {
                    places.push(disk);
                }
            });
        }
    });
    page.on_leave_out({
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            nimb_shell::choose_file(Path::new(APPLICATIONS), move |path| {
                edit(&weak, |settings| {
                    let without = &mut settings.search.files.without;
                    if !without.contains(&path) && without.len() < Place::MOST {
                        without.push(path);
                    }
                });
            });
        }
    });
    page.on_take_back({
        let weak = weak.clone();
        move |index| later(&weak, move |rules| remove(&mut rules.files.without, index))
    });
}

fn remove<T>(list: &mut Vec<T>, index: i32) {
    if let Some(index) = usize::try_from(index).ok().filter(|index| *index < list.len()) {
        list.remove(index);
    }
}

fn choose_place(
    weak: &Weak<Controller>,
    list: impl Fn(&mut Rules) -> Option<&mut Vec<Place>> + 'static,
) {
    let weak = weak.clone();
    let home = std::env::home_dir().unwrap_or_default();
    nimb_shell::choose_folder(&home, move |path| {
        let place = as_place(path);
        edit(&weak, |settings| {
            let Some(places) = list(&mut settings.search) else { return };
            if !places.contains(&place) && places.len() < Place::MOST {
                places.push(place);
            }
        });
    });
}

/// A folder of the system keeps its meaning, so the settings also work on another computer.
fn as_place(path: PathBuf) -> Place {
    let ready = Place::READY.into_iter();
    let same = |place: &Place| nimb_shell::path_of(place).as_ref() == Some(&path);
    ready.clone().find(same).unwrap_or(Place::Folder(path))
}

/// Makes the system ask for folders such as Documents, which it does only once. Later it opens
/// the page of the system. `done` runs on another thread, after the answers.
pub fn allow_folders(controller: &Rc<Controller>, done: impl FnOnce() + Send + 'static) {
    let (guarded, asked) = {
        let settings = controller.settings();
        let files = &settings.search.files;
        let folders = files.places.iter().filter_map(nimb_shell::path_of);
        (folders.filter(|folder| nimb_shell::is_guarded(folder)).collect::<Vec<_>>(), files.asked)
    };
    if asked {
        if !nimb_shell::open_permission(Permission::Folders) {
            eprintln!("cannot open the settings of the system");
        }
        return;
    }
    controller.edit_settings(|settings| settings.search.files.asked = true);
    let knock = move || {
        finder::knock(&guarded);
        done();
    };
    report("ask for the folders", thread::Builder::new().name("knock".into()).spawn(knock));
}

fn connect_looking(page: &SearchOptions, weak: &Weak<Controller>) {
    page.set_sees_things(look::SEES_THINGS);
    page.set_sees_text(look::SEES_TEXT);
    page.set_sees_videos(look::SEES_VIDEOS);
    page.set_reads(look::SEES_THINGS || look::can_read());
    page.on_get_language(|| {
        if !nimb_shell::open_languages() {
            eprintln!("cannot open the settings of Windows");
        }
    });
    let act = |action: fn(&Rc<Controller>)| {
        let weak = weak.clone();
        move || crate::controller::later(&weak, action)
    };
    page.on_look_now(act(|controller| controller.looking().start_now(controller)));
    page.on_pause(act(|controller| controller.looking().pause(controller)));
    page.on_erase(act(|controller| controller.looking().erase(controller)));
    let rules = |apply: fn(&mut Rules, i32)| {
        let weak = weak.clone();
        move |number| {
            edit(&weak, |settings| {
                apply(&mut settings.search, number);
                settings.search.looking.tidy();
            });
        }
    };
    let switch = |apply: fn(&mut Rules, bool)| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| apply(&mut settings.search, on))
    };
    page.on_set_pictures(switch(|rules, on| rules.looking.pictures = on));
    page.on_set_videos(switch(|rules, on| rules.looking.videos = on));
    page.on_set_awake(switch(|rules, on| rules.looking.awake = on));
    page.on_set_only_some_pictures(switch(|rules, on| {
        rules.looking.picture_places = on.then(|| vec![Place::Pictures]);
    }));
    page.on_set_only_some_videos(switch(|rules, on| {
        rules.looking.video_places = on.then(|| vec![Place::Videos, Place::Downloads]);
    }));
    page.on_pick_step(rules(|rules, step| rules.looking.step = step.try_into().unwrap_or(1)));
    page.on_pick_away(rules(|rules, away| rules.looking.away = away.try_into().unwrap_or(1)));
    page.on_pick_limit(rules(|rules, limit| rules.looking.limit = limit.try_into().unwrap_or(1)));
    page.on_pick_when(rules(|rules, when| {
        rules.looking.when = match when {
            0 => When::AwayOnCharger,
            1 => When::Away,
            _ => When::AtOnce,
        };
    }));
    page.on_add_picture_place({
        let weak = weak.clone();
        move || choose_place(&weak, |rules| rules.looking.picture_places.as_mut())
    });
    page.on_add_video_place({
        let weak = weak.clone();
        move || choose_place(&weak, |rules| rules.looking.video_places.as_mut())
    });
    page.on_remove_picture_place({
        let weak = weak.clone();
        move |index| {
            later(&weak, move |rules| {
                if let Some(places) = &mut rules.looking.picture_places {
                    remove(places, index);
                }
            });
        }
    });
    page.on_remove_video_place({
        let weak = weak.clone();
        move |index| {
            later(&weak, move |rules| {
                if let Some(places) = &mut rules.looking.video_places {
                    remove(places, index);
                }
            });
        }
    });
}

pub fn show(window: &Settings, settings: &Stored) {
    let page = window.global::<SearchOptions>();
    let rules = &settings.search;
    page.set_enabled(settings.modules.search);
    page.set_alone(rules.alone);
    page.set_rival(rival(rules).into());
    page.set_on_main(rules.display == Display::Main);
    page.set_answers(rules.answers);
    page.set_questions(rules.questions != Questions::Off);
    page.set_at_once(rules.questions == Questions::AtOnce);
    let place = |place: Option<usize>| place.and_then(|place| place.try_into().ok()).unwrap_or(-1);
    page.set_engine(place(Engine::READY.iter().position(|engine| *engine == rules.engine)));
    page.set_assistant(place(Assistant::READY.iter().position(|one| *one == rules.assistant)));
    let own = |own: &Engine| if let Engine::Own(form) = own { form.into() } else { "".into() };
    page.set_own_engine(own(&rules.engine));
    page.set_own_assistant(match &rules.assistant {
        Assistant::Own(form) => form.into(),
        _ => SharedString::default(),
    });
    page.set_remember(rules.remember);
    let translate = &rules.translate;
    page.set_translate(translate.on);
    page.set_inserts(translate.inserts);
    page.set_translator(place(Browser::READY.iter().position(|one| *one == translate.browser)));
    page.set_own_translator(match &translate.browser {
        Browser::Own(form) => form.into(),
        _ => SharedString::default(),
    });
    let languages = translator::listed(translator::home(spoken(settings.language)));
    let chosen = |to: &String| languages.iter().position(|(code, _)| code == to);
    page.set_language(place(translate.to.as_ref().and_then(chosen)) + 1);
    let names = languages.into_iter().map(|(_, name)| name.into()).collect();
    follow(&page.get_languages(), names);
    let line = |line: nimb_core::search::GroupLine| {
        let group = shown_group(line.group);
        OrderLine {
            icon: page.invoke_group_icon(group),
            title: page.invoke_group_name(group),
            checked: line.on,
            count: number(line.rows),
            most: number(MOST_ROWS),
            ..OrderLine::default()
        }
    };
    follow(&page.get_groups(), rules.groups.iter().map(line).collect());

    page.set_files(rules.files.choice == Choice::On);
    show_places(&page, rules);
    let names = |paths: &mut dyn Iterator<Item = PathBuf>| {
        let names = paths.map(|path| nimb_shell::folder_name(&path).into());
        ModelRc::new(names.collect::<VecModel<SharedString>>())
    };
    page.set_left_out(names(&mut rules.files.without.iter().cloned()));

    let looking = &rules.looking;
    let places = |places: &Option<Vec<Place>>| {
        names(&mut places.iter().flatten().filter_map(nimb_shell::path_of))
    };
    page.set_pictures(looking.pictures);
    page.set_only_some_pictures(looking.picture_places.is_some());
    page.set_picture_places(places(&looking.picture_places));
    page.set_videos(looking.videos);
    page.set_only_some_videos(looking.video_places.is_some());
    page.set_video_places(places(&looking.video_places));
    page.set_step(number(looking.step));
    page.set_when(match looking.when {
        When::AwayOnCharger => 0,
        When::Away => 1,
        When::AtOnce => 2,
    });
    page.set_away(number(looking.away));
    page.set_awake(looking.awake);
    page.set_limit(number(looking.limit));
}

pub fn shown_group(group: Group) -> SearchGroup {
    match group {
        Group::Programs => SearchGroup::Programs,
        Group::Own => SearchGroup::Own,
        Group::Videos => SearchGroup::Videos,
        Group::Pictures => SearchGroup::Pictures,
        Group::Files => SearchGroup::Files,
        Group::Text => SearchGroup::Text,
    }
}

/// Another program that is running and opens with the same keys, as far as that is known.
fn rival(rules: &Rules) -> String {
    if rules.shortcut != Rules::default().shortcut {
        return String::new();
    }
    let running = nimb_shell::running_programs();
    let names = running.iter().filter_map(|path| path.file_stem()?.to_str());
    let mut rivals = names.filter_map(|name| RIVALS.iter().find(|rival| name.starts_with(**rival)));
    rivals.next().map_or_else(String::new, |rival| (*rival).to_owned())
}

/// The disks beside the one of the system.
fn disks() -> Vec<PathBuf> {
    let disks = Disks::default().list(true).into_iter();
    disks.filter(|disk| !is_system(disk)).map(|disk| disk.path).collect()
}

fn show_places(page: &SearchOptions, rules: &Rules) {
    let allowed = nimb_shell::sees_whole_disk();
    page.set_disk_allowed(allowed);
    let disks = disks();
    let is_disk = |place: &Place| matches!(place, Place::Folder(path) if disks.contains(path));
    let line = |place: &Place| {
        let path = nimb_shell::path_of(place)?;
        let is_guarded = !allowed && nimb_shell::is_guarded(&path);
        // The system answers without a question, because it was asked before.
        let is_closed =
            is_guarded && (!rules.files.asked || !finder::knock(slice::from_ref(&path)).is_empty());
        Some(SearchPlace { name: nimb_shell::folder_name(&path).into(), closed: is_closed })
    };
    let places = &rules.files.places;
    follow(
        &page.get_places(),
        places.iter().filter(|place| !is_disk(place)).filter_map(line).collect(),
    );
    let disk = |path: &PathBuf| SearchDisk {
        name: nimb_shell::folder_name(path).into(),
        on: places.contains(&Place::Folder(path.clone())),
    };
    page.set_disks(ModelRc::new(disks.iter().map(disk).collect::<VecModel<_>>()));
}

/// What changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &Settings) {
    let page = window.global::<SearchOptions>();
    page.set_has_remembered(controller.search().remembers());
    show_places(&page, &controller.settings().search);
    show_looking(controller, window);
}

/// How far the looking at pictures and videos has come.
pub fn show_looking(controller: &Controller, window: &Settings) {
    let page = window.global::<SearchOptions>();
    let (progress, size, state) = controller.looking().state();
    let count = |count: usize| count.try_into().unwrap_or(i32::MAX);
    page.set_picture_count(count(progress.pictures));
    page.set_video_count(count(progress.videos));
    page.set_seen_pictures(count(progress.seen_pictures));
    page.set_seen_videos(count(progress.seen_videos));
    page.set_size(size.try_into().unwrap_or(i32::MAX));
    page.set_state(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_the_system_keeps_its_meaning() {
        if let Some(documents) = nimb_shell::path_of(&Place::Documents) {
            assert_eq!(as_place(documents.join("Work")), Place::Folder(documents.join("Work")));
            assert_eq!(as_place(documents), Place::Documents);
        }
    }
}
