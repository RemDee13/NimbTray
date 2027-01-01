//! Reads the values beside the camera from the pixels.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
};

use nimb_core::layout::{Cutout, Display, ShellStyle, place};
use nimb_ui::{
    GaugeKind, Island, IslandEvent, IslandRow, LevelKind, LimitWindow, Limits, Media, MessageLine,
    Mixer, NoticeContent, NoticeSource, PauseKind, PauseState, Pauses, ProgramLine, Rest,
    ServiceBrief, ServiceKind, Slot, SlotKind, Theme,
};
use slint::{
    ComponentHandle, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    platform::{
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const SCALE: f32 = 2.0;
const CAMERA: f32 = 180.0;
const HEIGHT: f32 = 38.0;

thread_local! {
    static WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOW.replace(Some(window.clone()));
        Ok(window)
    }
}

struct Stage {
    rest: Rest,
    window: Rc<MinimalSoftwareWindow>,
}

impl Stage {
    fn new() -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let rest = Rest::new().unwrap();
        let window = WINDOW.take().unwrap();
        window
            .dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor: SCALE })
            .unwrap();
        // Shapes and values are at their places at once.
        rest.global::<Theme>().set_pace(0.0);
        rest.set_island(true);
        rest.set_camera(CAMERA);
        rest.set_rest_height(HEIGHT);
        rest.show().unwrap();
        Self { rest, window }
    }

    fn show(&self, case: &Case) {
        let island = self.rest.global::<Island>();
        island.set_signs(ModelRc::from(&*case.signs));
        island.set_left(case.left.clone());
        island.set_right(case.right.clone());
        nimb_ui::settle(self.rest.window());
    }

    /// Whether anything brighter than the island is in each column. The size is the final one.
    fn bright_columns(&self, width: f32, height: f32, name: &str) -> Vec<bool> {
        self.rest.set_shape_width(width);
        self.rest.set_shape_height(height);
        let size = LogicalSize::new(width, height);
        self.window.dispatch_event_with_result(WindowEvent::Resized { size }).unwrap();
        nimb_ui::settle(self.rest.window());
        let (columns, rows) = ((width * SCALE) as usize, (height * SCALE) as usize);
        let mut pixels = vec![Rgb8Pixel::default(); columns * rows];
        self.window.request_redraw();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, columns);
        });
        if let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") {
            save(&Path::new(&folder).join(format!("island-{name}.ppm")), columns, &pixels);
        }
        let bright = |x| pixels.iter().skip(x).step_by(columns).any(|pixel| pixel.g > 90);
        (0..columns).map(bright).collect()
    }
}

