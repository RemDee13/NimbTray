//! The menu of the icon in the menu bar and the wheel around the pointer.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case.
#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, fs, path::Path, rc::Rc};

use nimb_ui::{BarMenu, Theme, ThemeKind, Wheel, WheelItem, WheelKind};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, ModelRc, PlatformError, Rgb8Pixel, SharedString,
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
/// The width in bar_menu.rs.
const MENU_WIDTH: f32 = 292.0;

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

#[test]
fn the_menu_has_room_for_every_text() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let menu = BarMenu::new().unwrap();
    let window = WINDOW.take().unwrap();
    menu.global::<Theme>().set_reduce_motion(true);
    menu.show().unwrap();
    menu.set_open(true);
    for language in LANGUAGES {
        slint::select_bundled_translation(language).unwrap();
        for full in [true, false] {
            menu.set_awake_available(full);
            menu.set_awake(full);
            menu.set_notices(!full);
            menu.set_wheel_available(full);
            menu.set_shortcut(if full { "⌃⌥⇧⌘F12".into() } else { "".into() });
            menu.set_new_version(if full { "10.20.30".into() } else { "".into() });
            resize(&window, MENU_WIDTH, 1.0);
            nimb_ui::settle(menu.window());
            let height = menu.get_content_height();
            resize(&window, MENU_WIDTH, height);
            nimb_ui::settle(menu.window());
            let case = format!("menu-{full}-{language}");
            assert!(menu.get_content_min_width() <= MENU_WIDTH, "{case}");
            assert!((menu.get_content_height() - height).abs() < 0.5, "{case}");
            assert!((menu.get_shape_height() - height).abs() < 0.5, "{case}");
            for (kind, theme) in THEMES {
                menu.global::<Theme>().set_kind(kind);
                save(&window, &format!("{case}-{theme}"));
            }
        }
    }
}

fn items(count: usize) -> ModelRc<WheelItem> {
    let kinds = [
        WheelKind::Emoji,
        WheelKind::Phrases,
        WheelKind::Notes,
        WheelKind::Timer,
        WheelKind::Awake,
        WheelKind::Panel,
        WheelKind::Clipboard,
        WheelKind::Link,
        WheelKind::Keys,
        WheelKind::Settings,
    ];
    let item = |kind: &WheelKind| WheelItem {
        kind: *kind,
        label: match kind {
            WheelKind::Link => "github.com/some/very/long/address".into(),
            WheelKind::Keys => "⌃⌥⇧⌘F12".into(),
            _ => SharedString::default(),
        },
        ..WheelItem::default()
    };
    ModelRc::from(&*kinds[..count].iter().map(item).collect::<Vec<_>>())
}

#[test]
fn the_wheel_answers_to_a_direction() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let picked = Rc::new(RefCell::new(Vec::new()));
    let places = Rc::new(RefCell::new(Vec::new()));
    for count in [0, 1, 2, 3, 6, 10] {
        let wheel = Wheel::new().unwrap();
        let window = WINDOW.take().unwrap();
        wheel.global::<Theme>().set_reduce_motion(true);
        wheel.on_picked({
            let picked = picked.clone();
            move |index| picked.borrow_mut().push(index)
        });
        wheel.on_dismissed({
            let picked = picked.clone();
            move || picked.borrow_mut().push(-1)
        });
        places.replace(vec![(0.0, 0.0, 0.0); count + 1]);
        wheel.on_moved({
            let places = places.clone();
            move |index, x, y, width, _, _| places.borrow_mut()[index as usize] = (x, y, width)
        });
        wheel.set_items(items(count));
        let side = wheel.get_side();
        resize(&window, side, side);
        wheel.show().unwrap();
        wheel.set_open(true);
        nimb_ui::settle(wheel.window());
        draw(&window);
        draw(&window);

        let glass = places.borrow().clone();
        let circle = |(x, y, width): (f32, f32, f32)| (x + width / 2.0, y + width / 2.0, width);
        for (index, first) in glass.iter().enumerate() {
            let (x, y, width) = circle(*first);
            assert!(width > 50.0, "{count}: piece {index} has no glass: {first:?}");
            assert!(first.0 >= 0.0 && first.0 + width <= side, "{count}: {index} is cut");
            assert!(first.1 >= 0.0 && first.1 + width <= side, "{count}: {index} is cut");
            for second in &glass[index + 1..] {
                let (other_x, other_y, other) = circle(*second);
                let gap = (x - other_x).hypot(y - other_y) - (width + other) / 2.0;
                assert!(gap > 4.0, "{count}: {first:?} and {second:?} touch");
            }
        }

        let press = |x: f32, y: f32| {
            let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
            ] {
                wheel.window().dispatch_event_with_result(event).unwrap();
            }
            picked.take()
        };
        for (index, place) in glass[..count].iter().enumerate() {
            let (x, y, _) = circle(*place);
            assert_eq!(press(x, y), [index as i32], "{count}: a press on the drop");
            // Beyond it as well, almost at the edge.
            let further = |along: f32| side / 2.0 + (along - side / 2.0) * 1.2;
            assert_eq!(press(further(x), further(y)), [index as i32], "{count}: and behind it");
        }
        assert_eq!(press(side / 2.0, side / 2.0), [-1], "{count}: the middle closes it");

        for language in LANGUAGES {
            slint::select_bundled_translation(language).unwrap();
            if let Some((x, y, _)) = glass[..count].last().map(|place| circle(*place)) {
                let position = LogicalPosition::new(x, y);
                let event = WindowEvent::PointerMoved { position };
                wheel.window().dispatch_event_with_result(event).unwrap();
            }
            for (kind, theme) in THEMES {
                wheel.global::<Theme>().set_kind(kind);
                save(&window, &format!("wheel-{count}-{language}-{theme}"));
            }
        }
    }
}

