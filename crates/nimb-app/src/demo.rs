//! Sample data for screenshots and layout checks.

use std::{path::Path, rc::Rc};

use nimb_core::settings::Settings;
use nimb_limits::{
    Service,
    usage::{Activity, Bar, Cell, Part, Period, Report, Start, WEEKS, Work},
};
use nimb_ui::{
    Awake, Calculator, Clip, Clips, Controls, Countdown, CountdownPhase, DiskLine, Exchange,
    Island, IslandEvent, IslandRow, ItemKind, LimitWindow, Limits, Media, MessageLine, Mixer,
    Notes, Panel, PastSum, Pressure, ProgramLine, QuickPanel, Readouts, Rest, ServiceBrief,
    ServiceCard, ServiceKind, Shelf, ShelfItem, Slot, SlotKind, SoundOutput, System, Usage, World,
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString};

use crate::{
    layouts,
    messages::ICON_SIDE,
    notices::{Button, Notice, Source},
    usage,
};

pub fn fill(panel: &Panel, rest: &Rest, settings: &Settings) {
    for media in [panel.global::<Media>(), rest.global::<Media>()] {
        media.set_available(true);
        media.set_title("Northern Lights".into());
        media.set_artist("Sample Artist".into());
        media.set_playing(true);
        media.set_progress(0.42);
        media.set_elapsed("1:38".into());
        media.set_duration("3:54".into());
        media.set_length(234);
    }
    let media = panel.global::<Media>();
    let weak = panel.as_weak();
    media.on_toggle(move || {
        if let Some(panel) = weak.upgrade() {
            let media = panel.global::<Media>();
            media.set_playing(!media.get_playing());
        }
    });

    let controls = panel.global::<Controls>();
    controls.set_volume_available(true);
    controls.set_brightness_available(true);
    controls.set_volume(0.62);
    controls.set_brightness(0.8);
    let output =
        |name: &str| SoundOutput { id: name.into(), name: name.into(), worn: name == "Headphones" };
    let outputs = [output("Headphones"), output("Laptop speakers"), output("Living room")];
    controls.set_outputs(ModelRc::from(outputs.clone()));
    controls.set_output("Headphones".into());
    controls.set_output_name("Headphones".into());
    controls.set_headphones(true);
    fill_mixer(panel, rest, outputs);

    let quick = panel.global::<QuickPanel>();
    quick.set_microphone("MacBook Air Microphone".into());
    quick.set_has_sensitivity(true);
    quick.set_sensitivity(0.7);
    quick.set_keys_light(0.6);
    quick.set_keys_light_adapts(true);
    quick.set_warmth(0.5);

    let readouts = panel.global::<Readouts>();
    readouts.set_battery("82%".into());
    readouts.set_processor("14%".into());
    readouts.set_memory("61%".into());

    fill_awake(panel, rest);
    fill_countdown(panel);
    fill_limits(panel);
    fill_island(panel, rest);
    fill_usage(panel);
    fill_system(panel);
    fill_pages(panel);
    let notes = icon("Notes.app").unwrap_or_default();
    layouts::show_sample(panel, settings, "Notes", "Ideas for the trip", notes);
}

/// The sound of three programs, one of them on another device.
fn fill_mixer(panel: &Panel, rest: &Rest, outputs: [SoundOutput; 3]) {
    let program = |name: &str, app: &str, percent| ProgramLine {
        id: name.into(),
        name: name.into(),
        icon: icon(app).unwrap_or_default(),
        percent,
        plays: true,
        ..ProgramLine::default()
    };
    let music = ProgramLine {
        output: outputs[1].clone(),
        changed: true,
        ..program("Music", "Music.app", 40)
    };
    let programs =
        [music.clone(), program("Podcasts", "Podcasts.app", 100), program("TV", "TV.app", 150)];
    let mixer = panel.global::<Mixer>();
    mixer.set_programs_shown(true);
    mixer.set_programs(ModelRc::from(programs));
    mixer.set_outputs(ModelRc::from(outputs));
    mixer.set_changed(true);
    mixer.set_player(music.clone());
    mixer.set_program(music.clone());
    mixer.set_microphone_shown(true);
    mixer.set_microphone("MacBook Air Microphone".into());
    mixer.set_microphone_levels(true);
    mixer.set_microphone_level(70);
    rest.global::<Mixer>().set_player(music);
}

