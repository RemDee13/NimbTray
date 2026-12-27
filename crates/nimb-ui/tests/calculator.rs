//! Types and presses on the page of the calculator, and lays out the states that the other tests
//! do not have.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each state.
#![allow(clippy::unwrap_used)]

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use nimb_ui::{Calculator, Exchange, PageKind, Panel, PastSum, Side, Theme, Typing, UnitChoice};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc, PlatformError, Rgb8Pixel,
    SharedString,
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

type Log = Rc<RefCell<Vec<String>>>;

struct Desk {
    panel: Panel,
    window: Rc<MinimalSoftwareWindow>,
    log: Log,
}

impl Desk {
    fn new() -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let panel = Panel::new().unwrap();
        let window = WINDOW.take().unwrap();
        panel.global::<Theme>().set_pace(0.0);
        let page = panel.global::<Calculator>();
        page.set_enabled(true);
        page.set_left_unit("миля".into());
        page.set_right_unit("километр".into());
        panel.set_open(true);
        panel.set_columns(2);
        panel.set_page(PageKind::Calculator);
        let desk = Self { panel, window, log: Log::default() };
        desk.follow();
        desk.panel.show().unwrap();
        desk.resize(640.0);
        desk
    }

    fn page(&self) -> Calculator<'_> {
        self.panel.global()
    }

    fn follow(&self) {
        let page = self.page();
        let log = |name: &'static str| {
            let log = self.log.clone();
            move |text: String| log.borrow_mut().push(format!("{name} {text}").trim().to_owned())
        };
        let write = log("typed");
        page.on_typed(move |text| write(text.into()));
        let write = log("search");
        page.on_search(move |text| write(text.into()));
        let write = log("copy");
        page.on_copy(move || write(String::new()));
        let write = log("swap");
        page.on_swap(move || write(String::new()));
        let write = log("recall");
        page.on_recall(move |index| write(index.to_string()));
        let write = log("kind");
        page.on_pick_kind(move |index| write(index.to_string()));
        let write = log("unit");
        page.on_pick_unit(move |index| write(index.to_string()));
        let write = log("begin");
        page.on_begin(move |side| write(format!("{side:?}")));
        let write = log("choose");
        page.on_choose_unit(move |side| write(format!("{side:?}")));
        let write = log("converted");
        page.on_converted(move |side, text| write(format!("{side:?} {text}")));
        self.panel.on_dismissed({
            let write = log("dismissed");
            move || write(String::new())
        });
    }

    fn take(&self) -> Vec<String> {
        self.log.take()
    }

    fn resize(&self, width: f32) {
        self.panel.window().set_size(LogicalSize::new(width, 1.0));
        nimb_ui::settle(self.panel.window());
        let height = self.panel.get_content_height();
        self.panel.window().set_size(LogicalSize::new(width, height));
        nimb_ui::settle(self.panel.window());
    }

    fn send(&self, event: WindowEvent) {
        slint::platform::update_timers_and_animations();
        self.panel.window().dispatch_event_with_result(event).unwrap();
        slint::platform::update_timers_and_animations();
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
        nimb_ui::settle(self.panel.window());
    }

    fn click(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
        // Not before the end, because it takes the pointer away and that ends a press.
        nimb_ui::settle(self.panel.window());
    }

    /// Nothing is drawn between the page and the right edge of the panel.
    fn has_free_edge(&self) -> bool {
        let (width, height, pixels) = draw(&self.window);
        let rows = pixels.chunks(width).take(height - 60).skip(60);
        rows.map(|row| &row[width - 12..width - 4]).all(|edge| edge.iter().all(|p| *p == edge[0]))
    }

    /// Presses every place of the page until this happens. Below the field, whose cross would
    /// clear it.
    fn find(&self, wanted: &str) -> bool {
        self.find_below(112, wanted)
    }

    fn find_below(&self, top: usize, wanted: &str) -> bool {
        let size = self.panel.window().size().to_logical(self.panel.window().scale_factor());
        let rows = (top..size.height as usize - 60).step_by(7);
        let mut places =
            rows.flat_map(|y| (16..size.width as usize - 16).step_by(9).map(move |x| (x, y)));
        places.any(|(x, y)| {
            self.click(x as f32, y as f32);
            self.take().iter().any(|entry| entry == wanted)
        })
    }
}

