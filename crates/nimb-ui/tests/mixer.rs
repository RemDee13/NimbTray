//! The page about the sound: how it looks in every state, and what a press on it does.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case.
#![allow(clippy::unwrap_used)]

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use nimb_ui::{
    Controls, MixPart, MixState, MixTrouble, Mixer, PageKind, Panel, ProgramLine, SoundOutput,
    Theme, ThemeKind,
};
use slint::{
    ComponentHandle, Image, LogicalPosition, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    Rgba8Pixel, SharedPixelBuffer, SharedString,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const SCALE: f32 = 2.0;
const LANGUAGES: [&str; 3] = ["", "ru", "xx"];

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

fn icon(colour: [u8; 3]) -> Image {
    let mut icon = SharedPixelBuffer::<Rgba8Pixel>::new(64, 64);
    let [r, g, b] = colour;
    icon.make_mut_slice().fill(Rgba8Pixel { r, g, b, a: 255 });
    Image::from_rgba8(icon)
}

fn output(name: &str, worn: bool) -> SoundOutput {
    SoundOutput { id: name.to_lowercase().into(), name: name.into(), worn }
}

fn program(name: &str, percent: i32) -> ProgramLine {
    ProgramLine {
        id: name.to_lowercase().into(),
        name: name.into(),
        icon: icon([111, 182, 255]),
        percent,
        plays: true,
        ..ProgramLine::default()
    }
}

/// A computer with headphones and loudspeakers, where three programs play.
fn fill(panel: &Panel) {
    let controls = panel.global::<Controls>();
    controls.set_volume_available(true);
    controls.set_volume(0.55);
    let outputs = [output("AirPods Pro", true), output("MacBook Air Speakers", false)];
    controls.set_outputs(ModelRc::from(outputs.clone()));
    controls.set_output("airpods pro".into());
    controls.set_output_name("AirPods Pro".into());
    controls.set_headphones(true);
    let mixer = panel.global::<Mixer>();
    mixer.set_programs_shown(true);
    mixer.set_outputs(ModelRc::from(outputs));
    mixer.set_programs(ModelRc::from([
        ProgramLine {
            output: output("MacBook Air Speakers", false),
            changed: true,
            ..program("Music", 40)
        },
        program("Browser", 100),
        ProgramLine { changed: true, ..program("Player", 150) },
    ]));
    mixer.set_changed(true);
    mixer.set_microphone_shown(true);
    mixer.set_microphone("MacBook Air Microphone".into());
    mixer.set_microphones(ModelRc::from([
        output("MacBook Air Microphone", false),
        output("AirPods Pro", true),
    ]));
    mixer.set_microphone_levels(true);
    mixer.set_microphone_level(72);
}

type Case = (&'static str, fn(&Panel));

/// What the page can look like, each time beginning with [`fill`].
const CASES: [Case; 13] = [
    ("three", |_| {}),
    ("silent", |panel| {
        let mixer = panel.global::<Mixer>();
        mixer.set_programs(ModelRc::default());
        mixer.set_changed(false);
    }),
    ("states", |panel| {
        panel.global::<Mixer>().set_programs(ModelRc::from([
            ProgramLine { state: MixState::Call, ..program("Meetings", 100) },
            ProgramLine {
                state: MixState::Lost,
                output: output("AirPods Pro", true),
                ..program("Music", 60)
            },
            ProgramLine {
                state: MixState::Away,
                output: output("Studio Display", false),
                ..program("Browser", 100)
            },
            ProgramLine { plays: false, ..program("Player", 100) },
            ProgramLine { muted: true, ..program("Game", 80) },
        ]));
    }),
    ("refused", |panel| panel.global::<Mixer>().set_trouble(MixTrouble::Refused)),
    ("device", |panel| panel.global::<Mixer>().set_trouble(MixTrouble::Device)),
    ("many", |panel| {
        let mixer = panel.global::<Mixer>();
        mixer.set_searches(true);
        let names: Vec<_> =
            (1..10).map(|index| program(&format!("Program {index}"), 100)).collect();
        mixer.set_programs(ModelRc::from(&*names));
    }),
    ("long", |panel| {
        let mixer = panel.global::<Mixer>();
        let long = "A program with a name that never seems to end ".repeat(3);
        let far = output(&"Living room, the large loudspeaker by the window ".repeat(3), false);
        let line = ProgramLine { output: far.clone(), ..program(&long, 400) };
        mixer.set_programs(ModelRc::from([line]));
        mixer.set_microphone(far.name.clone());
        panel.global::<Controls>().set_output_name(far.name);
    }),
    ("one output", |panel| {
        let only = || ModelRc::from([output("MacBook Air Speakers", false)]);
        panel.global::<Controls>().set_outputs(only());
        panel.global::<Mixer>().set_outputs(only());
    }),
    ("without programs", |panel| panel.global::<Mixer>().set_programs_shown(false)),
    ("microphone off", |panel| panel.global::<Mixer>().set_microphone_off(true)),
    ("output", |panel| panel.global::<Mixer>().set_part(MixPart::Output)),
    ("program", |panel| {
        let mixer = panel.global::<Mixer>();
        mixer.set_program(ProgramLine {
            output: output("MacBook Air Speakers", false),
            changed: true,
            ..program("Music", 40)
        });
        mixer.set_outputs_elsewhere(true);
        mixer.set_part(MixPart::Program);
    }),
    ("microphone", |panel| panel.global::<Mixer>().set_part(MixPart::Microphone)),
];

fn clear(panel: &Panel) {
    let mixer = panel.global::<Mixer>();
    mixer.set_part(MixPart::List);
    mixer.set_trouble(MixTrouble::None);
    mixer.set_searches(false);
    mixer.set_outputs_elsewhere(false);
    mixer.set_microphone_off(false);
    fill(panel);
}

fn resize(window: &MinimalSoftwareWindow, width: f32, height: f32) {
    let window = window.window();
    window
        .dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor: SCALE })
        .unwrap();
    window.set_size(LogicalSize::new(width, height));
}

