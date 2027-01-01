//! The lines of the home page in the order of the user.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
};

use nimb_ui::{
    Awake, Clips, Controls, Countdown, Home, HomePart, Limits, Media, Notes, PageKind, Panel,
    QuickFace, QuickPanel, Readouts, ServiceBrief, SoundOutput, System, Theme, Typing, WheelItem,
    WheelKind,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc, PlatformError, Rgb8Pixel,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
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
}

const ALL: [HomePart; 7] = [
    HomePart::Readings,
    HomePart::Music,
    HomePart::Levels,
    HomePart::Quick,
    HomePart::Awake,
    HomePart::Timer,
    HomePart::Limits,
];

fn fill(panel: &Panel) {
    let media = panel.global::<Media>();
    media.set_enabled(true);
    media.set_available(true);
    media.set_title("Northern Lights".into());
    media.set_artist("Sample Artist".into());
    media.set_progress(0.4);
    let controls = panel.global::<Controls>();
    controls.set_volume_available(true);
    controls.set_brightness_available(true);
    controls.set_volume(0.7);
    controls.set_brightness(0.4);
    let output = |name: &str| SoundOutput { id: name.into(), name: name.into(), worn: false };
    controls.set_outputs(ModelRc::from([output("Headphones"), output("Loudspeaker")]));
    let readouts = panel.global::<Readouts>();
    readouts.set_battery("100%".into());
    readouts.set_processor("100%".into());
    readouts.set_memory("100%".into());
    panel.global::<System>().set_enabled(true);
    panel.global::<Awake>().set_enabled(true);
    panel.global::<Countdown>().set_enabled(true);
    panel.global::<Countdown>().set_length(25);
    let limits = panel.global::<Limits>();
    limits.set_enabled(true);
    limits.set_briefs(ModelRc::from(
        [0.1, 0.5, 0.9].map(|used| ServiceBrief { used, ..Default::default() }),
    ));
    panel.global::<QuickPanel>().set_faces(buttons(6));
}

/// As many buttons as a user may have, with a long name of their own among them.
fn buttons(count: usize) -> ModelRc<QuickFace> {
    let kinds = [
        WheelKind::Microphone,
        WheelKind::KeysLight,
        WheelKind::Focus,
        WheelKind::Dark,
        WheelKind::ScreenOff,
        WheelKind::Screenshot,
        WheelKind::Timer,
        WheelKind::Link,
    ];
    let faces = kinds.into_iter().cycle().take(count).enumerate().map(|(index, kind)| {
        let name = if kind == WheelKind::Link { "A page with a very long name" } else { "" };
        let item = WheelItem { kind, name: name.into(), ..Default::default() };
        QuickFace { item, on: index % 3 == 2, ..Default::default() }
    });
    ModelRc::from(&*faces.collect::<Vec<_>>())
}

/// Every place for every line, and pages with only a few of them.
fn orders() -> Vec<Vec<HomePart>> {
    let mut orders: Vec<Vec<HomePart>> = (0..ALL.len())
        .map(|by| {
            let mut order = ALL.to_vec();
            order.rotate_left(by);
            order
        })
        .collect();
    orders.push(ALL.iter().rev().copied().collect());
    orders.extend(ALL.iter().map(|part| vec![*part]));
    orders
        .extend(ALL.iter().map(|gone| ALL.iter().filter(|part| *part != gone).copied().collect()));
    orders.push(vec![HomePart::Limits, HomePart::Music]);
    orders.push(vec![HomePart::Timer, HomePart::Readings, HomePart::Awake]);
    orders
}

#[test]
fn the_levels_show_what_the_user_wants() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    fill(&panel);
    panel.global::<Home>().set_parts(ModelRc::from([HomePart::Levels]));
    panel.set_page(PageKind::Home);
    panel.set_open(true);
    panel.show().unwrap();
    let controls = panel.global::<Controls>();
    let nothing = {
        panel.global::<Home>().set_parts(ModelRc::default());
        resize(&window, 640.0, 1.0);
        nimb_ui::settle(panel.window());
        panel.get_content_height()
    };
    panel.global::<Home>().set_parts(ModelRc::from([HomePart::Levels]));
    for (width, columns) in [(341.0, 1), (640.0, 2), (992.0, 3)] {
        panel.set_columns(columns);
        panel.set_compact(width < 400.0);
        for choice in 0..8 {
            let [volume, brightness, outputs] = [1, 2, 4].map(|bit| choice & bit > 0);
            controls.set_shows_volume(volume);
            controls.set_shows_brightness(brightness);
            controls.set_shows_page(outputs);
            resize(&window, width, 1.0);
            nimb_ui::settle(panel.window());
            let height = panel.get_content_height();
            resize(&window, width, height);
            draw(&window);
            let case = format!("{width}: {volume} {brightness} {outputs}");
            assert!(panel.get_content_min_width() <= width, "{case}");
            if width == 640.0 && choice == 0 {
                assert_eq!(height, nothing, "{case}: the line is empty");
            }
        }
    }
}