fn save(path: &Path, width: usize, pixels: &[Rgb8Pixel]) {
    let mut bytes = format!("P6 {width} {} 255\n", pixels.len() / width).into_bytes();
    bytes.extend(pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
    fs::write(path, bytes).unwrap();
}

fn slot(kind: SlotKind, seconds: i32, amount: f32) -> Slot {
    Slot { kind, seconds, amount, ..Slot::default() }
}

/// What is going on, or the two chosen values.
#[derive(Default)]
struct Case {
    signs: Vec<Slot>,
    left: Slot,
    right: Slot,
}

impl Case {
    fn chosen(left: Slot, right: Slot) -> Self {
        Self { left, right, ..Self::default() }
    }

    /// The chosen values stay hidden behind what is going on.
    fn going_on(signs: &[Slot]) -> Self {
        let hidden = slot(SlotKind::Network, -1, 1_240_000.0);
        Self { signs: signs.to_vec(), left: hidden.clone(), right: hidden }
    }
}

fn task(service: ServiceKind, seconds: i32, tokens: f32) -> Slot {
    Slot { service, ..slot(SlotKind::Task, seconds, tokens) }
}

/// Everything that the island can show, with the longest value of each kind.
fn cases() -> Vec<(&'static str, Case)> {
    let nothing = Slot::default;
    let music = || slot(SlotKind::Music, -1, -1.0);
    let claude = |seconds, tokens| task(ServiceKind::Claude, seconds, tokens);
    vec![
        ("time", Case::chosen(slot(SlotKind::Time, 18 * 60 + 42, -1.0), nothing())),
        (
            "readings",
            Case::chosen(
                slot(SlotKind::Network, -1, 1_240_000.0),
                slot(SlotKind::Battery, -1, 1.0),
            ),
        ),
        (
            "load",
            Case::chosen(slot(SlotKind::Processor, -1, 0.07), slot(SlotKind::Memory, -1, 0.61)),
        ),
        ("task", Case::going_on(&[claude(27 * 60 + 13, 48_200.0)])),
        ("task-new", Case::going_on(&[claude(7, 0.0)])),
        ("task-long", Case::going_on(&[claude(3 * 3600 + 47 * 60, 48_200.0)])),
        ("tokens", Case::going_on(&[claude(-1, 48_200.0)])),
        ("two", Case::going_on(&[task(ServiceKind::ChatGpt, 185, 70.0), claude(-1, 0.0)])),
        ("task-music", Case::going_on(&[task(ServiceKind::Gemini, 185, -1.0), music()])),
        ("music", Case::going_on(&[music()])),
        ("timer", Case::going_on(&[slot(SlotKind::Timer, 24 * 60 + 58, -1.0)])),
        ("messages", Case::going_on(&[slot(SlotKind::Message, -1, 128.0)])),
        ("awake-music", Case::going_on(&[slot(SlotKind::Awake, -1, 42.0), music()])),
    ]
}

#[test]
fn values_stay_beside_the_camera() {
    let stage = Stage::new();
    for awake in [false, true] {
        stage.rest.set_awake(awake);
        for (name, shown) in cases() {
            let case = format!("{name}{}", if awake { "-awake" } else { "" });
            stage.show(&shown);
            let room = stage.rest.get_room();
            // The digits of the system font are a little wider on Windows.
            assert!((CAMERA + 60.0..CAMERA + 200.0).contains(&room), "{case}: {room}");
            let bright = stage.bright_columns(room, HEIGHT, &case);
            let (wing, edge) = ((room - CAMERA) / 2.0 * SCALE, 6.0 * SCALE);
            let camera = wing as usize..bright.len() - wing as usize;
            assert!(!bright[camera.clone()].contains(&true), "{case}: a value is under the camera");
            assert!(bright[..camera.start].contains(&true), "{case}: nothing on the left");
            let going_on = !shown.signs.is_empty();
            let on_the_right = awake || going_on || shown.right.kind != SlotKind::Nothing;
            assert_eq!(bright[camera.end..].contains(&true), on_the_right, "{case}");
            assert!(
                !bright[..edge as usize].contains(&true)
                    && !bright[bright.len() - edge as usize..].contains(&true),
                "{case}: a value touches the edge"
            );
        }
    }
}

#[test]
fn the_width_does_not_follow_the_digits() {
    let stage = Stage::new();
    let room = |slot: Slot| {
        stage.show(&Case::chosen(slot, Slot::default()));
        stage.rest.get_room()
    };
    assert_eq!(room(slot(SlotKind::Nothing, -1, -1.0)), 0.0);
    for kind in [SlotKind::Battery, SlotKind::Memory, SlotKind::Processor] {
        assert_eq!(room(slot(kind, -1, 0.05)), room(slot(kind, -1, 1.0)));
    }
    let time = |minutes| room(slot(SlotKind::Time, minutes, -1.0));
    assert_eq!(time(11 * 60 + 11), time(20 * 60));
    let speed = |bytes| room(slot(SlotKind::Network, -1, bytes));
    for bytes in [-1.0, 0.0, 86_000.0, 999_000.0, 1_240_000.0, 48_000_000.0] {
        assert_eq!(speed(bytes), speed(888_000.0), "{bytes}");
    }
    let task = |seconds, tokens| {
        stage.show(&Case::going_on(&[task(ServiceKind::Claude, seconds, tokens)]));
        stage.rest.get_room()
    };
    assert!(task(-1, 0.0) > CAMERA);
    assert_eq!(task(11 * 60 + 11, 0.0), task(48 * 60 + 8, 0.0));
    for tokens in [0.0, 950.0, 1_100.0, 48_200.0, 999_000.0, 1_240_000.0] {
        assert_eq!(task(-1, tokens), task(-1, 888_000.0), "{tokens}");
    }
}

/// On both sides of the camera, in every way to draw a limit, and without touching the round ends.
#[test]
fn a_level_takes_the_place_of_the_values() {
    let stage = Stage::new();
    stage.show(&cases().remove(3).1);
    let island = stage.rest.global::<Island>();
    let resting = stage.rest.get_room();
    let gauges = [
        (GaugeKind::Divisions, "divisions"),
        (GaugeKind::Line, "line"),
        (GaugeKind::Rings, "rings"),
    ];
    for (gauge, name) in gauges {
        stage.rest.global::<Limits>().set_gauge(gauge);
        let mut rooms = Vec::new();
        for (kind, share) in [
            (LevelKind::Volume, 0.0),
            (LevelKind::Volume, 0.4),
            (LevelKind::Volume, 1.0),
            (LevelKind::Brightness, 0.75),
        ] {
            island.set_volume(share);
            island.set_brightness(share);
            island.set_level(kind);
            nimb_ui::settle(stage.rest.window());
            let room = stage.rest.get_room();
            rooms.push(room);
            let name = format!("level-{name}-{kind:?}-{share}");
            let bright = stage.bright_columns(room, HEIGHT, &name);
            let wing = ((room - CAMERA) / 2.0 * SCALE) as usize;
            let edge = (5.0 * SCALE) as usize;
            assert!(bright[edge..wing].contains(&true), "{name}: no sign");
            assert!(
                share == 0.0 || bright[bright.len() - wing..].contains(&true),
                "{name}: no level"
            );
            // The cross reaches farther to the right than the waves.
            let crossed = bright[(27.0 * SCALE) as usize];
            assert_eq!(crossed, share == 0.0 || kind == LevelKind::Brightness, "{name}: the sign");
            assert!(!bright[wing..bright.len() - wing].contains(&true), "{name}: under the camera");
            assert!(
                !bright[..edge].contains(&true) && !bright[bright.len() - edge..].contains(&true),
                "{name}: touches the edge"
            );
        }
        assert!(rooms.windows(2).all(|pair| pair[0] == pair[1]), "{name}: {rooms:?}");
    }
    island.set_level(LevelKind::None);
    nimb_ui::settle(stage.rest.window());
    assert_eq!(stage.rest.get_room(), resting);
}

#[test]
fn no_other_style_has_values() {
    let stage = Stage::new();
    stage.show(&cases().remove(3).1);
    stage.rest.set_island(false);
    assert_eq!(stage.rest.get_room(), 0.0);
    stage.rest.set_capsule(false);
    let bright = stage.bright_columns(200.0, 3.0, "handle");
    assert!(!bright.contains(&true), "a thin handle has no room for them");
}

#[test]
fn the_details_hang_below() {
    let stage = Stage::new();
    let shown = cases().remove(3).1;
    stage.show(&shown);
    let event = |slot, title: &str, note: &str| IslandEvent {
        slot,
        title: title.into(),
        note: note.into(),
    };
    stage.rest.global::<Island>().set_playing(true);
    stage.rest.global::<Island>().set_events(ModelRc::from([
        event(shown.signs[0].clone(), "Garden Planner", ""),
        event(
            task(ServiceKind::ChatGpt, 3 * 3600 + 47 * 60, 1_240_000.0),
            "A project whose name does not end anywhere soon",
            "",
        ),
        event(task(ServiceKind::Gemini, 185, -1.0), "", ""),
        event(
            slot(SlotKind::Music, -1, -1.0),
            "A song with a very long name as well",
            "Several artists who sing together",
        ),
    ]));
    let window = |used, length, runs_out| LimitWindow {
        used,
        even: 0.55,
        length,
        reset: 3 * 24 * 60 + 240,
        runs_out,
        ..LimitWindow::default()
    };
    let row = |kind, first, window| IslandRow { kind, first, window };
    stage.rest.global::<Island>().set_rows(ModelRc::from([
        row(ServiceKind::Claude, true, window(0.38, 300, -1)),
        row(ServiceKind::Claude, false, window(0.71, 7 * 24 * 60, 900)),
        row(ServiceKind::ChatGpt, true, window(1.0, 7 * 24 * 60, -1)),
    ]));
    let cutout = Cutout { width: CAMERA.into(), height: HEIGHT.into() };
    let top_inset = HEIGHT.into();
    let display = Display { width: 1512.0, height: 982.0, cutout: Some(cutout), top_inset };
    let placement = place(ShellStyle::Island, display, 0.0)
        .with_room(stage.rest.get_room().into(), display)
        .with_details(stage.rest.get_details_height().into());
    assert_eq!(placement.closed.width, f64::from(stage.rest.get_room()));
    let size = placement.detailed;
    for language in ["", "ru", "xx"] {
        slint::select_bundled_translation(language).unwrap();
        stage.rest.set_detailed(true);
        let name = format!("details-{language}");
        let bright = stage.bright_columns(size.width as f32, size.height as f32, &name);
        let edge = (14.0 * SCALE) as usize;
        assert!(bright[edge..edge * 4].contains(&true), "{language}: no name of a service");
        assert!(
            !bright[..edge / 2].contains(&true)
                && !bright[bright.len() - edge / 2..].contains(&true),
            "{language}: a row touches the edge"
        );
    }
}

fn line(title: &str, text: &str, count: i32, age: i32) -> MessageLine {
    let mut icon = slint::SharedPixelBuffer::new(64, 64);
    icon.make_mut_slice().fill(slint::Rgba8Pixel { r: 111, g: 182, b: 255, a: 255 });
    let notice = NoticeContent {
        source: NoticeSource::Message,
        title: title.into(),
        text: text.into(),
        picture: slint::Image::from_rgba8(icon),
        share: -1.0,
        minutes: -1,
        ..NoticeContent::default()
    };
    MessageLine { notice, count, age }
}

/// Above the limits and the notifications, with buttons of its own and a place for the track.
#[test]
fn the_music_has_its_buttons_below() {
    let stage = Stage::new();
    stage.show(&cases().remove(3).1);
    let (island, media) = (stage.rest.global::<Island>(), stage.rest.global::<Media>());
    let width = 420.0;
    stage.rest.set_details_width(width);
    let height = || {
        nimb_ui::settle(stage.rest.window());
        stage.rest.get_details_height()
    };
    assert_eq!(height(), 0.0);
    media.set_available(true);
    media.set_playing(true);
    media.set_progress(0.42);
    media.set_elapsed("1:42".into());
    media.set_duration("4:03".into());
    media.set_length(243);
    assert!(height() > 60.0);
    media.set_controllable(false);
    assert_eq!(height(), 0.0, "nothing to press for a program that only plays sound");
    media.set_controllable(true);
    media.set_under_island(false);
    assert_eq!(height(), 0.0);
    media.set_under_island(true);
    stage.rest.set_detailed(true);

    let brief = |kind, used, warning| ServiceBrief { kind, used, warning };
    let strips = [
        brief(ServiceKind::Claude, 0.71, true),
        brief(ServiceKind::ChatGpt, 0.18, false),
        brief(ServiceKind::Gemini, 0.06, false),
    ];
    island.set_strips(ModelRc::from(strips));
    let long = "A song with a name that does not end anywhere soon ".repeat(3);
    for (language, title) in [("", "Northern Lights"), ("ru", "Северное сияние"), ("xx", &*long)]
    {
        slint::select_bundled_translation(language).unwrap();
        media.set_title(title.into());
        media.set_artist(title.into());
        for (name, listing, messages) in
            [("events", false, 0), ("alone", true, 0), ("messages", true, 2)]
        {
            for step in [0, 15, 600] {
                media.set_step(step);
                island.set_listing(listing);
                let rows = vec![line("Garden club", "On Thursday at six", 1, 42); messages];
                island.set_messages(ModelRc::from(&*rows));
                let name = format!("music-{name}-{step}-{language}");
                let bright = stage.bright_columns(width, HEIGHT + height(), &name);
                let edge = (8.0 * SCALE) as usize;
                assert!(
                    !bright[..edge].contains(&true)
                        && !bright[bright.len() - edge..].contains(&true),
                    "{name}: something touches the edge"
                );
            }
        }
    }
    slint::select_bundled_translation("").unwrap();
    media.set_step(0);
    play(&stage);
}

fn play(stage: &Stage) {
    let media = stage.rest.global::<Media>();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let note = |what: &'static str| {
        let seen = seen.clone();
        move || seen.borrow_mut().push(what.to_owned())
    };
    media.on_previous(note("previous"));
    media.on_toggle(note("toggle"));
    media.on_next(note("next"));
    media.on_skip({
        let seen = seen.clone();
        move |seconds| seen.borrow_mut().push(format!("skip {seconds}"))
    });
    let shares = Rc::new(RefCell::new(Vec::new()));
    media.on_seek({
        let shares = shares.clone();
        move |share| shares.borrow_mut().push(share)
    });
    let place = Rc::new(Cell::new(SlotKind::Time));
    stage.rest.on_pressed({
        let place = place.clone();
        move |kind| place.set(kind)
    });
    let drag = |from: f32, to: f32, y: f32| {
        let position = |x| slint::LogicalPosition::new(x, HEIGHT + y);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position: position(from) },
            WindowEvent::PointerPressed { position: position(from), button },
            WindowEvent::PointerMoved { position: position(to) },
            WindowEvent::PointerReleased { position: position(to), button },
        ] {
            stage.rest.window().dispatch_event_with_result(event).unwrap();
        }
        seen.take()
    };
    assert_eq!(drag(312.0, 312.0, 22.0), ["previous"]);
    assert_eq!(drag(349.0, 349.0, 22.0), ["toggle"]);
    assert_eq!(drag(386.0, 386.0, 22.0), ["next"]);
    media.set_step(15);
    assert_eq!(drag(312.0, 312.0, 22.0), ["skip -15"]);
    assert_eq!(drag(386.0, 386.0, 22.0), ["skip 15"]);
    assert_eq!(place.get(), SlotKind::Time, "the panel stays closed");

    assert_eq!(drag(150.0, 150.0, 49.0), [""; 0]);
    drag(150.0, 300.0, 49.0);
    drag(300.0, 900.0, 49.0);
    let shares = shares.take();
    assert_eq!(shares.len(), 3, "one place for each drag");
    assert!(shares[0] > 0.05 && shares[0] < 0.4, "{shares:?}");
    assert!(shares[1] > shares[0] + 0.3 && shares[1] < 0.9, "{shares:?}");
    assert_eq!(shares[2], 1.0);
    // The rest of it opens the panel.
    drag(120.0, 120.0, 22.0);
    assert_eq!(place.get(), SlotKind::Music);
    tune(stage, &drag);
}

