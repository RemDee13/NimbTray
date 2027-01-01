//! Moves a pointer over the page with the places for a window, over the form for one of the user
//! and over the page of the settings. Everything on them has to answer, and the form has to fit.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save pictures of the form, the wheel and the quick buttons.
#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, collections::BTreeSet, fs, path::Path, rc::Rc};

use nimb_ui::{
    Home, HomePart, LayoutOptions, PageKind, Panel, PlaceDraft, PlaceKind, PlaceLine, QuickFace,
    QuickPanel, Settings, SettingsPage, ShortcutOf, Shortcuts, Theme, Wheel, WheelItem, WheelKind,
    WindowPlace, Windows,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, ModelRc, PlatformError, Rgb8Pixel, SharedString,
    Window,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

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

struct Hands<'a>(&'a Window);

impl Hands<'_> {
    fn send(&self, event: WindowEvent) {
        slint::platform::update_timers_and_animations();
        self.0.dispatch_event_with_result(event).unwrap();
        slint::platform::update_timers_and_animations();
    }

    fn click(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    /// Presses everywhere, from the top of a page that scrolls and then further down in between.
    fn press_everywhere(&self, (width, height): (f32, f32), step: usize, pages: usize) {
        let position = LogicalPosition::new(width / 2.0, height / 2.0);
        self.send(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: 10_000.0 });
        for _ in 0..pages {
            for y in (4..height as usize).step_by(step) {
                for x in (4..width as usize).step_by(step) {
                    self.click(x as f32, y as f32);
                }
            }
            let (delta_x, delta_y) = (0.0, -height / 3.0);
            self.send(WindowEvent::PointerScrolled { position, delta_x, delta_y });
        }
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }
}

/// What the window that was made last shows, at twice the size.
fn draw((width, height): (f32, f32)) -> (usize, usize, Vec<Rgb8Pixel>) {
    let window = WINDOW.with_borrow(|window| window.clone().unwrap());
    let scale = |scale_factor| {
        let event = WindowEvent::ScaleFactorChanged { scale_factor };
        window.window().dispatch_event_with_result(event).unwrap();
        window.window().set_size(LogicalSize::new(width, height));
        slint::platform::update_timers_and_animations();
    };
    scale(2.0);
    let size = window.window().size();
    let (wide, high) = (size.width as usize, size.height as usize);
    let mut pixels = vec![Rgb8Pixel::new(96, 128, 168); wide * high];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, wide);
    });
    scale(1.0);
    (wide, high, pixels)
}