fn click(panel: &Panel, x: f32, y: f32, button: PointerEventButton) {
    let position = LogicalPosition::new(x, y);
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        panel.window().dispatch_event_with_result(event).unwrap();
    }
}

#[test]
fn buttons_wrap_press_and_open_their_details() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    fill(&panel);
    panel.global::<Home>().set_parts(ModelRc::from([HomePart::Quick]));
    panel.set_page(PageKind::Home);
    panel.set_open(true);
    panel.show().unwrap();
    let quick = panel.global::<QuickPanel>();
    quick.set_keys_light_adapts(true);
    let (pressed, settings) = (Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(0)));
    quick.on_press({
        let pressed = pressed.clone();
        move |index| pressed.borrow_mut().push(index)
    });
    quick.on_open_settings({
        let settings = settings.clone();
        move || settings.set(settings.get() + 1)
    });
    for (width, columns) in [(341.0, 1), (640.0, 2), (992.0, 3)] {
        panel.set_columns(columns);
        panel.set_compact(width < 400.0);
        let height = |count| {
            quick.set_faces(buttons(count));
            quick.set_details(-1);
            resize(&window, width, 1.0);
            nimb_ui::settle(panel.window());
            let height = panel.get_content_height();
            resize(&window, width, height);
            draw(&window);
            assert!(panel.get_content_min_width() <= width, "{width}: {count}");
            height
        };
        let [none, one, six, twelve] = [0, 1, 6, 12].map(height);
        assert!(none < one && one <= six && six < twelve, "{width}: {none} {one} {six} {twelve}");
        // Every button is hit somewhere, once by each click, and nothing else is.
        let (mut hit, mut points) = (Vec::new(), Vec::new());
        for y in (0..(twelve - panel.get_tabs_height()) as i32).step_by(8) {
            for x in (0..width as i32).step_by(16) {
                pressed.borrow_mut().clear();
                click(&panel, x as f32, y as f32, PointerEventButton::Left);
                // The light of the keys has a slider instead of on and off.
                if quick.get_detailed() {
                    assert_eq!(quick.get_kind(), WheelKind::KeysLight);
                    pressed.borrow_mut().push(quick.get_details());
                    quick.set_details(-1);
                    nimb_ui::settle(panel.window());
                }
                if let [index] = pressed.borrow()[..]
                    && !hit.contains(&index)
                {
                    hit.push(index);
                    points.push((index, x as f32, y as f32));
                }
            }
        }
        hit.sort_unstable();
        assert_eq!(hit, (0..12).collect::<Vec<_>>(), "{width}");
        for (index, x, y) in points {
            pressed.borrow_mut().clear();
            settings.set(0);
            height(12);
            click(&panel, x, y, PointerEventButton::Right);
            let kind = quick.get_faces().row_data(index as usize).unwrap().item.kind;
            let detailed = quick.invoke_has_details(kind);
            assert_eq!(quick.get_detailed(), detailed, "{width}: {index}");
            assert_eq!(settings.get() == 0, detailed, "{width}: {index}");
            assert!(pressed.borrow().is_empty(), "the other button only asks");
            nimb_ui::settle(panel.window());
            draw(&window);
            assert!(panel.get_content_min_width() <= width, "{width}: details of {index}");
        }
    }
}

fn press(panel: &Panel, key: Key) {
    let text = slint::SharedString::from(key);
    for event in [WindowEvent::KeyPressed { text: text.clone() }, WindowEvent::KeyReleased { text }]
    {
        panel.window().dispatch_event_with_result(event).unwrap();
    }
}

