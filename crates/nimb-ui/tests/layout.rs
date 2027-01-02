//! Lays out the panel and the settings for every size, style, language and set of modules.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case, and `NIMB_SNAPSHOT_CASES` to a
//! part of the names when only some of them are needed.
#![allow(clippy::unwrap_used)]

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use nimb_core::{
    language::Language,
    layout::{Display, Placement, ShellStyle, place},
    world::map::Map,
};
use nimb_ui::{
    AppMessages, Awake, AwakeOptions, BarOptions, BarReading, Calculator, CalculatorOptions,
    Calendar, CalendarAccess, CalendarDay, CalendarLine, CalendarOptions, CalendarSource, CalmText,
    ChangedProgram, CleaningOptions, Clip, Clips, CodeKind, ComputerOptions, Controls, Countdown,
    CountdownMode, CountdownOptions, CountdownPart, CountdownPhase, CountryLine, CurrencyLine,
    DiskChoice, DiskKind, DiskLine, DiskState, DisplayLine, Exchange, FileNote, GaugeKind,
    Happening, HappeningLine, HomeLine, HomePart, ItemKind, LanguageLine, LanguageState,
    LayoutOptions, LimitLine, LimitWindow, Limits, LimitsProblem, Load, LoadLine, LoadPart,
    LoadReason, LogOptions, LookState, Media, MenuPart, MessageOptions, MessagesPart, MixAccess,
    MixState, Mixer, MixerOptions, NewsBlock, NewsKind, NewsPart, Notes, NoticeOptions, Options,
    OrderLine, OwnDayLine, PageKind, Pages, Panel, PanelOptions, PastSum, PauseState, Pauses,
    PlaceKind, PlaceLine, PresentingOptions, Pressure, ProgramLine, ProgramOptions, ProgramState,
    QuickOptions, Readouts, SETTINGS_PAGES, SearchDisk, SearchGroup, SearchOptions, SearchPlace,
    ServiceBrief, ServiceCard, ServiceKind, Settings, SettingsPage, Shelf, ShelfItem, ShortcutKeys,
    Shortcuts, SoundOutput, Speed, SpeedDetail, SpeedGrade, SpeedMark, SpeedMoment, SpeedNetwork,
    SpeedNumber, SpeedPast, SpeedState, SpeedTask, StyleKind, System, TaskChoice, Theme, ThemeKind,
    TranslationOptions, UpdateState, Updates, Usage, UsageBar, UsageDay, UsagePart, UsageWork,
    WheelItem, WheelKind, WheelOptions, WheelWords, WindowNote, WindowPlace, Windows, WorkOptions,
    World, WorldFavourite, WorldHit, WorldOptions, WorldSide,
};
use slint::{
    ComponentHandle, Image, LogicalSize, Model, ModelRc, PlatformError, Rgb8Pixel, Rgba8Pixel,
    SharedPixelBuffer,
    platform::{
        Platform, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType},
    },
};

const SCALE: f32 = 2.0;
const THEMES: [(ThemeKind, &str); 4] = [
    (ThemeKind::NightGlass, "night"),
    (ThemeKind::DayGlass, "day"),
    (ThemeKind::Ink, "ink"),
    (ThemeKind::Paper, "paper"),
];

thread_local! {
    static WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOW.set(Some(window.clone()));
        Ok(window)
    }
}

/// Bundled translations. `xx` makes every text 40% longer than English.
const LANGUAGES: [&str; 3] = ["", "ru", "xx"];

/// What the panel has to show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Content {
    Full,
    /// Nothing plays, and the computer has neither a battery nor a dimmable display.
    Sparse,
    /// Every module is off.
    Empty,
}

fn fill(panel: &Panel, content: Content, language: &str) {
    let full = content == Content::Full;
    let media = panel.global::<Media>();
    media.set_enabled(content != Content::Empty);
    media.set_available(full);
    media.set_playing(true);
    media.set_progress(0.42);
    media.set_elapsed("1:02:38".into());
    media.set_duration("2:13:54".into());
    media.set_length(8034);
    let (title, artist) = match language {
        "ru" => ("Северное сияние".into(), "Пример исполнителя".into()),
        "xx" => (
            "An unusually long track title that never seems to end ".repeat(3),
            "Künstlergemeinschaft für zeitgenössische Musik ".repeat(3),
        ),
        _ => ("Northern Lights".into(), "Sample Artist".into()),
    };
    media.set_title(title.into());
    media.set_artist(artist.into());

    let controls = panel.global::<Controls>();
    controls.set_volume_available(content != Content::Empty);
    controls.set_brightness_available(full);
    controls.set_volume(1.0);
    controls.set_brightness(0.35);
    // Without a level a device of its own still leaves the choice.
    let output = |index: usize| SoundOutput {
        id: slint::format!("{index}"),
        name: ["Headphones", "Living room, the large loudspeaker by the window"][index % 2].into(),
        worn: index.is_multiple_of(2),
    };
    let count = if full { 9 } else { 0 };
    controls.set_outputs(ModelRc::from(&*(0..count).map(output).collect::<Vec<_>>()));
    controls.set_output("1".into());
    controls.set_output_name(output(1).name);
    controls.set_microphone_off(!full);
    fill_mixer(panel, full, language);

    let readouts = panel.global::<Readouts>();
    let show = |visible: bool, text: &str| if visible { text.into() } else { "".into() };
    readouts.set_battery(show(full, "100%"));
    readouts.set_processor(show(content != Content::Empty, "100%"));
    readouts.set_memory(show(content != Content::Empty, "100%"));

    // On with the longest time or with a chosen end, or stopped by the battery.
    let chosen = panel.global::<Limits>().get_gauge() == GaugeKind::Line;
    let (choice, left) = if chosen { (4, 1435) } else { (2, 119) };
    let awake = panel.global::<Awake>();
    awake.set_enabled(content != Content::Empty);
    awake.set_lid(true);
    awake.set_lid_blocked(chosen);
    awake.set_choice(if full { choice } else { -1 });
    awake.set_left(if full { left } else { -1 });
    awake.set_until("18:30".into());
    awake.set_low(if full { 0 } else { 20 });

    // The longest time in every phase, and the longest length of the next one.
    let countdown = panel.global::<Countdown>();
    countdown.set_enabled(content != Content::Empty);
    countdown.set_phase(match panel.global::<Limits>().get_gauge() {
        _ if !full => CountdownPhase::Idle,
        GaugeKind::Divisions => CountdownPhase::Running,
        GaugeKind::Line => CountdownPhase::Finished,
        GaugeKind::Rings => CountdownPhase::Paused,
    });
    countdown.set_seconds(3 * 60 * 60);
    countdown.set_quick(ModelRc::from([10, 15, 45, 90, 150, 170]));
    // The longest title that runs, and every mode at rest.
    countdown.set_mode(match panel.global::<Limits>().get_gauge() {
        GaugeKind::Divisions if !full => CountdownMode::Stopwatch,
        GaugeKind::Rings if !full => CountdownMode::Timer,
        _ => CountdownMode::Pomodoro,
    });
    countdown.set_part(CountdownPart::LongBreak);
    countdown.set_length(if full { 180 } else { 25 });
    countdown.set_share(0.7);
    countdown.set_sessions(20);
    countdown.set_long_break(180);
}

/// Full: a program in every state, with the longest names.
/// Sparse: nothing has played yet, and there is no microphone.
fn fill_mixer(panel: &Panel, full: bool, language: &str) {
    let mixer = panel.global::<Mixer>();
    let name = |text: &str| if language == "xx" { text.repeat(4).into() } else { text.into() };
    let program = |text: &str, percent, state, output: Option<SoundOutput>| ProgramLine {
        id: text.into(),
        name: name(text),
        icon: Image::from_rgba8(icon([111, 182, 255])),
        percent,
        plays: true,
        state,
        output: output.unwrap_or_default(),
        changed: true,
        ..ProgramLine::default()
    };
    let output = |text: &str, worn| SoundOutput { id: text.into(), name: name(text), worn };
    let programs = [
        program("Music", 150, MixState::Usual, Some(output("Loudspeaker", false))),
        program("Meetings", 100, MixState::Call, None),
        program("Browser", 30, MixState::Lost, Some(output("AirPods Pro", true))),
        ProgramLine { plays: false, ..program("Player", 100, MixState::Away, None) },
    ];
    mixer.set_programs_shown(true);
    mixer.set_programs(if full { ModelRc::from(programs.clone()) } else { ModelRc::default() });
    mixer.set_player(if full { programs[0].clone() } else { ProgramLine::default() });
    mixer.set_changed(full);
    mixer.set_outputs(ModelRc::from([output("AirPods Pro", true), output("Loudspeaker", false)]));
    mixer.set_microphone_shown(true);
    mixer.set_microphone(if full { name("MacBook Air Microphone") } else { "".into() });
    mixer.set_microphone_levels(full);
    mixer.set_microphone_level(100);
}

const PAGES: [(PageKind, &str); 14] = [
    (PageKind::Home, "home"),
    (PageKind::Limits, "limits"),
    (PageKind::System, "system"),
    (PageKind::Timer, "timer"),
    (PageKind::Clipboard, "clipboard"),
    (PageKind::Shelf, "shelf"),
    (PageKind::Notes, "notes"),
    (PageKind::World, "world"),
    (PageKind::Calendar, "calendar"),
    (PageKind::Calculator, "calculator"),
    (PageKind::Windows, "windows"),
    (PageKind::Sound, "sound"),
    (PageKind::Load, "load"),
    (PageKind::Speed, "speed"),
];

/// Full: ordinary readings, a saved one with a problem, and one that is over.
/// Sparse: nothing but problems.
fn fill_limits(panel: &Panel, content: Content, language: &str) {
    let limits = panel.global::<Limits>();
    limits.set_enabled(content != Content::Empty);
    limits.set_show_used(language == "ru");
    let window = |scope: &str, used, length, reset, even, runs_out| LimitWindow {
        scope: if language == "xx" { scope.repeat(4).into() } else { scope.into() },
        used,
        length,
        reset,
        even,
        runs_out,
        current: true,
    };
    let old = |length| LimitWindow { current: false, ..window("", 0.4, length, -1, -1.0, -1) };
    let card = |kind, windows: &[LimitWindow], problem| ServiceCard {
        kind,
        windows: ModelRc::from(windows),
        age: if windows.is_empty() { -1 } else { 1200 },
        problem,
        ..ServiceCard::default()
    };
    let (claude, chat_gpt, gemini) =
        (ServiceKind::Claude, ServiceKind::ChatGpt, ServiceKind::Gemini);
    let cards = if content == Content::Full {
        [
            card(claude, &[old(300), window("", 1.0, 10080, -1, -1.0, -1)], LimitsProblem::TooOld),
            ServiceCard {
                plan: "Enterprise".into(),
                busy: true,
                ..card(
                    chat_gpt,
                    &[
                        window("", 0.13, 300, 161, 0.46, -1),
                        window("", 0.82, 10080, 4127, 0.59, 1322),
                        window("Small model", 0.0, 10080, 10079, -1.0, -1),
                    ],
                    LimitsProblem::None,
                )
            },
            card(gemini, &[window("Gemini Models", 0.0, 0, 8640, -1.0, -1)], LimitsProblem::None),
        ]
    } else {
        [
            card(claude, &[], LimitsProblem::SignedOut),
            card(chat_gpt, &[], LimitsProblem::Failed),
            card(gemini, &[], LimitsProblem::NotInstalled),
        ]
    };
    limits.set_cards(ModelRc::from(cards));
    let brief = |kind, used, warning| ServiceBrief { kind, used, warning };
    let briefs = [brief(claude, 1.0, true), brief(chat_gpt, 0.82, true), brief(gemini, 0.0, false)];
    limits.set_briefs(if content == Content::Full {
        ModelRc::from(briefs)
    } else {
        ModelRc::default()
    });
}