/// The program that plays has a level of its own, which takes the place of the time.
fn tune(stage: &Stage, drag: &dyn Fn(f32, f32, f32) -> Vec<String>) {
    let mixer = stage.rest.global::<Mixer>();
    let told = Rc::new(RefCell::new(Vec::new()));
    mixer.on_set_percent({
        let told = told.clone();
        move |id, percent| told.borrow_mut().push((id.to_string(), percent))
    });
    let settle = || {
        nimb_ui::settle(stage.rest.window());
        stage.rest.get_details_height()
    };
    let before = settle();
    let program =
        ProgramLine { id: "music".into(), name: "Music".into(), percent: 100, ..<_>::default() };
    mixer.set_player(ProgramLine { plays: true, ..program });
    assert_eq!(settle(), before, "one more button takes no more room");
    // It stands before the other buttons.
    drag(272.0, 272.0, 22.0);
    assert!(mixer.get_tunes());
    assert!(settle() > before);
    stage.bright_columns(420.0, HEIGHT + settle(), "music-level");
    drag(200.0, 200.0, 60.0);
    let mut changed = told.take();
    // Nobody has stored it here, so it is told with every movement.
    changed.dedup();
    assert_eq!(changed.len(), 1);
    assert!(changed[0].0 == "music" && (20..90).contains(&changed[0].1), "{changed:?}");
    drag(272.0, 272.0, 22.0);
    assert!(!mixer.get_tunes(), "the same button brings the time back");
}