/// A picture that needs no library.
fn save(name: &str, size: (f32, f32)) {
    let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") else { return };
    // The colours of a theme come with an animation.
    draw(size);
    std::thread::sleep(std::time::Duration::from_millis(200));
    let (width, height, pixels) = draw(size);
    let mut file = format!("P6 {width} {height} 255\n").into_bytes();
    file.extend(pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
    fs::write(Path::new(&folder).join(format!("windows-{name}.ppm")), file).unwrap();
}

type Log = Rc<RefCell<BTreeSet<String>>>;

/// Writes down that something was asked for, and with what.
macro_rules! note {
    ($log:ident, $from:ident . $on:ident, [$($name:ident),*] $text:expr) => {{
        let log = $log.clone();
        $from.$on(move |$($name),*| { log.borrow_mut().insert($text); });
    }};
}

fn places(count: usize) -> Vec<WindowPlace> {
    let place = WindowPlace { width: 0.5, height: 1.0, ..WindowPlace::default() };
    let own = WindowPlace {
        kind: PlaceKind::Own,
        name: "Переписка рядом с браузером".into(),
        wide: 70,
        high: 100,
        ..place.clone()
    };
    (0..count).map(|index| if index < 16 { place.clone() } else { own.clone() }).collect()
}

fn panel() -> Panel {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    let page = panel.global::<Windows>();
    page.set_enabled(true);
    page.set_found(true);
    page.set_app("Notes".into());
    page.set_other_display(true);
    page.set_can_go_back(true);
    page.set_places(places(18).as_slice().into());
    panel.set_open(true);
    panel.set_page(PageKind::Windows);
    panel.show().unwrap();
    panel
}

fn resize(panel: &Panel, width: f32) -> f32 {
    panel.set_columns(if width < 512.0 { 1 } else { 2 });
    panel.set_compact(width < 400.0);
    panel.window().set_size(LogicalSize::new(width, 100.0));
    nimb_ui::settle(panel.window());
    let height = panel.get_content_height();
    panel.window().set_size(LogicalSize::new(width, height));
    nimb_ui::settle(panel.window());
    height
}

#[test]
fn every_place_of_the_page_answers() {
    let panel = panel();
    let log = Log::default();
    let page = panel.global::<Windows>();
    note!(log, page.on_place, [index] format!("place {index:02}"));
    note!(log, page.on_go_to_other_display, [] "other display".to_owned());
    note!(log, page.on_go_back, [] "back".to_owned());
    note!(log, page.on_make_own, [] "own".to_owned());
    note!(log, page.on_open_settings, [] "settings".to_owned());
    let mut expected: BTreeSet<_> = (0..18).map(|index| format!("place {index:02}")).collect();
    expected.extend(["other display", "back", "own", "settings"].map(Into::into));
    for width in [341.0, 640.0, 1248.0] {
        let height = resize(&panel, width);
        // The buttons for the pages are below.
        let size = (width, height - panel.get_tabs_height());
        Hands(panel.window()).press_everywhere(size, 14, 4);
        assert_eq!(std::mem::take(&mut *log.borrow_mut()), expected, "{width}");
    }

    // Without a window only the settings answer, and without the permission its button does too.
    let size = (640.0, resize(&panel, 640.0) - panel.get_tabs_height());
    note!(log, page.on_allow, [] "allow".to_owned());
    page.set_found(false);
    nimb_ui::settle(panel.window());
    Hands(panel.window()).press_everywhere(size, 14, 2);
    let only =
        |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect::<BTreeSet<_>>();
    assert_eq!(std::mem::take(&mut *log.borrow_mut()), only(&["settings"]));
    page.set_allowed(false);
    nimb_ui::settle(panel.window());
    Hands(panel.window()).press_everywhere(size, 14, 2);
    assert_eq!(std::mem::take(&mut *log.borrow_mut()), only(&["allow", "settings"]));
}

#[test]
fn the_form_answers_and_fits() {
    let panel = panel();
    let draft = panel.global::<PlaceDraft>();
    draft.set_place(WindowPlace {
        kind: PlaceKind::Own,
        wide: 1920,
        wide_in_points: true,
        high: 100,
        corner: 5,
        ..places(1).remove(0)
    });
    draft.set_open(true);
    draft.set_known(true);
    draft.set_can_try(true);
    for language in ["", "ru", "de", "xx"] {
        slint::select_bundled_translation(language).unwrap();
        for width in [341.0, 512.0, 640.0, 1248.0] {
            resize(&panel, width);
            let needed = panel.get_content_min_width();
            assert!(needed <= width, "{language}: the form needs {needed} of {width}");
            if language == "ru" {
                save(&format!("form-{width}"), (width, panel.get_content_height()));
            }
        }
    }

    slint::select_bundled_translation("").unwrap();
    let log = Log::default();
    note!(log, draft.on_pick_corner, [index] format!("corner {index}"));
    note!(log, draft.on_pick_unit, [across, points] format!("unit {across} {points}"));
    note!(log, draft.on_place_it, [] "place".to_owned());
    note!(log, draft.on_save, [] "save".to_owned());
    note!(log, draft.on_remove, [] "remove".to_owned());
    note!(log, draft.on_cancel, [] "cancel".to_owned());
    let mut expected: BTreeSet<_> = (0..9).map(|index| format!("corner {index}")).collect();
    // The unit that is chosen already may say nothing.
    expected.extend(["unit true false", "unit false true"].map(Into::into));
    expected.extend(["place", "save", "remove", "cancel"].map(Into::into));
    for width in [341.0, 640.0] {
        let height = resize(&panel, width);
        let size = (width, height - panel.get_tabs_height());
        Hands(panel.window()).press_everywhere(size, 7, 1);
        let answers = std::mem::take(&mut *log.borrow_mut());
        let missing: Vec<_> = expected.difference(&answers).collect();
        assert!(missing.is_empty(), "{width}: {missing:?} of {answers:?}");
    }

    // Escape leaves the form, and the panel stays open.
    let left = Log::default();
    note!(left, panel.on_dismissed, [] "closed".to_owned());
    Hands(panel.window()).key(Key::Escape);
    Hands(panel.window()).key(Key::Escape);
    assert!(log.borrow().contains("cancel"));
    assert!(left.borrow().is_empty(), "the panel has closed");
}

#[test]
fn every_line_of_the_settings_takes_keys() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let settings = Settings::new().unwrap();
    let size = (760.0, 660.0);
    settings.window().set_size(LogicalSize::new(size.0, size.1));
    settings.global::<Theme>().set_pace(0.0);
    settings.show().unwrap();
    let page = settings.global::<LayoutOptions>();
    page.set_available(true);
    page.set_allowed(false);
    page.set_has_strip(true);
    page.set_modifiers("⌃⌥".into());
    let line = |place| PlaceLine { place, keys: "⌃⌥F12".into(), taken: false };
    let lines: Vec<_> = places(20).into_iter().map(line).collect();
    page.set_lines(ModelRc::from(lines.as_slice()));
    let shortcuts = settings.global::<Shortcuts>();
    shortcuts.set_available(true);
    settings.set_page(SettingsPage::Windows);
    nimb_ui::settle(settings.window());

    let log = Log::default();
    for asked in ["record", "clear"] {
        let (log, settings) = (log.clone(), settings.as_weak());
        let write = move |of| {
            let line = settings.unwrap().global::<Shortcuts>().get_place();
            assert_eq!(of, ShortcutOf::Place);
            log.borrow_mut().insert(format!("{asked} {line:02}"));
        };
        if asked == "record" { shortcuts.on_record(write) } else { shortcuts.on_clear(write) }
    }
    note!(log, page.on_open, [line] format!("open {line}"));
    note!(log, page.on_allow, [] "allow".to_owned());
    note!(log, page.on_use_ready, [on] format!("ready {on}"));
    note!(log, page.on_pick_gap, [points] format!("gap {points}"));
    note!(log, page.on_pick_again, [index] format!("again {index}"));
    note!(log, page.on_set_keep_strip, [on] format!("strip {on}"));
    let mut expected: BTreeSet<_> =
        (0..20).flat_map(|at| [format!("record {at:02}"), format!("clear {at:02}")]).collect();
    // Two places of the user can be changed, and one can be added.
    expected.extend(["open 18", "open 19", "open 20"].map(Into::into));
    expected.extend(["allow", "ready true", "gap 8", "gap 16"].map(Into::into));
    expected.extend(["again 1", "again 2", "strip false"].map(Into::into));
    // Only the page, because a press in the list would leave it.
    let hands = Hands(settings.window());
    for _ in 0..8 {
        for y in (40..size.1 as usize).step_by(9) {
            for x in (430..size.0 as usize).step_by(9) {
                hands.click(x as f32, y as f32);
            }
        }
        let position = LogicalPosition::new(600.0, 330.0);
        hands.send(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: -260.0 });
    }
    let answers = log.borrow();
    let missing: Vec<_> = expected.difference(&answers).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

