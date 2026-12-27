//! The window for emoji.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case.
#![allow(clippy::unwrap_used)]

use std::{
    cell::RefCell,
    fs,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use nimb_ui::{Heading, Picker, PickerState, PickerTab, Theme, ThemeKind, Tile};
use slint::{
    ComponentHandle, Image, LogicalPosition, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    Rgba8Pixel, SharedPixelBuffer, SharedString,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const LANGUAGES: [&str; 3] = ["", "ru", "xx"];
const THEMES: [(ThemeKind, &str); 4] = [
    (ThemeKind::NightGlass, "night"),
    (ThemeKind::DayGlass, "day"),
    (ThemeKind::Ink, "ink"),
    (ThemeKind::Paper, "paper"),
];
const SCALE: f32 = 2.0;
const SIZE: (f32, f32) = (344.0, 390.0);

thread_local! {
    static WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
    static START: Instant = Instant::now();
}

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOW.set(Some(window.clone()));
        Ok(window)
    }

    fn duration_since_start(&self) -> Duration {
        START.with(Instant::elapsed)
    }
}

/// What the window has asked for.
#[derive(Debug, Clone, PartialEq)]
enum Said {
    Picked(i32),
    Held(i32),
    Tone(i32),
    Step(i32, i32),
    Group(i32),
    Searched(String),
    Dismissed,
    Allow,
}

struct Hands {
    picker: Picker,
    window: Rc<MinimalSoftwareWindow>,
    said: Rc<RefCell<Vec<Said>>>,
}

fn face(red: u8, green: u8, blue: u8) -> Image {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(52, 52);
    for (index, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (index as f32 % 52.0 - 25.5, (index / 52) as f32 - 25.5);
        if x.hypot(y) < 25.0 {
            *pixel = Rgba8Pixel { r: red, g: green, b: blue, a: 255 };
        }
    }
    Image::from_rgba8_premultiplied(pixels)
}

fn tiles() -> ModelRc<Tile> {
    let tile = |index: i32| {
        // 11 that were used last, and then the first group.
        let (row, column, top) = if index < 11 {
            (index / 8, index % 8, 24.0)
        } else {
            ((index - 11) / 8, (index - 11) % 8, 128.0)
        };
        Tile {
            index,
            x: column as f32 * 40.0,
            y: top + row as f32 * 40.0,
            width: 40.0,
            height: 40.0,
            label: format!("emoji {index}").into(),
            picture: face(250, 200 - (index % 8) as u8 * 12, 60),
            more: index % 2 == 0,
            ..Tile::default()
        }
    };
    ModelRc::from(&*(0..70).map(tile).collect::<Vec<_>>())
}