/// In place of what goes on, with a place to press for every row.
#[test]
fn the_notifications_hang_below() {
    let stage = Stage::new();
    stage.show(&cases().remove(3).1);
    let island = stage.rest.global::<Island>();
    let width = 420.0;
    stage.rest.set_details_width(width);
    island.set_listing(true);
    let height = || {
        nimb_ui::settle(stage.rest.window());
        stage.rest.get_details_height()
    };
    let empty = height();
    assert!(empty > 30.0, "an empty list says so");
    let brief = |kind, used, warning| ServiceBrief { kind, used, warning };
    island.set_strips(ModelRc::from([
        brief(ServiceKind::Claude, 0.75, true),
        brief(ServiceKind::ChatGpt, 0.18, false),
        brief(ServiceKind::Gemini, 1.0, false),
    ]));
    assert!(height() > empty);
    stage.rest.set_detailed(true);
    for language in ["", "ru", "xx"] {
        slint::select_bundled_translation(language).unwrap();
        stage.bright_columns(width, HEIGHT + height(), &format!("list-empty-{language}"));
    }

    let long = "We meet at the north entrance at half past six and then go on together. ".repeat(4);
    let own = NoticeContent {
        source: NoticeSource::AiFinished,
        share: -1.0,
        minutes: -1,
        ..NoticeContent::default()
    };
    let lines = [
        line("Northern Lights", "See you at six", 3, 0),
        line("A conversation whose name does not end anywhere soon at all", &long, 128, 59),
        line("Mail", "", 1, 1439),
        MessageLine { notice: own, count: 1, age: 6 },
        line("The fifth", "Can be seen after scrolling", 1, 3000),
        line("The sixth", "And this one too", 1, 3000),
    ];
    let mut heights = Vec::new();
    for count in 1..=lines.len() {
        island.set_messages(ModelRc::from(&lines[..count]));
        heights.push(height());
    }
    assert!(heights[..4].windows(2).all(|pair| pair[1] > pair[0] + 30.0), "{heights:?}");
    assert_eq!(heights[3], heights[5], "the others are below");
    // Two lines of the long text at most, or as many as the user wants.
    island.set_message_lines(4);
    assert!(height() > heights[5] + 20.0);
    island.set_message_lines(2);

    for language in ["", "ru", "xx"] {
        slint::select_bundled_translation(language).unwrap();
        let name = format!("list-{language}");
        let bright = stage.bright_columns(width, HEIGHT + height(), &name);
        let edge = (8.0 * SCALE) as usize;
        assert!(
            !bright[..edge].contains(&true) && !bright[bright.len() - edge..].contains(&true),
            "{language}: a row touches the edge"
        );
    }
    slint::select_bundled_translation("").unwrap();
    presses(&stage, width);
}