/// What a notification of this source looks like.
pub fn notice(source: Source) -> Notice {
    let empty = Notice::new(source);
    let more = |minutes| Button { label: String::new(), minutes, run: Rc::new(|| {}) };
    match source {
        Source::AiFinished => Notice { text: "garden-planner".into(), minutes: Some(12), ..empty },
        Source::LimitAlmostUsed => Notice { share: Some(0.92), minutes: Some(100), ..empty },
        Source::LimitReset => Notice { share: Some(1.0), ..empty },
        Source::Timer => {
            Notice { text: "Pasta".into(), minutes: Some(10), buttons: vec![more(5)], ..empty }
        }
        Source::Event => {
            let join = Button { label: "Join".into(), minutes: 0, run: Rc::new(|| {}) };
            let (title, text) = ("Team call".into(), "10:00, Zoom".into());
            Notice { title, text, minutes: Some(5), buttons: vec![join], ..empty }
        }
        Source::KeepAwakeEnded => Notice { buttons: vec![more(60)], ..empty },
        Source::BatteryLow => Notice { share: Some(0.1), minutes: Some(24), ..empty },
        Source::BatteryFull => Notice { share: Some(1.0), ..empty },
        Source::Keys => Notice { buttons: vec![more(0)], ..empty },
        Source::ProcessorHot => Notice { text: "97 °C".into(), ..empty },
        Source::DiskLow => Notice { minutes: Some(24), ..empty },
        Source::MemoryLow => Notice { text: "Browser 3.3 GB, Claude Code 2.9 GB".into(), ..empty },
        Source::Relief => {
            let back = Button { label: "Give back".into(), minutes: 0, run: Rc::new(|| {}) };
            Notice { text: "cargo, rustc".into(), buttons: vec![back], ..empty }
        }
        Source::AwakeSwitched => Notice { share: Some(1.0), ..empty },
        Source::TimerSwitched => Notice { share: Some(1.0), minutes: Some(25), ..empty },
        Source::PictureText => {
            let show = Button { label: "Show".into(), minutes: 0, run: Rc::new(|| {}) };
            Notice {
                share: Some(1.0),
                text: "The Lighthouse".into(),
                minutes: Some(2),
                buttons: vec![show],
                ..empty
            }
        }
        Source::Microphone => {
            Notice { text: "MacBook Air Microphone".into(), share: Some(0.0), ..empty }
        }
        Source::Sound => Notice {
            title: "FaceTime".into(),
            text: "Call, volume 100".into(),
            picture: icon("FaceTime.app"),
            ..empty
        },
        Source::Focus => Notice { share: Some(1.0), ..empty },
        Source::Language => Notice {
            title: "Greek is downloaded".into(),
            text: "translate hello to greek".into(),
            ..empty
        },
        Source::Window => Notice { title: "Only one display".into(), ..empty },
        Source::App => empty,
        Source::Message => Notice {
            title: "Anna".into(),
            text: "The tomatoes are ripe. Shall I bring you some tomorrow?".into(),
            picture: icon("Messages.app"),
            ..empty
        },
        Source::Alert => {
            let answer =
                |label: &str| Button { label: label.into(), minutes: 0, run: Rc::new(|| {}) };
            let buttons = vec![answer("Decline"), answer("Answer")];
            let picture = icon("FaceTime.app");
            Notice { title: "Ben".into(), text: "Is calling".into(), picture, buttons, ..empty }
        }
    }
}

/// One hour that began a while ago. The buttons work, but nothing keeps the computer awake.
fn fill_awake(panel: &Panel, rest: &Rest) {
    let page = panel.global::<Awake>();
    page.set_enabled(true);
    let (panel, rest) = (panel.as_weak(), rest.as_weak());
    page.set_until("18:30".into());
    let show = move |choice, left| {
        if let (Some(panel), Some(rest)) = (panel.upgrade(), rest.upgrade()) {
            let page = panel.global::<Awake>();
            page.set_choice(choice);
            page.set_left(left);
            rest.set_awake(choice >= 0);
        }
    };
    show(1, 47);
    let pick = show.clone();
    page.on_pick(move |choice| {
        pick(choice, [30, 60, 120, -1, 105].get(choice as usize).copied().unwrap_or(-1));
    });
    let start = show.clone();
    page.on_start(move || start(3, -1));
    page.on_stop(move || show(-1, -1));
}

/// It began a while ago and stands still, so pictures can be compared.
fn fill_countdown(panel: &Panel) {
    let page = panel.global::<Countdown>();
    page.set_enabled(true);
    let panel = panel.as_weak();
    let show = move |phase, left| {
        if let Some(panel) = panel.upgrade() {
            let page = panel.global::<Countdown>();
            page.set_phase(phase);
            page.set_seconds(left);
            page.set_share(0.74);
        }
    };
    show(CountdownPhase::Running, 18 * 60 + 24);
    page.on_stop(move || show(CountdownPhase::Idle, 0));
}

