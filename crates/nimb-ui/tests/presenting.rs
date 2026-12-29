//! The window with the keys that others see.
//!
//! `NIMB_SNAPSHOT_DIR=/tmp/shots cargo test -p nimb-ui --test presenting` writes pictures of it.

#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, fs, path::Path, rc::Rc, time::Duration};

use nimb_ui::{KeyCap, KeyLook, KeysWindow, Theme};
use slint::{
    Color, ComponentHandle, LogicalPosition, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    platform::{
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const SCALE: f32 = 2.0;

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

    fn duration_since_start(&self) -> Duration {
        Duration::ZERO
    }
}

fn caps(keys: &[(&str, i32)]) -> ModelRc<KeyCap> {
    let cap = |(text, times): &(&str, i32)| KeyCap { text: (*text).into(), times: *times };
    ModelRc::from(&*keys.iter().map(cap).collect::<Vec<_>>())
}

struct Keys {
    keys: KeysWindow,
    window: Rc<MinimalSoftwareWindow>,
}

impl Keys {
    fn new() -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let keys = KeysWindow::new().unwrap();
        let window = WINDOW.take().unwrap();
        keys.global::<Theme>().set_pace(0.0);
        keys.set_lit(true);
        let scale = WindowEvent::ScaleFactorChanged { scale_factor: SCALE };
        keys.window().dispatch_event_with_result(scale).unwrap();
        keys.show().unwrap();
        Self { keys, window }
    }

    fn size(&self) -> (f32, f32) {
        nimb_ui::settle(self.keys.window());
        (self.keys.get_wide(), self.keys.get_high())
    }

    /// Draws it on a ground that is neither black nor white. Returns the pixels in one row.
    fn draw(&self, name: &str) -> (usize, Vec<Rgb8Pixel>) {
        let (width, height) = self.size();
        self.window.window().set_size(LogicalSize::new(width, height));
        slint::platform::update_timers_and_animations();
        let size = self.window.window().size();
        let wide = size.width as usize;
        let mut pixels = vec![Rgb8Pixel::new(120, 140, 170); wide * size.height as usize];
        self.window.request_redraw();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, wide);
        });
        if let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") {
            let mut file = format!("P6 {} {} 255\n", size.width, size.height).into_bytes();
            file.extend(pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
            fs::write(Path::new(&folder).join(format!("keys-{name}.ppm")), file).unwrap();
        }
        (wide, pixels)
    }

    /// Nothing may be cut off at the sides. The glass goes to the very edge.
    fn has_room(&self, name: &str) -> bool {
        let (wide, pixels) = self.draw(name);
        let same = |x: usize| {
            pixels.chunks(wide).all(|row| {
                row[x].r.abs_diff(row[0].r) < 90 || self.keys.get_look() == KeyLook::Caps
            })
        };
        same(wide - 1)
    }
}

const LOOKS: [(KeyLook, &str); 3] =
    [(KeyLook::Glass, "glass"), (KeyLook::Caps, "caps"), (KeyLook::Plain, "plain")];

#[test]
fn every_line_has_room_for_its_keys() {
    let keys = Keys::new();
    let lines = [
        ("one", caps(&[("⌘", 1)])),
        ("shortcut", caps(&[("⌃", 1), ("⌥", 1), ("⇧", 1), ("⌘", 1), ("K", 3)])),
        ("words", caps(&[("Ctrl", 1), ("Shift", 1), ("Page Down", 12)])),
        ("text", caps(&[("Привет, это проверка", 1), ("⏎", 1), ("⌫", 24)])),
    ];
    let tones = [("white", 0xffffff), ("orange", 0xff9447), ("blue", 0x00_33_99)];
    for (look, look_name) in LOOKS {
        keys.keys.set_look(look);
        for (tone_name, tone) in tones {
            keys.keys.set_tone(Color::from_argb_encoded(0xff00_0000 | tone));
            for (name, line) in &lines {
                keys.keys.set_caps(line.clone());
                assert!(keys.has_room(&format!("{look_name}-{tone_name}-{name}")), "{name}");
            }
        }
    }
}

