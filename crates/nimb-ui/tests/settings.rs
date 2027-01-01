//! The offer to delete the clipboard history, the donation button, the search, and numbers, texts and
//! keys that the user types.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use nimb_ui::{
    AwakeOptions, BarOptions, BarReading, ComputerOptions, ComputerSwitch, CountdownOptions,
    DiskChoice, DisplayLine, Happening, HappeningLine, HomeLine, HomePart, LogOptions, MenuPart,
    NoticeOptions, NoticeSource, Options, OrderLine, PanelOptions, PauseKind, PauseState, Pauses,
    ProgramOptions, QuickOptions, Settings, SettingsPage, ShortcutOf, Shortcuts, Theme,
    WheelOptions, WorkOptions,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc, PlatformError, SharedString,
    VecModel,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

/// The size in settings.slint.
const SIZE: (f32, f32) = (760.0, 660.0);
/// Where the list of pages ends and the page begins.
const SIDE: i32 = 206;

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
fn the_history_is_deleted_only_after_a_second_press() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let settings = Settings::new().unwrap();
    WINDOW.take().unwrap().set_size(LogicalSize::new(SIZE.0, SIZE.1));
    settings.show().unwrap();
    settings.global::<Theme>().set_pace(0.0);
    settings.set_page(SettingsPage::Clipboard);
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
    // The offer is at the right end of its row, and the answers are at the left end.
    const RIGHT: i32 = SIZE.0 as i32 - 50;
    let ask = |y: i32| press(RIGHT as f32, y as f32);
    // Asks in every place from top to bottom, and tries every answer from left to right.
    let find = || {
        (0..SIZE.1 as i32).step_by(10).find_map(|y| {
            ask(y);
            let delete = (SIDE + 20..SIDE + 200).step_by(10).find(|x| {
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
        set(true, 0);
        assert_eq!(find(), None, "{language}: nothing is stored");
        set(false, 3);
        find().expect("a history that is off cannot be deleted");
        set(true, 3);
        let (delete, y) = find().expect("the history cannot be deleted");

        // A double click on the offer, wherever its button was hit.
        ask(y);
        for x in (RIGHT - 60..RIGHT + 20).step_by(5) {
            press(x as f32, y as f32);
        }
        assert_eq!(deleted.get(), 0, "{language}: a double click deletes the history");

        // From the right, the other answer comes first and takes the question away.
        for x in (delete..RIGHT).rev().step_by(5) {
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
    settings.set_page(SettingsPage::About);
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
    let middle = SIDE + (SIZE.0 as i32 - SIDE) / 2;
    let rows: Vec<i32> = (0..SIZE.1 as i32).step_by(4).filter(|y| answers(middle, *y)).collect();
    assert!((12..=16).contains(&rows.len()), "{rows:?}");
    assert!(rows[0] < 100, "{rows:?}");
    let columns = (SIDE..SIZE.0 as i32).step_by(4).filter(|x| answers(*x, rows[6])).count();
    assert!(columns * 4 > 380, "{columns}");
}

/// A page of the settings, with a mouse and a keyboard.
struct Hands {
    settings: Settings,
}

impl Hands {
    fn new(page: SettingsPage) -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let settings = Settings::new().unwrap();
        WINDOW.take().unwrap().set_size(LogicalSize::new(SIZE.0, SIZE.1));
        settings.show().unwrap();
        settings.global::<Theme>().set_pace(0.0);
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

    /// Turns the wheel over the page.
    fn scroll(&self, delta_y: f32) {
        let position = LogicalPosition::new(SIZE.0 - 100.0, SIZE.1 / 2.0);
        let wheel = WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y };
        self.settings.window().dispatch_event_with_result(wheel).unwrap();
        nimb_ui::settle(self.settings.window());
    }

    /// Presses along a line down the page and tells where something answered.
    fn press_down<T: PartialEq>(&self, x: i32, answer: impl Fn() -> Option<T>) -> Vec<(T, i32)> {
        let mut places: Vec<(T, i32)> = Vec::new();
        for y in (40..SIZE.1 as i32).step_by(6) {
            self.press((x, y));
            if let Some(answer) = answer()
                && places.last().is_none_or(|(last, _)| *last != answer)
            {
                places.push((answer, y));
            }
        }
        places
    }

    /// Holds the first place and lets go at the second one.
    fn drag(&self, from: (i32, i32), to: (i32, i32)) {
        let send = |event| {
            self.settings.window().dispatch_event_with_result(event).unwrap();
        };
        let at = |part: i32| {
            let way = |from: i32, to: i32| (from + (to - from) * part / 8) as f32;
            LogicalPosition::new(way(from.0, to.0), way(from.1, to.1))
        };
        let button = PointerEventButton::Left;
        send(WindowEvent::PointerMoved { position: at(0) });
        send(WindowEvent::PointerPressed { position: at(0), button });
        for part in 1..=8 {
            send(WindowEvent::PointerMoved { position: at(part) });
        }
        send(WindowEvent::PointerReleased { position: at(8), button });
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
        let mut places =
            places.flat_map(|y| (SIDE + 14..SIZE.0 as i32 - 8).step_by(16).map(move |x| (x, y)));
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
    let hands = Hands::new(SettingsPage::Clipboard);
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
fn a_typed_number_is_not_lost_with_its_page() {
    let hands = Hands::new(SettingsPage::Clipboard);
    let settings = &hands.settings;
    let picked = Rc::new(Cell::new(30));
    let options = settings.global::<Options>();
    nimb_ui::connect_search(&options);
    options.on_pick_keep_for({
        let (picked, settings) = (picked.clone(), settings.as_weak());
        move |days| {
            picked.set(days);
            settings.unwrap().global::<Options>().set_keep_for(days);
        }
    });
    let place = hands.find(|| {
        hands.write("4");
        hands.key(Key::Return);
        picked.get() == 4
    });
    hands.press(place);
    hands.write("14");
    assert_eq!(picked.get(), 4);
    hands.press((SIDE / 2, 90));
    assert_ne!(settings.get_page(), SettingsPage::Clipboard);
    assert_eq!(picked.get(), 14, "another page from the list");

    settings.set_page(SettingsPage::Clipboard);
    nimb_ui::settle(settings.window());
    hands.press(place);
    hands.write("15");
    settings.invoke_turn_to(SettingsPage::About);
    nimb_ui::settle(settings.window());
    assert_eq!(settings.get_page(), SettingsPage::About);
    assert_eq!(picked.get(), 15, "another page from outside");
}

#[test]
fn another_page_ends_the_wait_for_keys() {
    let hands = Hands::new(SettingsPage::Shortcuts);
    let shortcuts = hands.settings.global::<Shortcuts>();
    let asked = Rc::new(Cell::new(None));
    shortcuts.on_record({
        let asked = asked.clone();
        move |of| asked.set(Some(of))
    });
    hands.settings.invoke_turn_to(SettingsPage::About);
    assert_eq!(asked.get(), None, "nobody was waiting");
    shortcuts.set_recording(ShortcutOf::Panel);
    hands.settings.invoke_turn_to(SettingsPage::Shortcuts);
    assert_eq!(asked.take(), Some(ShortcutOf::Nothing));
    hands.settings.invoke_finish_typing();
    assert_eq!(asked.get(), Some(ShortcutOf::Nothing), "the window closes");
}

#[test]
fn a_battery_level_can_be_typed() {
    let hands = Hands::new(SettingsPage::Awake);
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
fn the_room_on_the_disk_can_be_typed() {
    let hands = Hands::new(SettingsPage::System);
    let picked = Rc::new(Cell::new(25));
    hands.settings.global::<ComputerOptions>().on_pick_low_disk({
        let (picked, settings) = (picked.clone(), hands.settings.as_weak());
        move |gigabytes| {
            picked.set(gigabytes);
            settings.unwrap().global::<ComputerOptions>().set_low_disk(gigabytes);
        }
    });
    check_field(&hands, &picked, 999, true);
}

#[test]
fn every_reading_has_its_switch() {
    let hands = Hands::new(SettingsPage::System);
    let page = hands.settings.global::<ComputerOptions>();
    page.set_temperatures_available(true);
    let pressed: Rc<RefCell<Vec<ComputerSwitch>>> = Rc::default();
    page.on_set({
        let pressed = pressed.clone();
        move |switch, _| pressed.borrow_mut().push(switch)
    });
    nimb_ui::settle(hands.settings.window());
    let mut seen = Vec::new();
    // The page is longer than the window.
    for _ in 0..2 {
        for y in (60..SIZE.1 as i32).step_by(8) {
            hands.press((SIZE.0 as i32 - 60, y));
        }
        for switch in pressed.take() {
            if !seen.contains(&switch) {
                seen.push(switch);
            }
        }
        hands.scroll(-400.0);
    }
    let all = [
        ComputerSwitch::Processor,
        ComputerSwitch::Memory,
        ComputerSwitch::Disk,
        ComputerSwitch::Network,
        ComputerSwitch::Temperatures,
        ComputerSwitch::NetworkDisks,
        ComputerSwitch::WarnDisk,
        ComputerSwitch::WarnHot,
        ComputerSwitch::WarnMemory,
    ];
    assert_eq!(seen, all);
}

#[test]
fn each_disk_has_a_switch() {
    let hands = Hands::new(SettingsPage::System);
    let page = hands.settings.global::<ComputerOptions>();
    let disk =
        |name: &str, here| DiskChoice { name: name.into(), here, on: here, ..Default::default() };
    page.set_disks(ModelRc::from([disk("Macintosh HD", true), disk("Backup", false)]));
    let allowed = Rc::new(RefCell::new(None));
    page.on_allow_disk({
        let allowed = allowed.clone();
        move |name, on| {
            allowed.replace(Some((name.to_string(), on)));
        }
    });
    nimb_ui::settle(hands.settings.window());
    let places = hands.press_down(SIZE.0 as i32 - 50, || allowed.take());
    let pressed: Vec<_> = places.into_iter().map(|(what, _)| what).collect();
    assert_eq!(pressed, [("Macintosh HD".to_owned(), false), ("Backup".to_owned(), true)]);
}

#[test]
fn the_seconds_of_a_notification_can_be_typed() {
    let hands = Hands::new(SettingsPage::Notices);
    hands.scroll(-400.0);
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
fn a_pause_is_typed_in_seconds_with_a_fraction() {
    let hands = Hands::new(SettingsPage::Panel);
    let picked = Rc::new(Cell::new(1));
    let page = hands.settings.global::<PanelOptions>();
    page.on_pick_open_after({
        let (picked, settings) = (picked.clone(), hands.settings.as_weak());
        move |tenths| {
            picked.set(tenths);
            settings.unwrap().global::<PanelOptions>().set_open_after(tenths);
        }
    });
    let place = hands.find(|| {
        hands.write("4");
        hands.key(Key::Return);
        picked.get() == 40
    });
    for language in ["", "ru"] {
        slint::select_bundled_translation(language).unwrap();
        let typed =
            [("0.3", 3), ("1,2", 12), (".7", 7), ("2.4", 24), (",8", 8), ("0", 0), ("3", 30)];
        for (text, tenths) in typed {
            hands.press(place);
            hands.write(text);
            hands.key(Key::Return);
            assert_eq!(picked.get(), tenths, "{language}: {text}");
            // A look at it changes nothing.
            hands.press(place);
            hands.key(Key::Return);
            assert_eq!(picked.get(), tenths, "{language}: {text} is shown as something else");
        }
        hands.press(place);
        hands.write("5.1");
        hands.key(Key::Return);
        assert!(picked.get() <= 50, "{} is too long", picked.get());
    }
}

#[test]
fn a_language_is_picked_from_a_list() {
    let hands = Hands::new(SettingsPage::General);
    let options = hands.settings.global::<Options>();
    options.set_language(0);
    let picked = Rc::new(Cell::new(None));
    options.on_pick_language({
        let picked = picked.clone();
        move |index| picked.set(Some(index))
    });
    // The list opens under the first line, and each of its lines is another language.
    let x = SIZE.0 as i32 - 130;
    let opens = |y| {
        hands.press((x, y));
        hands.key(Key::DownArrow);
        hands.key(Key::Return);
        picked.take() == Some(1)
    };
    let field = (60..200).step_by(6).find(|y| opens(*y)).unwrap();
    hands.press((x, field));
    hands.key(Key::Escape);
    hands.key(Key::Return);
    assert_eq!(picked.take(), None, "Escape changes nothing");
    let mut seen = Vec::new();
    for y in (field + 20..field + 130).step_by(6) {
        hands.press((x, field));
        assert_eq!(picked.take(), None);
        hands.press((x, y));
        seen.extend(picked.take().filter(|index| seen.last() != Some(index)));
        hands.key(Key::Escape);
    }
    assert_eq!(seen, [0, 1, 2]);
}

#[test]
fn a_display_loses_its_island_and_gets_it_back() {
    let hands = Hands::new(SettingsPage::Panel);
    let page = hands.settings.global::<PanelOptions>();
    page.set_follows_pointer(true);
    page.set_display(3);
    let line =
        |name: &str| DisplayLine { name: name.into(), size: "1920 × 1080".into(), on: true };
    let lines = Rc::new(VecModel::from(vec![line("Built-in"), line("Desk"), line("Wall")]));
    page.set_displays(lines.clone().into());
    let switched = Rc::new(Cell::new(None));
    page.on_allow_display({
        let (switched, lines) = (switched.clone(), lines.clone());
        move |index, on| {
            let mut line = lines.row_data(index as usize).unwrap();
            line.on = on;
            lines.set_row_data(index as usize, line);
            switched.set(Some((index, on)));
        }
    });
    nimb_ui::settle(hands.settings.window());
    let places = hands.press_down(SIZE.0 as i32 - 50, || switched.take());
    let mut switches = places.iter().map(|((index, _), y)| (*index, *y)).collect::<Vec<_>>();
    switches.dedup_by_key(|(index, _)| *index);
    let found: Vec<_> = switches.iter().map(|(index, _)| *index).collect();
    assert_eq!(found, [0, 1, 2], "each has a switch of its own");
    lines.set_vec(vec![line("Built-in"), line("Desk"), line("Wall")]);
    for on in [false, true] {
        hands.press((SIZE.0 as i32 - 50, switches[1].1));
        assert_eq!(switched.take(), Some((1, on)));
    }
}

#[test]
fn the_lines_of_the_home_page_are_moved_and_switched() {
    let hands = Hands::new(SettingsPage::Panel);
    let settings = &hands.settings;
    let page = settings.global::<PanelOptions>();
    let parts = [
        HomePart::Readings,
        HomePart::Music,
        HomePart::Levels,
        HomePart::Quick,
        HomePart::Awake,
        HomePart::Timer,
        HomePart::Limits,
    ];
    let lines = Rc::new(VecModel::from(parts.map(|part| HomeLine { part, shown: true }).to_vec()));
    page.set_lines(lines.clone().into());
    page.on_move_line({
        let lines = lines.clone();
        move |from, to| {
            let line = lines.remove(from as usize);
            lines.insert(to as usize, line);
        }
    });
    let switched = Rc::new(Cell::new(None));
    page.on_show_line({
        let switched = switched.clone();
        move |part, on| switched.set(Some((part, on)))
    });
    nimb_ui::settle(settings.window());
    let order = || lines.iter().map(|line| line.part).collect::<Vec<_>>();

    // Every line has its own switch at the right end.
    let places = hands.press_down(SIZE.0 as i32 - 50, || {
        let (part, on) = switched.take()?;
        assert!(!on, "it was on");
        Some(part)
    });
    assert_eq!(places.iter().map(|(part, _)| *part).collect::<Vec<_>>(), parts);
    assert_eq!(order(), parts, "a press moves nothing");

    // The third line goes to the top by hand, and the first one to the end.
    let drag = |from, to| hands.drag((SIDE + 120, from), (SIDE + 120, to));
    drag(places[2].1, places[0].1 - 30);
    use HomePart::{Awake, Levels, Limits, Music, Quick, Readings, Timer};
    assert_eq!(order(), [Levels, Readings, Music, Quick, Awake, Timer, Limits]);
    drag(places[0].1, places[6].1 + 60);
    assert_eq!(order(), [Readings, Music, Quick, Awake, Timer, Limits, Levels]);
}

#[test]
fn the_quick_buttons_are_moved_switched_and_removed() {
    let hands = Hands::new(SettingsPage::Quick);
    let settings = &hands.settings;
    let page = settings.global::<QuickOptions>();
    let line = |name: &str| OrderLine {
        title: name.into(),
        checked: true,
        removable: name == "Own",
        ..OrderLine::default()
    };
    let lines = Rc::new(VecModel::from(["One", "Two", "Own"].map(line).to_vec()));
    page.set_lines(lines.clone().into());
    page.on_move({
        let lines = lines.clone();
        move |from, to| {
            let line = lines.remove(from as usize);
            lines.insert(to as usize, line);
        }
    });
    let told = Rc::new(Cell::new(None));
    page.on_show({
        let told = told.clone();
        move |index, on| told.set(Some((index, on)))
    });
    let removed = Rc::new(Cell::new(None));
    page.on_remove({
        let removed = removed.clone();
        move |index| removed.set(Some(index))
    });
    nimb_ui::settle(settings.window());
    let places = hands.press_down(SIZE.0 as i32 - 50, || told.take());
    let switched: Vec<_> = places.iter().map(|(answer, _)| *answer).collect();
    assert_eq!(switched, [(0, false), (1, false), (2, false)]);

    // Only what the user has added has a cross, and it is beside the switch.
    let mut crossed = Vec::new();
    for (_, y) in &places {
        for x in (SIZE.0 as i32 - 130..SIZE.0 as i32 - 70).step_by(6) {
            hands.press((x, *y));
            crossed.extend(removed.take());
        }
    }
    crossed.dedup();
    assert_eq!(crossed, [2]);

    hands.drag((SIDE + 120, places[2].1), (SIDE + 120, places[0].1 - 30));
    let order: Vec<_> = lines.iter().map(|line| line.title.to_string()).collect();
    assert_eq!(order, ["Own", "One", "Two"]);
}

#[test]
fn the_tabs_have_an_order_and_home_always_stays() {
    let hands = Hands::new(SettingsPage::Panel);
    let page = hands.settings.global::<PanelOptions>();
    let line = |(name, fixed): (&str, bool)| OrderLine {
        title: name.into(),
        checked: true,
        fixed,
        ..OrderLine::default()
    };
    let tabs = [("Home", true), ("Timer", false), ("Notes", false)];
    page.set_tabs(slint::ModelRc::from(tabs.map(line)));
    let told = Rc::new(Cell::new(None));
    page.on_show_tab({
        let told = told.clone();
        move |index, on| told.set(Some((index, on)))
    });
    nimb_ui::settle(hands.settings.window());
    hands.scroll(-2000.0);
    let places = hands.press_down(SIZE.0 as i32 - 50, || told.take());
    let switched: Vec<_> = places.iter().map(|(answer, _)| *answer).collect();
    assert_eq!(switched, [(1, false), (2, false)]);
}

#[test]
fn the_readings_of_the_menu_bar_are_moved_switched_and_chosen() {
    let hands = Hands::new(SettingsPage::Bar);
    let settings = &hands.settings;
    let page = settings.global::<BarOptions>();
    let readings = [BarReading::Processor, BarReading::Battery, BarReading::Limits];
    let faces: Vec<_> =
        readings.iter().map(|reading| page.invoke_face(*reading, true, 0)).collect();
    let options: Vec<_> = faces.iter().map(|face| face.options.row_count()).collect();
    assert_eq!(options, [0, 2, 3]);
    page.set_readings(ModelRc::from(readings));
    page.set_faces(ModelRc::from(&*faces));
    let done = Rc::new(RefCell::new(Vec::new()));
    let note = |what: &'static str| {
        let done = done.clone();
        move |reading, number: i32| done.borrow_mut().push((what, reading, number))
    };
    let (switched, picked) = (note("switch"), note("pick"));
    page.on_show_line(move |reading, on| switched(reading, on.into()));
    page.on_pick_option(picked);
    let moved = Rc::new(Cell::new(None));
    page.on_move_line({
        let moved = moved.clone();
        move |from, to| moved.set(Some((from, to)))
    });
    nimb_ui::settle(settings.window());

    // Every line has a switch at its right end, also behind a choice.
    let places = hands.press_down(SIZE.0 as i32 - 50, || {
        let (what, reading, on) = done.borrow_mut().pop()?;
        assert_eq!((what, on), ("switch", 0));
        Some(reading)
    });
    assert_eq!(places.iter().map(|(reading, _)| *reading).collect::<Vec<_>>(), readings);
    // The choices are to the left of it, each with all of its options.
    let choices = |line: usize| {
        let mut picked = Vec::new();
        for x in (SIDE + 120..SIZE.0 as i32 - 80).step_by(6) {
            hands.press((x, places[line].1));
            let mut done = done.borrow_mut();
            let options = done.drain(..).filter(|(what, ..)| *what == "pick");
            picked.extend(options.map(|(_, reading, option)| (reading, option)));
        }
        picked.dedup();
        picked
    };
    assert_eq!(choices(0), []);
    assert_eq!(choices(1), [(BarReading::Battery, 0), (BarReading::Battery, 1)]);
    assert_eq!(choices(2), [0, 1, 2].map(|option| (BarReading::Limits, option)));

    let name = |line: usize| (SIDE + 90, places[line].1);
    hands.drag(name(2), (SIDE + 90, places[0].1 - 30));
    assert_eq!(moved.take(), Some((2, 0)));
}

#[test]
fn only_readings_that_are_shown_have_a_limit() {
    let hands = Hands::new(SettingsPage::Bar);
    let page = hands.settings.global::<BarOptions>();
    let picked = Rc::new(Cell::new(0));
    page.on_pick_battery_low({
        let (picked, settings) = (picked.clone(), hands.settings.as_weak());
        move |minutes| {
            picked.set(minutes);
            settings.unwrap().global::<BarOptions>().set_battery_low(minutes);
        }
    });
    let without = hands.settings.get_page_min_height();
    page.set_battery(true);
    nimb_ui::settle(hands.settings.window());
    assert!(hands.settings.get_page_min_height() > without + 60.0);
    check_field(&hands, &picked, 600, true);
}

#[test]
fn the_shelf_is_cleared_with_one_press_or_with_two() {
    let hands = Hands::new(SettingsPage::Shelf);
    let page = hands.settings.global::<WorkOptions>();
    hands.settings.global::<Options>().set_shelf(true);
    page.set_shelf_length(3);
    let cleared = Rc::new(Cell::new(0));
    page.on_clear_shelf({
        let cleared = cleared.clone();
        move || cleared.set(cleared.get() + 1)
    });
    let press_right = || {
        for y in (40..SIZE.1 as i32).step_by(8) {
            hands.press((SIZE.0 as i32 - 60, y));
        }
    };
    page.set_ask_before_clearing(false);
    nimb_ui::settle(hands.settings.window());
    press_right();
    assert!(cleared.take() > 0, "one press is enough");
    page.set_ask_before_clearing(true);
    nimb_ui::settle(hands.settings.window());
    press_right();
    assert_eq!(cleared.get(), 0, "the question comes first");
    hands.find(|| cleared.get() > 0);
}

#[test]
fn the_look_follows_the_slider_and_is_kept_when_the_hand_lets_go() {
    let hands = Hands::new(SettingsPage::Appearance);
    let page = hands.settings.global::<ProgramOptions>();
    page.set_transparency(35);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let kept = Rc::new(Cell::new(0));
    page.on_move_transparency({
        let (seen, settings) = (seen.clone(), hands.settings.as_weak());
        move |value| {
            seen.borrow_mut().push(value);
            settings.unwrap().global::<ProgramOptions>().set_transparency(value);
        }
    });
    let sizes = Rc::new(RefCell::new(Vec::new()));
    page.on_move_size({
        let (sizes, settings) = (sizes.clone(), hands.settings.as_weak());
        move |value| {
            sizes.borrow_mut().push(value);
            settings.unwrap().global::<ProgramOptions>().set_size(value);
        }
    });
    page.on_keep_look({
        let kept = kept.clone();
        move || kept.set(kept.get() + 1)
    });
    // Where a press in the middle of the slider answers.
    let x = 560;
    let row = |values: &Rc<RefCell<Vec<i32>>>| {
        let values = values.clone();
        values.take();
        let rows = hands.press_down(x, move || values.take().last().map(|_| ()));
        rows.first().expect("no slider").1 + 10
    };
    let size = row(&sizes);
    // The first walk down the page has moved it to where the next one presses.
    page.set_transparency(35);
    let transparency = row(&seen);
    assert!(size < transparency);
    kept.set(0);
    seen.take();

    hands.drag((x, transparency), (x + 200, transparency));
    let moves = seen.take();
    assert!(moves.len() > 3, "it follows all the way: {moves:?}");
    assert!(moves.is_sorted(), "{moves:?}");
    assert_eq!(moves.last(), Some(&80), "the end is the most");
    assert_eq!(kept.take(), 1, "only the end is kept");
    hands.drag((x, transparency), (x - 200, transparency));
    assert_eq!(seen.take().last(), Some(&0));
    kept.set(0);

    // The keys go one by one, and a number is typed beside it.
    hands.key(Key::RightArrow);
    hands.key(Key::RightArrow);
    assert_eq!((seen.take(), kept.take()), (vec![1, 2], 2));
    hands.press((SIZE.0 as i32 - 64, transparency));
    hands.write("52");
    hands.key(Key::Return);
    assert_eq!(seen.take().last(), Some(&52));
    assert!(kept.take() > 0);
    hands.press((SIZE.0 as i32 - 64, size));
    hands.write("400");
    hands.key(Key::Return);
    assert!(sizes.take().iter().all(|size| (70..=150).contains(size)));
}

#[test]
fn an_accent_is_picked_or_typed() {
    let hands = Hands::new(SettingsPage::Appearance);
    let page = hands.settings.global::<ProgramOptions>();
    let accents = [0xff_ff9447_u32, 0xff_5b9dff, 0xff_4cc38a];
    let accents = accents.map(slint::Color::from_argb_encoded);
    page.set_accents(accents.as_slice().into());
    nimb_ui::settle(hands.settings.window());
    let (picked, typed) = (Rc::new(Cell::new(None)), Rc::new(RefCell::new(Vec::new())));
    page.on_pick_accent({
        let picked = picked.clone();
        move |index| picked.set(Some(index))
    });
    page.on_type_accent({
        let typed = typed.clone();
        move |text| {
            typed.borrow_mut().push(text.to_string());
            text.starts_with('#')
        }
    });
    let place = hands.find(|| picked.get().is_some());
    let mut seen = Vec::new();
    // As far as the field with the colour.
    for x in (place.0..SIZE.0 as i32 - 120).step_by(6) {
        hands.press((x, place.1 + 4));
        seen.extend(picked.take());
    }
    seen.dedup();
    assert_eq!(seen, [0, 1, 2]);
    hands.press((SIZE.0 as i32 - 60, place.1 + 4));
    hands.write("#123abc");
    hands.key(Key::Return);
    assert_eq!(typed.take(), ["#123abc"]);
}

#[test]
fn what_goes_on_is_moved_and_switched() {
    let hands = Hands::new(SettingsPage::Capsule);
    let page = hands.settings.global::<ProgramOptions>();
    use Happening::{Awake, Charger, Levels, Messages, Music, Timer, Work};
    let all = [Levels, Charger, Timer, Work, Messages, Music, Awake];
    page.set_lines(all.map(|what| HappeningLine { what, shown: true }).as_slice().into());
    let (moved, switched) = (Rc::new(Cell::new(None)), Rc::new(Cell::new(None)));
    page.on_move_line({
        let moved = moved.clone();
        move |from, to| moved.set(Some((from, to)))
    });
    page.on_show_line({
        let switched = switched.clone();
        move |what, on| switched.set(Some((what, on)))
    });
    hands.scroll(-400.0);
    let places = hands.press_down(SIZE.0 as i32 - 50, || {
        let (what, on) = switched.take()?;
        assert!(!on, "it was on");
        Some(what)
    });
    let found: Vec<_> = places.iter().map(|(what, _)| *what).collect();
    // The AI tasks offer more than on and off.
    assert_eq!(found, [Levels, Charger, Timer, Messages, Music, Awake]);
    let place = |what| places.iter().find(|(known, _)| *known == what).unwrap().1;
    hands.drag((SIDE + 120, place(Awake)), (SIDE + 120, place(Levels) - 30));
    assert_eq!(moved.take(), Some((6, 0)));
}

#[test]
fn the_rows_of_the_menu_are_moved_and_hidden() {
    let hands = Hands::new(SettingsPage::Bar);
    let settings = &hands.settings;
    let page = settings.global::<BarOptions>();
    let rows = [MenuPart::Awake, MenuPart::Timer, MenuPart::Clipboard];
    let faces = rows.map(|row| page.invoke_menu_face(row, row != MenuPart::Timer));
    assert!(!faces[0].faded && faces[1].faded && !faces[1].checked);
    page.set_menu(ModelRc::from(rows));
    page.set_menu_faces(ModelRc::from(faces));
    let (shown, moved) = (Rc::new(Cell::new(None)), Rc::new(Cell::new(None)));
    page.on_show_row({
        let shown = shown.clone();
        move |row, on| shown.set(Some((row, on)))
    });
    page.on_move_row({
        let moved = moved.clone();
        move |from, to| moved.set(Some((from, to)))
    });
    nimb_ui::settle(settings.window());
    hands.scroll(-4000.0);
    let places = hands.press_down(SIZE.0 as i32 - 50, || shown.take());
    let answers: Vec<_> = places.iter().map(|(answer, _)| *answer).collect();
    let wanted = [(rows[0], false), (rows[1], true), (rows[2], false)];
    assert_eq!(answers, wanted);
    hands.drag((SIDE + 120, places[2].1), (SIDE + 120, places[0].1 - 30));
    assert_eq!(moved.take(), Some((2, 0)));
}

#[test]
fn a_pause_is_seen_and_ends_in_the_settings() {
    let hands = Hands::new(SettingsPage::Notices);
    let pauses = hands.settings.global::<Pauses>();
    let stopped = Rc::new(Cell::new(None));
    pauses.on_stop({
        let stopped = stopped.clone();
        move |kind| stopped.set(Some(kind))
    });
    for (page, kind) in [
        (SettingsPage::Notices, PauseKind::Notices),
        (SettingsPage::Clipboard, PauseKind::Clipboard),
    ] {
        pauses.set_clipboard(PauseState::default());
        pauses.set_notices(PauseState::default());
        hands.settings.set_page(page);
        nimb_ui::settle(hands.settings.window());
        let state = |on, scheduled| PauseState {
            on,
            scheduled,
            choice: 1,
            left: 40,
            length: 0,
            until: "18:30".into(),
        };
        let without = hands.settings.get_page_min_height();
        pauses.set_notices(state(false, true));
        nimb_ui::settle(hands.settings.window());
        assert_eq!(hands.settings.get_page_min_height(), without, "the hours have their own row");
        pauses.set_notices(state(kind == PauseKind::Notices, false));
        pauses.set_clipboard(state(kind == PauseKind::Clipboard, false));
        nimb_ui::settle(hands.settings.window());
        assert!(hands.settings.get_page_min_height() > without + 30.0);
        let places = hands.press_down(SIZE.0 as i32 - 60, || stopped.take());
        assert_eq!(places.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(), [kind]);
    }
}

#[test]
fn quiet_hours_and_levels_are_typed() {
    let hands = Hands::new(SettingsPage::Notices);
    let page = hands.settings.global::<NoticeOptions>();
    page.set_battery(true);
    page.set_battery_full(true);
    page.set_quiet_hours(true);
    page.set_quiet_from("23:00".into());
    page.set_quiet_to("08:00".into());
    let numbers = Rc::new(RefCell::new(Vec::new()));
    let note = |name: &'static str| {
        let numbers = numbers.clone();
        move |value| numbers.borrow_mut().push((name, value))
    };
    page.on_pick_ai_after(note("AI"));
    page.on_pick_low(note("low"));
    page.on_pick_full(note("full"));
    let sources = Rc::new(Cell::new(None));
    page.on_set_source({
        let sources = sources.clone();
        move |source, on| sources.set(Some((source, on)))
    });
    nimb_ui::settle(hands.settings.window());
    let rows = hands.press_down(SIZE.0 as i32 - 50, || sources.take().map(|(source, _)| source));
    let row = |wanted| rows.iter().find(|(source, _)| *source == wanted).unwrap().1 + 6;
    let type_in = |source, text| {
        for x in (SIZE.0 as i32 - 180..SIZE.0 as i32 - 80).step_by(12) {
            hands.press((x, row(source)));
            hands.write(text);
            hands.key(Key::Return);
        }
    };
    type_in(NoticeSource::AiFinished, "0");
    type_in(NoticeSource::BatteryLow, "35");
    type_in(NoticeSource::BatteryFull, "90");
    let numbers = numbers.take();
    for wanted in [("AI", 0), ("low", 35), ("full", 90)] {
        assert!(numbers.contains(&wanted), "{wanted:?} is not in {numbers:?}");
    }

    let times = Rc::new(RefCell::new(Vec::new()));
    let note = |name: &'static str| {
        let times = times.clone();
        move |text: SharedString| {
            times.borrow_mut().push((name, text.to_string()));
            true
        }
    };
    page.on_type_quiet_from(note("from"));
    page.on_type_quiet_to(note("to"));
    hands.scroll(-600.0);
    for y in (SIZE.1 as i32 - 120..SIZE.1 as i32 - 20).step_by(12) {
        for x in (SIZE.0 as i32 - 260..SIZE.0 as i32 - 80).step_by(20) {
            hands.press((x, y));
            hands.write("7:30");
            hands.key(Key::Return);
        }
    }
    let times = times.take();
    for wanted in ["from", "to"] {
        assert!(times.contains(&(wanted, "7:30".into())), "{wanted} is not in {times:?}");
    }
}

#[test]
fn quick_lengths_are_added_and_taken_away() {
    let hands = Hands::new(SettingsPage::Timer);
    let page = hands.settings.global::<CountdownOptions>();
    let lengths = Rc::new(VecModel::from(vec![5, 15, 25, 60]));
    page.set_quick(lengths.clone().into());
    page.on_add_quick({
        let lengths = lengths.clone();
        move |minutes| lengths.push(minutes)
    });
    let removed = Rc::new(RefCell::new(Vec::new()));
    page.on_remove_quick({
        let removed = removed.clone();
        move |minutes| removed.borrow_mut().push(minutes)
    });
    nimb_ui::settle(hands.settings.window());
    let last = || lengths.iter().last().unwrap();
    let field = hands.find(|| {
        hands.write("7");
        hands.key(Key::Return);
        last() == 7
    });
    // The field is empty again, and the same number would only be a second one of its kind.
    hands.press(field);
    hands.write("90");
    assert_eq!(last(), 7, "while it is typed");
    hands.key(Key::Return);
    assert_eq!(last(), 90);
    removed.take();
    for x in (SIDE + 14..SIZE.0 as i32 - 8).step_by(12) {
        hands.press((x, field.1));
    }
    removed.borrow_mut().dedup();
    assert_eq!(*removed.borrow(), [5, 15, 25, 60, 7, 90]);
}

#[test]
fn the_text_of_pictures_has_its_choices() {
    let hands = Hands::new(SettingsPage::Clipboard);
    let page = hands.settings.global::<WorkOptions>();
    page.set_reads_available(true);
    page.set_reads(true);
    page.set_languages(ModelRc::from(["English".into(), "Русский".into()]));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = || {
        let seen = seen.clone();
        move |what: String| seen.borrow_mut().push(what)
    };
    let (reads, lines, language) = (log(), log(), log());
    page.on_set_reads(move |on| reads(format!("reads {on}")));
    page.on_pick_lines(move |index| lines(format!("lines {index}")));
    page.on_pick_language(move |index| language(format!("language {index}")));
    nimb_ui::settle(hands.settings.window());
    hands.scroll(-2000.0);
    let x = SIZE.0 as i32 - 60;
    for y in (40..SIZE.1 as i32).step_by(8) {
        hands.press((x, y));
        hands.key(Key::DownArrow);
        hands.key(Key::Return);
        if seen.borrow().iter().any(|what| what.starts_with("language")) {
            break;
        }
    }
    let mut seen = seen.take();
    seen.dedup();
    assert_eq!(seen, ["reads false", "lines 2", "language 1"]);
}

#[test]
fn the_entries_of_an_application_go_after_a_question() {
    let hands = Hands::new(SettingsPage::Clipboard);
    let page = hands.settings.global::<WorkOptions>();
    page.set_excluded(ModelRc::from(["Mail", "Chat", "Vault"].map(Into::into)));
    page.set_excluded_lengths(ModelRc::from([0, 14, 2]));
    let (deleted, removed) = (Rc::new(Cell::new(None)), Rc::new(Cell::new(None)));
    page.on_delete_entries({
        let deleted = deleted.clone();
        move |index| deleted.set(Some(index))
    });
    page.on_remove_app({
        let removed = removed.clone();
        move |index| removed.set(Some(index))
    });
    nimb_ui::settle(hands.settings.window());
    let crosses = hands.press_down(SIZE.0 as i32 - 46, || removed.take());
    assert_eq!(crosses.iter().map(|(index, _)| *index).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(deleted.get(), None);

    let press_line = |y: i32| {
        for x in (SIZE.0 as i32 - 240..SIZE.0 as i32 - 70).step_by(8) {
            hands.press((x, y));
        }
    };
    // The question starts a clock, which runs only here.
    let wait = || {
        slint::platform::update_timers_and_animations();
        std::thread::sleep(std::time::Duration::from_millis(520));
        slint::platform::update_timers_and_animations();
        nimb_ui::settle(hands.settings.window());
    };
    press_line(crosses[0].1 + 6);
    wait();
    press_line(crosses[0].1 + 6);
    assert_eq!(deleted.get(), None, "there is nothing to delete");
    let chat = crosses[1].1 + 6;
    press_line(chat);
    assert_eq!(deleted.get(), None, "the question comes first");
    press_line(chat);
    assert_eq!(deleted.get(), None, "a double click is no answer");
    wait();
    // The answers stand in the middle of a higher line.
    let answer = (0..30).step_by(6).find(|more| {
        press_line(chat + more);
        deleted.get().is_some()
    });
    assert_eq!((answer.is_some(), deleted.take(), removed.take()), (true, Some(1), None));
}

#[test]
fn an_application_is_typed_where_none_can_be_chosen() {
    let hands = Hands::new(SettingsPage::Clipboard);
    let page = hands.settings.global::<WorkOptions>();
    let typed = Rc::new(RefCell::new(SharedString::new()));
    page.on_type_app({
        let typed = typed.clone();
        move |name| {
            typed.replace(name);
        }
    });
    let place = hands.find(|| {
        hands.write("vault");
        hands.key(Key::Return);
        *typed.borrow() == "vault"
    });
    hands.press(place);
    hands.write("mail");
    hands.key(Key::Return);
    assert_eq!(*typed.borrow(), "mail", "the field was not empty again");
}

#[test]
fn keys_are_recorded_for_every_action() {
    let hands = Hands::new(SettingsPage::Shortcuts);
    let shortcuts = hands.settings.global::<Shortcuts>();
    shortcuts.set_available(true);
    shortcuts.set_microphone_available(true);
    hands.settings.global::<WheelOptions>().set_available(true);
    let asked = Rc::new(RefCell::new(Vec::new()));
    shortcuts.on_record({
        let asked = asked.clone();
        move |of| asked.borrow_mut().push(of)
    });
    nimb_ui::settle(hands.settings.window());
    for y in (40..SIZE.1 as i32).step_by(8) {
        hands.press((SIZE.0 as i32 - 60, y));
    }
    asked.borrow_mut().dedup();
    assert_eq!(
        *asked.borrow(),
        [
            ShortcutOf::Panel,
            ShortcutOf::Search,
            ShortcutOf::Wheel,
            ShortcutOf::Picker,
            ShortcutOf::Awake,
            ShortcutOf::Timer,
            ShortcutOf::Clipboard,
            ShortcutOf::Note,
            ShortcutOf::Microphone,
        ]
    );
}

#[test]
fn quick_texts_are_typed_and_shortcuts_recorded() {
    let hands = Hands::new(SettingsPage::Wheel);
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

#[test]
fn the_log_can_be_switched_off_copied_and_cleared() {
    let hands = Hands::new(SettingsPage::About);
    let page = hands.settings.global::<LogOptions>();
    page.set_filled(true);
    let done = Rc::new(Cell::new(None));
    let tell = |what: &'static str| {
        let done = done.clone();
        move || done.set(Some(what))
    };
    page.on_copy(tell("copy"));
    page.on_reveal(tell("show"));
    page.on_clear(tell("clear"));
    page.on_set_events({
        let done = done.clone();
        move |events| done.set(Some(if events { "events" } else { "errors" }))
    });
    page.on_set_on({
        let done = done.clone();
        move |on| done.set(Some(if on { "on" } else { "off" }))
    });
    nimb_ui::settle(hands.settings.window());
    let names = |x: i32| {
        let found = hands.press_down(x, || done.take());
        found.into_iter().map(|(what, _)| what).collect::<Vec<_>>()
    };
    // The buttons begin at the left edge of the surface, and the last one ends at the right.
    assert_eq!(names(SIDE + 60), ["copy"]);
    assert_eq!(names(SIDE + 130), ["show"]);
    let right = SIZE.0 as i32 - 24 - 13;
    assert_eq!(names(right - 170), ["errors"]);
    assert_eq!(names(right - 20), ["off", "events", "clear"]);
    page.set_on(false);
    nimb_ui::settle(hands.settings.window());
    assert_eq!(names(right - 20), ["on", "clear"], "without the choice, when it is off");
    page.set_filled(false);
    nimb_ui::settle(hands.settings.window());
    assert_eq!(names(SIDE + 60), [""; 0], "nothing is written, so there is nothing to copy");
}

#[test]
fn the_search_finds_a_page_by_what_is_on_it() {
    let hands = Hands::new(SettingsPage::General);
    let settings = &hands.settings;
    nimb_ui::connect_search(&settings.global::<Options>());
    settings.global::<WheelOptions>().set_available(true);
    slint::select_bundled_translation("ru").unwrap();
    nimb_ui::settle(settings.window());
    let search = (SIDE / 2, 22);
    for (text, page) in [
        ("буф", SettingsPage::Clipboard),
        ("ЭМОДЗИ", SettingsPage::Wheel),
        ("автомат", SettingsPage::General),
        ("кофе", SettingsPage::About),
        ("журнал", SettingsPage::About),
    ] {
        settings.set_page(SettingsPage::Shelf);
        hands.press(search);
        hands.write(text);
        hands.key(Key::Return);
        assert_eq!(settings.get_page(), page, "{text}");
        settings.set_query("".into());
    }
    hands.press(search);
    hands.write("щщщ");
    hands.key(Key::Return);
    assert_eq!(settings.get_page(), SettingsPage::About, "nothing is found, nothing happens");
}

/// On a small display the list is longer than the window.
#[test]
fn the_page_that_opens_is_in_sight_in_the_list() {
    let hands = Hands::new(SettingsPage::Calculator);
    let settings = &hands.settings;
    // Its line is the last one above "About", so a press there changes nothing only if it is seen.
    let last = (SIDE / 2, SIZE.1 as i32 - 41 - 20);
    hands.press(last);
    assert_eq!(settings.get_page(), SettingsPage::Calculator);
    for page in [SettingsPage::General, SettingsPage::Calculator] {
        settings.set_page(page);
        nimb_ui::settle(settings.window());
    }
    hands.press(last);
    assert_eq!(settings.get_page(), SettingsPage::Calculator);
    settings.set_page(SettingsPage::General);
    nimb_ui::settle(settings.window());
    hands.press((SIDE / 2, 90));
    assert_ne!(settings.get_page(), SettingsPage::Notices, "the list is back at its beginning");
}

#[test]
fn the_search_knows_no_case_and_no_order() {
    assert!(nimb_ui::matches("Clipboard Forget entries after", "forget CLIP"));
    assert!(nimb_ui::matches("Не засыпать", "ЗАСЫ"));
    assert!(nimb_ui::matches("anything", "  "));
    assert!(!nimb_ui::matches("Timer", "timer sound"));
}