/// A place, and the part of a display that it takes.
const DRAWN: [(PlaceKind, [f32; 4]); 18] = [
    (PlaceKind::TopHalf, [0.0, 0.0, 1.0, 0.5]),
    (PlaceKind::TopRight, [0.5, 0.0, 0.5, 0.5]),
    (PlaceKind::RightHalf, [0.5, 0.0, 0.5, 1.0]),
    (PlaceKind::BottomRight, [0.5, 0.5, 0.5, 0.5]),
    (PlaceKind::BottomHalf, [0.0, 0.5, 1.0, 0.5]),
    (PlaceKind::BottomLeft, [0.0, 0.5, 0.5, 0.5]),
    (PlaceKind::LeftHalf, [0.0, 0.0, 0.5, 1.0]),
    (PlaceKind::TopLeft, [0.0, 0.0, 0.5, 0.5]),
    (PlaceKind::Full, [0.0, 0.0, 1.0, 1.0]),
    (PlaceKind::Before, [0.0; 4]),
    (PlaceKind::NextDisplay, [0.0; 4]),
    (PlaceKind::Middle, [0.2, 0.2, 0.6, 0.6]),
    (PlaceKind::LeftThird, [0.0, 0.0, 0.33, 1.0]),
    (PlaceKind::MiddleThird, [0.33, 0.0, 0.33, 1.0]),
    (PlaceKind::RightThird, [0.67, 0.0, 0.33, 1.0]),
    (PlaceKind::LeftTwoThirds, [0.0, 0.0, 0.67, 1.0]),
    (PlaceKind::MiddleTwoThirds, [0.17, 0.0, 0.67, 1.0]),
    (PlaceKind::RightTwoThirds, [0.33, 0.0, 0.67, 1.0]),
];