/// The longest amounts and names that are possible, or a first day without any work.
fn fill_usage(panel: &Panel, content: Content, language: &str) {
    let usage = panel.global::<Usage>();
    let full = content == Content::Full;
    let long = language == "xx";
    let name = |text: &str| if long { text.repeat(4).into() } else { text.into() };
    usage.set_enabled(content != Content::Empty);
    usage.set_counting(true);
    usage.set_period(if long { 2 } else { 0 });
    usage.set_amount(if full { "$123,456".into() } else { "$0".into() });
    usage.set_tokens(if full { 9.6e11 } else { 0.0 });
    usage.set_cached(0.98);
    let part = |kind, text: &str, amount: &str, share| UsagePart {
        kind,
        name: name(text),
        amount: amount.into(),
        share,
    };
    let (claude, chat_gpt) = (ServiceKind::Claude, ServiceKind::ChatGpt);
    let services = [part(claude, "", "$1", 0.999), part(chat_gpt, "", "$1", 0.001)];
    let models = [
        part(claude, "Opus 5.6", "$120,000", 1.0),
        part(chat_gpt, "GPT-6.1 Sol", "$3,456", 0.03),
        part(claude, "some-model-of-the-future", "", 0.0),
    ];
    let projects = [
        part(claude, "garden", "$120,000", 1.0),
        part(claude, "Averyveryverylongnamewithoutanyspaces", "<$0.01", 0.0),
    ];
    let works = [
        UsageWork {
            kind: claude,
            project: name("garden-planner"),
            model: "Opus 5.6".into(),
            live: true,
            minutes: 1439,
            written: 999_400.0,
            amount: "$1,234".into(),
        },
        UsageWork {
            kind: chat_gpt,
            live: true,
            model: "GPT-6 Luna".into(),
            ..UsageWork::default()
        },
    ];
    let count = if long { 30 } else { 24 };
    let bars: Vec<_> = (0..count)
        .map(|index| UsageBar {
            claude: if full { (index % 9) as f32 / 10.0 } else { 0.0 },
            chat_gpt: if full { (index % 3) as f32 / 20.0 } else { 0.0 },
            hour: if long { -1 } else { index },
            month: 9,
            day: index + 1,
            amount: "$1,234".into(),
        })
        .collect();
    let days: Vec<_> = (0..91)
        .map(|index| UsageDay {
            month: 9,
            day: index % 30 + 1,
            amount: "$1,234".into(),
            level: if full { (index % 5) as f32 / 4.0 } else { 0.0 },
            ahead: index > 87,
        })
        .collect();
    let some = |parts: &[UsagePart]| if full { ModelRc::from(parts) } else { ModelRc::default() };
    usage.set_services(some(&services));
    usage.set_models(some(&models));
    usage.set_projects(some(&projects));
    usage.set_works(if full { ModelRc::from(works) } else { ModelRc::default() });
    usage.set_bars(ModelRc::from(&*bars));
    usage.set_days(ModelRc::from(&*days));
    usage.set_days_amount(if full { "$1,234,567".into() } else { "$0".into() });
    usage.set_busiest_amount(if full { "$123,456".into() } else { "$0".into() });
    usage.set_active_days(if full { 91 } else { 0 });
    usage.set_streak(if full { 91 } else { 0 });
}

/// Full: everything there is, with the longest numbers.
/// Sparse: a computer that reports neither temperatures nor network traffic.
fn fill_system(panel: &Panel, content: Content, cores: usize) {
    let system = panel.global::<System>();
    let full = content == Content::Full;
    system.set_enabled(content != Content::Empty);
    let graph = |count: usize| {
        let values: Vec<_> = (0..count).map(|index| (index * 7 % 11) as f32 / 10.0).collect();
        ModelRc::from(&*values)
    };
    system.set_cores(graph(cores));
    system.set_load(graph(if full { 120 } else { 1 }));
    system.set_received(graph(120));
    system.set_sent(graph(40));
    system.set_memory_used(if full { 127.6 } else { 3.94 });
    system.set_memory_total(if full { 128.0 } else { 4.0 });
    system.set_pressure(if full { Pressure::High } else { Pressure::Unknown });
    let disk = |name: &str, kind, used, total| DiskLine {
        name: name.into(),
        kind,
        used,
        total,
        low: total - used < 25.0,
        state: DiskState::Ready,
        leaves: kind != DiskKind::Internal,
    };
    let system_disk = disk("Macintosh HD", DiskKind::Internal, 0.0, 7999.0);
    system.set_disks(match content {
        Content::Full => ModelRc::from([
            disk("Macintosh HD", DiskKind::Internal, 994.4, 1000.0),
            disk("Samsung T7 with the pictures of all summers", DiskKind::External, 1982.0, 2000.0),
            DiskLine {
                state: DiskState::Failed,
                ..disk("Домашний сервер", DiskKind::Network, 1500.0, 4000.0)
            },
            DiskLine { state: DiskState::Busy, ..disk("NO NAME", DiskKind::External, 0.1, 64.0) },
            disk("Backup", DiskKind::Network, 0.0, 0.0),
        ]),
        Content::Empty => ModelRc::default(),
        _ => ModelRc::from([system_disk]),
    });
    system.set_network(full);
    system.set_download(999_499.0);
    system.set_upload(998_000_000.0);
    system.set_processor_heat(if full { 104 } else { 0 });
    system.set_graphics_heat(if full { 100 } else { 0 });
    system.set_processor_hot(true);
    system.set_lists(full);
    system.set_tests(full);
    show_relief(panel, if full { CalmText::Held } else { CalmText::Nothing });
}

/// What the button says, with three programs that have long names.
fn show_relief(panel: &Panel, text: CalmText) {
    let system = panel.global::<System>();
    system.set_calms(true);
    system.set_calm(matches!(text, CalmText::Held | CalmText::Quiet | CalmText::Memory));
    system.set_calm_text(text);
    let names = "Claude Code (NimbTray, the search of pictures), Google Chrome, Spotlight";
    system.set_calm_names(names.into());
}

/// Full: every state of a line, and the longest line is open. Sparse: nothing is known yet.
fn fill_load(panel: &Panel, content: Content, language: &str) {
    let load = panel.global::<Load>();
    let full = content == Content::Full;
    let long = language == "xx";
    let name = |text: &str| if long { text.repeat(4).into() } else { text.into() };
    load.set_available(true);
    load.set_used(if full { 127.8 } else { 7.5 });
    load.set_total(if full { 128.0 } else { 8.0 });
    load.set_swapped(if full { 119.4 } else { 0.0 });
    load.set_busy(full);
    load.set_short(full);
    load.set_relief(full);
    load.set_relieving(full);
    load.set_held(if full { 3 } else { 0 });
    load.set_by_memory(long);
    let line = |key: &str, share: f32, memory: f32| LoadLine {
        key: key.into(),
        name: name(key),
        share,
        memory,
        limit: -1,
        shares: true,
        windowed: true,
        ..LoadLine::default()
    };
    let part = |number: i32, name: &str, minutes: i32| LoadPart {
        number,
        name: name.into(),
        minutes,
        share: 0.31,
        memory: 1.4,
        ..LoadPart::default()
    };
    let parts = ModelRc::from([
        part(1, "NimbTray, a folder with a name that is longer than the line", -1),
        part(2, "AI Bot", 3 * 60 + 5),
        LoadPart { ending: true, ..part(3, "", 12) },
        LoadPart { stuck: true, ..part(4, "Landing", -1) },
    ]);
    // The question takes the most room.
    load.set_asked(if long { 2 } else { 0 });
    let lines = [
        LoadLine { from: "Claude Code".into(), ending: true, ..line("cargo", 1.0, 118.0) },
        LoadLine { limit: 95, lasting: true, parts, ..line("Google Chrome", 0.95, 3.3) },
        LoadLine { limit: 0, unasked: true, shares: false, ..line("rustc", 0.64, 1.8) },
        LoadLine { sessions: 21, shares: false, windowed: false, ..line("Claude Code", 0.11, 5.1) },
        LoadLine { reason: LoadReason::Front, ..line("Claude", 0.05, 1.6) },
        LoadLine { reason: LoadReason::Call, limit: 25, ..line("Telegram", 0.01, 0.4) },
        LoadLine { failed: true, ..line("Python", 0.0, 0.05) },
        LoadLine { stuck: true, ..line("Preview", 0.0, 0.3) },
        LoadLine { name: "macOS".into(), ..line("", 0.1, -1.0) },
    ];
    load.set_opened(if full { "Google Chrome".into() } else { "".into() });
    load.set_lines(match content {
        Content::Full => ModelRc::from(lines),
        _ => ModelRc::from([line("Safari", -1.0, 0.9), line("", -1.0, -1.0)]),
    });
}

const TASKS: [SpeedTask; 8] = [
    SpeedTask::Mail,
    SpeedTask::Photos,
    SpeedTask::Hd,
    SpeedTask::Uhd,
    SpeedTask::Calls,
    SpeedTask::Games,
    SpeedTask::Files,
    SpeedTask::Cloud,
];

/// A slow line that is good for nothing much, and many tests before it. Every state is in
/// `the_speed_test_fits_in_every_state`.
fn fill_speed(panel: &Panel, state: SpeedState, full: bool) {
    let page = panel.global::<Speed>();
    let grades = [SpeedGrade::Good, SpeedGrade::Fair, SpeedGrade::Poor];
    let mark = |(index, task)| SpeedMark { task, grade: grades[index % 3] };
    let marks: Vec<_> = TASKS.into_iter().enumerate().map(mark).collect();
    let marks = ModelRc::from(&*marks);
    page.set_available(true);
    page.set_state(state);
    page.set_listing(false);
    page.set_network(if full { SpeedNetwork::Phone } else { SpeedNetwork::Wifi });
    page.set_vpn(full);
    page.set_down(if full { 9999.0 } else { 450.0 });
    page.set_up(if full { 1024.4 } else { 101.0 });
    page.set_idle(if full { 1999.0 } else { 54.0 });
    page.set_loaded(if full { 9999.0 } else { 89.0 });
    page.set_spent(if full { 9999 } else { 830 });
    page.set_plan(if full { 9999 } else { 830 });
    page.set_limit(if full { 9999 } else { 1000 });
    page.set_seconds(if full { 60 } else { 12 });
    page.set_elapsed(if full { 59 } else { 6 });
    page.set_progress(0.55);
    let wave = |phase: f32| {
        let wave = |index: u8| 0.7 + 0.3 * (f32::from(index) / 3.0 + phase).sin();
        ModelRc::from(&*(0..70).map(wave).collect::<Vec<_>>())
    };
    page.set_downs(wave(0.0));
    page.set_ups(wave(2.0));
    let at = |away| SpeedMoment { away, month: 9, day: 28, time: "14:20".into() };
    page.set_at(at(if full { 30 } else { 0 }));
    page.set_file_time(if full { 3540 } else { 18 });
    page.set_marks(marks.clone());
    page.set_chosen(if full { 4 } else { 5 });
    let detail = |number, value, wanted, grade| SpeedDetail { number, value, wanted, grade };
    page.set_details(ModelRc::from([
        detail(SpeedNumber::Loaded, 1410.0, 150.0, SpeedGrade::Poor),
        detail(SpeedNumber::Up, 3.0, 3.8, SpeedGrade::Fair),
        detail(SpeedNumber::Loss, -1.0, 2.0, SpeedGrade::Nothing),
    ]));
    let networks = [SpeedNetwork::Wifi, SpeedNetwork::Phone, SpeedNetwork::Cable];
    let past = |index: usize| SpeedPast {
        at: at(index as i32),
        network: networks[index % 3],
        vpn: index % 4 == 1,
        down: if index == 0 { 9999.0 } else { 24.5 },
        up: 3.1,
        idle: if index == 2 { -1.0 } else { 1096.0 },
        loaded: 4100.0,
        marks: marks.clone(),
    };
    page.set_past(ModelRc::from(&*(0..if full { 20 } else { 2 }).map(past).collect::<Vec<_>>()));
}