fn pause(on: bool) -> PauseState {
    PauseState {
        on,
        scheduled: !on,
        choice: if on { 1 } else { -1 },
        left: 40,
        length: 0,
        until: "18:30".into(),
    }
}

#[test]
fn a_pause_is_marked_on_the_island() {
    let stage = Stage::new();
    stage.show(&Case::default());
    let settle = || nimb_ui::settle(stage.rest.window());
    let pauses = stage.rest.global::<Pauses>();
    assert!(stage.rest.get_idle());
    assert_eq!(stage.rest.get_room(), 0.0);
    // The hours of every night are only in the list.
    pauses.set_notices(pause(false));
    settle();
    assert!(stage.rest.get_idle());
    pauses.set_notices(pause(true));
    settle();
    assert!(!stage.rest.get_idle(), "somebody has to see why nothing comes");
    let one = stage.rest.get_room();
    assert!(one > CAMERA);
    stage.bright_columns(one, HEIGHT, "pause-notices");
    pauses.set_clipboard(pause(true));
    settle();
    let both = stage.rest.get_room();
    assert!(both > one + 20.0, "{both} after {one}");
    let bright = stage.bright_columns(both, HEIGHT, "pause-both");
    let camera = ((both - CAMERA) / 2.0 * SCALE) as usize;
    let right = camera + (CAMERA * SCALE) as usize;
    assert!(!bright[camera..right].contains(&true), "a sign is behind the camera");
    assert!(bright[right..].contains(&true));
}