#[test]
fn the_arrows_turn_the_tabs_where_nothing_else_wants_them() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    fill(&panel);
    panel.global::<Clips>().set_enabled(true);
    panel.global::<Notes>().set_enabled(true);
    panel.global::<Notes>().set_current(0);
    panel.set_open(true);
    panel.show().unwrap();
    let turned = Rc::new(RefCell::new(Vec::new()));
    // As the program does it: the page changes at once, and what had the keyboard goes with it.
    panel.global::<Typing>().on_turn({
        let (turned, panel) = (turned.clone(), panel.as_weak());
        move |step| {
            let panel = panel.unwrap();
            turned.borrow_mut().push((panel.get_page(), step));
            let next = match panel.get_page() {
                PageKind::Home => PageKind::Clipboard,
                PageKind::Clipboard => PageKind::Notes,
                _ => PageKind::Home,
            };
            panel.set_page(next);
            panel.invoke_stop_typing();
        }
    });
    let show = |page| {
        panel.set_page(page);
        resize(&window, 640.0, 460.0);
        nimb_ui::settle(panel.window());
        draw(&window);
        turned.borrow_mut().clear();
    };
    panel.window().dispatch_event_with_result(WindowEvent::WindowActiveChanged(true)).unwrap();

    show(PageKind::Home);
    panel.invoke_stop_typing();
    for key in [Key::RightArrow, Key::RightArrow, Key::LeftArrow, Key::UpArrow, Key::DownArrow] {
        press(&panel, key);
        draw(&window);
    }
    let pages = [(PageKind::Home, 1), (PageKind::Clipboard, 1), (PageKind::Notes, -1)];
    assert_eq!(*turned.borrow(), pages, "one press after another, and only to the sides");

    for held in [Key::Shift, Key::Control, Key::Alt, Key::Meta] {
        show(PageKind::Home);
        let text = slint::SharedString::from(held);
        let down = WindowEvent::KeyPressed { text: text.clone() };
        panel.window().dispatch_event_with_result(down).unwrap();
        press(&panel, Key::RightArrow);
        panel.window().dispatch_event_with_result(WindowEvent::KeyReleased { text }).unwrap();
        assert!(turned.borrow().is_empty(), "with another key held it means something else");
    }

    // The fields for the search, for the name of a note and for its text.
    let started = Rc::new(Cell::new(false));
    panel.global::<Typing>().on_started({
        let started = started.clone();
        move || started.set(true)
    });
    for (page, x, y) in [
        (PageKind::Clipboard, 300.0, 66.0),
        (PageKind::Notes, 400.0, 66.0),
        (PageKind::Notes, 400.0, 160.0),
    ] {
        for text in ["", "words"] {
            started.set(false);
            panel.global::<Clips>().set_query(text.into());
            panel.global::<Notes>().set_name(text.into());
            panel.global::<Notes>().set_text(text.into());
            show(page);
            click(&panel, x, y, PointerEventButton::Left);
            draw(&window);
            assert!(started.get(), "{page:?}: there is no field at {x}, {y}");
            press(&panel, Key::LeftArrow);
            let expected = if text.is_empty() { vec![(page, -1)] } else { Vec::new() };
            assert_eq!(*turned.borrow(), expected, "{page:?} at {y} with `{text}`");
            panel.invoke_stop_typing();
        }
    }

    // The ruler of the timer has arrows of its own. Everything else on the way to it has none.
    let countdown = panel.global::<Countdown>();
    countdown.on_pick_length({
        let panel = panel.as_weak();
        move |minutes| panel.unwrap().global::<Countdown>().set_length(minutes)
    });
    show(PageKind::Timer);
    panel.global::<Typing>().on_turn({
        let turned = turned.clone();
        move |step| turned.borrow_mut().push((PageKind::Timer, step))
    });
    let mut moved = 0;
    for _ in 0..30 {
        turned.borrow_mut().clear();
        let before = countdown.get_length();
        press(&panel, Key::Tab);
        press(&panel, Key::RightArrow);
        draw(&window);
        if countdown.get_length() != before {
            moved += 1;
            assert!(turned.borrow().is_empty(), "the ruler keeps its arrows");
        }
    }
    assert!(moved > 0, "the ruler was never reached");
}