/// Full: six weeks and a day with more than fits. Sparse: the question for the permission.
/// More of it is in tests/calendar.rs.
fn fill_calendar(panel: &Panel, content: Content, language: &str) {
    let page = panel.global::<Calendar>();
    let full = content == Content::Full;
    let long = language == "xx";
    let title = |text: &str| if long { text.repeat(8).into() } else { text.into() };
    page.set_enabled(content != Content::Empty);
    page.set_access(if full { CalendarAccess::Full } else { CalendarAccess::Ask });
    page.set_offers_holidays(!full);
    page.set_without_holidays(full);
    page.set_year(2026);
    page.set_month(9);
    page.set_chosen_day(30);
    page.set_chosen_month(9);
    page.set_chosen_weekday(2);
    page.set_away(if full { 0 } else { 40 });
    let days: Vec<_> = (0..42)
        .map(|index| CalendarDay {
            number: index % 30 + 1,
            month: 9 + index / 30,
            inside: index < 30,
            holiday: index % 7 == 6,
            today: index == 3,
            chosen: index == 29,
            dots: index % 5,
        })
        .collect();
    page.set_days(ModelRc::from(&*days));
    let line = |index: i32| CalendarLine {
        id: index,
        title: title("Planning of the next quarter"),
        holiday: index == 0,
        start: if index < 2 { "".into() } else { "10:00".into() },
        end: "11:30".into(),
        day: 30,
        month: 9,
        last_day: 31,
        last_month: 12,
        part: 1,
        parts: if index == 3 { 12 } else { 1 },
        place: title("Meeting room"),
        call: if index == 2 { "Microsoft Teams".into() } else { "".into() },
        joins: index == 2,
        ..CalendarLine::default()
    };
    let lines: Vec<_> = (0..9).map(line).collect();
    let some = |lines: &[CalendarLine]| if full { lines.into() } else { ModelRc::default() };
    page.set_lines(some(&lines));
    page.set_next(some(&lines));
}

fn fill_pages(panel: &Panel, content: Content, language: &str) {
    let cores = match language {
        "ru" => 2,
        "xx" => 32,
        _ => 8,
    };
    fill_system(panel, content, cores);
    fill_load(panel, content, language);
    let state = if content == Content::Full { SpeedState::Done } else { SpeedState::Ready };
    fill_speed(panel, state, content == Content::Full);
    fill_limits(panel, content, language);
    fill_usage(panel, content, language);
    fill_calendar(panel, content, language);
    let on = content != Content::Empty;
    let full = content == Content::Full;
    let long = language == "xx";
    let title = |text: &str| if long { text.repeat(8).into() } else { text.into() };

    let clips = panel.global::<Clips>();
    clips.set_enabled(on);
    if full {
        panel.global::<Pauses>().set_clipboard(pause());
    }
    clips.set_access_needed(!full);
    clips.set_copied(1);
    clips.set_reads(true);
    let entry = |kind, text: &str, source: &str, age_unit, pinned| Clip {
        kind,
        title: title(text),
        source: title(source),
        width: 12800,
        height: 7200,
        age_unit,
        age: 28,
        pinned,
        ..Clip::default()
    };
    let entries = [
        entry(ItemKind::Text, "The quick brown fox jumps over the lazy dog", "Notes", 0, false),
        entry(
            ItemKind::Link,
            "https://example.com/some/long/address?with=query",
            "Safari",
            1,
            true,
        ),
        entry(ItemKind::Picture, "", "Preview", 2, false),
        entry(ItemKind::File, "Report 2026.pdf, Photo.jpg", "Finder", 3, false),
        entry(ItemKind::Text, "+7 900 000-00-00", "", 3, true),
        entry(ItemKind::Text, "Съешь же ещё этих мягких французских булок", "Safari", 3, false),
    ];
    clips.set_items(if full { ModelRc::from(entries) } else { ModelRc::default() });

    let shelf = panel.global::<Shelf>();
    shelf.set_enabled(on);
    shelf.set_drop_target(false);
    let item = |kind, text: &str, missing| ShelfItem {
        kind,
        title: title(text),
        missing,
        ..ShelfItem::default()
    };
    shelf.set_mixed(full);
    shelf.set_paste_keys("⌘V".into());
    let page = |text: &str, letter: &str, tone| ShelfItem {
        letter: letter.into(),
        tone: slint::Color::from_argb_encoded(tone),
        ..item(ItemKind::Link, text, false)
    };
    let items = [
        item(ItemKind::File, "Report for the third quarter.pdf", false),
        item(ItemKind::Folder, "Project", false),
        page("example.com", "E", 0xff8a_4b2a),
        page("Карта и маршрут до северного входа", "К", 0xffd3_3f31),
        item(ItemKind::Text, "Remember to buy milk", false),
        item(ItemKind::File, "Old.txt", true),
        item(ItemKind::File, "Averyveryverylongnamewithoutanyspaces.tar.gz", false),
    ];
    shelf.set_items(if full { ModelRc::from(items) } else { ModelRc::default() });

    let notes = panel.global::<Notes>();
    notes.set_enabled(on);
    let names = [title("Shopping"), title("Ideas for the trip"), title("Заметка")];
    notes.set_names(if full { ModelRc::from(names) } else { ModelRc::default() });
    notes.set_current(if full { 1 } else { -1 });
    notes.set_name(title("Ideas for the trip"));
    notes.set_text(title("Lake, then the old town.\n\nBook the train before Friday. "));
    fill_world(panel, content, language);
    fill_calculator(panel, content, long);
    fill_windows(panel, content, language);
}

/// Every place, and three of the user with a short, a long and no name.
fn window_places(language: &str) -> Vec<WindowPlace> {
    let third = 1.0 / 3.0;
    let ready = [
        (PlaceKind::LeftHalf, (0.0, 0.0, 0.5, 1.0)),
        (PlaceKind::RightHalf, (0.5, 0.0, 0.5, 1.0)),
        (PlaceKind::TopHalf, (0.0, 0.0, 1.0, 0.5)),
        (PlaceKind::BottomHalf, (0.0, 0.5, 1.0, 0.5)),
        (PlaceKind::Full, (0.0, 0.0, 1.0, 1.0)),
        (PlaceKind::Middle, (0.2, 0.2, 0.6, 0.6)),
        (PlaceKind::LeftThird, (0.0, 0.0, third, 1.0)),
        (PlaceKind::MiddleThird, (third, 0.0, third, 1.0)),
        (PlaceKind::RightThird, (2.0 * third, 0.0, third, 1.0)),
        (PlaceKind::LeftTwoThirds, (0.0, 0.0, 2.0 * third, 1.0)),
        (PlaceKind::MiddleTwoThirds, (third / 2.0, 0.0, 2.0 * third, 1.0)),
        (PlaceKind::RightTwoThirds, (third, 0.0, 2.0 * third, 1.0)),
        (PlaceKind::TopLeft, (0.0, 0.0, 0.5, 0.5)),
        (PlaceKind::TopRight, (0.5, 0.0, 0.5, 0.5)),
        (PlaceKind::BottomLeft, (0.0, 0.5, 0.5, 0.5)),
        (PlaceKind::BottomRight, (0.5, 0.5, 0.5, 0.5)),
    ];
    let place = |(kind, (x, y, width, height))| WindowPlace {
        kind,
        x,
        y,
        width,
        height,
        ..WindowPlace::default()
    };
    let long = if language == "ru" {
        "Переписка рядом с браузером"
    } else {
        "Mail beside the browser"
    };
    let own = ["", "Video", long].map(|name| WindowPlace {
        name: name.into(),
        wide: 1920,
        wide_in_points: true,
        high: 1080,
        high_in_points: name.is_empty(),
        corner: 8,
        ..place((PlaceKind::Own, (0.4, 0.3, 0.6, 0.7)))
    });
    ready.map(place).into_iter().chain(own).collect()
}

/// Full: a window with a long title. Sparse: nothing in front, and the permission is missing.
fn fill_windows(panel: &Panel, content: Content, language: &str) {
    let page = panel.global::<Windows>();
    let full = content == Content::Full;
    page.set_enabled(content != Content::Empty);
    page.set_allowed(full);
    page.set_found(full);
    page.set_icon(Image::from_rgba8(icon([255, 214, 90])));
    page.set_app("An application with a long name".into());
    page.set_title("Report for the third quarter, the version after the meeting.pages".into());
    page.set_note(if language == "ru" { WindowNote::FullScreen } else { WindowNote::Nothing });
    page.set_other_display(true);
    page.set_can_go_back(true);
    page.set_places(window_places(language).as_slice().into());
    page.set_current(1);
}

/// All places with their keys, and the form below the last one.
fn fill_layouts(settings: &Settings, language: &str) {
    let page = settings.global::<LayoutOptions>();
    page.set_available(true);
    page.set_allowed(false);
    let mut places = window_places(language);
    let more = [PlaceKind::NextDisplay, PlaceKind::Before];
    let more = more.map(|kind| WindowPlace { kind, ..WindowPlace::default() });
    places.splice(16..16, more);
    let line = |(index, place)| PlaceLine {
        place,
        keys: if index % 3 == 2 { "".into() } else { "⌃⌥⇧⌘F12".into() },
        taken: index == 1,
    };
    let lines: Vec<_> = places.into_iter().enumerate().map(line).collect();
    page.set_count(14);
    page.set_modifiers("⌃⌥".into());
    page.set_lines(lines.as_slice().into());
    page.set_gap(12);
    page.set_edges(true);
    page.set_has_strip(true);
}