#[test]
fn a_pause_ends_in_the_list() {
    let stage = Stage::new();
    stage.show(&cases().remove(3).1);
    let island = stage.rest.global::<Island>();
    let width = 420.0;
    stage.rest.set_details_width(width);
    stage.rest.set_detailed(true);
    island.set_listing(true);
    let stopped = Rc::new(Cell::new(0));
    let pauses = stage.rest.global::<Pauses>();
    pauses.on_stop({
        let stopped = stopped.clone();
        move |kind| {
            assert_eq!(kind, PauseKind::Notices);
            stopped.set(stopped.get() + 1);
        }
    });
    for messages in [Vec::new(), vec![line("Mail", "See you at six", 1, 4)]] {
        island.set_messages(ModelRc::from(&*messages));
        pauses.set_notices(PauseState::default());
        nimb_ui::settle(stage.rest.window());
        let without = stage.rest.get_details_height();
        for on in [true, false] {
            pauses.set_notices(pause(on));
            nimb_ui::settle(stage.rest.window());
            let height = stage.rest.get_details_height();
            assert_eq!(height, without + 40.0);
            for language in ["", "ru", "xx"] {
                slint::select_bundled_translation(language).unwrap();
                let name = format!("list-pause-{on}-{}-{language}", messages.len());
                stage.bright_columns(width, HEIGHT + height, &name);
            }
            slint::select_bundled_translation("").unwrap();
            let position = slint::LogicalPosition::new(width - 45.0, HEIGHT + 2.0 + 4.0 + 17.0);
            let button = PointerEventButton::Left;
            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
            ] {
                stage.rest.window().dispatch_event_with_result(event).unwrap();
            }
            assert_eq!(stopped.take(), 1, "{on}");
        }
    }
}

