//! What the user can choose about the sound, the music and the readings of the computer.

use std::{
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::{
    load::{self, Always},
    settings::Settings as Stored,
    speed::{self, Task},
};
use nimb_system::{Disks, Group, Sampler, programs, speed::TESTS};
use nimb_ui::{
    ComputerOptions, ComputerSwitch as Switch, DiskChoice, DiskKind, LimitLine, Load, Settings,
    Speed, TaskChoice,
};
use slint::{ComponentHandle, ModelRc, SharedString, Timer};

use crate::{
    choices::{APPLICATIONS, edit, number},
    controller::Controller,
    disks::kind,
    load::{name_of, relieves},
    speed::name as task_name,
    work_options::app_id,
};

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<ComputerOptions>();
    page.set_chooses_apps(nimb_shell::chooses_files());
    window.global::<Load>().set_available(programs::LISTS);
    window.global::<Load>().set_relieves(relieves());
    window.global::<Speed>().set_available(TESTS);
    let sampler = Sampler::new();
    page.set_temperatures_available(sampler.support(Group::CpuTemperature).is_available());
    let weak = Rc::downgrade(controller);
    page.on_set({
        let weak = weak.clone();
        move |switch, on| edit(&weak, |settings| *field(settings, switch) = on)
    });
    page.on_set_fahrenheit({
        let weak = weak.clone();
        move |fahrenheit| edit(&weak, |settings| settings.system.set_fahrenheit(fahrenheit))
    });
    let change = |field: fn(&mut Stored) -> &mut u32| {
        let weak = weak.clone();
        move |number: i32| {
            if let Ok(number) = number.try_into() {
                edit(&weak, |settings| *field(settings) = number);
            }
        }
    };
    page.on_pick_step(change(|settings| &mut settings.sound.step));
    page.on_pick_skip(change(|settings| &mut settings.music.skip));
    page.on_pick_hide_after(change(|settings| &mut settings.music.hide_after));
    page.on_pick_refresh(change(|settings| &mut settings.system.refresh));
    page.on_pick_hot(change(|settings| &mut settings.system.hot));
    page.on_pick_low_disk(change(|settings| &mut settings.system.low_disk));
    connect_players(&page, &weak);
    connect_load(&page, &weak);
    connect_speed(&page, &weak);
    // Later, because the row still handles the press.
    page.on_allow_disk(move |name, on| {
        let weak = weak.clone();
        Timer::single_shot(Duration::ZERO, move || {
            edit(&weak, |settings| settings.disks.allow(&name, on));
        });
    });
}

fn field(settings: &mut Stored, switch: Switch) -> &mut bool {
    let (sound, music, system) = (&mut settings.sound, &mut settings.music, &mut settings.system);
    match switch {
        Switch::Volume => &mut sound.volume,
        Switch::Brightness => &mut sound.brightness,
        Switch::Outputs => &mut sound.outputs,
        Switch::Cover => &mut music.cover,
        Switch::Progress => &mut music.progress,
        Switch::UnderIsland => &mut music.player,
        Switch::Processor => &mut system.processor,
        Switch::Memory => &mut system.memory,
        Switch::Disk => &mut system.disk,
        Switch::Network => &mut system.network,
        Switch::Temperatures => &mut system.temperatures,
        Switch::WarnHot => &mut system.warn_hot,
        Switch::WarnDisk => &mut system.warn_disk,
        Switch::WarnMemory => &mut system.warn_memory,
        Switch::NetworkDisks => &mut settings.disks.network,
        Switch::Relief => &mut settings.load.relief,
        Switch::ReliefButton => &mut settings.load.button,
        Switch::ReliefNotice => &mut settings.load.notify,
        Switch::ReliefSign => &mut settings.load.sign,
        Switch::SpeedAsks => &mut settings.speed.always_asks,
        Switch::SpeedBytes => &mut settings.speed.bytes,
    }
}

fn connect_players(page: &ComputerOptions, weak: &Weak<Controller>) {
    page.on_choose_app({
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            nimb_shell::choose_file(Path::new(APPLICATIONS), move |path| {
                if let Some(id) = app_id(&path) {
                    hide(&weak, id);
                }
            });
        }
    });
    // Later, because the row that goes is still handling the press.
    page.on_type_app({
        let weak = weak.clone();
        move |name| {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                let name = name.trim();
                if !name.is_empty() {
                    hide(&weak, name.to_owned());
                }
            });
        }
    });
    page.on_hide_player({
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                let player = weak.upgrade().and_then(|controller| controller.modules().player());
                if let Some(player) = player {
                    hide(&weak, player);
                }
            });
        }
    });
    let weak = weak.clone();
    page.on_remove_app(move |index| {
        let weak = weak.clone();
        Timer::single_shot(Duration::ZERO, move || {
            edit(&weak, |settings| {
                let apps = &mut settings.music.hidden_apps;
                if let Some(index) = usize::try_from(index).ok().filter(|index| *index < apps.len())
                {
                    apps.remove(index);
                }
            });
        });
    });
}

fn hide(controller: &Weak<Controller>, id: String) {
    edit(controller, |settings| {
        let apps = &mut settings.music.hidden_apps;
        if !apps.iter().any(|app| app.eq_ignore_ascii_case(&id)) {
            apps.push(id);
        }
    });
}

fn name(id: &str) -> SharedString {
    nimb_shell::app_name(id).unwrap_or_else(|| id.to_owned()).into()
}

/// What changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &Settings) {
    let player = controller.modules().player();
    let page = window.global::<ComputerOptions>();
    page.set_player(player.as_deref().map(name).unwrap_or_default());
}