fn fill_limits(panel: &Panel) {
    const HOUR: i32 = 60;
    const DAY: i32 = 24 * HOUR;
    let window = |used, length, reset, runs_out| LimitWindow {
        used,
        length,
        reset,
        runs_out,
        even: 1.0 - reset as f32 / length as f32,
        current: true,
        ..LimitWindow::default()
    };
    let card = |kind, plan: &str, age, windows: &[LimitWindow]| ServiceCard {
        kind,
        plan: plan.into(),
        age,
        windows: ModelRc::from(windows),
        ..ServiceCard::default()
    };
    let limits = panel.global::<Limits>();
    limits.set_enabled(true);
    limits.set_cards(ModelRc::from([
        card(
            ServiceKind::Claude,
            "Max 5x",
            2,
            &[
                window(0.38, 5 * HOUR, 2 * HOUR + 10, -1),
                window(0.71, 7 * DAY, 3 * DAY + 4 * HOUR, 37 * HOUR),
                LimitWindow {
                    scope: "Fable".into(),
                    ..window(0.24, 7 * DAY, 3 * DAY + 4 * HOUR, -1)
                },
            ],
        ),
        card(
            ServiceKind::ChatGpt,
            "Plus",
            2,
            &[
                window(0.13, 5 * HOUR, HOUR + 25, -1),
                window(0.18, 7 * DAY, 2 * DAY + 20 * HOUR, -1),
            ],
        ),
        card(ServiceKind::Gemini, "", 2, &[window(0.06, 7 * DAY, 5 * DAY + 3 * HOUR, -1)]),
    ]));
    let brief = |kind, used, warning| ServiceBrief { kind, used, warning };
    limits.set_briefs(ModelRc::from([
        brief(ServiceKind::Claude, 0.71, true),
        brief(ServiceKind::ChatGpt, 0.18, false),
        brief(ServiceKind::Gemini, 0.06, false),
    ]));
}

/// Claude and Codex are at work, and music plays.
fn fill_island(panel: &Panel, rest: &Rest) {
    let island = rest.global::<Island>();
    let media = panel.global::<Media>();
    let slot = |kind, seconds, amount| Slot { kind, seconds, amount, ..Slot::default() };
    let task = |service, seconds, amount, title: &str| IslandEvent {
        slot: Slot { service, ..slot(SlotKind::Task, seconds, amount) },
        title: title.into(),
        note: SharedString::new(),
    };
    let events = [
        task(ServiceKind::Claude, 27 * 60 + 13, 48_200.0, "Garden Planner"),
        task(ServiceKind::ChatGpt, 3 * 60 + 5, 6_400.0, "Weather Station"),
        IslandEvent {
            slot: slot(SlotKind::Music, -1, -1.0),
            title: media.get_title(),
            note: media.get_artist(),
        },
    ];
    island.set_playing(true);
    island.set_signs(ModelRc::from([events[0].slot.clone(), events[2].slot.clone()]));
    island.set_events(ModelRc::from(events));
    let card = panel.global::<Limits>().get_cards().row_data(0).unwrap_or_default();
    let rows = card.windows.iter().enumerate().map(|(index, window)| IslandRow {
        kind: card.kind,
        first: index == 0,
        window,
    });
    island.set_rows(ModelRc::from(&*rows.collect::<Vec<_>>()));
    island.set_strips(panel.global::<Limits>().get_briefs());
    let line = |notice: Notice, count, age| MessageLine { notice: notice.content(), count, age };
    let mail = Notice {
        title: "Garden club".into(),
        text: "We meet on Thursday at six this week".into(),
        picture: icon("Mail.app"),
        ..Notice::new(Source::Message)
    };
    island.set_messages(ModelRc::from([
        line(notice(Source::Message), 2, 1),
        line(notice(Source::AiFinished), 0, 6),
        line(mail, 0, 42),
    ]));
}

/// Of an application that comes with macOS. Elsewhere the sign of the source has to do.
fn icon(name: &str) -> Option<Image> {
    let path = Path::new("/System/Applications").join(name);
    let icon = path.exists().then(|| nimb_shell::file_icon(&path, ICON_SIDE)).flatten();
    icon.map(Image::from_rgba8)
}

fn fill_usage(panel: &Panel) {
    let page = panel.global::<Usage>();
    page.set_enabled(true);
    let weak = panel.as_weak();
    page.on_pick_period(move |period| {
        if let Some(panel) = weak.upgrade() {
            panel.global::<Usage>().set_period(period);
            usage::show(&panel, &sample_usage());
        }
    });
    usage::show(panel, &sample_usage());
}