/// Every row, its cross, the button below and the limits above answer on their own.
fn presses(stage: &Stage, width: f32) {
    let island = stage.rest.global::<Island>();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let note = |what: &'static str| {
        let seen = seen.clone();
        move |index| seen.borrow_mut().push((what, index))
    };
    island.on_open_message(note("open"));
    island.on_remove_message(note("remove"));
    let clear = note("clear");
    island.on_clear_messages(move || clear(0));
    let place = Rc::new(Cell::new(SlotKind::Time));
    stage.rest.on_pressed({
        let place = place.clone();
        move |kind| place.set(kind)
    });
    let window = stage.rest.window();
    let position = |x, y| slint::LogicalPosition::new(x, y);
    let press = |x: f32, y: f32| {
        let button = PointerEventButton::Left;
        let position = position(x, y);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            window.dispatch_event_with_result(event).unwrap();
        }
        seen.take()
    };
    let top = HEIGHT + 2.0 + 28.0;
    assert_eq!(press(100.0, top + 20.0), [("open", 0)]);
    assert_eq!(press(width - 24.0, top + 14.0), [("remove", 0)]);
    assert_eq!(press(100.0, top + 70.0), [("open", 1)]);
    let bottom = HEIGHT + stage.rest.get_details_height();
    assert_eq!(press(width / 2.0, bottom - 26.0), [("clear", 0)]);
    assert_eq!(place.get(), SlotKind::Time, "nothing else was pressed");
    assert_eq!(press(100.0, HEIGHT + 10.0), []);
    assert_eq!(place.replace(SlotKind::Time), SlotKind::Task, "the limits");
    let wheel = WindowEvent::PointerScrolled {
        position: position(100.0, top + 70.0),
        delta_x: 0.0,
        delta_y: -400.0,
    };
    window.dispatch_event_with_result(wheel).unwrap();
    let last = HEIGHT + stage.rest.get_details_height() - 12.0 - 34.0;
    assert_eq!(press(100.0, last - 10.0), [("open", 5)]);
}