/// Full: the map with a zone under the pointer, or in Russian a search with every kind of line.
/// Sparse: a place that is not in the list, and nothing else.
fn fill_world(panel: &Panel, content: Content, language: &str) {
    let world = panel.global::<World>();
    let full = content == Content::Full;
    let name = |text: &str| if language == "xx" { text.repeat(3).into() } else { text.into() };
    world.set_enabled(content != Content::Empty);
    let side = |city: &str, country: &str, code: &str, time: &str, day, (x, y): (f32, f32)| {
        let placed = x > 0.0;
        let (hour, minute) = time.split_once(':').unwrap();
        let minute = hour.parse::<i32>().unwrap() * 60 + minute.parse::<i32>().unwrap();
        WorldSide {
            name: name(city),
            country: name(country),
            code: code.into(),
            time: time.into(),
            minute,
            day,
            month: 12,
            weekday: day % 7,
            placed,
            x,
            y,
        }
    };
    let (bangkok, chatham) = (Map::share(100.5, 13.7), Map::share(-176.5, -44.0));
    world.set_own(if full {
        side("Бангкок", "Таиланд", "+66", "23:59", 28, bangkok)
    } else {
        side("Tucuman", "", "", "00:00", 28, (-1.0, -1.0))
    });
    world.set_other(side("Острова Чатем", "Новая Зеландия", "+64", "05:44", 29, chatham));
    world.set_at_home(!full);
    world.set_at_now(!full);
    world.set_ahead(if full { "+5:45".into() } else { "".into() });
    let favourite =
        |city: &str, chosen| WorldFavourite { name: name(city), time: "12:34".into(), chosen };
    let cities = ["Лиссабон", "Нью-Йорк", "Токио", "São Paulo", "Петропавловск-Камчатский"];
    let favourites = cities.map(|city| favourite(city, city == "Токио"));
    world.set_favourites(if full { ModelRc::from(favourites) } else { ModelRc::default() });
    let hit = |kind, code: &str, name: &str, more: &str| WorldHit {
        kind,
        code: code.into(),
        name: name.into(),
        more: more.into(),
        time: if kind == CodeKind::Country { "12:34".into() } else { "".into() },
    };
    let hits = [
        hit(CodeKind::Country, "+351", "Португалия", "Лиссабон, Порту, Фуншал"),
        hit(CodeKind::Country, "+44 1481", "Объединённые Арабские Эмираты", "Абу-Даби, Дубай"),
        hit(CodeKind::Shared, "", "", ""),
        hit(CodeKind::Satellite, "", "", ""),
        hit(CodeKind::Country, "+1", "Портленд", "США"),
        hit(CodeKind::Country, "+509", "Порт-о-Пренс", "Гаити"),
    ];
    world.set_hits(if full { ModelRc::from(hits) } else { ModelRc::default() });
    // Something was found, nothing was found, or the map is there.
    let searching = if full { language.is_empty() } else { language == "ru" };
    world.set_query(if searching { "порт".into() } else { "".into() });
    world.set_lights(full);
    world.set_lit_offset("+9".into());
    world.set_lit_middle(0.875);
    world.set_lit_cities(name("Токио, Сеул, Якутск"));
    world.set_lit_time("3:40".into());
    world.set_lit_ahead("+2".into());
    // The real map takes too long for every size, and only a picture shows it.
    let real = std::env::var_os("NIMB_SNAPSHOT_DIR").is_some();
    let weak = panel.as_weak();
    world.on_sized(move |width, height| {
        let Some(panel) = weak.upgrade().filter(|_| real && width > 1.0 && height > 1.0) else {
            return;
        };
        let map = Map::new(width, height, (width / 150.0).clamp(3.2, 6.5));
        let picture = |radius, wanted: &dyn Fn(&str) -> bool| {
            let mask = map.draw(SCALE, radius, wanted);
            let size = (mask.width as u32, mask.height as u32);
            let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(size.0, size.1);
            for (pixel, point) in pixels.make_mut_slice().iter_mut().zip(&mask.points) {
                *pixel = Rgba8Pixel::new(*point, *point, *point, *point);
            }
            Image::from_rgba8_premultiplied(pixels)
        };
        let radius = 1.4 * map.step / 4.05;
        let world = panel.global::<World>();
        world.set_dots(picture(radius, &|_| true));
        let same = ["Asia/Tokyo", "Asia/Seoul", "Asia/Yakutsk", "Asia/Chita", "Asia/Jayapura"];
        world.set_lit(picture(radius * 1.15, &|zone| same.contains(&zone)));
    });
}

/// Full: money with everything beside it. Sparse: the first use without a connection.
fn fill_calculator(panel: &Panel, content: Content, long: bool) {
    let page = panel.global::<Calculator>();
    page.set_enabled(content != Content::Empty);
    let full = content == Content::Full;
    page.set_text("100 тысяч бат в долларах".into());
    let result = if long { "123 456 789 012 345 678,123456 CN¥" } else { "2 947,11 $" };
    page.set_result(if full { result.into() } else { "".into() });
    page.set_waiting(!full);
    page.set_copied(full);
    page.set_rate(if full { "1 ฿ = 0,0295 $".into() } else { "".into() });
    page.set_month(9);
    page.set_day(28);
    page.set_old(long);
    let other = |name: &str, amount: &str| Exchange {
        name: if long { name.repeat(3).into() } else { name.into() },
        amount: if long { amount.repeat(4).into() } else { amount.into() },
    };
    let others = [
        other("Евро", "2 753,86 €"),
        other("Рубль", "242 176,61 ₽"),
        other("Юань", "19 717,16 ¥"),
        other("Фунт", "2 331,40 £"),
        other("Лира", "121 210,00 ₺"),
    ];
    page.set_others(if full { ModelRc::from(others) } else { ModelRc::default() });
    let sum = |text: &str, result: &str| PastSum {
        text: if long { text.repeat(5).into() } else { text.into() },
        result: result.into(),
    };
    let history = [
        sum("15% от 4200", "630"),
        sum("5 миль", "8,05 км"),
        sum("48 × 12", "576"),
        sum("6 футов 2 дюйма в см", "187,96 см"),
    ];
    page.set_history(if full { ModelRc::from(history) } else { ModelRc::default() });
    // The last kind is on the last row of the chips.
    page.set_kind(if long { 13 } else { 0 });
    page.set_left("100 000".into());
    page.set_right(if full { "2 947,11".into() } else { "".into() });
    let unit = |name: &str| if long { name.repeat(3).into() } else { name.into() };
    page.set_left_unit(unit("THB, бат"));
    page.set_right_unit(unit("USD, доллар"));
    page.set_left_sign("THB".into());
    page.set_right_sign("USD".into());
}

// The interface platform belongs to a thread, and every test has its own, so these run in parallel.

#[test]
fn nothing_overflows_in_english() {
    check(|folder, problems| check_panel(&[""], GaugeKind::Divisions, folder, problems));
}

#[test]
fn nothing_overflows_in_russian() {
    check(|folder, problems| check_panel(&["ru"], GaugeKind::Divisions, folder, problems));
}

#[test]
fn nothing_overflows_with_long_texts() {
    check(|folder, problems| check_panel(&["xx"], GaugeKind::Divisions, folder, problems));
}

#[test]
fn nothing_overflows_in_western_europe() {
    let languages = ["de", "es", "fr", "it", "pt-BR"];
    check(|folder, problems| check_panel(&languages, GaugeKind::Divisions, folder, problems));
}

#[test]
fn nothing_overflows_further_east() {
    let languages = ["pl", "tr", "uk", "th", "zh-Hans", "ja", "ko"];
    check(|folder, problems| check_panel(&languages, GaugeKind::Divisions, folder, problems));
}

#[test]
fn nothing_overflows_with_lines() {
    check(|folder, problems| check_panel(&LANGUAGES, GaugeKind::Line, folder, problems));
}

#[test]
fn nothing_overflows_with_rings() {
    check(|folder, problems| check_panel(&LANGUAGES, GaugeKind::Rings, folder, problems));
}

/// Two limits of the whole plan, one of them about to run out, and one of a single model.
#[test]
fn three_limits_fit_on_a_card() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    panel.set_open(true);
    panel.set_columns(1);
    panel.set_page(PageKind::Limits);
    panel.show().unwrap();
    let week = LimitWindow {
        used: 0.71,
        length: 10080,
        reset: 4560,
        even: 0.55,
        runs_out: 2220,
        current: true,
        ..LimitWindow::default()
    };
    let session = LimitWindow {
        used: 0.17,
        length: 300,
        reset: 143,
        even: 0.52,
        runs_out: -1,
        ..week.clone()
    };
    let model = LimitWindow { scope: "Fable".into(), used: 0.2, runs_out: -1, ..week.clone() };
    let limits = panel.global::<Limits>();
    limits.set_enabled(true);
    let card = |kind| ServiceCard {
        kind,
        age: 1200,
        plan: "Max 5x".into(),
        windows: ModelRc::from([session.clone(), week.clone(), model.clone()]),
        ..ServiceCard::default()
    };
    limits.set_cards(ModelRc::from([
        card(ServiceKind::Claude),
        card(ServiceKind::ChatGpt),
        card(ServiceKind::Gemini),
    ]));
    let gauges = [GaugeKind::Divisions, GaugeKind::Line, GaugeKind::Rings];
    for (language, gauge) in LANGUAGES.into_iter().flat_map(|l| gauges.map(|g| (l, g))) {
        slint::select_bundled_translation(language).unwrap();
        limits.set_gauge(gauge);
        resize(&window, 640.0, 1.0);
        nimb_ui::settle(panel.window());
        resize(&window, 640.0, panel.get_content_height());
        let (width, height, pixels) = draw(&window);
        if let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") {
            save(
                &window,
                &Path::new(&folder).join(format!("three-limits-{gauge:?}-{language}.bmp")),
            );
        }
        // A margin of 14 is above the tabs. A text that is cut would leave its colour above it.
        let line = height - ((panel.get_tabs_height() + 14.0 + 2.0) * SCALE) as usize;
        let row = &pixels[line * width..][(28.0 * SCALE) as usize..(612.0 * SCALE) as usize];
        assert!(row.iter().all(|p| *p == row[0]), "{language}, {gauge:?}: the last limit is cut");
    }
}