pub fn show(window: &Settings, settings: &Stored) {
    let page = window.global::<ComputerOptions>();
    let (sound, music, system) = (&settings.sound, &settings.music, &settings.system);
    page.set_step(number(sound.step));
    page.set_volume(sound.volume);
    page.set_brightness(sound.brightness);
    page.set_outputs(sound.outputs);
    page.set_cover(music.cover);
    page.set_progress(music.progress);
    page.set_under_island(music.player);
    page.set_skip(number(music.skip));
    page.set_hide_after(number(music.hide_after));
    let hidden: Vec<_> = music.hidden_apps.iter().map(|id| name(id)).collect();
    page.set_hidden(ModelRc::from(&*hidden));
    page.set_processor(system.processor);
    page.set_memory(system.memory);
    page.set_disk(system.disk);
    page.set_network(system.network);
    page.set_temperatures(system.temperatures);
    page.set_fahrenheit(system.fahrenheit);
    page.set_refresh(number(system.refresh));
    page.set_warn_hot(system.warn_hot);
    page.set_hot(number(system.hot));
    page.set_warn_disk(system.warn_disk);
    page.set_low_disk(number(system.low_disk));
    page.set_warn_memory(system.warn_memory);
    page.set_network_disks(settings.disks.network);
    page.set_disks(ModelRc::from(&*disks(settings)));
    let load = &settings.load;
    page.set_relief(load.relief);
    page.set_relief_start(number(load.start));
    page.set_relief_limit(number(load.slow.into()));
    page.set_relief_button(load.button);
    page.set_relief_notice(load.notify);
    page.set_relief_sign(load.sign);
    let spared: Vec<SharedString> = load.spared.iter().map(|key| name_of(key).into()).collect();
    page.set_spared(ModelRc::from(&*spared));
    let line = |always: &Always| LimitLine {
        name: name_of(&always.program).into(),
        limit: number(always.limit.into()),
    };
    page.set_limits(ModelRc::from(&*load.always.iter().map(line).collect::<Vec<_>>()));
    let speed = &settings.speed;
    page.set_speed_seconds(number(speed.seconds));
    page.set_speed_most(number(speed.most));
    page.set_speed_asks(speed.always_asks);
    page.set_speed_bytes(speed.bytes);
    page.set_speed_kept(number(speed.kept));
    let task = |task: Task| TaskChoice { task: task_name(task), on: !speed.hidden.contains(&task) };
    page.set_speed_tasks(ModelRc::from(Task::ALL.map(task).as_slice()));
    page.set_speed_shown(number(speed.tasks().count() as u32));
}

fn connect_speed(page: &ComputerOptions, weak: &Weak<Controller>) {
    let pick = |field: fn(&mut speed::Choices) -> &mut u32| {
        let weak = weak.clone();
        move |number: i32| {
            if let Ok(number) = number.try_into() {
                edit(&weak, |settings| *field(&mut settings.speed) = number);
            }
        }
    };
    page.on_pick_speed_seconds(pick(|choices| &mut choices.seconds));
    page.on_pick_speed_most(pick(|choices| &mut choices.most));
    page.on_pick_speed_kept(pick(|choices| &mut choices.kept));
    let weak = weak.clone();
    // Later, because the switch still handles the press.
    page.on_show_task(move |name, on| {
        let weak = weak.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(task) = Task::ALL.into_iter().find(|task| task_name(*task) == name) {
                edit(&weak, |settings| settings.speed.set_shown(task, on));
            }
        });
    });
}

fn connect_load(page: &ComputerOptions, weak: &Weak<Controller>) {
    let pick = |field: fn(&mut load::Choices, u32)| {
        let weak = weak.clone();
        move |number: i32| {
            if let Ok(number) = number.try_into() {
                edit(&weak, |settings| field(&mut settings.load, number));
            }
        }
    };
    page.on_pick_relief_start(pick(|choices, percent| choices.start = percent));
    page.on_pick_relief_limit(pick(|choices, percent| choices.slow = percent.into()));
    page.on_choose_spared({
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            nimb_shell::choose_file(Path::new(APPLICATIONS), move |path| {
                edit(&weak, |settings| settings.load.spare(&path.to_string_lossy()));
            });
        }
    });
    // Later, because the row that goes is still handling the press.
    page.on_type_spared({
        let weak = weak.clone();
        move |name| {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                edit(&weak, |settings| settings.load.spare(&name));
            });
        }
    });
    let remove = |remove: fn(&mut load::Choices, usize)| {
        let weak = weak.clone();
        move |index: i32| {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Ok(index) = index.try_into() {
                    edit(&weak, |settings| remove(&mut settings.load, index));
                }
            });
        }
    };
    page.on_remove_spared(remove(|choices, index| {
        if index < choices.spared.len() {
            choices.spared.remove(index);
        }
    }));
    page.on_remove_limit(remove(|choices, index| {
        if index < choices.always.len() {
            choices.always.remove(index);
        }
    }));
}

/// What is plugged in, and what is hidden and may come back.
fn disks(settings: &Stored) -> Vec<DiskChoice> {
    let choices = &settings.disks;
    let mut lines: Vec<DiskChoice> = Vec::new();
    for disk in Disks::new().list(choices.network) {
        if !lines.iter().any(|line| line.name == disk.name) {
            let (name, kind) = (disk.name.as_str().into(), kind(disk.kind));
            lines.push(DiskChoice { name, kind, here: true, on: !choices.hides(&disk.name) });
        }
    }
    for name in &choices.hidden {
        if !lines.iter().any(|line| line.name == *name) {
            let (name, kind) = (name.as_str().into(), DiskKind::External);
            lines.push(DiskChoice { name, kind, here: false, on: false });
        }
    }
    lines
}