fn units() -> ModelRc<UnitChoice> {
    let unit = |name: &str, sign: &str, chosen| UnitChoice {
        name: name.into(),
        sign: sign.into(),
        chosen,
    };
    let mut units = vec![
        unit("доллар США", "USD", true),
        unit("евро", "EUR", false),
        unit("российский рубль", "RUB", false),
        unit("конвертируемая марка Боснии и Герцеговины", "BAM", false),
    ];
    units.extend((0..160).map(|index| unit(&format!("валюта номер {index}"), "XXX", false)));
    ModelRc::from(&*units)
}

#[test]
fn the_field_has_the_keyboard_and_enter_copies() {
    let desk = Desk::new();
    let typing = desk.panel.global::<Typing>();
    typing.set_wanted(true);
    desk.key("5");
    desk.key("+");
    assert_eq!(desk.take(), ["typed 5", "typed 5+"]);
    desk.key(Key::Return);
    assert_eq!(desk.take(), ["copy"]);
    // Everything is selected now, so the next key begins a new calculation.
    desk.key("7");
    assert_eq!(desk.take(), ["typed 7"]);
    desk.key(Key::Escape);
    assert_eq!(desk.take(), ["typed"]);
    assert_eq!(desk.page().get_text(), "");
    desk.key(Key::Escape);
    assert_eq!(desk.take(), ["dismissed"]);

    // The page keeps what was typed, and coming back begins a new one.
    desk.page().set_text("48 × 12".into());
    desk.panel.set_page(PageKind::Home);
    nimb_ui::settle(desk.panel.window());
    desk.panel.set_page(PageKind::Calculator);
    typing.set_wanted(true);
    nimb_ui::settle(desk.panel.window());
    desk.key("9");
    assert_eq!(desk.take().last().map(String::as_str), Some("typed 9"));
}

#[test]
fn every_part_of_the_page_can_be_pressed() {
    let desk = Desk::new();
    let page = desk.page();
    page.set_text("5 миль".into());
    page.set_result("8,05 км".into());
    page.set_kind(1);
    page.set_left("5".into());
    page.set_right("8,05".into());
    let sum = |text: &str| PastSum { text: text.into(), result: "576".into() };
    page.set_history(ModelRc::from([sum("48 × 12"), sum("24 × 24")]));
    nimb_ui::settle(desk.panel.window());
    // The number itself copies, and the empty room beside it does not.
    let mut rows = (112..200).step_by(6).map(|row| row as f32);
    let row = rows.find(|row| {
        desk.click(30.0, *row);
        desk.take() == ["copy"]
    });
    let row = row.expect("the number is below the field");
    desk.click(400.0, row + 6.0);
    assert_eq!(desk.take(), [""; 0]);
    // The kinds first, because on the way to the rest the button for more of them is pressed.
    for wanted in [
        "copy",
        "kind 0",
        "kind 6",
        "swap",
        "recall 0",
        "recall 1",
        "begin Left",
        "begin Right",
        "choose Left",
        "choose Right",
    ] {
        assert!(desk.find(wanted), "nothing does `{wanted}`");
    }

    // The other kinds are behind one more press, and the chosen one is always in sight.
    page.set_kind(9);
    nimb_ui::settle(desk.panel.window());
    assert!(desk.find("kind 13"));
    page.set_kind(1);
    nimb_ui::settle(desk.panel.window());
    assert!(desk.find("kind 2"));

    // Without an answer there is nothing to copy.
    page.set_result("".into());
    nimb_ui::settle(desk.panel.window());
    assert!(!desk.find("copy"));
}

