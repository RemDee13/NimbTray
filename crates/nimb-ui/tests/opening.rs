//! Steps a clock through the movement of the island and of the opening panel.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use nimb_ui::{Clips, Notes, PageKind, Panel, Rest, Typing, settle};
use slint::{
    ComponentHandle, LogicalSize, PlatformError, Window,
    platform::{
        Platform, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType},
    },
};

thread_local! {
    static NOW: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    static WINDOW: Cell<Option<Rc<MinimalSoftwareWindow>>> = const { Cell::new(None) };
}

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOW.set(Some(window.clone()));
        Ok(window)
    }

    fn duration_since_start(&self) -> Duration {
        NOW.get()
    }
}

fn wait(milliseconds: u64) {
    NOW.set(NOW.get() + Duration::from_millis(milliseconds));
    slint::platform::update_timers_and_animations();
}

fn resize(window: &Window, width: f32, height: f32) {
    let size = LogicalSize::new(width, height);
    window.dispatch_event_with_result(WindowEvent::Resized { size }).unwrap();
}

fn draw(window: &MinimalSoftwareWindow, width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![PremultipliedRgbaColor::default(); width * height];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    pixels.iter().map(|pixel| pixel.alpha).collect()
}

/// Whether something is drawn in the four corners, and in the middle of the four sides.
fn outline(alpha: &[u8], width: usize) -> ([bool; 4], [bool; 4]) {
    let bottom = alpha.len() - width;
    let middle = bottom / width / 2 * width;
    (
        [0, width - 1, bottom, alpha.len() - 1].map(|at| alpha[at] > 0),
        [width / 2, middle, middle + width - 1, bottom + width / 2].map(|at| alpha[at] > 0),
    )
}

const ROUND: ([bool; 4], [bool; 4]) = ([false; 4], [true; 4]);

#[test]
fn the_panel_grows_out_of_the_island() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.show().unwrap();
    resize(panel.window(), 640.0, 300.0);
    panel.set_mouth(200.0);
    // The size of the window arrives just before the first opening and must not be animated.
    let shape = || (panel.get_shape_width(), panel.get_shape_height());
    assert_eq!(shape(), (200.0, 0.0));

    panel.set_open(true);
    shape();
    wait(60);
    let (width, height) = shape();
    assert!((201.0..640.0).contains(&width) && (1.0..300.0).contains(&height), "{width} {height}");
    wait(1000);
    assert_eq!(shape(), (640.0, 300.0));
    assert_eq!(outline(&draw(&window, 640, 300), 640), ROUND, "all corners are alike");

    // Closing in the middle of opening goes on from there, without a jump.
    panel.set_open(false);
    shape();
    wait(60);
    let half = shape();
    panel.set_open(true);
    assert_eq!(shape(), half);
    wait(1000);
    assert_eq!(shape(), (640.0, 300.0));
    panel.set_open(false);
    shape();
    wait(1000);
    assert_eq!(shape(), (200.0, 0.0));
}

#[test]
fn letters_typed_while_the_panel_comes_out_are_kept() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let typed = Rc::new(RefCell::new(String::new()));
    let keep = |typed: &Rc<RefCell<String>>| {
        let typed = typed.clone();
        move |text| *typed.borrow_mut() = String::from(text)
    };
    panel.global::<Notes>().set_current(0);
    panel.global::<Notes>().on_edited(keep(&typed));
    panel.global::<Clips>().on_search(keep(&typed));
    let press = |text: &str| {
        for event in [
            WindowEvent::KeyPressed { text: text.into() },
            WindowEvent::KeyReleased { text: text.into() },
        ] {
            panel.window().dispatch_event_with_result(event).unwrap();
            slint::platform::update_timers_and_animations();
        }
    };
    for page in [PageKind::Notes, PageKind::Clipboard, PageKind::Notes] {
        panel.global::<Notes>().set_text("".into());
        panel.global::<Clips>().set_query("".into());
        typed.borrow_mut().clear();
        panel.set_page(page);
        panel.show().unwrap();
        resize(panel.window(), 640.0, 392.0);
        panel.set_open(true);
        panel.global::<Typing>().set_wanted(true);
        wait(16);
        settle(panel.window());
        press("a");
        wait(60);
        settle(panel.window());
        press("b");
        wait(1000);
        settle(panel.window());
        assert_eq!(*typed.borrow(), "ab", "{page:?}");
        press("c");
        assert_eq!(*typed.borrow(), "abc", "{page:?}");

        panel.set_open(false);
        panel.invoke_stop_typing();
        wait(1000);
        settle(panel.window());
        press("d");
        assert_eq!(*typed.borrow(), "abc", "nothing listens in a closed panel");
        panel.hide().unwrap();
    }
}

#[test]
fn the_island_grows_only_under_the_pointer() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let rest = Rest::new().unwrap();
    let window = WINDOW.take().unwrap();
    // How many points of the middle row and of the middle column are black.
    let black = |width: usize, height: usize| {
        let alpha = draw(&window, width, height);
        let row = alpha.iter().skip(height / 2 * width).take(width);
        let column = alpha.iter().skip(width / 2).step_by(width);
        (row.filter(|a| **a > 0).count(), column.filter(|a| **a > 0).count())
    };
    let shape = |width: f32, height: f32| {
        rest.set_shape_width(width);
        rest.set_shape_height(height);
    };
    shape(180.0, 38.0);
    rest.set_rest_height(38.0);
    rest.show().unwrap();
    resize(rest.window(), 180.0, 38.0);
    assert_eq!(black(180, 38), (0, 0), "around a camera nothing is drawn at rest");
    rest.set_capsule(true);
    assert_eq!(black(180, 38), (180, 38), "a capsule is always there");
    assert_eq!(outline(&draw(&window, 180, 38), 180), ROUND);

    // The window gets its largest size at once, and the shape moves inside it.
    rest.set_capsule(false);
    resize(rest.window(), 194.0, 43.0);
    shape(194.0, 43.0);
    black(194, 43);
    wait(60);
    let (width, _) = black(194, 43);
    assert!((181..194).contains(&width), "{width}");
    wait(1000);
    assert_eq!(black(194, 43), (194, 43));
    assert_eq!(outline(&draw(&window, 194, 43), 194), ROUND);
    shape(180.0, 38.0);
    black(194, 43);
    wait(1000);
    assert_eq!(black(194, 43), (0, 0), "nothing is left after the pointer has gone");
}