impl Hands {
    fn new() -> Self {
        let picker = Picker::new().unwrap();
        let window = WINDOW.take().unwrap();
        picker.global::<Theme>().set_pace(0.0);
        let said = Rc::new(RefCell::new(Vec::new()));
        let say = |what: fn(i32) -> Said| {
            let said = said.clone();
            move |index| said.borrow_mut().push(what(index))
        };
        picker.on_picked(say(Said::Picked));
        picker.on_held(say(Said::Held));
        picker.on_picked_tone(say(Said::Tone));
        picker.on_go_to_group(say(Said::Group));
        picker.on_dismissed({
            let said = said.clone();
            move || said.borrow_mut().push(Said::Dismissed)
        });
        picker.on_allow({
            let said = said.clone();
            move || said.borrow_mut().push(Said::Allow)
        });
        picker.on_step({
            let said = said.clone();
            move |right, down| said.borrow_mut().push(Said::Step(right, down))
        });
        picker.on_searched({
            let (said, picker) = (said.clone(), picker.as_weak());
            move || {
                let query = picker.unwrap().get_query();
                said.borrow_mut().push(Said::Searched(query.into()));
            }
        });
        picker.set_tabs(ModelRc::from([PickerTab::Emoji]));
        picker.set_tiles(tiles());
        picker.set_headings(ModelRc::from([
            Heading { y: 0.0, name: 0 },
            Heading { y: 104.0, name: 1 },
        ]));
        picker.set_content_height(1200.0);
        let size = LogicalSize::new(SIZE.0, SIZE.1);
        picker
            .window()
            .dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor: SCALE })
            .unwrap();
        window.window().set_size(size);
        picker.show().unwrap();
        picker.window().dispatch_event_with_result(WindowEvent::WindowActiveChanged(true)).unwrap();
        picker.set_open(true);
        picker.invoke_start();
        let this = Self { picker, window, said };
        this.settle();
        this
    }

    fn settle(&self) {
        nimb_ui::settle(self.picker.window());
        for _ in 0..2 {
            slint::platform::update_timers_and_animations();
            self.draw();
        }
    }

    fn draw(&self) -> Vec<Rgb8Pixel> {
        let size = self.window.window().size();
        let mut pixels = vec![Rgb8Pixel::new(90, 120, 160); (size.width * size.height) as usize];
        self.window.request_redraw();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, size.width as usize);
        });
        pixels
    }

    fn send(&self, event: WindowEvent) {
        self.picker.window().dispatch_event_with_result(event).unwrap();
    }

    fn down(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    }

    fn up(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
    }

    fn press(&self, x: f32, y: f32) -> Vec<Said> {
        self.down(x, y);
        self.up(x, y);
        self.said.take()
    }

    fn key(&self, text: impl Into<SharedString>) -> Vec<Said> {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
        self.said.take()
    }

    /// The middle of the first tile. The list begins below the field and the groups.
    fn first(&self) -> (f32, f32) {
        let top = SIZE.1 - self.picker.get_visible_height();
        (10.0 + 20.0, top + 24.0 + 20.0)
    }
}

fn start() {
    // Every test runs on its own thread, and so does the platform.
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
}

#[test]
fn a_press_picks_and_a_long_one_offers_more() {
    start();
    let hands = Hands::new();
    let (x, y) = hands.first();
    assert_eq!(hands.press(x, y), [Said::Picked(0)]);
    assert_eq!(hands.press(x + 80.0, y), [Said::Picked(2)]);
    assert_eq!(hands.press(x, y + 40.0), [Said::Picked(8)]);

    for (column, more) in [(0.0, true), (1.0, false)] {
        hands.down(x + column * 40.0, y);
        std::thread::sleep(Duration::from_millis(460));
        slint::platform::update_timers_and_animations();
        hands.up(x + column * 40.0, y);
        let expected = if more { Said::Held(0) } else { Said::Picked(1) };
        assert_eq!(hands.said.take(), [expected], "a long press on tile {column}");
    }
}

#[test]
fn the_tones_are_above_the_emoji() {
    start();
    let hands = Hands::new();
    hands.picker.set_tones(ModelRc::from([
        face(250, 200, 60),
        face(250, 220, 190),
        face(225, 185, 145),
        face(190, 145, 105),
        face(155, 100, 60),
        face(90, 65, 50),
    ]));
    // Those of the third row, in the middle of the window.
    hands.picker.set_toned_x(180.0);
    hands.picker.set_toned_y(208.0);
    hands.picker.set_toned(27);
    hands.settle();
    let top = SIZE.1 - hands.picker.get_visible_height();
    let y = top + 208.0 - 23.0;
    assert_eq!(hands.press(190.0 - 100.0, y), [Said::Tone(0)]);
    assert_eq!(hands.press(190.0 + 100.0, y), [Said::Tone(5)]);
    // A press beside it only takes the tones away.
    let (x, y) = hands.first();
    assert_eq!(hands.press(x, y), []);
    assert_eq!(hands.picker.get_toned(), -1);
    assert_eq!(hands.press(x, y), [Said::Picked(0)]);
}

