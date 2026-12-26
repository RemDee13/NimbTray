//! The offer to delete the clipboard history after it was switched off, and the donation button.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use nimb_ui::{Options, Settings, Theme};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, PlatformError,
    platform::{
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const MODULES_PAGE: i32 = 2;
const ABOUT_PAGE: i32 = 6;
/// The size in settings.slint.
const SIZE: (f32, f32) = (640.0, 576.0);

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
fn a_history_that_is_off_is_deleted_only_after_a_second_press() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let settings = Settings::new().unwrap();
    WINDOW.take().unwrap().set_size(LogicalSize::new(SIZE.0, SIZE.1));
    settings.show().unwrap();
    settings.global::<Theme>().set_reduce_motion(true);
    settings.set_page(MODULES_PAGE);
    let options = settings.global::<Options>();
    let deleted = Rc::new(Cell::new(0));
    options.on_clear_history({
        let deleted = deleted.clone();
        move || deleted.set(deleted.get() + 1)
    });

    let press = |x: f32, y: f32| {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            settings.window().dispatch_event_with_result(event).unwrap();
        }
        nimb_ui::settle(settings.window());
    };
    // The offer is the first thing in its row. Its button ends before `RIGHT`, whatever its label.
    const LEFT: i32 = 184 + 24;
    const RIGHT: i32 = LEFT + 190;
    let ask = |y: i32| press((LEFT + 20) as f32, y as f32);
    // Asks in every place from top to bottom, and tries every answer from left to right.
    let find = || {
        (0..SIZE.1 as i32).step_by(10).find_map(|y| {
            ask(y);
            let answers = (RIGHT..616).step_by(10);
            let delete = answers.into_iter().find(|x| {
                press(*x as f32, y as f32);
                deleted.take() > 0
            });
            delete.map(|x| (x, y))
        })
    };
    let set = |on: bool, entries: i32| {
        options.set_clipboard(on);
        options.set_history_length(entries);
        nimb_ui::settle(settings.window());
    };
    for language in ["", "ru", "xx"] {
        slint::select_bundled_translation(language).unwrap();
        set(true, 3);
        assert_eq!(find(), None, "{language}: the history is in use");
        set(false, 0);
        assert_eq!(find(), None, "{language}: nothing is stored");
        set(false, 3);
        let (delete, y) = find().expect("the history cannot be deleted");

        // A double click on the offer, wherever its button was hit.
        ask(y);
        for x in (LEFT..RIGHT).step_by(5) {
            press(x as f32, y as f32);
        }
        assert_eq!(deleted.get(), 0, "{language}: a double click deletes the history");
        let needed = settings.get_content_min_height();
        assert!(needed <= SIZE.1, "{language}: the question needs {needed} of {}", SIZE.1);

        // From the right, the other answer comes first and takes the question away.
        for x in (delete..616).rev().step_by(5) {
            press(x as f32, y as f32);
        }
        assert_eq!(deleted.get(), 0, "{language}: the history cannot be kept");
        ask(y);
        press(delete as f32, y as f32);
        assert_eq!(deleted.take(), 1, "{language}: the offer is gone after the other answer");
    }
}

#[test]
fn the_donation_button_is_large_and_near_the_top() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let settings = Settings::new().unwrap();
    WINDOW.take().unwrap().set_size(LogicalSize::new(SIZE.0, SIZE.1));
    settings.show().unwrap();
    settings.set_page(ABOUT_PAGE);
    nimb_ui::settle(settings.window());
    let pressed = Rc::new(Cell::new(0));
    settings.global::<Options>().on_donate({
        let pressed = pressed.clone();
        move || pressed.set(pressed.get() + 1)
    });
    let answers = |x: i32, y: i32| {
        let position = LogicalPosition::new(x as f32, y as f32);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            settings.window().dispatch_event_with_result(event).unwrap();
        }
        pressed.take() == 1
    };
    let middle = 184 + (640 - 184) / 2;
    let rows: Vec<i32> = (0..SIZE.1 as i32).step_by(4).filter(|y| answers(middle, *y)).collect();
    assert!((12..=16).contains(&rows.len()), "{rows:?}");
    assert!(rows[0] < 100, "{rows:?}");
    let columns = (184..640).step_by(4).filter(|x| answers(*x, rows[6])).count();
    assert!(columns * 4 > 380, "{columns}");
}