#[test]
fn a_unit_is_chosen_from_the_list() {
    let desk = Desk::new();
    let page = desk.page();
    page.set_choices(units());
    page.set_choosing(Side::Right);
    nimb_ui::settle(desk.panel.window());
    // The search has the cursor.
    desk.key("р");
    assert_eq!(desk.take(), ["search р"]);
    desk.key(Key::Escape);
    assert_eq!(desk.take(), ["search"]);
    assert_eq!(page.get_choosing(), Side::Right);
    desk.key(Key::Return);
    assert_eq!(desk.take(), ["unit 0"]);
    // Below the search, whose cross would close the list.
    assert!(desk.find_below(160, "unit 2"));
    assert!(desk.find_below(160, "unit 4"));
    page.set_choosing(Side::Right);
    nimb_ui::settle(desk.panel.window());
    desk.key(Key::Escape);
    assert_eq!(page.get_choosing(), Side::None);

    // The field whose unit was chosen takes the cursor.
    page.set_choosing(Side::Left);
    nimb_ui::settle(desk.panel.window());
    page.set_chosen(Side::Left);
    page.set_choosing(Side::None);
    nimb_ui::settle(desk.panel.window());
    desk.take();
    desk.key("7");
    assert_eq!(desk.take(), ["converted Left 7"]);
}

/// The states that a page with everything on it does not show.
#[test]
fn every_state_fits() {
    let desk = Desk::new();
    let page = desk.page();
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR").map(PathBuf::from);
    let mut problems = Vec::new();
    for language in ["", "ru", "xx"] {
        slint::select_bundled_translation(language).unwrap();
        for (width, columns, compact) in [(341.0, 1, true), (640.0, 2, false), (1470.0, 3, false)] {
            desk.panel.set_columns(columns);
            desk.panel.set_compact(compact);
            for state in
                ["empty", "units", "impossible", "loading", "picker", "nothing-found", "long"]
            {
                let has_text = !matches!(state, "empty");
                page.set_text(if has_text { "5 / 0".into() } else { "".into() });
                page.set_result("".into());
                page.set_impossible(state == "impossible");
                page.set_waiting(state == "loading");
                page.set_loading(state == "loading");
                page.set_kind(0);
                page.set_others(ModelRc::default());
                page.set_history(ModelRc::default());
                if state == "units" {
                    page.set_text("6 футов 2 дюйма в см".into());
                    page.set_result("187,96 см".into());
                    page.set_kind(1);
                }
                if state == "long" {
                    let amount = "123 456 789 012 345 678,123456 CN¥";
                    let text = "100 тысяч бат в долларах + 15% от 4200 долларов в долларах";
                    page.set_text(text.into());
                    page.set_result(amount.into());
                    let other = Exchange {
                        name: "Конвертируемая марка".into(),
                        amount: amount.into(),
                    };
                    page.set_others(ModelRc::from([other.clone(), other.clone(), other]));
                    let sum = PastSum { text: text.into(), result: amount.into() };
                    page.set_history(ModelRc::from([sum.clone(), sum.clone(), sum]));
                    page.set_left("123 456 789 012 345 678,123456".into());
                }
                let picks = matches!(state, "picker" | "nothing-found");
                page.set_choices(if state == "picker" { units() } else { ModelRc::default() });
                page.set_choosing(if picks { Side::Left } else { Side::None });
                assert_eq!(page.get_choices().row_count() > 0, state == "picker");
                desk.resize(width);
                let case = format!("calculator-{state}-{width}-{language}");
                let needed = desk.panel.get_content_min_width();
                if needed > width {
                    problems.push(format!("{case}: content needs {needed} of {width}"));
                }
                if !desk.has_free_edge() {
                    problems.push(format!("{case}: something reaches over the right edge"));
                }
                if let Some(folder) = &folder {
                    save(&desk.window, &folder.join(format!("{case}.bmp")));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

fn draw(window: &Rc<MinimalSoftwareWindow>) -> (usize, usize, Vec<Rgb8Pixel>) {
    let size = window.window().size();
    let (width, height) = (size.width as usize, size.height as usize);
    let mut pixels = vec![Rgb8Pixel::default(); width * height];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    (width, height, pixels)
}

/// Writes an uncompressed 24-bit BMP, which needs no image library.
fn save(window: &Rc<MinimalSoftwareWindow>, path: &Path) {
    let (width, height, pixels) = draw(window);
    let row = (width * 3).next_multiple_of(4);
    let mut file = b"BM".to_vec();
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