/// The same numbers every time, so pictures can be compared.
fn sample_usage() -> Report {
    // Dollars of every day until today, a Thursday in the thirteenth week.
    let ago = |day: usize| {
        let wave = [9.4, 14.2, 6.1, 18.8, 11.5, 0.0, 2.3, 21.7, 7.9, 12.6, 16.3];
        let quiet = day % 7 == 4 || (day > 40 && day % 5 == 0);
        if quiet { 0.0 } else { wave[day * 5 % 11] * (1.0 - day as f64 / 140.0) }
    };
    let split = |dollars: f64| [dollars * 0.78, dollars * 0.22];
    let days = |count: usize| {
        let bar = |index: usize| {
            let day = 31 + 31 + 24 - (count - 1 - index);
            let (month, day) = match day {
                0..=31 => (7, day),
                32..=62 => (8, day - 31),
                _ => (9, day - 62),
            };
            let start = Start::Day { month, day: day as u8 };
            Bar { start, dollars: split(ago(count - 1 - index)) }
        };
        (0..count).map(bar).collect::<Vec<_>>()
    };
    let hours = (0..24_u8).map(|hour| {
        let work = [0.6, 1.4, 2.1, 0.9, 0.0, 1.2, 1.8, 1.4];
        let dollars = hour.checked_sub(9).and_then(|at| work.get(usize::from(at)));
        Bar { start: Start::Hour(hour), dollars: split(dollars.copied().unwrap_or(0.0)) }
    });
    let period = |bars: Vec<Bar>, cached| {
        let dollars: f64 = bars.iter().map(|bar| bar.dollars[0] + bar.dollars[1]).sum();
        let part = |service, name: &str, share: f64| Part {
            service,
            name: name.into(),
            dollars: Some(dollars * share),
            tokens: (dollars * share * 1_020_000.0) as u64,
        };
        let (claude, chat_gpt) = (Some(Service::Claude), Some(Service::ChatGpt));
        Period {
            dollars,
            tokens: (dollars * 1_020_000.0) as u64,
            cached,
            services: vec![part(claude, "", 0.78), part(chat_gpt, "", 0.22)],
            bars,
            models: vec![
                part(claude, "Opus 5.6", 0.59),
                part(chat_gpt, "GPT-6.1 Sol", 0.22),
                part(claude, "Sonnet 5.6", 0.14),
                part(claude, "Haiku 5.5", 0.05),
            ],
            projects: vec![
                part(None, "garden-planner", 0.46),
                part(None, "recipe-box", 0.31),
                part(None, "weather-map", 0.15),
                part(None, "notes", 0.08),
            ],
        }
    };
    let now = std::time::SystemTime::now().duration_since(std::time::SystemTime::UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_secs().try_into().unwrap_or(u32::MAX));
    let work = |service, project: &str, model: &str, minutes: u32, output, dollars| Work {
        service,
        project: project.into(),
        model: model.into(),
        live: true,
        started: now.saturating_sub(minutes * 60 + 20),
        last: now,
        output,
        dollars,
    };
    // From Monday, 6 July to Sunday, 4 October.
    let cells = (0..WEEKS * 7).map(|index| {
        let (month, day) = match index {
            0..=25 => (7, index + 6),
            26..=56 => (8, index - 25),
            57..=86 => (9, index - 56),
            _ => (10, index - 86),
        };
        let dollars = 80_usize.checked_sub(index).map(ago);
        Cell {
            month,
            day: day as u8,
            dollars: dollars.unwrap_or(0.0),
            active: dollars.is_some_and(|dollars| dollars > 0.0),
            ahead: dollars.is_none(),
        }
    });
    let cells: Vec<_> = cells.collect();
    Report {
        counting: false,
        periods: [period(hours.collect(), 0.93), period(days(7), 0.91), period(days(30), 0.9)],
        works: vec![
            work(Service::Claude, "garden-planner", "Opus 5.6", 12, 3800, 0.69),
            work(Service::ChatGpt, "weather-map", "GPT-6.1 Sol", 4, 1200, 0.18),
        ],
        activity: Activity {
            dollars: cells.iter().map(|cell| cell.dollars).sum(),
            active_days: cells.iter().filter(|cell| cell.active).count() as u32,
            streak: (0..80).take_while(|day| ago(*day) > 0.0).count() as u32,
            days: cells,
        },
    }
}

