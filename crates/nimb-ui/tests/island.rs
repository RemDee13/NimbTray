//! Reads the values beside the camera from the pixels.
#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, fs, path::Path, rc::Rc};

use nimb_core::layout::{Cutout, Display, ShellStyle, place};
use nimb_ui::{
    GaugeKind, Island, IslandEvent, IslandRow, LevelKind, LimitWindow, Limits, Rest, ServiceKind,
    Slot, SlotKind, Theme,
};
use slint::{
    ComponentHandle, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    platform::{
        Platform, WindowAdapter, WindowEvent,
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
        rest.global::<Theme>().set_reduce_motion(true);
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