#[test]
fn the_texts_take_the_place_of_the_wheel() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let wheel = Wheel::new().unwrap();
    let window = WINDOW.take().unwrap();
    wheel.global::<Theme>().set_reduce_motion(true);
    let picked = Rc::new(RefCell::new(Vec::new()));
    wheel.on_picked_phrase({
        let picked = picked.clone();
        move |index| picked.borrow_mut().push(index)
    });
    wheel.on_edit_phrases({
        let picked = picked.clone();
        move || picked.borrow_mut().push(-1)
    });
    wheel.set_items(items(6));
    let side = wheel.get_side();
    resize(&window, side, side);
    wheel.show().unwrap();
    wheel.set_open(true);
    for count in [0, 3, 20] {
        let text = |index: usize| match index {
            0 => SharedString::from("Thank you, I will look at it today and come back to you!"),
            _ => slint::format!("Text number {index}"),
        };
        wheel.set_phrases(ModelRc::from(&*(0..count).map(text).collect::<Vec<_>>()));
        wheel.set_listing(true);
        nimb_ui::settle(wheel.window());
        draw(&window);
        for y in (0..side as i32).step_by(6) {
            let position = LogicalPosition::new(side / 2.0, y as f32);
            let button = PointerEventButton::Left;
            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
            ] {
                wheel.window().dispatch_event_with_result(event).unwrap();
            }
        }
        let mut found = picked.take();
        found.dedup();
        let shown: Vec<_> = (0..count as i32).chain([-1]).collect();
        if count < 8 {
            assert_eq!(found, shown);
        } else {
            assert!(shown.starts_with(&found) && found.len() >= 7, "{found:?}");
        }
        for language in LANGUAGES {
            slint::select_bundled_translation(language).unwrap();
            for (kind, theme) in THEMES {
                wheel.global::<Theme>().set_kind(kind);
                save(&window, &format!("texts-{count}-{language}-{theme}"));
            }
        }
        // Back to the wheel, not out of it.
        let text = SharedString::from(Key::Escape);
        wheel.window().dispatch_event_with_result(WindowEvent::KeyPressed { text }).unwrap();
        assert!(!wheel.get_listing(), "Escape leaves the texts");
    }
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
    let mut pixels = vec![Rgb8Pixel::new(96, 128, 168); width * height];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    (width, height, pixels)
}

/// A picture that needs no library.
fn save(window: &Rc<MinimalSoftwareWindow>, name: &str) {
    let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") else { return };
    if !name.contains(&std::env::var("NIMB_SNAPSHOT_CASES").unwrap_or_default()) {
        return;
    }
    // The colours of a theme come with an animation.
    draw(window);
    std::thread::sleep(std::time::Duration::from_millis(200));
    let (width, height, pixels) = draw(window);
    let mut file = format!("P6 {width} {height} 255\n").into_bytes();
    file.extend(pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
    fs::write(Path::new(&folder).join(format!("{name}.ppm")), file).unwrap();
}