fn item((kind, [x, y, width, height]): (PlaceKind, [f32; 4])) -> WheelItem {
    let place = WindowPlace { kind, x, y, width, height, ..WindowPlace::default() };
    WheelItem { kind: WheelKind::Window, place, ..WheelItem::default() }
}

#[test]
fn every_place_has_a_picture_of_its_own() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    slint::select_bundled_translation("ru").unwrap();
    let wheel = Wheel::new().unwrap();
    wheel.global::<Theme>().set_pace(0.0);
    let show = |items: &[(PlaceKind, [f32; 4])]| {
        let items: Vec<_> = items.iter().copied().map(item).collect();
        wheel.set_items(items.as_slice().into());
        let side = wheel.get_side();
        wheel.window().set_size(LogicalSize::new(side, side));
        nimb_ui::settle(wheel.window());
        (side, side)
    };
    show(&DRAWN[..1]);
    wheel.show().unwrap();
    wheel.set_open(true);
    let mut seen: Vec<(PlaceKind, Vec<Rgb8Pixel>)> = Vec::new();
    for place in DRAWN {
        let size = show(&[place]);
        draw(size);
        let (_, _, pixels) = draw(size);
        for (other, same) in &seen {
            assert!(*same != pixels, "{:?} looks like {other:?}", place.0);
        }
        seen.push((place.0, pixels));
    }

    // The ready folder for windows, with the pointer on the second.
    let size = show(&DRAWN[..8]);
    let position = LogicalPosition::new(size.0 * 0.75, size.0 * 0.25);
    Hands(wheel.window()).send(WindowEvent::PointerMoved { position });
    save("wheel", size);

    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    panel.global::<Home>().set_parts([HomePart::Quick].as_slice().into());
    let quick = [WheelKind::Microphone, WheelKind::ScreenText]
        .map(|kind| WheelItem { kind, ..WheelItem::default() });
    let places = [DRAWN[6], DRAWN[2], DRAWN[8], DRAWN[9]].map(item);
    let faces: Vec<_> = (quick.into_iter().chain(places))
        .map(|item| QuickFace { item, ..QuickFace::default() })
        .collect();
    panel.global::<QuickPanel>().set_faces(faces.as_slice().into());
    panel.set_open(true);
    panel.set_page(PageKind::Home);
    panel.show().unwrap();
    let height = resize(&panel, 512.0);
    assert!(panel.get_content_min_width() <= 512.0, "the quick buttons are too wide");
    save("quick", (512.0, height));
}