fn draw(window: &MinimalSoftwareWindow) -> (usize, Vec<Rgb8Pixel>) {
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let size = window.window().size();
    let (width, height) = (size.width as usize, size.height as usize);
    let mut pixels = vec![Rgb8Pixel::default(); width * height];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    (width, pixels)
}

/// Writes an uncompressed 24-bit BMP, which needs no image library.
fn save(window: &MinimalSoftwareWindow, path: &Path) {
    let (width, pixels) = draw(window);
    let (height, row) = (pixels.len() / width, (width * 3).next_multiple_of(4));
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

/// The panel on this page, as high as it wants to be.
fn open(page: PageKind) -> (Panel, Rc<MinimalSoftwareWindow>) {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_kind(ThemeKind::Ink);
    panel.global::<Theme>().set_pace(0.0);
    fill(&panel);
    panel.set_open(true);
    panel.set_page(page);
    panel.show().unwrap();
    (panel, window)
}

fn fit(panel: &Panel, window: &MinimalSoftwareWindow, width: f32) {
    panel.set_compact(width < 400.0);
    panel.set_columns(if width < 600.0 { 1 } else { 2 });
    resize(window, width, 1.0);
    nimb_ui::settle(panel.window());
    resize(window, width, panel.get_content_height());
    draw(window);
}

#[test]
fn every_state_fits() {
    let (panel, window) = open(PageKind::Sound);
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR").map(PathBuf::from);
    let mut problems = Vec::new();
    for language in LANGUAGES {
        slint::select_bundled_translation(language).unwrap();
        for width in [341.0, 480.0, 640.0, 1000.0] {
            for (name, change) in CASES {
                clear(&panel);
                change(&panel);
                fit(&panel, &window, width);
                let case = format!("{name}-{width}-{language}");
                if let Some(folder) = &folder {
                    save(&window, &folder.join(format!("mixer-{case}.bmp")));
                }
                let needed = panel.get_content_min_width();
                if needed > width {
                    problems.push(format!("{case}: content needs {needed} of {width}"));
                }
                // The background, and nothing else, is left of the content and right of it.
                let (stride, pixels) = draw(&window);
                for x in [8.0, width - 8.0] {
                    let column = pixels.iter().skip((x * SCALE) as usize).step_by(stride);
                    let rows = column.skip((20.0 * SCALE) as usize).take((230.0 * SCALE) as usize);
                    let mut colours: Vec<_> = rows.map(|p| (p.r, p.g, p.b)).collect();
                    colours.dedup();
                    if colours.len() > 1 {
                        problems.push(format!("{case}: something reaches {x}"));
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The page with a list of what it wants, 640 points wide.
struct Stage {
    panel: Panel,
    window: Rc<MinimalSoftwareWindow>,
    seen: Rc<RefCell<Vec<String>>>,
}

/// The levels go from here to there, and the devices are on the right of them.
const LEFT: f32 = 16.0;
const RIGHT: f32 = 460.0;
const DEVICE: f32 = 540.0;
const SIGN: f32 = 39.0;
const NUMBER: f32 = 440.0;
const HEADING: f32 = 80.0;
/// The first program is the music, and the second one a browser.
const FIRST: f32 = 186.0;
const SECOND: f32 = 238.0;
const MICROPHONE: f32 = 346.0;
/// Where the usual level is.
const MARK: f32 = LEFT + (RIGHT - LEFT) * 0.75;

impl Stage {
    fn new() -> Self {
        let (panel, window) = open(PageKind::Sound);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let mixer = panel.global::<Mixer>();
        macro_rules! note {
            ($on:ident, $name:literal $(, $value:ident)*) => {
                mixer.$on({
                    let seen = seen.clone();
                    move |$($value),*| {
                        #[allow(unused_mut)]
                        let mut told = vec![$name.to_owned()];
                        $(told.push($value.to_string());)*
                        seen.borrow_mut().push(told.join(" "));
                    }
                });
            };
        }
        note!(on_set_percent, "percent", id, percent);
        note!(on_keep, "keep");
        note!(on_mute, "mute", id);
        note!(on_pick_output, "output", id, output);
        note!(on_set_in_calls, "calls", id, on);
        note!(on_reset, "reset", id);
        note!(on_reset_all, "reset all");
        note!(on_undo, "undo");
        note!(on_open_program, "open", id);
        note!(on_allow, "allow");
        note!(on_open_settings, "settings");
        note!(on_set_microphone_level, "microphone", percent);
        note!(on_mute_microphone, "mute microphone");
        note!(on_pick_microphone, "pick", id);
        let this = Self { panel, window, seen };
        this.fit();
        this
    }

    fn mixer(&self) -> Mixer<'_> {
        self.panel.global::<Mixer>()
    }

    fn fit(&self) {
        fit(&self.panel, &self.window, 640.0);
    }

    fn send(&self, event: WindowEvent) {
        self.panel.window().dispatch_event_with_result(event).unwrap();
        slint::platform::update_timers_and_animations();
    }

    /// Returns what the page has asked for.
    fn drag(&self, button: PointerEventButton, y: f32, xs: &[f32]) -> Vec<String> {
        let at = |x: f32| LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerMoved { position: at(xs[0]) });
        self.send(WindowEvent::PointerPressed { position: at(xs[0]), button });
        for x in &xs[1..] {
            self.send(WindowEvent::PointerMoved { position: at(*x) });
        }
        let last = xs[xs.len() - 1];
        self.send(WindowEvent::PointerReleased { position: at(last), button });
        self.fit();
        self.seen.take()
    }

    fn click(&self, x: f32, y: f32) -> Vec<String> {
        self.drag(PointerEventButton::Left, y, &[x])
    }

    fn keys(&self, keys: &[&str]) -> Vec<String> {
        for key in keys {
            let text: SharedString = (*key).into();
            self.send(WindowEvent::KeyPressed { text: text.clone() });
            self.send(WindowEvent::KeyReleased { text });
        }
        self.fit();
        self.seen.take()
    }
}

fn key(key: Key) -> String {
    SharedString::from(key).into()
}

#[test]
fn a_hand_moves_the_level() {
    let stage = Stage::new();
    // Half of what is usual, and that is stored once the hand has let go.
    let half = LEFT + (RIGHT - LEFT) * 0.375;
    assert_eq!(stage.click(half, FIRST), ["percent music 50", "keep"]);
    let left = PointerEventButton::Left;
    let told = stage.drag(left, FIRST, &[half, MARK - 3.0, MARK + 3.0, 900.0]);
    let wanted = ["percent music 50", "percent music 100", "percent music 100"];
    assert_eq!(told[..3], wanted, "it stays at the mark for a moment");
    assert_eq!(told[3..], ["percent music 200", "keep"]);
    assert_eq!(stage.click(MARK, SECOND), ["keep"], "it is like that already");

    assert_eq!(stage.click(SIGN, FIRST), ["mute music"]);
    assert_eq!(stage.click(DEVICE, SECOND), ["open browser"]);
    let right = PointerEventButton::Right;
    assert_eq!(stage.drag(right, SECOND, &[half]), ["open browser"]);
    assert_eq!(stage.click(half, MICROPHONE), ["microphone 38"]);
    assert_eq!(stage.click(SIGN, MICROPHONE), ["mute microphone"]);
}

#[test]
fn a_number_can_be_typed() {
    let stage = Stage::new();
    let (enter, escape, right) = (key(Key::Return), key(Key::Escape), key(Key::RightArrow));
    assert_eq!(stage.click(NUMBER, FIRST), [""; 0]);
    assert_eq!(stage.keys(&["2", "5", "0", &enter]), ["percent music 250", "keep"]);
    // The keys stay with this level.
    assert_eq!(stage.keys(&["7", "5", &enter]), ["percent music 75", "keep"]);
    assert_eq!(stage.keys(&["9", "0", "0", "0", &enter]), ["percent music 400", "keep"]);
    assert_eq!(stage.keys(&["7", &escape]), [""; 0]);
    assert_eq!(stage.keys(&[&right]), ["percent music 45", "keep"]);
    assert_eq!(stage.keys(&["m"]), ["mute music"]);
    assert_eq!(stage.keys(&["ь"]), ["mute music"]);
    assert_eq!(stage.keys(&[&enter]), ["open music"]);
}

#[test]
fn what_cannot_be_changed_only_opens_its_page() {
    let stage = Stage::new();
    let line = ProgramLine { state: MixState::Call, ..program("Meetings", 100) };
    stage.mixer().set_programs(ModelRc::from([line]));
    stage.fit();
    for x in [SIGN, 200.0, NUMBER] {
        assert_eq!(stage.click(x, FIRST), ["open meetings"], "{x}");
    }
    let microphone = MICROPHONE - 40.0;
    stage.mixer().set_microphone_off(true);
    stage.fit();
    assert_eq!(stage.click(SIGN, microphone), ["mute microphone"]);
    assert_eq!(stage.click(200.0, microphone), [""; 0], "a level does not turn it on");
    assert_eq!(stage.mixer().get_part(), MixPart::Microphone, "but there is more about it");
}

#[test]
fn everything_can_be_put_back() {
    let stage = Stage::new();
    let button = 550.0;
    assert_eq!(stage.click(button, HEADING), ["reset all"]);
    assert_eq!(stage.click(480.0, HEADING), [""; 0], "the button is as wide as its text");
    stage.mixer().set_changed(false);
    stage.fit();
    assert_eq!(stage.click(button, HEADING), [""; 0], "nothing is different");
    stage.mixer().set_can_undo(true);
    stage.fit();
    assert_eq!(stage.click(button, HEADING), ["undo"]);
    assert_eq!(stage.click(608.0, HEADING), ["settings"]);
}

#[test]
fn a_program_has_a_page_of_its_own() {
    let stage = Stage::new();
    let music = ProgramLine {
        output: output("MacBook Air Speakers", false),
        changed: true,
        ..program("Music", 40)
    };
    stage.mixer().set_program(music);
    stage.mixer().set_part(MixPart::Program);
    stage.fit();
    // Like everything, the headphones, the loudspeakers, and then its calls.
    for (y, wanted) in
        [(184.0, "output music "), (224.0, "output music airpods pro"), (305.0, "calls music true")]
    {
        let x = if wanted.starts_with("calls") { 594.0 } else { 200.0 };
        assert_eq!(stage.click(x, y), [wanted]);
    }
    assert_eq!(stage.click(590.0, HEADING), ["reset music"]);
    // The program does this whenever the panel takes the keyboard.
    stage.panel.invoke_stop_typing();
    stage.keys(&[&key(Key::Escape)]);
    assert_eq!(stage.mixer().get_part(), MixPart::List, "one step back, and not all the way");
}

#[test]
fn the_light_ends_where_the_hand_is() {
    let (panel, _window) = open(PageKind::Sound);
    let mixer = panel.global::<Mixer>();
    let near = |percent: i32, limit: i32, wanted: f32| {
        let position = mixer.invoke_position(percent, limit);
        assert!((position - wanted).abs() < 1e-4, "{percent} of {limit}: {position}");
    };
    near(0, 200, 0.0);
    near(50, 200, 0.375);
    near(100, 200, 0.75);
    near(150, 200, 0.875);
    near(200, 200, 1.0);
    near(300, 200, 1.0);
    // Without anything above it there is no mark.
    near(50, 100, 0.5);
    near(100, 100, 1.0);

    let percent = |position: f32, limit: i32| mixer.invoke_percent(position, limit);
    for limit in [100, 150, 200, 400] {
        for wanted in (0..=limit).filter(|percent: &i32| (percent - 100).abs() > 3) {
            let position = mixer.invoke_position(wanted, limit);
            assert_eq!(percent(position, limit), wanted, "{limit}");
        }
        assert_eq!(percent(mixer.invoke_position(100, limit), limit), 100);
        assert_eq!((percent(-1.0, limit), percent(2.0, limit)), (0, limit));
    }
    assert_eq!(percent(mixer.invoke_position(98, 200), 200), 100, "it holds on to the mark");
    assert_eq!(percent(mixer.invoke_position(98, 100), 100), 98, "nothing to hold at the end");
}
