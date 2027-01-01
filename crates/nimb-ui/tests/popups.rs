//! The menu of the icon in the menu bar and the wheel around the pointer.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
};

use nimb_core::{language::Language, look::Colour, wheel::COLOURS};
use nimb_ui::{
    Awake, AwakeOptions, BarMenu, Cleaning, Clip, Clips, Controls, Countdown, CountdownMode,
    CountdownPart, CountdownPhase, LimitWindow, Limits, LimitsLine, LimitsProblem, MenuPart,
    MessageOptions, NoticeOptions, Options, PauseKind, PauseState, Pauses, PresentingOptions,
    ServiceCard, ServiceKind, SettingsPage, ShortcutKeys, Shortcuts, SlotKind, SoundOutput,
    StyleKind, Theme, ThemeKind, Tint, UpdateState, Updates, Wheel, WheelItem, WheelKind,
    WheelOptions,
};
use slint::{
    Color, ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc, PlatformError, Rgb8Pixel,
    SharedString,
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
const MENU_WIDTH: f32 = 340.0;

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

const PAGES: [(&str, SettingsPage); 8] = [
    ("awake", SettingsPage::Awake),
    ("notices", SettingsPage::Notices),
    ("timer", SettingsPage::Timer),
    ("limits", SettingsPage::Limits),
    ("sound", SettingsPage::Sound),
    ("capsule", SettingsPage::Capsule),
    ("wheel", SettingsPage::Wheel),
    ("clipboard", SettingsPage::Clipboard),
];

const ROWS: [MenuPart; 9] = [
    MenuPart::Awake,
    MenuPart::Notices,
    MenuPart::Timer,
    MenuPart::Limits,
    MenuPart::Sound,
    MenuPart::Capsule,
    MenuPart::Presenting,
    MenuPart::Wheel,
    MenuPart::Clipboard,
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mood {
    /// Everything runs, and every number is long.
    Busy,
    /// Something is wrong everywhere.
    Broken,
    /// Everything is off.
    Off,
}

fn pause(choice: i32, left: i32) -> PauseState {
    let until = if left < 0 { "" } else { "18:30" };
    PauseState { on: true, scheduled: false, choice, left, length: 1440, until: until.into() }
}

fn fill_menu(menu: &BarMenu, mood: Mood) {
    let (busy, on) = (mood == Mood::Busy, mood != Mood::Off);
    menu.set_rows(ModelRc::from(ROWS));
    menu.global::<PresentingOptions>().set_available(true);
    let pauses = menu.global::<Pauses>();
    pauses.set_notices(match mood {
        Mood::Busy => pause(4, 1439),
        Mood::Broken => PauseState { on: false, scheduled: true, ..pause(-1, 400) },
        Mood::Off => PauseState { on: false, ..pause(-1, -1) },
    });
    pauses.set_clipboard(match mood {
        Mood::Busy => pause(-1, 72),
        Mood::Broken => pause(3, -1),
        Mood::Off => PauseState { on: false, ..pause(-1, -1) },
    });
    let awake = menu.global::<Awake>();
    awake.set_choice(if busy { 4 } else { -1 });
    awake.set_left(if busy { 72 } else { -1 });
    awake.set_length(120);
    awake.set_until(if busy { "18:30".into() } else { "".into() });
    awake.set_low(if mood == Mood::Broken { 18 } else { 0 });
    awake.set_lid(true);
    let rules = menu.global::<AwakeOptions>();
    rules.set_battery(true);
    rules.set_has_lid(true);
    rules.set_lid_blocked(mood == Mood::Broken);
    rules.set_stop_below(20);
    let notices = menu.global::<NoticeOptions>();
    notices.set_size([1, 3, 0][mood as usize]);
    notices.set_on(mood != Mood::Off);
    let messages = menu.global::<MessageOptions>();
    messages.set_available(true);
    messages.set_on(mood == Mood::Busy);
    notices.set_battery(true);
    notices.set_timer(true);
    notices.set_ai_finished(true);
    let countdown = menu.global::<Countdown>();
    countdown.set_enabled(on);
    countdown.set_mode(if busy { CountdownMode::Pomodoro } else { CountdownMode::Timer });
    countdown.set_part(if busy { CountdownPart::Focus } else { CountdownPart::Timer });
    countdown.set_phase(
        [CountdownPhase::Running, CountdownPhase::Finished, CountdownPhase::Idle][mood as usize],
    );
    countdown.set_session(2);
    countdown.set_sessions(4);
    countdown.set_seconds(if busy { 10_760 } else { 0 });
    countdown.set_length(25);
    countdown.set_longest(180);
    countdown.set_share(0.6);
    let options = menu.global::<Options>();
    options.set_limits(on);
    options.set_controls(on);
    options.set_clipboard(on);
    options.set_history_length(if busy { 1240 } else { 0 });
    options.set_keep_for(14);
    options.set_style(if on { StyleKind::Island } else { StyleKind::Hidden });
    options.set_island_left(SlotKind::Processor);
    options.set_island_right(SlotKind::Battery);
    options.set_island_work(1);
    options.set_keys_available(true);
    options.set_keys_allowed(busy);
    menu.set_limits(LimitsLine {
        text: if busy { "Claude 8%".into() } else { "".into() },
        urgent: busy,
        reset: if busy { 40 } else { -1 },
        problem: if mood == Mood::Broken { LimitsProblem::SignedOut } else { LimitsProblem::None },
        kind: ServiceKind::Gemini,
        ..LimitsLine::default()
    });
    let window = |length, used| LimitWindow {
        length,
        used,
        current: true,
        reset: 220,
        even: 0.5,
        runs_out: if used > 0.8 { 130 } else { -1 },
        ..LimitWindow::default()
    };
    let windows = [window(300, 0.38), window(10_080, 0.92)];
    let card = |kind, problem| ServiceCard {
        kind,
        plan: "Max".into(),
        age: if busy { 2 } else { -1 },
        problem,
        windows: ModelRc::from(if busy { &windows[..] } else { &[] }),
        ..ServiceCard::default()
    };
    let limits = menu.global::<Limits>();
    limits.set_copied(-1);
    limits.set_enabled(on);
    limits.set_cards(ModelRc::from(&*match mood {
        Mood::Busy => vec![
            card(ServiceKind::Claude, LimitsProblem::None),
            card(ServiceKind::ChatGpt, LimitsProblem::None),
        ],
        Mood::Broken => vec![
            card(ServiceKind::Claude, LimitsProblem::SignedOut),
            card(ServiceKind::Gemini, LimitsProblem::Failed),
        ],
        Mood::Off => Vec::new(),
    }));
    let controls = menu.global::<Controls>();
    controls.set_volume_available(on);
    controls.set_volume(0.45);
    controls.set_brightness_available(on);
    controls.set_brightness(0.7);
    let output =
        |id: &str, name: &str| SoundOutput { id: id.into(), name: name.into(), worn: false };
    controls.set_outputs(ModelRc::from([
        output("1", "MacBook Air Speakers"),
        output("2", "Living room and kitchen, everything together"),
        output("3", "Headphones"),
    ]));
    controls.set_output("1".into());
    menu.set_output("MacBook Air Speakers".into());
    controls.set_mutes(true);
    controls.set_muted(mood == Mood::Broken);
    let wheel = menu.global::<WheelOptions>();
    wheel.set_available(true);
    wheel.set_fingers_available(true);
    wheel.set_four_fingers(true);
    wheel.set_enabled(on);
    wheel.set_allowed(busy);
    wheel.set_items(items(6));
    let texts = ["Thank you!", "I will look at it today and come back to you with an answer."];
    wheel.set_phrases(ModelRc::from(texts.map(Into::into)));
    let shortcuts = menu.global::<Shortcuts>();
    shortcuts.set_available(true);
    shortcuts.set_wheel(ShortcutKeys { keys: "⌃⌥⇧⌘F12".into(), taken: false });
    let clips = menu.global::<Clips>();
    clips.set_access_needed(mood == Mood::Broken);
    clips.set_items(ModelRc::from(
        &*(0..if busy { 30 } else { 0 })
            .map(|index| Clip {
                title: slint::format!("Entry number {index}, with a text longer than its line"),
                source: "Text editor".into(),
                age_unit: 1,
                age: index,
                pinned: index == 0,
                ..Clip::default()
            })
            .collect::<Vec<_>>(),
    ));
    let updates = menu.global::<Updates>();
    updates.set_version(if on { "10.20.30".into() } else { "".into() });
    updates.set_replaceable(busy);
    updates.set_command(if busy { "".into() } else { "brew upgrade nimbtray".into() });
    updates.set_state(if busy { UpdateState::Available } else { UpdateState::NotInstalled });
}

/// Gives the window the height that its content needs, as the application does.
fn fit(menu: &BarMenu, window: &MinimalSoftwareWindow) -> f32 {
    resize(window, MENU_WIDTH, 900.0);
    nimb_ui::settle(menu.window());
    let height = menu.get_content_height();
    resize(window, MENU_WIDTH, height);
    nimb_ui::settle(menu.window());
    assert!((menu.get_content_height() - height).abs() < 0.5, "the height changes itself");
    height
}

#[test]
fn the_menu_has_room_for_every_text() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let menu = BarMenu::new().unwrap();
    let window = WINDOW.take().unwrap();
    menu.global::<Theme>().set_pace(0.0);
    menu.show().unwrap();
    menu.set_open(true);
    let mut problems = Vec::new();
    for mood in [Mood::Busy, Mood::Broken, Mood::Off] {
        fill_menu(&menu, mood);
        for language in LANGUAGES {
            slint::select_bundled_translation(language).unwrap();
            let pages = PAGES.iter().map(|(name, page)| (*name, Some(*page)));
            for (name, page) in [("list", None)].into_iter().chain(pages) {
                menu.set_listing(page.is_none());
                menu.set_page(page.unwrap_or(SettingsPage::Awake));
                let height = fit(&menu, &window);
                let case = format!("menu-{name}-{mood:?}-{language}");
                let needed = menu.get_content_min_width();
                if needed > MENU_WIDTH {
                    problems.push(format!("{case}: needs {needed} of {MENU_WIDTH}"));
                }
                // A small display has about this much. Beyond it the menu scrolls.
                if height > 720.0 && language != "xx" {
                    problems.push(format!("{case}: {height} is too high"));
                }
                assert!((menu.get_shape_height() - height).abs() < 0.5, "{case}");
                for (kind, theme) in THEMES {
                    menu.global::<Theme>().set_kind(kind);
                    save(&window, &format!("{case}-{theme}"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn what_is_typed_in_the_menu_counts() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let menu = BarMenu::new().unwrap();
    let window = WINDOW.take().unwrap();
    menu.global::<Theme>().set_pace(0.0);
    menu.show().unwrap();
    menu.set_open(true);
    let picked = Rc::new(Cell::new(-1));
    menu.global::<Pauses>().on_pick_length({
        let (picked, menu) = (picked.clone(), menu.as_weak());
        move |kind, minutes| {
            assert_eq!(kind, PauseKind::Clipboard);
            picked.set(minutes);
            let state = PauseState { length: minutes, ..pause(4, minutes) };
            menu.unwrap().global::<Pauses>().set_clipboard(state);
        }
    });
    menu.global::<AwakeOptions>().on_pick_stop_below({
        let (picked, menu) = (picked.clone(), menu.as_weak());
        move |level| {
            picked.set(level);
            menu.unwrap().global::<AwakeOptions>().set_stop_below(level);
        }
    });
    let send = |event| {
        menu.window().dispatch_event_with_result(event).unwrap();
        nimb_ui::settle(menu.window());
    };
    let key = |key: Key| send(WindowEvent::KeyPressed { text: key.into() });
    let write = |text: &str| {
        text.chars().for_each(|letter| send(WindowEvent::KeyPressed { text: letter.into() }));
    };
    let press = |(x, y): (i32, i32)| {
        let (position, button) =
            (LogicalPosition::new(x as f32, y as f32), PointerEventButton::Left);
        send(WindowEvent::PointerMoved { position });
        send(WindowEvent::PointerPressed { position, button });
        send(WindowEvent::PointerReleased { position, button });
    };
    let show = |page| {
        menu.set_listing(false);
        menu.set_page(page);
        fit(&menu, &window)
    };
    // Below the head, where a press would leave the page.
    let find = |height: f32| {
        let places = (52..height as i32).step_by(8);
        let mut places =
            places.flat_map(|y| (14..MENU_WIDTH as i32 - 8).step_by(12).map(move |x| (x, y)));
        places
            .find(|place| {
                press(*place);
                write("4");
                key(Key::Return);
                picked.get() == 4
            })
            .expect("there is a field")
    };

    menu.global::<Clips>().set_enabled(true);
    menu.global::<Options>().set_clipboard(true);
    // The end of a pause has its place above the field, so there is one from the beginning.
    menu.global::<Pauses>().set_clipboard(pause(4, 72));
    let field = find(show(SettingsPage::Clipboard));
    key(Key::Escape);
    assert!(menu.get_listing(), "Return gives the keys back to the menu");
    show(SettingsPage::Clipboard);
    press(field);
    write("14");
    key(Key::Escape);
    assert!(menu.get_listing(), "Escape goes back to the list");
    assert_eq!(picked.get(), 14);

    menu.global::<Awake>().set_enabled(true);
    menu.global::<AwakeOptions>().set_battery(true);
    let field = find(show(SettingsPage::Awake));
    press(field);
    key(Key::Backspace);
    assert_eq!(picked.get(), 4, "an empty field does not mean \"never\"");
    write("0");
    assert_eq!(picked.get(), 0, "but a zero does");
}

#[test]
fn the_menu_has_the_rows_that_the_user_wants() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let menu = BarMenu::new().unwrap();
    let window = WINDOW.take().unwrap();
    menu.global::<Theme>().set_pace(0.0);
    menu.show().unwrap();
    menu.set_open(true);
    fill_menu(&menu, Mood::Busy);
    // Every press from the top to the bottom, and where it leads.
    let pages = |rows: &[MenuPart]| {
        menu.set_rows(ModelRc::from(rows));
        menu.set_listing(true);
        let height = fit(&menu, &window);
        let mut pages = Vec::new();
        // The buttons at the bottom lead nowhere here.
        for y in (0..height as i32 - 70).step_by(6) {
            click(&menu, 60.0, y as f32);
            if !menu.get_listing() {
                pages.push(menu.get_page());
                menu.set_listing(true);
                fit(&menu, &window);
            }
        }
        pages.dedup();
        pages
    };
    use MenuPart::{Awake, Clipboard, Limits, Notices, Timer};
    assert_eq!(
        pages(&[Clipboard, Timer, Awake]),
        [SettingsPage::Clipboard, SettingsPage::Timer, SettingsPage::Awake]
    );
    assert_eq!(pages(&[Limits, Notices]), [SettingsPage::Limits, SettingsPage::Notices]);
}

fn click(menu: &BarMenu, x: f32, y: f32) {
    let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        menu.window().dispatch_event_with_result(event).unwrap();
    }
    nimb_ui::settle(menu.window());
}

#[test]
fn a_pause_begins_and_ends_in_the_menu() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let menu = BarMenu::new().unwrap();
    let window = WINDOW.take().unwrap();
    menu.global::<Theme>().set_pace(0.0);
    menu.show().unwrap();
    menu.set_open(true);
    let done = Rc::new(RefCell::new(Vec::new()));
    let pauses = menu.global::<Pauses>();
    pauses.on_pick({
        let done = done.clone();
        move |kind, choice| done.borrow_mut().push((kind, format!("choice {choice}")))
    });
    pauses.on_pick_until({
        let done = done.clone();
        move |kind, time| {
            let known = time == "18:30";
            if known {
                done.borrow_mut().push((kind, "time".into()));
            }
            known
        }
    });
    pauses.on_stop({
        let done = done.clone();
        move |kind| done.borrow_mut().push((kind, "stop".into()))
    });
    for (kind, page) in [
        (PauseKind::Notices, SettingsPage::Notices),
        (PauseKind::Clipboard, SettingsPage::Clipboard),
    ] {
        let press_everywhere = |paused: bool| {
            fill_menu(&menu, Mood::Busy);
            if !paused {
                pauses.set_notices(PauseState { on: false, ..pause(-1, -1) });
                pauses.set_clipboard(PauseState { on: false, ..pause(-1, -1) });
            }
            menu.set_listing(false);
            menu.set_page(page);
            fit(&menu, &window);
            // Below the head, where a press would leave the page.
            for y in (52..230).step_by(8) {
                for x in (14..MENU_WIDTH as i32 - 8).step_by(12) {
                    click(&menu, x as f32, y as f32);
                    for letter in "18:30".chars() {
                        let text = SharedString::from(letter);
                        let event = WindowEvent::KeyPressed { text };
                        menu.window().dispatch_event_with_result(event).unwrap();
                    }
                }
            }
            let mut done = done.take();
            assert!(done.iter().all(|(known, _)| *known == kind), "{done:?}");
            done.sort_by(|one, other| one.1.cmp(&other.1));
            done.dedup();
            done.into_iter().map(|(_, what)| what).collect::<Vec<_>>()
        };
        let choices = ["choice 0", "choice 1", "choice 2", "choice 3"];
        let wanted = |last: &[&'static str]| [&choices[..], last].concat();
        assert_eq!(press_everywhere(false), wanted(&["time"]), "nothing to end");
        // The ready choice that runs answers as well.
        assert_eq!(press_everywhere(true), wanted(&["stop", "time"]));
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
        wheel.global::<Theme>().set_pace(0.0);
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
fn the_card_of_the_cleaning_mode_counts() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let card = Cleaning::new().unwrap();
    let window = WINDOW.take().unwrap();
    card.global::<Theme>().set_pace(0.0);
    let pressed = Rc::new(RefCell::new(Vec::new()));
    card.on_pressed({
        let pressed = pressed.clone();
        move |space, held| pressed.borrow_mut().push((space, held))
    });
    card.show().unwrap();
    card.set_lit(true);
    // The pixels in the colour of a mark that is lit.
    let lit = || {
        let (.., pixels) = draw(&window);
        pixels.iter().filter(|pixel| pixel.r > 230 && pixel.b < 100).count()
    };
    for language in Language::ALL.map(Language::code).into_iter().chain(["", "xx"]) {
        slint::select_bundled_translation(language).unwrap();
        nimb_ui::settle(card.window());
        let (width, height) = (card.get_wide(), card.get_high());
        assert!((250.0..=480.0).contains(&width), "{language}: {width} wide");
        resize(&window, width, height);
        let mut before = None;
        for spaces in [0, 3, 5] {
            card.set_spaces(spaces);
            let now = lit();
            assert!(before.is_none_or(|before| now > before), "{language}: {spaces} marks");
            assert_eq!(now == 0, spaces == 0, "{language}: {spaces} marks");
            before = Some(now);
            save(&window, &format!("cleaning-{spaces}-{language}"));
        }
    }

    // It is there for what the shield has missed.
    card.invoke_take_keys();
    for text in [" ", "a"] {
        let text: SharedString = text.into();
        for event in [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyPressRepeated { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ] {
            card.window().dispatch_event_with_result(event).unwrap();
        }
    }
    assert_eq!(pressed.take(), [(true, false), (true, true), (false, false), (false, true)]);

    card.set_lit(false);
    let (.., pixels) = draw(&window);
    let first = pixels[0];
    assert!(pixels.iter().all(|pixel| *pixel == first), "nothing is left of it in the dark");
}

/// How much light a colour gives, as the guidelines for accessibility count it.
fn light(colour: Color) -> f64 {
    let part = |value: u8| {
        let value = f64::from(value) / 255.0;
        if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(colour.red()) + 0.7152 * part(colour.green()) + 0.0722 * part(colour.blue())
}

#[test]
fn a_sign_can_be_seen_on_every_colour() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let wheel = Wheel::new().unwrap();
    let window = WINDOW.take().unwrap();
    let colour = |Colour([red, green, blue]): Colour| Color::from_rgb_u8(red, green, blue);
    let steps = [0, 51, 102, 153, 204, 255];
    let grid = steps.iter().flat_map(|red| {
        steps.iter().flat_map(move |green| steps.map(|blue| Colour([*red, *green, blue])))
    });
    for tint in COLOURS.into_iter().chain(grid) {
        let ink = light(wheel.global::<Tint>().invoke_ink(colour(tint)));
        let ground = light(colour(tint));
        let contrast = (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05);
        assert!(contrast >= 2.9, "{tint}: {contrast}");
    }

    wheel.global::<Theme>().set_pace(0.0);
    let kinds = [
        WheelKind::Emoji,
        WheelKind::Phrases,
        WheelKind::Folder,
        WheelKind::Timer,
        WheelKind::Awake,
        WheelKind::Notes,
        WheelKind::Panel,
        WheelKind::Clipboard,
        WheelKind::Link,
        WheelKind::Settings,
    ];
    let item = |(at, kind): (usize, WheelKind)| WheelItem {
        kind,
        tinted: at != 5,
        tint: colour(COLOURS[at]),
        ..WheelItem::default()
    };
    wheel.set_items(ModelRc::from(&*kinds.into_iter().enumerate().map(item).collect::<Vec<_>>()));
    wheel.set_awake(true);
    let side = wheel.get_side();
    resize(&window, side, side);
    wheel.show().unwrap();
    wheel.set_open(true);
    nimb_ui::settle(wheel.window());
    draw(&window);
    // The second one is chosen and keeps its colour.
    let position = LogicalPosition::new(side / 2.0 + 60.0, side / 2.0 - 82.0);
    wheel.window().dispatch_event_with_result(WindowEvent::PointerMoved { position }).unwrap();
    for (kind, theme) in THEMES {
        wheel.global::<Theme>().set_kind(kind);
        save(&window, &format!("tints-{theme}"));
    }
}

/// Presses the button at a place from 0, clockwise from the top.
fn press_drop(wheel: &Wheel, places: &[(f32, f32, f32)], index: usize) {
    let (x, y, width) = places[index];
    press_at(wheel.window(), x + width / 2.0, y + width / 2.0);
}

fn press_at(window: &slint::Window, x: f32, y: f32) {
    let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        window.dispatch_event_with_result(event).unwrap();
    }
}

#[test]
fn a_folder_opens_in_the_place_of_the_wheel() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let wheel = Wheel::new().unwrap();
    let window = WINDOW.take().unwrap();
    wheel.global::<Theme>().set_pace(0.0);
    let events = Rc::new(RefCell::new(Vec::new()));
    let note = |name: &'static str| {
        let events = events.clone();
        move || events.borrow_mut().push(name.to_owned())
    };
    wheel.on_dismissed(note("dismissed"));
    wheel.on_picked({
        let (events, weak) = (events.clone(), wheel.as_weak());
        move |index| {
            events.borrow_mut().push(format!("picked {index}"));
            let wheel = weak.unwrap();
            if wheel.get_items().row_data(index as usize).unwrap().kind == WheelKind::Folder {
                wheel.invoke_turn();
            }
        }
    });
    wheel.on_left({
        let weak = wheel.as_weak();
        move || weak.unwrap().invoke_turn()
    });
    let music = || {
        let kinds = [
            WheelKind::PlayPause,
            WheelKind::NextTrack,
            WheelKind::Louder,
            WheelKind::Quieter,
            WheelKind::PreviousTrack,
        ];
        ModelRc::from(kinds.map(|kind| WheelItem { kind, ..WheelItem::default() }))
    };
    let outside = || {
        let folder = WheelItem {
            kind: WheelKind::Folder,
            name: "Music".into(),
            sign: "M40,40h176v176h-176Z".into(),
            ..WheelItem::default()
        };
        let all: Vec<_> = items(6).iter().chain([folder]).collect();
        ModelRc::from(&*all)
    };
    wheel.on_turned({
        let weak = wheel.as_weak();
        move || {
            let wheel = weak.unwrap();
            let inside = !wheel.get_inside();
            wheel.set_inside(inside);
            wheel.set_folder("Music".into());
            wheel.set_musical(inside);
            wheel.set_items(if inside { music() } else { outside() });
        }
    });
    let places = Rc::new(RefCell::new(vec![(0.0, 0.0, 0.0); 8]));
    wheel.on_moved({
        let places = places.clone();
        move |index, x, y, width, _, _| places.borrow_mut()[index as usize] = (x, y, width)
    });
    wheel.set_most(7);
    wheel.set_items(outside());
    let side = wheel.get_side();
    resize(&window, side, side);
    wheel.show().unwrap();
    wheel.set_open(true);
    nimb_ui::settle(wheel.window());
    draw(&window);
    draw(&window);
    let show = |name: &str| {
        for language in LANGUAGES {
            slint::select_bundled_translation(language).unwrap();
            for (kind, theme) in THEMES {
                wheel.global::<Theme>().set_kind(kind);
                save(&window, &format!("folder-{name}-{language}-{theme}"));
            }
        }
    };
    show("outside");
    let turn = || {
        for _ in 0..4 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            draw(&window);
        }
    };

    let drops = places.borrow().clone();
    press_drop(&wheel, &drops, 6);
    turn();
    assert_eq!(events.take(), ["picked 6"]);
    assert!(wheel.get_inside(), "the folder is open");
    assert_eq!(wheel.get_items().row_count(), 5);
    assert_eq!(wheel.get_side(), side, "the window keeps its size");
    show("silent");

    // Nothing plays, so only the volume does something.
    let drops = places.borrow().clone();
    (0..5).for_each(|index| press_drop(&wheel, &drops, index));
    assert_eq!(events.take(), ["picked 2", "picked 3"]);
    wheel.set_controllable(true);
    wheel.set_plays(true);
    wheel.set_track("A song with a rather long name (remastered in 2026)".into());
    wheel.set_artist("A band with a long name as well".into());
    press_drop(&wheel, &drops, 0);
    assert_eq!(events.take(), ["picked 0"]);
    assert!(wheel.get_inside(), "it stays open for the next press");
    show("music");
    let position = LogicalPosition::new(side / 2.0, side / 2.0);
    wheel.window().dispatch_event_with_result(WindowEvent::PointerMoved { position }).unwrap();
    show("track");

    // The middle leads back and then out, and so does Escape.
    press_at(wheel.window(), side / 2.0, side / 2.0);
    turn();
    assert!(!wheel.get_inside() && events.take().is_empty());
    let drops = places.borrow().clone();
    press_drop(&wheel, &drops, 6);
    turn();
    assert!(wheel.get_inside());
    let escape = || {
        let text = SharedString::from(Key::Escape);
        wheel.window().dispatch_event_with_result(WindowEvent::KeyPressed { text }).unwrap();
        turn();
    };
    escape();
    assert!(!wheel.get_inside());
    escape();
    assert_eq!(events.take(), ["picked 6", "dismissed"]);
}

#[test]
fn the_texts_take_the_place_of_the_wheel() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let wheel = Wheel::new().unwrap();
    let window = WINDOW.take().unwrap();
    wheel.global::<Theme>().set_pace(0.0);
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