/// Fits the numbers in the row at the top.
fn fill_system(panel: &Panel) {
    let system = panel.global::<System>();
    system.set_enabled(true);
    system.set_cores(ModelRc::from([0.31, 0.24, 0.19, 0.12, 0.17, 0.06, 0.02, 0.01]));
    // Newest first: calm, with two short bursts of work and two downloads.
    let graph = |rest: f32, bursts: &[(usize, f32)]| {
        let value = |index: usize| {
            let wave = [0.2, 0.7, 0.4, 0.0, 0.9, 0.3, 0.6][index % 7] * rest;
            let near = |&(at, height): &(usize, f32)| {
                (height * (1.0 - index.abs_diff(at) as f32 / 9.0)).max(0.0)
            };
            (rest + wave + bursts.iter().map(near).sum::<f32>()).min(1.0)
        };
        ModelRc::from(&*(0..120).map(value).collect::<Vec<_>>())
    };
    system.set_load(graph(0.08, &[(26, 0.6), (33, 0.4), (62, 0.35)]));
    system.set_received(graph(0.02, &[(14, 0.8), (20, 0.5), (57, 0.5)]));
    system.set_sent(graph(0.02, &[(16, 0.2), (59, 0.12)]));
    system.set_memory_used(9.8);
    system.set_memory_total(16.0);
    system.set_pressure(Pressure::Normal);
    system.set_disks(ModelRc::from([DiskLine {
        name: "Macintosh HD".into(),
        used: 312.0,
        total: 494.0,
        ..DiskLine::default()
    }]));
    system.set_network(true);
    system.set_download(1_240_000.0);
    system.set_upload(86_000.0);
    system.set_processor_heat(48);
    system.set_graphics_heat(44);
}

fn fill_pages(panel: &Panel) {
    let entry = |kind, title: &str, source: &str, age_unit, age| Clip {
        kind,
        title: title.into(),
        source: source.into(),
        width: 1440,
        height: 900,
        age_unit,
        age,
        pinned: age == 25,
        ..Clip::default()
    };
    let clips = panel.global::<Clips>();
    clips.set_enabled(true);
    clips.set_items(ModelRc::from([
        entry(ItemKind::Text, "Meet at the north entrance at half past six", "Messages", 0, 0),
        entry(ItemKind::Link, "https://www.rust-lang.org/learn", "Safari", 1, 4),
        entry(ItemKind::Picture, "", "Preview", 1, 12),
        entry(ItemKind::Text, "cargo run --release", "Terminal", 1, 25),
        entry(ItemKind::File, "Budget.xlsx, Report.pdf", "Finder", 2, 3),
    ]));

    let item = |kind, title: &str| ShelfItem { kind, title: title.into(), ..ShelfItem::default() };
    let shelf = panel.global::<Shelf>();
    shelf.set_enabled(true);
    shelf.set_mixed(true);
    shelf.set_items(ModelRc::from([
        item(ItemKind::File, "Report.pdf"),
        item(ItemKind::Folder, "Holiday photos"),
        ShelfItem {
            letter: "R".into(),
            tone: slint::Color::from_rgb_u8(0x8a, 0x4b, 0x2a),
            ..item(ItemKind::Link, "rust-lang.org/learn")
        },
        item(ItemKind::Text, "Meet at the north entrance"),
    ]));

    // The time in other places is no secret, so this page shows the real one.
    panel.global::<World>().set_enabled(true);

    let notes = panel.global::<Notes>();
    notes.set_enabled(true);
    let names = ["Weekend trip", "Shopping", "Ideas"].map(SharedString::from);
    notes.set_names(ModelRc::from(names));
    notes.set_current(0);
    notes.set_name("Weekend trip".into());
    notes
        .set_text("Train leaves at 9:40, platform 3.\n\nPack the camera and a warm jacket.".into());
    fill_calculator(&panel.global());
}

fn fill_calculator(page: &Calculator) {
    page.set_enabled(true);
    page.set_text("100 thousand baht in dollars".into());
    page.set_result("$2,947.11".into());
    page.set_rate("฿1 = $0.0295".into());
    page.set_month(12);
    page.set_day(27);
    let other = |name: &str, amount: &str| Exchange { name: name.into(), amount: amount.into() };
    page.set_others(ModelRc::from([
        other("Euro", "€2,753.86"),
        other("Ruble", "₽242,176.61"),
        other("Yuan", "¥19,717.16"),
    ]));
    page.set_left("100,000.00".into());
    page.set_left_unit("THB, baht".into());
    page.set_right("2,947.11".into());
    page.set_right_unit("USD, dollar".into());
    let sum = |text: &str, result: &str| PastSum { text: text.into(), result: result.into() };
    page.set_history(ModelRc::from([
        sum("15% of 4200 + 380", "1,010"),
        sum("6 feet 2 inches in cm", "187.96 cm"),
        sum("5 miles", "8.05 km"),
    ]));
}