/// A sign that the font of the system does not have leaves its key empty.
#[test]
fn every_sign_is_drawn() {
    let keys = Keys::new();
    keys.keys.set_look(KeyLook::Plain);
    // Everywhere else the other keys have words.
    let signs = if cfg!(target_os = "macos") {
        "⌘⌃⌥⇧⇪⏎⌫⌦←→↑↓↖↘"
    } else {
        "←→↑↓"
    };
    for sign in signs.chars() {
        keys.keys.set_caps(caps(&[(&sign.to_string(), 1)]));
        let (_, pixels) = keys.draw(&format!("sign-{}", sign as u32));
        let drawn = pixels.iter().filter(|pixel| pixel.r > 240 && pixel.g > 240).count();
        assert!(drawn > 60, "{sign} has {drawn} light pixels");
    }
}

#[test]
fn it_grows_with_its_size_and_with_what_is_typed() {
    let keys = Keys::new();
    keys.keys.set_caps(caps(&[("⌘", 1), ("S", 1)]));
    for (look, name) in LOOKS {
        keys.keys.set_look(look);
        keys.keys.set_zoom(1.0);
        let (width, height) = keys.size();
        keys.keys.set_zoom(2.5);
        let (wide, high) = keys.size();
        assert!((2.1..2.7).contains(&(wide / width)), "{name}: {width} and {wide}");
        assert!((2.1..2.7).contains(&(high / height)), "{name}: {height} and {high}");
        keys.keys.set_zoom(0.5);
        assert!(keys.size().0 < width, "{name}");
    }
    keys.keys.set_zoom(1.0);
    keys.keys.set_look(KeyLook::Glass);
    let before = keys.size();
    keys.keys.set_caps(caps(&[("⌘", 1), ("S", 5)]));
    let after = keys.size();
    assert!(after.0 > before.0, "the number needs room");
    assert_eq!(after.1, before.1, "and the line is as high as it was");
}

#[test]
fn a_password_is_a_lock_and_nothing_else() {
    let keys = Keys::new();
    keys.keys.set_secret(true);
    let mut sizes = Vec::new();
    for line in [caps(&[]), caps(&[("secret", 1), ("⏎", 1)])] {
        keys.keys.set_caps(line);
        sizes.push((keys.size(), keys.draw("lock").1));
    }
    assert!(sizes[0] == sizes[1], "not even its length can be seen");
}

#[test]
fn the_example_can_be_moved() {
    let keys = Keys::new();
    keys.keys.set_caps(caps(&[("⌘", 1), ("⇧", 1), ("4", 1)]));
    keys.draw("example");
    let said = Rc::new(RefCell::new(Vec::new()));
    keys.keys.on_dragged({
        let said = said.clone();
        move |right, down| said.borrow_mut().push((right, down))
    });
    keys.keys.on_dropped({
        let said = said.clone();
        move || said.borrow_mut().push((0.0, 0.0))
    });
    let send = |event| keys.keys.window().dispatch_event_with_result(event).unwrap();
    let pull = || {
        let (from, to) = (LogicalPosition::new(20.0, 20.0), LogicalPosition::new(32.0, 15.0));
        let button = PointerEventButton::Left;
        send(WindowEvent::PointerMoved { position: from });
        send(WindowEvent::PointerPressed { position: from, button });
        send(WindowEvent::PointerMoved { position: to });
        send(WindowEvent::PointerReleased { position: to, button });
        said.take()
    };
    assert_eq!(pull(), [], "the audience cannot move it");
    keys.keys.set_movable(true);
    keys.draw("example");
    assert_eq!(pull(), [(12.0, -5.0), (0.0, 0.0)]);
}