#[test]
fn the_keys_are_enough() {
    start();
    let hands = Hands::new();
    assert_eq!(hands.key(Key::Return), [Said::Picked(0)], "the first one");
    assert_eq!(hands.key("c"), [Said::Searched("c".into())]);
    assert_eq!(hands.key("a"), [Said::Searched("ca".into())]);
    assert_eq!(hands.key(Key::LeftArrow), [], "the cursor moves in the text");
    assert_eq!(hands.key(Key::DownArrow), [Said::Step(0, 1)]);
    hands.picker.set_hot(4);
    assert_eq!(hands.key(Key::RightArrow), [Said::Step(1, 0)]);
    assert_eq!(hands.key(Key::LeftArrow), [Said::Step(-1, 0)]);
    assert_eq!(hands.key(Key::UpArrow), [Said::Step(0, -1)]);
    assert_eq!(hands.key(Key::Return), [Said::Picked(4)]);
    hands.picker.set_toned(4);
    assert_eq!(hands.key(Key::Escape), []);
    assert_eq!(hands.picker.get_toned(), -1);
    assert_eq!(hands.key(Key::Escape), [Said::Searched(String::new())]);
    assert_eq!(hands.key(Key::Escape), [Said::Dismissed]);
}

#[test]
fn the_list_scrolls_only_as_far_as_it_goes() {
    start();
    let hands = Hands::new();
    let height = hands.picker.get_visible_height();
    assert!(height > 250.0, "{height}");
    hands.picker.invoke_scroll_to(300.0);
    assert_eq!(hands.picker.get_top(), 300.0);
    hands.picker.invoke_scroll_to(9000.0);
    assert_eq!(hands.picker.get_top(), 1200.0 - height);
    hands.picker.invoke_reveal(40.0, 80.0);
    assert_eq!(hands.picker.get_top(), 40.0);
    hands.picker.invoke_reveal(60.0, 100.0);
    assert_eq!(hands.picker.get_top(), 40.0, "it is in sight already");
    hands.picker.invoke_scroll_to(-5.0);
    assert_eq!(hands.picker.get_top(), 0.0);
    let (x, y) = (170.0, 300.0);
    let position = LogicalPosition::new(x, y);
    hands.send(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: -60.0 });
    assert_eq!(hands.picker.get_top(), 60.0);
}

#[test]
fn every_state_has_a_picture() {
    start();
    let hands = Hands::new();
    let picker = &hands.picker;
    for language in LANGUAGES {
        slint::select_bundled_translation(language).unwrap();
        for (theme, theme_name) in THEMES {
            picker.global::<Theme>().set_kind(theme);
            picker.global::<Theme>().set_fill_opacity(0.86);
            let language = if language.is_empty() { "en" } else { language };
            let save = |state: &str| {
                hands.settle();
                if std::env::var_os("NIMB_SNAPSHOT_DIR").is_some() {
                    // The colours of a theme come with an animation.
                    std::thread::sleep(Duration::from_millis(200));
                    hands.settle();
                }
                let pixels = hands.draw();
                let first = pixels[pixels.len() / 2];
                assert!(pixels.iter().any(|pixel| *pixel != first), "{state} is empty");
                save_picture(&pixels, &format!("picker-{state}-{theme_name}-{language}"));
            };
            save("list");
            picker.set_hot(3);
            picker.set_allowed(false);
            save("not-allowed");
            picker.set_copied(true);
            save("copied");
            picker.set_copied(false);
            picker.set_allowed(true);
            picker.set_hot(-1);
            picker.set_tones(ModelRc::from([
                face(250, 200, 60),
                face(250, 220, 190),
                face(225, 185, 145),
                face(190, 145, 105),
                face(155, 100, 60),
                face(90, 65, 50),
            ]));
            picker.set_toned_x(300.0);
            picker.set_toned_y(208.0);
            picker.set_toned(30);
            save("tones");
            picker.set_toned(-1);
            picker.set_state(PickerState::Nothing);
            picker.set_query("something long that nobody has ever looked for".into());
            save("nothing");
            picker.set_query("".into());
            picker.set_state(PickerState::List);
        }
    }
}

fn save_picture(pixels: &[Rgb8Pixel], name: &str) {
    let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") else { return };
    let (width, height) = (SIZE.0 * SCALE, SIZE.1 * SCALE);
    let mut file = format!("P6 {width} {height} 255\n").into_bytes();
    file.extend(pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
    fs::write(Path::new(&folder).join(format!("{name}.ppm")), file).unwrap();
}