#[test]
fn the_panel_hears_of_pasting_where_it_is_asked_to() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    fill(&panel);
    // As the program does it before the panel opens for the first time.
    panel.invoke_stop_typing();
    panel.set_open(true);
    panel.show().unwrap();
    panel.set_page(PageKind::Shelf);
    resize(&window, 640.0, 460.0);
    nimb_ui::settle(panel.window());
    draw(&window);
    panel.window().dispatch_event_with_result(WindowEvent::WindowActiveChanged(true)).unwrap();
    let typing = panel.global::<Typing>();
    let pasted = Rc::new(Cell::new(0));
    typing.on_paste({
        let pasted = pasted.clone();
        move || pasted.set(pasted.get() + 1)
    });
    let paste_with = |held: &[Key]| {
        let held: Vec<_> = held.iter().map(|key| slint::SharedString::from(*key)).collect();
        let letter = slint::SharedString::from("v");
        let all: Vec<_> = held.into_iter().chain([letter]).collect();
        for text in all.iter().cloned() {
            let down = WindowEvent::KeyPressed { text };
            panel.window().dispatch_event_with_result(down).unwrap();
        }
        for text in all.into_iter().rev() {
            let up = WindowEvent::KeyReleased { text };
            panel.window().dispatch_event_with_result(up).unwrap();
        }
    };
    paste_with(&[Key::Control]);
    assert_eq!(pasted.get(), 0, "the keys belong to the whole system elsewhere");
    typing.set_hears_paste(true);
    paste_with(&[]);
    paste_with(&[Key::Control, Key::Shift]);
    paste_with(&[Key::Control, Key::Alt]);
    assert_eq!(pasted.get(), 0, "other keys mean something else");
    paste_with(&[Key::Control]);
    assert_eq!(pasted.get(), 1);
}

fn resize(window: &MinimalSoftwareWindow, width: f32, height: f32) {
    let window = window.window();
    let scale_factor = SCALE;
    window.dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor }).unwrap();
    window.set_size(LogicalSize::new(width, height));
}

fn draw(window: &Rc<MinimalSoftwareWindow>) -> (usize, Vec<Rgb8Pixel>) {
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let size = window.window().size();
    let width = size.width as usize;
    let mut pixels = vec![Rgb8Pixel::default(); width * size.height as usize];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    (width, pixels)
}

#[test]
fn every_order_fits() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    fill(&panel);
    panel.set_page(PageKind::Home);
    panel.set_open(true);
    panel.show().unwrap();
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR");
    let home = panel.global::<Home>();
    let mut problems = Vec::new();
    for (width, columns) in [(341.0, 1), (560.0, 1), (640.0, 2), (992.0, 3)] {
        panel.set_columns(columns);
        panel.set_compact(width < 400.0);
        let mut height = |parts: &[HomePart], case: &str| {
            home.set_parts(ModelRc::from(parts));
            resize(&window, width, 1.0);
            nimb_ui::settle(panel.window());
            let height = panel.get_content_height();
            resize(&window, width, height);
            let (stride, pixels) = draw(&window);
            let needed = panel.get_content_min_width();
            if needed > width {
                problems.push(format!("{case}: needs {needed} of {width}"));
            }
            let drawn = panel.get_content_height();
            if (drawn - height).abs() > 0.5 {
                problems.push(format!("{case}: height was {height}, then {drawn}"));
            }
            if let Some(folder) = &folder {
                save(&Path::new(folder).join(format!("home-{width}-{case}.bmp")), stride, &pixels);
            }
            height
        };
        let nothing = height(&[], "nothing");
        let mut heights = Vec::new();
        for order in orders() {
            let case =
                order.iter().map(|part| format!("{part:?}").to_lowercase()).collect::<Vec<_>>();
            heights.push((order.len(), height(&order, &case.join("-"))));
        }
        let of = |count: usize| heights.iter().filter(move |(n, _)| *n == count).map(|(_, h)| *h);
        let all = of(7).fold(0.0, f32::max);
        if of(6).any(|less| less > all + 0.5) {
            problems.push(format!("{width}: a page with less on it is higher than {all}"));
        }
        if nothing > all {
            problems.push(format!("{width}: the empty page is {nothing} high, the full one {all}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn save(path: &Path, width: usize, pixels: &[Rgb8Pixel]) {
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
        file.extend(line.iter().flat_map(|pixel| [pixel.b, pixel.g, pixel.r]));
        file.resize(start + row, 0);
    }
    fs::write(path, file).unwrap();
}