/// The page is longer than the panel, so the matrix sees only its beginning.
#[test]
fn the_whole_usage_fits() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    // One flat colour behind everything, so anything on the margin is easy to see.
    panel.global::<Theme>().set_kind(ThemeKind::Ink);
    panel.global::<Theme>().set_pace(0.0);
    panel.set_open(true);
    panel.show().unwrap();
    let mut problems = Vec::new();
    for language in LANGUAGES {
        slint::select_bundled_translation(language).unwrap();
        for (width, columns) in [(341.0, 1), (480.0, 1), (640.0, 1), (1000.0, 3)] {
            for content in [Content::Full, Content::Sparse] {
                fill_limits(&panel, Content::Full, language);
                fill_usage(&panel, content, language);
                // The limits are the same in both cases, so each shows them in its own way.
                let rings = content == Content::Sparse;
                let gauge = if rings { GaugeKind::Rings } else { GaugeKind::Divisions };
                panel.global::<Limits>().set_gauge(gauge);
                let case = format!("usage-{width}-{content:?}-{language}");
                let page = (PageKind::Limits, page_end(width, columns, PageKind::Limits));
                scroll_through(&panel, &window, (width, columns), page, &[], &case, &mut problems);
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn the_whole_system_page_fits() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_kind(ThemeKind::Ink);
    panel.global::<Theme>().set_pace(0.0);
    panel.set_open(true);
    panel.show().unwrap();
    let mut problems = Vec::new();
    for language in LANGUAGES {
        slint::select_bundled_translation(language).unwrap();
        for (width, columns) in [(341.0, 1), (480.0, 1), (560.0, 1), (640.0, 2), (1000.0, 3)] {
            for (content, cores) in [
                (Content::Full, 2),
                (Content::Full, 8),
                (Content::Full, 32),
                (Content::Full, 192),
                (Content::Sparse, 2),
            ] {
                fill(&panel, content, language);
                fill_system(&panel, content, cores);
                // Columns are 28 apart, and nothing may reach into that room.
                let end = page_end(width, columns, PageKind::System);
                let inner = end - 13.0 - 16.0;
                let parts = match end - 16.0 {
                    wide if wide >= 840.0 => 3,
                    wide if wide >= 500.0 => 2,
                    _ => 1,
                };
                let part = (inner - 28.0 * (parts - 1) as f32) / parts as f32;
                let gaps: Vec<_> =
                    (1..parts).map(|i| 16.0 + (part + 28.0) * i as f32 - 14.0).collect();
                let case = format!("system-{width}-{content:?}-{cores}-{language}");
                let page = (PageKind::System, end);
                // The row with the button for relief goes over all columns.
                for (gaps, calms) in [(&gaps[..], false), (&[], true)] {
                    if calms && cores != 2 {
                        continue;
                    }
                    panel.global::<System>().set_calms(calms);
                    scroll_through(
                        &panel,
                        &window,
                        (width, columns),
                        page,
                        gaps,
                        &format!("{case}-{calms}"),
                        &mut problems,
                    );
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn the_speed_test_fits_in_every_state() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_kind(ThemeKind::Ink);
    panel.global::<Theme>().set_pace(0.0);
    panel.set_open(true);
    panel.show().unwrap();
    let states = [
        SpeedState::Ready,
        SpeedState::Asking,
        SpeedState::Running,
        SpeedState::Done,
        SpeedState::Stopped,
        SpeedState::Changed,
        SpeedState::Silent,
        SpeedState::Offline,
    ];
    let mut problems = Vec::new();
    for language in ["", "ru", "xx", "de", "fr"] {
        slint::select_bundled_translation(language).unwrap();
        fill_system(&panel, Content::Full, 8);
        for (width, columns) in [(341.0, 1), (560.0, 1), (1000.0, 3)] {
            let cases = states.map(|state| (state, false)).into_iter();
            for (state, listing) in cases.chain([(SpeedState::Ready, true)]) {
                fill_speed(&panel, state, !language.is_empty());
                let page = (PageKind::Speed, page_end(width, columns, PageKind::Speed));
                panel.global::<Speed>().set_listing(listing);
                let name = if listing { "Past".into() } else { format!("{state:?}") };
                let case = format!("test-{width}-{name}-{language}");
                scroll_through(&panel, &window, (width, columns), page, &[], &case, &mut problems);
                let needed = panel.get_content_min_width();
                if needed > width {
                    problems.push(format!("{case}: content needs {needed} of {width}"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn small_numbers_keep_a_decimal() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let system = panel.global::<System>();
    slint::select_bundled_translation("").unwrap();
    for (gigabytes, text) in
        [(5.64, "5.6 GB"), (8.0, "8 GB"), (42.4, "42 GB"), (999.4, "999 GB"), (3996.0, "4 TB")]
    {
        assert_eq!(system.invoke_size(gigabytes), text);
    }
    for (bytes, text) in [
        (-1.0, "–"),
        (300.0, "0 KB/s"),
        (86_000.0, "86 KB/s"),
        (999_600.0, "1 MB/s"),
        (1_240_000.0, "1.2 MB/s"),
        (118_000_000.0, "118 MB/s"),
        (1_200_000_000.0, "1.2 GB/s"),
    ] {
        assert_eq!(system.invoke_rate(bytes), text);
    }
}

/// Where a page ends. In three columns the buttons are to the right, and the limits have two.
fn page_end(width: f32, columns: i32, page: PageKind) -> f32 {
    let buttons = if page == PageKind::Limits { 64.0 } else { 32.0 };
    width - 16.0 - if columns == 3 { buttons + 28.0 } else { 0.0 }
}

/// Goes down to the end of a page and looks at places that have to stay empty: the margin
/// between the content and the thumb, and `gaps`.
fn scroll_through(
    panel: &Panel,
    window: &Rc<MinimalSoftwareWindow>,
    (width, columns): (f32, i32),
    (page, end): (PageKind, f32),
    gaps: &[f32],
    case: &str,
    problems: &mut Vec<String>,
) {
    panel.set_page(PageKind::Home);
    panel.set_columns(columns);
    panel.set_compact(width < 400.0);
    resize(window, width, 1.0);
    nimb_ui::settle(panel.window());
    // A new page begins at its top.
    panel.set_page(page);
    nimb_ui::settle(panel.window());
    resize(window, width, panel.get_content_height());
    // Under the row with the readings, which three columns do not have.
    let top = if columns == 3 { 16.0 } else { 64.0 };
    let mut last = Vec::new();
    for step in 0..12 {
        let (stride, _, pixels) = draw(window);
        let case = format!("{case}-{step}");
        if let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") {
            save(window, &Path::new(&folder).join(format!("{case}.bmp")));
        }
        // The content ends 13 before the edge of the page, and the thumb is 2 wide.
        for x in gaps.iter().copied().chain([end - 6.0]) {
            let column = (x * SCALE) as usize;
            let rows = ((top + 2.0) * SCALE) as usize..((top + 220.0) * SCALE) as usize;
            let mut colours: Vec<_> = rows.map(|y| pixels[y * stride + column]).collect();
            colours.sort_by_key(|p| (p.r, p.g, p.b));
            colours.dedup();
            if colours.len() > 1 {
                problems.push(format!("{case}: {} colours at {x}", colours.len()));
            }
        }
        if pixels == last {
            break;
        }
        assert!(step < 11, "{case}: the page has no end");
        last = pixels;
        let position = slint::LogicalPosition::new(width / 2.0, top + 100.0);
        let wheel = |delta_y| WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y };
        panel.window().dispatch_event_with_result(wheel(-180.0)).unwrap();
    }
}

#[test]
fn nothing_overflows_in_the_settings() {
    check(check_settings);
}

/// The longest form of every page about the program itself.
fn fill_program(settings: &Settings) {
    let page = settings.global::<ProgramOptions>();
    page.set_follows_appearance(true);
    page.set_follow_system(true);
    page.set_themes([true, true, false, false].as_slice().into());
    let accents = [0xff_ff9447_u32, 0xff_5b9dff, 0xff_4cc38a, 0xff_d678e8, 0xff_f2c744];
    let accents = accents.map(slint::Color::from_argb_encoded);
    page.set_accents(accents.as_slice().into());
    page.set_has_files(true);
    page.set_file_note(FileNote::NotLoaded);
    page.set_sees_full_screen(true);
    page.set_has_lid(true);
    page.set_lid_allowed(true);
    let line = |what| HappeningLine { what, shown: what != Happening::Music };
    let lines = [
        Happening::Levels,
        Happening::Charger,
        Happening::Timer,
        Happening::Work,
        Happening::Messages,
        Happening::Music,
        Happening::Awake,
    ];
    page.set_lines(ModelRc::from(lines.map(line)));
    let notices = settings.global::<NoticeOptions>();
    notices.set_sees_focus(true);
    notices.set_gets_languages(true);
    notices.set_focus(true);
    notices.set_focus_stay(600);
    notices.set_battery(true);
    notices.set_battery_full(true);
    notices.set_ai_after(600);
    notices.set_sees_full_screen(true);
    notices.set_quiet_focus(true);
    notices.set_quiet_hours(true);
    notices.set_quiet_from("23:00".into());
    notices.set_quiet_to("08:00".into());
    fill_messages(settings);
    let pauses = settings.global::<Pauses>();
    pauses.set_notices(pause());
    pauses.set_clipboard(pause());
}

/// The longest line there is.
fn pause() -> PauseState {
    PauseState {
        on: true,
        scheduled: false,
        choice: 4,
        left: 1439,
        length: 1440,
        until: "18:30".into(),
    }
}

/// With a sound of its own, and with every kind of application.
fn fill_messages(settings: &Settings) {
    let page = settings.global::<MessageOptions>();
    page.set_available(true);
    page.set_allowed(false);
    page.set_sound(1);
    let tunes = [
        "Basso",
        "Blow",
        "Bottle",
        "Frog",
        "Funk",
        "Glass",
        "Hero",
        "Morse",
        "Ping",
        "Pop",
        "Purr",
        "Sosumi",
        "Submarine",
        "Tink",
    ];
    page.set_tunes(ModelRc::from(tunes.map(Into::into)));
    page.set_tune("Submarine".into());
    let app = AppMessages {
        name: "Chat".into(),
        picture: slint::Image::from_rgba8(icon([111, 182, 255])),
        words: -1,
        stay: -1,
        ..AppMessages::default()
    };
    let long = AppMessages {
        name: "An application with a very long name, version 2026".into(),
        picture: slint::Image::default(),
        words: 0,
        stay: 120,
        tuned: true,
        file: "A sound from a file with a long name".into(),
        ..app.clone()
    };
    let list = AppMessages { name: "Mail".into(), show: 1, ..app.clone() };
    let nothing = AppMessages { name: "Shop".into(), show: 2, ..app.clone() };
    page.set_apps(ModelRc::from([long.clone(), app, list, nothing]));
    page.set_app(long);
}

fn icon(colour: [u8; 3]) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let mut icon = slint::SharedPixelBuffer::new(64, 64);
    let [r, g, b] = colour;
    icon.make_mut_slice().fill(slint::Rgba8Pixel { r, g, b, a: 255 });
    icon
}

fn check(matrix: impl FnOnce(Option<&Path>, &mut Vec<String>)) {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR").map(PathBuf::from);
    let mut problems = Vec::new();
    matrix(folder.as_deref(), &mut problems);
    assert!(problems.is_empty(), "{problems:#?}");
}

fn check_panel(
    languages: &[&str],
    gauge: GaugeKind,
    folder: Option<&Path>,
    problems: &mut Vec<String>,
) {
    // The long texts stand for all languages. Of the others a few sizes are enough.
    let thorough = languages.iter().all(|language| LANGUAGES.contains(language));
    let widths = if thorough {
        &[341.0, 512.0, 720.0, 1024.0, 1280.0, 1470.0, 1920.0, 3440.0][..]
    } else {
        &[341.0, 720.0, 1470.0]
    };
    let mut slots: Vec<Placement> = Vec::new();
    for style in ShellStyle::ALL {
        for &width in widths {
            let display = Display { width, height: 900.0, cutout: None, top_inset: 24.0 };
            let slot = place(style, display, 0.0);
            if !slots.iter().any(|s| s.open.width == slot.open.width && s.columns == slot.columns) {
                slots.push(slot);
            }
        }
    }
    assert!(slots.len() >= if thorough { 6 } else { 3 }, "the matrix lost its variety: {slots:?}");

    // One panel goes through all cases, as it does when settings or the display change.
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    panel.set_open(true);
    panel.show().unwrap();
    panel.global::<Limits>().set_gauge(gauge);
    // On the other pages a gauge has the same size whatever its kind.
    let (shown, contents) = if !thorough {
        (&PAGES[..], &[Content::Full][..])
    } else if gauge == GaugeKind::Divisions {
        (&PAGES[..], &[Content::Full, Content::Sparse, Content::Empty][..])
    } else {
        (&PAGES[..4], &[Content::Full, Content::Sparse][..])
    };
    let cases = languages.iter().flat_map(|l| contents.iter().map(move |c| (*l, *c)));
    for (language, content) in cases {
        slint::select_bundled_translation(language).unwrap();
        fill(&panel, content, language);
        fill_pages(&panel, content, language);
        // Without modules there are no other pages to go to.
        let pages = if content == Content::Empty { &PAGES[..1] } else { shown };
        for (slot, (page, name)) in slots.iter().flat_map(|s| pages.iter().map(move |p| (s, p))) {
            let width = slot.open.width as f32;
            let case = format!("{name}-{gauge:?}-{width}x{}-{content:?}-{language}", slot.columns);
            panel.set_page(*page);
            panel.set_columns(slot.columns.into());
            panel.set_compact(slot.compact);
            resize(&window, width, 1.0);
            nimb_ui::settle(panel.window());
            let height = panel.get_content_height();
            resize(&window, width, height);
            draw(&window);

            let needed = panel.get_content_min_width();
            if needed > width {
                problems.push(format!("{case}: content needs {needed} of {width}"));
            }
            let drawn = panel.get_content_height();
            if (drawn - height).abs() > 0.5 {
                problems.push(format!("{case}: height was {height} before drawing, then {drawn}"));
            }
            let Some(folder) = folder else { continue };
            let themes = if content == Content::Full { &THEMES[..] } else { &THEMES[..1] };
            for (kind, theme) in themes {
                panel.global::<Theme>().set_kind(*kind);
                save(&window, &folder.join(format!("{case}-{theme}.bmp")));
            }
        }
    }
}

#[test]
fn the_button_for_relief_says_what_it_does() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    panel.set_open(true);
    panel.show().unwrap();
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR");
    let mut problems = Vec::new();
    let texts =
        [CalmText::Nothing, CalmText::Heaviest, CalmText::Held, CalmText::Quiet, CalmText::Memory];
    for language in LANGUAGES {
        slint::select_bundled_translation(language).unwrap();
        fill(&panel, Content::Full, language);
        fill_system(&panel, Content::Full, 8);
        panel.set_page(PageKind::System);
        for ((width, columns), text) in
            [(341.0, 1), (640.0, 2)].into_iter().flat_map(|size| texts.map(|text| (size, text)))
        {
            show_relief(&panel, text);
            panel.set_columns(columns);
            resize(&window, width, 1.0);
            nimb_ui::settle(panel.window());
            resize(&window, width, panel.get_content_height());
            draw(&window);
            let case = format!("relief-{width}-{text:?}-{language}");
            let needed = panel.get_content_min_width();
            if needed > width {
                problems.push(format!("{case}: content needs {needed} of {width}"));
            }
            if let Some(folder) = &folder {
                save(&window, &Path::new(folder).join(format!("{case}.bmp")));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The settings with something on every page.
fn full_settings() -> Settings {
    let settings = Settings::new().unwrap();
    settings.show().unwrap();
    let options = settings.global::<Options>();
    options.set_version("0.1.0".into());
    // As long as the news of a large version.
    let lines: Vec<_> = (0..3)
        .map(|index| {
            [
                "Short",
                "Music, volume and brightness, also in the island instead of the display of macOS",
            ][index % 2]
                .into()
        })
        .collect();
    let blocks = [NewsKind::Added, NewsKind::Removed, NewsKind::Fixed]
        .map(|kind| NewsBlock { kind, lines: lines.as_slice().into() });
    let part = NewsPart { version: "0.1.0".into(), blocks: blocks.as_slice().into() };
    options.set_news([part].as_slice().into());
    options.set_music_unavailable(true);
    // The longest form of the pages: the history is on, but not allowed.
    options.set_clipboard(true);
    options.set_clipboard_allowed(false);
    options.set_keys_available(true);
    options.set_keys_allowed(false);
    settings.set_title_bar(28.0);
    options.set_history_length(500);
    // The island page has one more line when another style is on.
    options.set_style(StyleKind::Hidden);
    options.set_island_movable(true);
    options.set_island_spot(3);
    options.set_tray_available(true);
    options.set_login_available(true);
    options.set_login_blocked(true);
    // Never together, but each has to fit.
    let updates = settings.global::<Updates>();
    updates.set_replaceable(true);
    updates.set_state(UpdateState::Available);
    updates.set_version("10.20.30".into());
    updates.set_command("npm install --global nimbtray@latest".into());
    let awake = settings.global::<AwakeOptions>();
    awake.set_battery(true);
    awake.set_has_lid(true);
    awake.set_lid_blocked(true);
    awake.set_follows_displays(true);
    awake.set_follows_apps(true);
    let apps = ["Mail", "A video editor with a long name, version 2026"];
    awake.set_apps(ModelRc::from(apps.map(Into::into)));
    let shortcuts = settings.global::<Shortcuts>();
    shortcuts.set_available(true);
    shortcuts.set_microphone_available(true);
    let taken = ShortcutKeys { keys: "⌃⌥⇧⌘F12".into(), taken: true };
    shortcuts.set_panel(taken.clone());
    shortcuts.set_microphone(taken);
    let page = settings.global::<PanelOptions>();
    page.set_follows_pointer(true);
    page.set_display(3);
    let displays = [
        ("Built-in Retina Display", "2560 × 1664", true),
        ("LG UltraFine Display Ergo 32UN880 of the desk", "3840 × 2160", true),
        ("DISPLAY3", "1920 × 1080", false),
    ];
    let displays =
        displays.map(|(name, size, on)| DisplayLine { name: name.into(), size: size.into(), on });
    page.set_displays(ModelRc::from(displays));
    page.set_open_after(25);
    let parts = [
        HomePart::Readings,
        HomePart::Music,
        HomePart::Levels,
        HomePart::Quick,
        HomePart::Awake,
        HomePart::Timer,
        HomePart::Limits,
    ];
    let line = |part| HomeLine { part, shown: part != HomePart::Music };
    page.set_lines(ModelRc::from(parts.map(line)));
    let pages = settings.global::<Pages>();
    let tab = |page: PageKind| OrderLine {
        icon: pages.invoke_icon(page),
        title: pages.invoke_name(page),
        checked: page != PageKind::Shelf,
        fixed: page == PageKind::Home,
        ..OrderLine::default()
    };
    page.set_tabs(ModelRc::from(&*pages.get_order().iter().map(tab).collect::<Vec<_>>()));
    fill_wheel(&settings);
    fill_work(&settings);
    fill_computer(&settings);
    fill_mixer_options(&settings);
    fill_quick(&settings);
    settings.global::<CleaningOptions>().set_available(true);
    fill_presenting(&settings);
    fill_program(&settings);
    fill_calendar_options(&settings);
    fill_log_options(&settings);
    fill_calculator_options(&settings);
    fill_search(&settings);
    fill_translation(&settings);
    fill_layouts(&settings, "");
    nimb_ui::connect_search(&options);
    settings
}

fn check_settings(folder: Option<&Path>, problems: &mut Vec<String>) {
    let settings = full_settings();
    let window = WINDOW.take().unwrap();
    let (width, height) = (760.0, 660.0);
    let others = Language::ALL.map(Language::code).into_iter();
    let others = others.filter(|language| !LANGUAGES.contains(language));
    for language in LANGUAGES.into_iter().chain(others) {
        slint::select_bundled_translation(language).unwrap();
        fill_bar(&settings);
        let parts = [("notices-own", MessagesPart::Own), ("notices-app", MessagesPart::App)];
        let parts = parts.map(|(name, part)| (name, SettingsPage::Notices, part));
        let pages = SETTINGS_PAGES.map(|(name, page)| (name, page, MessagesPart::All));
        for (name, page, part) in pages.into_iter().chain(parts) {
            settings.set_page(page);
            // The page before goes first, and it begins with everything.
            nimb_ui::settle(settings.window());
            slint::platform::update_timers_and_animations();
            settings.global::<MessageOptions>().set_part(part);
            resize(&window, width, height);
            nimb_ui::settle(settings.window());
            draw(&window);
            let case = format!("settings-{name}-{language}");
            let needed = settings.get_content_min_width();
            if needed > width {
                problems.push(format!("{case}: needs {needed} of {width}"));
            }
            let list = settings.get_list_min_height();
            // Of the window on a large display, without the title bar that macOS puts above it.
            // On a smaller one the list scrolls.
            if list > 898.0 {
                problems.push(format!("{case}: the list needs {list} of 898"));
            }
            let page_height = settings.get_page_min_height();
            // A long page scrolls a little. What is on the wheel has no fixed length.
            // The notifications are the longest one, with every application and the quiet hours.
            // The made-up long words take more lines, most of all in the wider font of Windows.
            let limit = match page {
                SettingsPage::Notices => 2.6,
                // All twenty buttons, and most of them are on no computer at once.
                SettingsPage::Quick => 2.1,
                // The keys, the mouse and the pointer, each with a look of its own.
                SettingsPage::Presenting => 2.0,
                SettingsPage::Capsule if language == "xx" => 1.9,
                SettingsPage::Capsule => 1.8,
                // With three displays, seven parts of Home and eleven tabs.
                SettingsPage::Panel => 2.2,
                // With three disks, both lists of programs and the speed test.
                SettingsPage::System => 2.7,
                // In a pause, without the permission, and with two excluded programs.
                SettingsPage::Clipboard => 1.65,
                // Every choice about programs, and below it those that were changed.
                SettingsPage::Sound => 1.6,
                // Eighteen places and those of the user, each with its keys.
                SettingsPage::Windows => 2.7,
                // Every reading, every limit of them, and the nine rows of the menu.
                SettingsPage::Bar => 2.1,
                // Three blocks, and a version may have many lines.
                SettingsPage::About => 1.6,
                // The keys, every group and the pages in the browser.
                SettingsPage::Search => 1.5,
                // With folders of their own for pictures and videos.
                SettingsPage::Looking => 2.4,
                _ if language == "xx" => 1.35,
                _ => 1.25,
            };
            let limit = height * limit;
            if page_height > limit && page != SettingsPage::Wheel {
                problems.push(format!("{case}: the page needs {page_height} of {height}"));
            }
            let Some(folder) = folder else { continue };
            for (kind, theme) in THEMES {
                settings.global::<Theme>().set_kind(kind);
                save(&window, &folder.join(format!("{case}-{theme}.bmp")));
            }
            // The rest of a long page.
            for step in 1..(page_height / (height - 60.0)).ceil() as usize {
                let position = slint::LogicalPosition::new(width - 100.0, height / 2.0);
                let (delta_x, delta_y) = (0.0, 60.0 - height);
                let wheel = WindowEvent::PointerScrolled { position, delta_x, delta_y };
                settings.window().dispatch_event_with_result(wheel).unwrap();
                save(&window, &folder.join(format!("{case}-{}-{step}.bmp", THEMES[3].1)));
            }
        }
    }
}

/// The model for descriptions comes with a press, and it can go again.
#[test]
fn the_model_fits_in_every_state() {
    check(|folder, problems| {
        let settings = full_settings();
        let window = WINDOW.take().unwrap();
        settings.set_page(SettingsPage::Looking);
        let page = settings.global::<SearchOptions>();
        let (width, height) = (760.0, 660.0);
        for language in LANGUAGES {
            slint::select_bundled_translation(language).unwrap();
            for (name, here, state, size, seen) in [
                ("rests", false, LanguageState::Rests, 119, 0),
                ("comes", false, LanguageState::Loading, 119, 88),
                ("offline", false, LanguageState::CutOff, 119, 0),
                ("full", false, LanguageState::NoRoom, 211, 90),
                ("failed", false, LanguageState::NotLoaded, 119, 0),
                ("here", true, LanguageState::Rests, 151, 0),
            ] {
                page.set_model_here(here);
                let share = seen as f32 / size as f32;
                page.set_model(LanguageLine { state, size, seen, share, ..Default::default() });
                nimb_ui::settle(settings.window());
                slint::platform::update_timers_and_animations();
                resize(&window, width, height);
                nimb_ui::settle(settings.window());
                draw(&window);
                let case = format!("model-{name}-{language}");
                let needed = settings.get_content_min_width();
                if needed > width {
                    problems.push(format!("{case}: needs {needed} of {width}"));
                }
                let Some(folder) = folder else { continue };
                // Below the folders.
                let position = slint::LogicalPosition::new(width - 100.0, height / 2.0);
                let wheel =
                    WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: -600.0 };
                settings.window().dispatch_event_with_result(wheel).unwrap();
                save(&window, &folder.join(format!("{case}.bmp")));
            }
        }
    });
}

/// What a pointer lights up belongs to the thing below it. The rest of the window stays as it is.
#[test]
fn pointing_at_one_thing_changes_nothing_else() {
    point_at_the_settings(0);
}

#[test]
fn pointing_at_one_thing_changes_nothing_else_on_more_pages() {
    point_at_the_settings(1);
}

#[test]
fn pointing_at_one_thing_changes_nothing_else_on_other_pages() {
    point_at_the_settings(2);
}

/// Every third page. All of them in one test would take longer than everything else together.
fn point_at_the_settings(first: usize) {
    check(|_, problems| {
        let settings = full_settings();
        let window = WINDOW.take().unwrap();
        settings.global::<Theme>().set_pace(0.0);
        fill_bar(&settings);
        for (name, page) in SETTINGS_PAGES.into_iter().skip(first).step_by(3) {
            settings.set_page(page);
            nimb_ui::settle(settings.window());
            point_everywhere(name, &window, 1.0, (760.0, 660.0), problems);
        }
    });
}

#[test]
fn pointing_at_one_thing_changes_nothing_else_in_the_panel() {
    check(|_, problems| {
        let panel = Panel::new().unwrap();
        let window = WINDOW.take().unwrap();
        panel.global::<Theme>().set_pace(0.0);
        // The glass of the system lies below it.
        panel.global::<Theme>().set_fill_opacity(0.5);
        panel.set_open(true);
        panel.show().unwrap();
        fill(&panel, Content::Full, "");
        fill_pages(&panel, Content::Full, "");
        for (page, name) in PAGES {
            panel.set_page(page);
            resize(&window, 640.0, 1.0);
            nimb_ui::settle(panel.window());
            let height = panel.get_content_height();
            // Of 92 percent, where hardly anything begins at a whole pixel.
            point_everywhere(name, &window, 0.92, (640.0, height), problems);
        }
    });
}

/// Moves the pointer over the whole window. Only a small part of the picture may change, and nothing
/// may stay behind. Only the changed part is drawn anew, as on macOS.
fn point_everywhere(
    name: &str,
    window: &Rc<MinimalSoftwareWindow>,
    zoom: f32,
    (width, height): (f32, f32),
    problems: &mut Vec<String>,
) {
    // The highest thing that lights up as a whole, such as a card.
    const HIGHEST: usize = 130;
    let scale = WindowEvent::ScaleFactorChanged { scale_factor: SCALE * zoom };
    window.window().dispatch_event_with_result(scale).unwrap();
    window.window().set_size(LogicalSize::new(width, height));
    window.window().dispatch_event_with_result(WindowEvent::PointerExited).unwrap();
    let size = window.window().size();
    let (columns, rows) = (size.width as usize, size.height as usize);
    let mut pixels = vec![PremultipliedRgbaColor::default(); columns * rows];
    // Returns the lines that were drawn.
    let paint = |pixels: &mut Vec<PremultipliedRgbaColor>, kind| {
        let mut drawn = 0..0;
        nimb_ui::settle(window.window());
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| {
            renderer.set_repaint_buffer_type(kind);
            let mut region = renderer.render(pixels, columns);
            if region.bounding_box_size() == size {
                // Nothing from before is left. But where two changed parts overlap, Slint draws an
                // icon twice, and its soft edges are a little heavier until the next time.
                renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
                region = renderer.render(pixels, columns);
            }
            let (first, height) =
                (region.bounding_box_origin().y, region.bounding_box_size().height);
            let first = first.max(0) as usize;
            drawn = first..(first + height as usize).min(rows);
        });
        drawn
    };
    // A page finds its place with the first picture.
    for _ in 0..2 {
        window.request_redraw();
        paint(&mut pixels, RepaintBufferType::NewBuffer);
    }
    let rest = pixels.clone();
    let differs = |pixels: &[PremultipliedRgbaColor], row: usize| {
        let line = row * columns..(row + 1) * columns;
        let colour = |of: &PremultipliedRgbaColor| [of.red, of.green, of.blue, of.alpha];
        let mut both = pixels[line.clone()].iter().zip(&rest[line]);
        both.position(|(now, before)| colour(now) != colour(before))
    };
    let mut worst = (0, String::new());
    for (row, y) in (4..height as usize).step_by(14).enumerate() {
        // Each row begins beside the one before, which finds as much in half the time.
        for x in (4 + row % 2 * 24..width as usize).step_by(48) {
            let position = slint::LogicalPosition::new(x as f32, y as f32);
            let moved = WindowEvent::PointerMoved { position };
            window.window().dispatch_event_with_result(moved).unwrap();
            // Whatever is drawn stays within these lines, together with what goes back.
            let drawn = paint(&mut pixels, RepaintBufferType::ReusedBuffer);
            if drawn.len() <= worst.0.max(HIGHEST) {
                continue;
            }
            let first = drawn.clone().find(|row| differs(&pixels, *row).is_some());
            let last = drawn.rev().find(|row| differs(&pixels, *row).is_some());
            let changed = first.zip(last).map_or(0, |(first, last)| last + 1 - first);
            if changed > worst.0 {
                worst = (changed, format!("{name}: {changed} of {rows} lines change at {x}, {y}"));
            }
        }
    }
    window.window().dispatch_event_with_result(WindowEvent::PointerExited).unwrap();
    paint(&mut pixels, RepaintBufferType::ReusedBuffer);
    let traces = (0..rows).filter_map(|row| Some((differs(&pixels, row)?, row)));
    let traces: Vec<_> = traces.collect();
    if let Some(first) = traces.first() {
        let count = traces.len();
        problems.push(format!("{name}: {count} lines keep a trace of the pointer, from {first:?}"));
    }
    if worst.0 > HIGHEST {
        problems.push(worst.1);
    }
}

/// Every folder and disk that somebody may have, and a base that is still growing.
fn fill_search(settings: &Settings) {
    let page = settings.global::<SearchOptions>();
    page.set_alone_available(true);
    page.set_rival("ChatGPT".into());
    page.set_engines(ModelRc::from(["Google", "DuckDuckGo"].map(Into::into)));
    page.set_assistants(ModelRc::from(["Duck.ai", "ChatGPT", ""].map(Into::into)));
    page.set_has_remembered(true);
    let groups = [
        SearchGroup::Programs,
        SearchGroup::Own,
        SearchGroup::Videos,
        SearchGroup::Pictures,
        SearchGroup::Files,
        SearchGroup::Text,
    ];
    let line = |group| OrderLine {
        icon: page.invoke_group_icon(group),
        title: page.invoke_group_name(group),
        checked: group != SearchGroup::Own,
        count: 5,
        most: 9,
        ..OrderLine::default()
    };
    page.set_groups(ModelRc::from(groups.map(line)));
    page.set_files(true);
    page.set_disk_available(true);
    page.set_chooses_folders(true);
    let place = |name: &str, closed| SearchPlace { name: name.into(), closed };
    page.set_places(ModelRc::from([
        place("Desktop", true),
        place("Documents", true),
        place("Downloads", false),
        place("Pictures", false),
        place("A folder with a very long name of the user", false),
    ]));
    let disk = |name: &str, on| SearchDisk { name: name.into(), on };
    page.set_disks(ModelRc::from([disk("Archive", true), disk("USB", false)]));
    page.set_left_out(ModelRc::from(["Old work", "Chess"].map(Into::into)));
    page.set_sees_things(true);
    page.set_sees_text(true);
    page.set_sees_videos(true);
    page.set_only_some_videos(true);
    page.set_video_places(ModelRc::from(["Movies", "Downloads"].map(Into::into)));
    page.set_model_available(true);
    page.set_model(LanguageLine { size: 119, ..LanguageLine::default() });
    page.set_state(LookState::Looks);
    page.set_picture_count(12480);
    page.set_video_count(312);
    page.set_seen_pictures(4830);
    page.set_seen_videos(12);
    page.set_size(38);
}

/// Two languages that are here, and the others in every state.
fn fill_translation(settings: &Settings) {
    let page = settings.global::<TranslationOptions>();
    page.set_languages(ModelRc::from(["English", "Portuguese (Brazil)"].map(Into::into)));
    page.set_language(2);
    page.set_inserts_available(true);
    page.set_translators(ModelRc::from(["Google", "DeepL", "Yandex"].map(Into::into)));
    page.set_of_system(25);
    let line = |name: &str, size, state| LanguageLine {
        code: name.into(),
        name: name.into(),
        size,
        state,
        seen: 29,
        share: 0.63,
        ..LanguageLine::default()
    };
    page.set_here(ModelRc::from([
        line("Greek", 36, LanguageState::Rests),
        LanguageLine { old: true, ..line("Norwegian Bokmål", 65, LanguageState::Rests) },
    ]));
    page.set_here_size(101);
    page.set_away(ModelRc::from([
        line("Azerbaijani", 47, LanguageState::Rests),
        line("Bulgarian", 46, LanguageState::Loading),
        line("Chinese, Traditional", 106, LanguageState::Waiting),
        line("Croatian", 46, LanguageState::CutOff),
        line("Estonian", 118, LanguageState::NoRoom),
        line("Latvian", 37, LanguageState::NotLoaded),
        line("Serbian", 47, LanguageState::Rests),
    ]));
}

/// More currencies than most people have, and a search that has found some.
fn fill_calculator_options(settings: &Settings) {
    let page = settings.global::<CalculatorOptions>();
    let line = |code: &str, name: &str| CurrencyLine { code: code.into(), name: name.into() };
    page.set_currencies(ModelRc::from([
        line("USD", "US dollar"),
        line("EUR", "Euro"),
        line("RUB", "Russian ruble"),
        line("BAM", "Bosnia and Herzegovina convertible mark"),
    ]));
    page.set_found(ModelRc::from([
        line("THB", "Thai baht"),
        line("STN", "Sao Tome and Principe dobra"),
    ]));
    page.set_past_length(20);
    page.set_decimals(10);
}

/// Every line of the pages at once.
fn fill_work(settings: &Settings) {
    let page = settings.global::<WorkOptions>();
    page.set_chooses_apps(true);
    page.set_pastes_available(true);
    page.set_pastes(true);
    page.set_reads_available(true);
    page.set_reads(true);
    page.set_languages(ModelRc::from(["English".into(), "Русский".into()]));
    let apps = ["Mail", "A password manager with a long name, version 2026"];
    page.set_excluded(ModelRc::from(apps.map(Into::into)));
    page.set_excluded_lengths(ModelRc::from([1000, 14]));
    page.set_files(true);
    page.set_drags_out(true);
    page.set_shelf_length(500);
    page.set_notes_length(500);
    page.set_claude_program(ProgramState::Found);
    page.set_gemini_program(ProgramState::Missing);
    settings
        .global::<Options>()
        .set_codex_program("/Applications/A folder with a long name/bin/codex".into());
    let world = settings.global::<WorldOptions>();
    world.set_home("Петропавловск-Камчатский, Россия".into());
    world.set_follows_system(false);
    let places =
        ["Lisbon, Portugal", "Bandar Seri Begawan, a country with a very long name indeed"];
    world.set_favourites(ModelRc::from(places.map(Into::into)));
    world.set_work_from(22);
    world.set_work_to(6);
    let timer = settings.global::<CountdownOptions>();
    timer.set_quick(ModelRc::from([5, 10, 15, 100, 120, 180]));
    timer.set_quick_full(true);
}

fn fill_log_options(settings: &Settings) {
    let page = settings.global::<LogOptions>();
    page.set_errors(1234);
    page.set_last("23:59".into());
    page.set_filled(true);
}

fn fill_calendar_options(settings: &Settings) {
    let page = settings.global::<CalendarOptions>();
    page.set_access(CalendarAccess::Full);
    let source = |name: &str, usual| CalendarSource {
        name: name.into(),
        account: "A mail account with a long name".into(),
        writable: true,
        shown: true,
        usual,
        ..CalendarSource::default()
    };
    page.set_sources(ModelRc::from([
        source("Home", true),
        source("A calendar with a long name, 2026", false),
    ]));
    page.set_before(10080);
    page.set_countries(ModelRc::from([CountryLine {
        name: "South Georgia and the South Sandwich Islands".into(),
        shown: true,
        missing: true,
    }]));
    page.set_days(ModelRc::from([OwnDayLine {
        name: "A birthday with a long name that does not end".into(),
        day: 30,
        month: 9,
        year: 2026,
        yearly: false,
    }]));
}

/// Everything is on. The names are texts of the language that was chosen before.
fn fill_bar(settings: &Settings) {
    let page = settings.global::<BarOptions>();
    page.set_available(true);
    page.set_on(true);
    let readings = [
        BarReading::Processor,
        BarReading::Memory,
        BarReading::Temperature,
        BarReading::Battery,
        BarReading::Network,
        BarReading::Disk,
        BarReading::Limits,
        BarReading::Timer,
        BarReading::Awake,
    ];
    page.set_readings(ModelRc::from(readings));
    page.set_faces(ModelRc::from(
        readings.map(|reading| page.invoke_face(reading, reading != BarReading::Disk, 0)),
    ));
    let rows = [
        MenuPart::Awake,
        MenuPart::Notices,
        MenuPart::Timer,
        MenuPart::Limits,
        MenuPart::Sound,
        MenuPart::Capsule,
        MenuPart::Presenting,
        MenuPart::Wheel,
        MenuPart::Clipboard,
    ];
    page.set_menu(ModelRc::from(rows));
    page.set_menu_faces(ModelRc::from(
        rows.map(|row| page.invoke_menu_face(row, row != MenuPart::Capsule)),
    ));
    page.set_look(1);
    page.set_refresh(60);
    page.set_busy_for(600);
    page.set_battery_low(600);
    page.set_processor(true);
    page.set_temperature(true);
    page.set_battery(true);
    page.set_disk(true);
    page.set_limits(true);
    page.set_disks(ModelRc::from(["Macintosh HD", "A backup with a long name"].map(Into::into)));
    page.set_disk_index(1);
}

fn fill_computer(settings: &Settings) {
    let options = settings.global::<Options>();
    options.set_keys_available(true);
    let page = settings.global::<ComputerOptions>();
    page.set_step(25);
    page.set_hide_after(180);
    page.set_chooses_apps(true);
    page.set_player("Music".into());
    let apps = ["Browser", "A video player with a long name, version 2026"];
    page.set_hidden(ModelRc::from(apps.map(Into::into)));
    page.set_temperatures_available(true);
    page.set_fahrenheit(true);
    page.set_refresh(10);
    page.set_warn_hot(true);
    page.set_hot(203);
    page.set_low_disk(999);
    page.set_warn_memory(true);
    let disk = |name: &str, kind, here| DiskChoice { name: name.into(), kind, here, on: here };
    page.set_disks(ModelRc::from([
        disk("Macintosh HD", DiskKind::Internal, true),
        disk("Samsung T7 with the pictures of all summers", DiskKind::External, true),
        disk("Домашний сервер", DiskKind::Network, false),
    ]));
    settings.global::<Load>().set_available(true);
    page.set_relief_button(true);
    page.set_relief(true);
    page.set_relief_limit(33);
    page.set_spared(ModelRc::from(apps.map(Into::into)));
    let limit = |name: &str, limit| LimitLine { name: name.into(), limit };
    page.set_limits(ModelRc::from([limit(apps[0], 0), limit(apps[1], 95)]));
    settings.global::<Speed>().set_available(true);
    page.set_speed_seconds(60);
    page.set_speed_most(9999);
    page.set_speed_kept(200);
    let task = |task| TaskChoice { task, on: true };
    page.set_speed_tasks(ModelRc::from(TASKS.map(task)));
    page.set_speed_shown(8);
}

/// Every choice of the presenter mode, with a display chosen by its name and a place of the user.
fn fill_presenting(settings: &Settings) {
    let page = settings.global::<PresentingOptions>();
    page.set_available(true);
    page.set_on(true);
    page.set_guesses_passwords(true);
    page.set_display(3);
    let displays = ["Built-in Retina Display", "LG UltraFine Display Ergo 32UN880 of the desk"];
    page.set_displays(ModelRc::from(displays.map(Into::into)));
    page.set_chosen(1);
    page.set_place(6);
    page.set_place_x(0.8);
    page.set_place_y(0.3);
    let holds = [(2, "⌥"), (2, "⌘"), (1, "⌃"), (3, "fn"), (0, "")];
    let holds = holds.map(|(side, key)| page.invoke_hold_name(side, key.into()));
    page.set_holds(ModelRc::from(holds));
    page.set_halo(true);
    page.set_size(250);
}

/// Everything that there is to choose about programs, with long names.
fn fill_mixer_options(settings: &Settings) {
    let page = settings.global::<MixerOptions>();
    page.set_available(true);
    page.set_plays_itself(true);
    page.set_limit(275);
    page.set_access(MixAccess::Refused);
    let program = |name: &str, note: &str| ChangedProgram {
        id: name.into(),
        name: name.into(),
        icon: Image::from_rgba8(icon([111, 182, 255])),
        note: note.into(),
    };
    page.set_changed(ModelRc::from([
        program("Music", "40%"),
        program(
            "A video player with a long name, version 2026",
            "150%, Living room, the large loudspeaker by the window",
        ),
    ]));
}

/// Every button that there is, and a program with a long name.
fn fill_quick(settings: &Settings) {
    let (page, words) = (settings.global::<QuickOptions>(), settings.global::<WheelWords>());
    let kinds = [
        WheelKind::Microphone,
        WheelKind::KeysLight,
        WheelKind::Focus,
        WheelKind::Dark,
        WheelKind::ScreenOff,
        WheelKind::Screenshot,
        WheelKind::ScreenText,
        WheelKind::Lock,
        WheelKind::NightShift,
        WheelKind::Cleaning,
        WheelKind::Presenting,
        WheelKind::Relief,
        WheelKind::Timer,
        WheelKind::Awake,
        WheelKind::SoundOutput,
        WheelKind::Emoji,
        WheelKind::Phrases,
        WheelKind::PlayPause,
        WheelKind::PreviousTrack,
        WheelKind::NextTrack,
    ];
    let line = |(index, kind): (usize, WheelKind)| OrderLine {
        icon: words.invoke_sign(kind),
        title: words.invoke_name(WheelItem { kind, ..WheelItem::default() }),
        checked: index < 6,
        note: if index == 0 { "⌃⌥⇧⌘F12".into() } else { "".into() },
        ..OrderLine::default()
    };
    let mut lines: Vec<_> = kinds.into_iter().enumerate().map(line).collect();
    lines.push(OrderLine {
        icon: words.invoke_sign(WheelKind::Open),
        title: "An application with a long name that hardly has room, version 2026".into(),
        removable: true,
        ..OrderLine::default()
    });
    page.set_lines(ModelRc::from(&*lines));
    page.set_chooses_apps(true);
    page.set_has_screenshot(true);
    page.set_in_row(12);
    page.set_minutes(180);
}

fn fill_wheel(settings: &Settings) {
    let wheel = settings.global::<WheelOptions>();
    wheel.set_available(true);
    wheel.set_fingers_available(true);
    wheel.set_allowed(false);
    let item = |kind| WheelItem { kind, ..WheelItem::default() };
    let folder =
        WheelItem { name: "A folder with a long name, 2026".into(), ..item(WheelKind::Folder) };
    wheel.set_opened(folder.clone());
    wheel.set_restorable(true);
    wheel.set_items(ModelRc::from([
        folder,
        item(WheelKind::Emoji),
        item(WheelKind::Phrases),
        item(WheelKind::Notes),
        item(WheelKind::Timer),
        item(WheelKind::Awake),
        item(WheelKind::Panel),
    ]));
    wheel.set_more(ModelRc::from([
        item(WheelKind::Limits),
        item(WheelKind::Clipboard),
        item(WheelKind::Shelf),
        item(WheelKind::Settings),
    ]));
    let texts = ["Thank you!", "I will look at it today and come back to you with an answer."];
    wheel.set_phrases(ModelRc::from(texts.map(Into::into)));
}

fn resize(window: &MinimalSoftwareWindow, width: f32, height: f32) {
    let window = window.window();
    window
        .dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor: SCALE })
        .unwrap();
    window.set_size(LogicalSize::new(width, height));
}

fn draw(window: &Rc<MinimalSoftwareWindow>) -> (usize, usize, Vec<Rgb8Pixel>) {
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let size = window.window().size();
    let (width, height) = (size.width as usize, size.height as usize);
    let mut pixels = vec![Rgb8Pixel::default(); width * height];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    (width, height, pixels)
}

/// Writes an uncompressed 24-bit BMP, which needs no image library.
fn save(window: &Rc<MinimalSoftwareWindow>, path: &Path) {
    let wanted = std::env::var("NIMB_SNAPSHOT_CASES").unwrap_or_default();
    if !path.file_name().unwrap().to_str().unwrap().contains(&wanted) {
        return;
    }
    // Colours that were just changed get there in a moment.
    draw(window);
    std::thread::sleep(std::time::Duration::from_millis(200));
    let (width, height, pixels) = draw(window);
    let row = (width * 3).next_multiple_of(4);
    let mut file = Vec::with_capacity(54 + row * height);
    file.extend(b"BM");
    file.extend(((54 + row * height) as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend(54_u32.to_le_bytes());
    file.extend(40_u32.to_le_bytes());
    file.extend((width as i32).to_le_bytes());
    file.extend((-(height as i32)).to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(24_u16.to_le_bytes());
    file.extend([0; 24]);
    for line in pixels.chunks(width) {
        let start = file.len();
        file.extend(line.iter().flat_map(|p| [p.b, p.g, p.r]));
        file.resize(start + row, 0);
    }
    fs::write(path, file).unwrap();
}
