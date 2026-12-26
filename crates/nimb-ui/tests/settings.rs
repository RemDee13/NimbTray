//! The offer to delete the clipboard history after it was switched off, the donation button, and
//! numbers, texts and keys that the user types.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use nimb_ui::{
    AwakeOptions, NoticeOptions, Options, Settings, ShortcutOf, Shortcuts, Theme, WheelOptions,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, PlatformError, SharedString, VecModel,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const MODULES_PAGE: i32 = 2;
const CLIPBOARD_PAGE: i32 = 4;
const ABOUT_PAGE: i32 = 6;
const AWAKE_PAGE: i32 = 7;
const NOTICES_PAGE: i32 = 10;
const WHEEL_PAGE: i32 = 11;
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

/// A page of the settings, with a mouse and a keyboard.
struct Hands {
    settings: Settings,
}

impl Hands {
    fn new(page: i32) -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let settings = Settings::new().unwrap();
        WINDOW.take().unwrap().set_size(LogicalSize::new(SIZE.0, SIZE.1));
        settings.show().unwrap();
        settings.global::<Theme>().set_reduce_motion(true);
        settings.set_page(page);
        nimb_ui::settle(settings.window());
        Self { settings }
    }

    fn press(&self, (x, y): (i32, i32)) {
        let position = LogicalPosition::new(x as f32, y as f32);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.settings.window().dispatch_event_with_result(event).unwrap();
        }
        nimb_ui::settle(self.settings.window());
    }

    fn write(&self, text: &str) {
        for letter in text.chars() {
            self.key(letter);
        }
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        for event in
            [WindowEvent::KeyPressed { text: text.clone() }, WindowEvent::KeyReleased { text }]
        {
            self.settings.window().dispatch_event_with_result(event).unwrap();
        }
        nimb_ui::settle(self.settings.window());
    }

    /// The first place from the top left where a press and `write` have an effect.
    fn find(&self, works: impl Fn() -> bool) -> (i32, i32) {
        let places = (40..SIZE.1 as i32).step_by(12);
        let mut places = places.flat_map(|y| (200..632).step_by(16).map(move |x| (x, y)));
        places
            .find(|place| {
                self.press(*place);
                works()
            })
            .expect("nothing answers")
    }
}

/// Finds the field with a number nobody can pick from the ready ones, and types others into it.
fn check_field(hands: &Hands, picked: &Cell<i32>, maximum: i32, patient: bool) {
    let place = hands.find(|| {
        hands.write("4");
        hands.key(Key::Return);
        picked.get() == 4
    });
    // The old number is selected, so the new one takes its place.
    hands.press(place);
    hands.write("12");
    assert_eq!(picked.get(), if patient { 4 } else { 12 }, "while it is typed");
    hands.key(Key::Return);
    assert_eq!(picked.get(), 12);
    // Leaving the field is enough, also when the window closes.
    hands.press(place);
    hands.write("14");
    hands.settings.invoke_finish_typing();
    nimb_ui::settle(hands.settings.window());
    assert_eq!(picked.get(), 14, "a closed window forgets the number");
    // Too much, and nothing at all.
    hands.press(place);
    hands.write(&(maximum + 1).to_string());
    hands.key(Key::Return);
    assert!(picked.get() <= maximum, "{} is more than {maximum}", picked.get());
    hands.press(place);
    hands.write("0");
    hands.key(Key::Return);
    assert_ne!(picked.get(), 0, "an empty number is not \"never\"");
}

#[test]
fn a_typed_number_of_days_counts_only_at_the_end() {
    let hands = Hands::new(CLIPBOARD_PAGE);
    let picked = Rc::new(Cell::new(30));
    hands.settings.global::<Options>().on_pick_keep_for({
        let (picked, settings) = (picked.clone(), hands.settings.as_weak());
        move |days| {
            picked.set(days);
            settings.unwrap().global::<Options>().set_keep_for(days);
        }
    });
    check_field(&hands, &picked, 365, true);
}

#[test]
fn a_battery_level_can_be_typed() {
    let hands = Hands::new(AWAKE_PAGE);
    let picked = Rc::new(Cell::new(20));
    let options = hands.settings.global::<AwakeOptions>();
    options.set_battery(true);
    options.on_pick_stop_below({
        let (picked, settings) = (picked.clone(), hands.settings.as_weak());
        move |level| {
            picked.set(level);
            settings.unwrap().global::<AwakeOptions>().set_stop_below(level);
        }
    });
    nimb_ui::settle(hands.settings.window());
    check_field(&hands, &picked, 99, false);
}

#[test]
fn the_seconds_of_a_notification_can_be_typed() {
    let hands = Hands::new(NOTICES_PAGE);
    let picked = Rc::new(Cell::new(5));
    hands.settings.global::<NoticeOptions>().on_pick_stay({
        let (picked, settings) = (picked.clone(), hands.settings.as_weak());
        move |seconds| {
            picked.set(seconds);
            settings.unwrap().global::<NoticeOptions>().set_stay(seconds);
        }
    });
    check_field(&hands, &picked, 600, false);
}

#[test]
fn quick_texts_are_typed_and_shortcuts_recorded() {
    let hands = Hands::new(WHEEL_PAGE);
    let settings = &hands.settings;
    let options = settings.global::<WheelOptions>();
    options.set_full(true);
    options.set_phrases(Rc::new(VecModel::from(vec!["On my way".into()])).into());
    let shortcuts = settings.global::<Shortcuts>();
    shortcuts.set_available(true);
    let recorded = Rc::new(Cell::new(ShortcutOf::Nothing));
    shortcuts.on_record({
        let recorded = recorded.clone();
        move |of| recorded.set(of)
    });
    let texts = Rc::new(RefCell::new(Vec::new()));
    options.on_change_phrase({
        let texts = texts.clone();
        move |index, text| texts.borrow_mut().push((index, text.to_string()))
    });
    nimb_ui::settle(settings.window());
    hands.find(|| recorded.get() == ShortcutOf::Wheel);
    // Every letter counts, so a window that closes loses nothing.
    hands.find(|| {
        hands.write("!");
        !texts.borrow().is_empty()
    });
    let (index, text) = texts.take().remove(0);
    assert_eq!(index, 0);
    assert!(text.len() == "On my way".len() + 1 && text.contains('!'), "{text}");
}
