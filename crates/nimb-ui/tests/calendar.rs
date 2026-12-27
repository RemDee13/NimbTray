//! The calendar page: every state fits, and each press does what the page shows.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each state.
#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, fs, path::Path, rc::Rc};

use nimb_core::language::Language;
use nimb_ui::{
    Calendar, CalendarAccess, CalendarDay, CalendarDraft, CalendarLine, CalendarProblem,
    CalendarRepeat, CalendarSource, PageKind, Panel, Theme, ThemeKind,
};
use slint::{
    Color, ComponentHandle, LogicalPosition, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    SharedString,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const SCALE: f32 = 2.0;
/// The narrowest panel, one with two parts and one with three.
const SIZES: [(f32, i32, bool); 4] =
    [(341.0, 1, true), (480.0, 1, false), (640.0, 2, false), (1000.0, 3, false)];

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

struct Stage {
    panel: Panel,
    window: Rc<MinimalSoftwareWindow>,
}

impl Stage {
    fn new() -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let panel = Panel::new().unwrap();
        let window = WINDOW.take().unwrap();
        panel.global::<Theme>().set_kind(ThemeKind::Ink);
        panel.global::<Theme>().set_pace(0.0);
        panel.set_open(true);
        panel.global::<Calendar>().set_enabled(true);
        panel.show().unwrap();
        fill(&panel.global());
        Self { panel, window }
    }

    fn page(&self) -> Calendar<'_> {
        self.panel.global()
    }

    fn resize(&self, (width, columns, compact): (f32, i32, bool)) {
        self.panel.set_columns(columns);
        self.panel.set_compact(compact);
        self.panel.set_page(PageKind::Calendar);
        let window = self.window.window();
        let scale = WindowEvent::ScaleFactorChanged { scale_factor: SCALE };
        window.dispatch_event_with_result(scale).unwrap();
        window.set_size(LogicalSize::new(width, 1.0));
        self.settle();
        window.set_size(LogicalSize::new(width, self.panel.get_content_height()));
        self.settle();
    }

    /// Twice, because a row of conditions needs more than one step.
    fn settle(&self) {
        nimb_ui::settle(self.panel.window());
        slint::platform::update_timers_and_animations();
        nimb_ui::settle(self.panel.window());
    }

    fn send(&self, event: WindowEvent) {
        self.panel.window().dispatch_event_with_result(event).unwrap();
        slint::platform::update_timers_and_animations();
    }

    fn click(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
        self.settle();
    }

    fn write(&self, text: &str) {
        for letter in text.chars() {
            self.key(letter);
        }
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn draw(&self) -> (usize, Vec<Rgb8Pixel>) {
        slint::platform::update_timers_and_animations();
        self.window.request_redraw();
        let size = self.window.window().size();
        let width = size.width as usize;
        let mut pixels = vec![Rgb8Pixel::default(); width * size.height as usize];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width);
        });
        (width, pixels)
    }

    /// Saves a picture if somebody wants to look at it.
    fn save(&self, name: &str) {
        let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") else { return };
        let (width, pixels) = self.draw();
        let height = pixels.len() / width;
        let mut file = format!("P6 {width} {height} 255\n").into_bytes();
        file.extend(pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
        fs::write(Path::new(&folder).join(format!("calendar-{name}.ppm")), file).unwrap();
    }
}

fn line(id: i32, title: &str, start: &str, end: &str) -> CalendarLine {
    CalendarLine {
        id,
        title: title.into(),
        tone: Color::from_rgb_u8(0x3f, 0x8c, 0xff),
        start: start.into(),
        end: end.into(),
        day: 14,
        month: 10,
        last_day: 14,
        last_month: 10,
        part: 1,
        parts: 1,
        ..CalendarLine::default()
    }
}

fn holiday(title: &str, places: (&str, &str)) -> CalendarLine {
    CalendarLine {
        holiday: true,
        place: places.0.into(),
        last_place: places.1.into(),
        ..line(-1, title, "", "")
    }
}

/// October 2026, which begins on a Thursday and needs five weeks.
fn fill(page: &Calendar) {
    page.set_access(CalendarAccess::Full);
    page.set_year(2026);
    page.set_month(10);
    page.set_chosen_day(14);
    page.set_chosen_month(10);
    page.set_chosen_weekday(2);
    page.set_away(0);
    let days: Vec<_> = (0..35)
        .map(|index: i32| {
            let day = index - 2;
            let (number, month) = match day {
                ..=0 => (day + 30, 9),
                1..=31 => (day, 10),
                _ => (day - 31, 11),
            };
            CalendarDay {
                number,
                month,
                inside: month == 10,
                holiday: day == 4,
                today: day == 14,
                chosen: day == 14,
                dots: index % 4,
            }
        })
        .collect();
    page.set_days(ModelRc::from(&*days));
    page.set_lines(ModelRc::from([
        holiday("Day of the Teacher", ("Russia, Germany", "Kazakhstan")),
        line(0, "Holidays", "", ""),
        CalendarLine {
            call: "Google Meet".into(),
            joins: true,
            ..line(1, "Call with the team", "10:00", "11:00")
        },
        CalendarLine { place: "Lenina 5".into(), ..line(2, "Dentist", "18:30", "19:15") },
    ]));
    page.set_next(ModelRc::from([CalendarLine {
        parts: 3,
        last_day: 17,
        ..line(3, "Trip to the lake", "", "")
    }]));
    let source = |name: &str, account: &str, writable, usual| CalendarSource {
        name: name.into(),
        account: account.into(),
        tone: Color::from_rgb_u8(0x3f, 0x8c, 0xff),
        writable,
        shown: true,
        usual,
    };
    page.set_sources(ModelRc::from([
        source("Work", "Exchange", true, true),
        source("Birthdays", "", false, false),
        source("Home", "iCloud", true, false),
    ]));
    page.set_draft(CalendarDraft {
        fresh: true,
        editable: true,
        title: "Call".into(),
        weekday: 3,
        day: 15,
        month: 10,
        start: "15:00".into(),
        end: "16:00".into(),
        alarm: -1,
        ..CalendarDraft::default()
    });
}

#[test]
fn every_state_fits_in_english() {
    every_state_fits(&[""], &SIZES);
}

#[test]
fn every_state_fits_in_russian() {
    every_state_fits(&["ru"], &SIZES);
}

#[test]
fn every_state_fits_with_long_texts() {
    every_state_fits(&["xx"], &SIZES);
}

/// The long texts stand for all of them, so the two sizes with the least room are enough.
#[test]
fn every_state_fits_in_every_language() {
    let others: Vec<_> = Language::ALL.map(Language::code).into_iter().collect();
    every_state_fits(&others, &[SIZES[0], SIZES[2]]);
}

/// Every state in every size. A text that does not fit takes room from others, so the page would
/// need more than there is.
fn every_state_fits(languages: &[&str], sizes: &[(f32, i32, bool)]) {
    let stage = Stage::new();
    let page = stage.page();
    type Change = fn(&Calendar);
    let states: [(&str, Change); 12] = [
        ("usual", |_| {}),
        ("ask", |page| {
            page.set_access(CalendarAccess::Ask);
            page.set_lines(ModelRc::from([holiday("New Year", ("Russia", ""))]));
        }),
        ("denied", |page| {
            page.set_access(CalendarAccess::Denied);
            page.set_lines(ModelRc::default());
            page.set_next(ModelRc::default());
        }),
        ("empty", |page| {
            page.set_lines(ModelRc::default());
            page.set_next(ModelRc::default());
            page.set_offers_holidays(true);
        }),
        ("offline", |page| page.set_without_holidays(true)),
        ("missing", |page| {
            page.set_access(CalendarAccess::Missing);
            page.set_lines(ModelRc::default());
        }),
        ("crowded", |page| {
            let lines: Vec<_> =
                (0..20).map(|id| line(id, "Appointment", "10:00", "11:00")).collect();
            page.set_lines(ModelRc::from(&*lines));
        }),
        ("new", |page| page.set_writing(true)),
        ("whole", |page| {
            page.set_writing(true);
            let draft = page.get_draft();
            page.set_draft(CalendarDraft { whole: true, last_day: 17, last_month: 10, ..draft });
        }),
        ("night", |page| {
            page.set_writing(true);
            let draft = page.get_draft();
            page.set_draft(CalendarDraft { last_day: 16, last_month: 10, ..draft });
        }),
        ("row", |page| {
            page.set_writing(true);
            page.set_text("Call with the team".into());
            page.set_draft(CalendarDraft {
                fresh: false,
                row: true,
                repeat: CalendarRepeat::Weekly,
                alarm: 10,
                place: "https://meet.google.com/abc-defg-hij".into(),
                call: "Google Meet".into(),
                ..page.get_draft()
            });
        }),
        ("problem", |page| {
            page.set_writing(true);
            page.set_problem(CalendarProblem::ReadOnly);
            page.set_draft(CalendarDraft { fresh: false, editable: false, ..page.get_draft() });
        }),
    ];
    let mut problems = Vec::new();
    let cases =
        languages.iter().flat_map(|language| sizes.iter().map(move |size| (language, *size)));
    for ((language, size), (name, change)) in cases.flat_map(|case| states.map(|s| (case, s))) {
        slint::select_bundled_translation(language).unwrap();
        page.set_writing(false);
        page.set_problem(CalendarProblem::None);
        page.set_without_holidays(false);
        page.set_offers_holidays(false);
        page.set_text("".into());
        fill(&page);
        stage.resize(size);
        change(&page);
        stage.settle();
        let case = format!("{name}-{}-{language}", size.0);
        stage.save(&case);
        let needed = stage.panel.get_content_min_width();
        if needed > size.0 {
            problems.push(format!("{case}: needs {needed}"));
        }
        // Nothing may reach the margin at the right. The buttons are there with three columns.
        let end = size.0 - if size.1 == 3 { 76.0 } else { 16.0 };
        let (stride, pixels) = stage.draw();
        let column = ((end + 5.0) * SCALE) as usize;
        let rows = (72.0 * SCALE) as usize..(300.0 * SCALE) as usize;
        let mut colours: Vec<_> = rows.map(|y| pixels[y * stride + column]).collect();
        colours.sort_by_key(|pixel| (pixel.r, pixel.g, pixel.b));
        colours.dedup();
        if colours.len() > 1 {
            problems.push(format!("{case}: something is on the margin"));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

type Log = Rc<RefCell<Vec<String>>>;

fn follow(page: &Calendar) -> Log {
    let log = Log::default();
    let plain = |name: &'static str| {
        let log = log.clone();
        move || log.borrow_mut().push(name.to_owned())
    };
    let number = |name: &'static str| {
        let log = log.clone();
        move |number: i32| log.borrow_mut().push(format!("{name} {number}"))
    };
    let switch = |name: &'static str| {
        let log = log.clone();
        move |on: bool| log.borrow_mut().push(format!("{name} {on}"))
    };
    let field = |name: &'static str| {
        let log = log.clone();
        move |text: SharedString| {
            log.borrow_mut().push(format!("{name} {text}"));
            true
        }
    };
    page.on_turn(number("turn"));
    page.on_step(number("step"));
    page.on_pick(number("pick"));
    page.on_go_today(plain("today"));
    page.on_allow(plain("allow"));
    page.on_open_permission(plain("permission"));
    page.on_set_up(plain("set up"));
    page.on_refresh_holidays(plain("refresh"));
    page.on_open(number("open"));
    page.on_join(number("join"));
    page.on_add(plain("add"));
    page.on_close(plain("close"));
    page.on_join_draft(plain("join draft"));
    page.on_pick_source(number("source"));
    page.on_pick_alarm(number("alarm"));
    page.on_set_whole(switch("whole"));
    page.on_save(switch("save"));
    page.on_remove(switch("remove"));
    page.on_type_day(field("day"));
    page.on_type_start(field("start"));
    page.on_type_end(field("end"));
    page.on_type_place(field("place"));
    page.on_typed({
        let log = log.clone();
        move |text| log.borrow_mut().push(format!("typed {text}"))
    });
    page.on_pick_repeat({
        let log = log.clone();
        move |repeat| log.borrow_mut().push(format!("repeat {repeat:?}"))
    });
    log
}

/// What a press does in each place of the page, without the row of tabs.
fn explore(stage: &Stage, log: &Log, before: impl Fn()) -> Vec<String> {
    let size = stage.panel.window().size().to_logical(SCALE);
    let mut found = Vec::new();
    for y in (18..size.height as i32 - 60).step_by(9) {
        for x in (18..size.width as i32 - 8).step_by(11) {
            before();
            stage.settle();
            log.borrow_mut().clear();
            stage.click(x as f32, y as f32);
            found.append(&mut log.borrow_mut());
            stage.panel.set_page(PageKind::Calendar);
        }
    }
    found.sort();
    found.dedup();
    found
}

#[test]
fn nothing_can_be_added_without_calendars() {
    let stage = Stage::new();
    let page = stage.page();
    let log = follow(&page);
    stage.resize(SIZES[2]);
    for (access, wanted) in [(CalendarAccess::Ask, "allow"), (CalendarAccess::Denied, "permission")]
    {
        page.set_access(access);
        let found = explore(&stage, &log, || {});
        assert!(found.iter().any(|press| press == wanted), "no {wanted}: {found:?}");
        assert!(!found.contains(&"add".to_owned()), "{access:?}");
    }
}

#[test]
fn every_part_can_be_pressed() {
    let stage = Stage::new();
    let page = stage.page();
    let log = follow(&page);
    stage.resize(SIZES[2]);
    let found = explore(&stage, &log, || {});
    for day in 0..35 {
        assert!(found.contains(&format!("pick {day}")), "day {day} cannot be chosen: {found:?}");
    }
    for wanted in ["turn -1", "turn 1", "today", "add", "open 0", "open 1", "open 2", "join 1"] {
        assert!(found.iter().any(|press| press == wanted), "no {wanted}: {found:?}");
    }
    // A holiday is nothing to open.
    assert!(!found.contains(&"open -1".to_owned()));
}

#[test]
fn an_event_is_written_in_the_narrowest_panel() {
    an_event_is_written(SIZES[0]);
}

#[test]
fn an_event_is_written_in_a_tight_panel() {
    an_event_is_written(SIZES[1]);
}

#[test]
fn an_event_is_written_beside_the_month() {
    an_event_is_written(SIZES[2]);
}

#[test]
fn an_event_is_written_in_a_wide_panel() {
    an_event_is_written(SIZES[3]);
}

fn an_event_is_written(size: (f32, i32, bool)) {
    let stage = Stage::new();
    let page = stage.page();
    let log = follow(&page);
    stage.resize(size);
    // The cursor is in the line, so that one can write at once.
    page.set_writing(true);
    stage.settle();
    log.borrow_mut().clear();
    stage.write("ab");
    assert_eq!(*log.borrow(), ["typed a", "typed ab"]);
    stage.key(Key::Return);
    stage.settle();
    assert_eq!(log.borrow().last().unwrap(), "save true");
    stage.key(Key::Escape);
    page.set_writing(false);
    stage.settle();

    // Everything that was understood can be corrected.
    let start = || {
        page.set_writing(false);
        stage.settle();
        page.set_writing(true);
    };
    let found = explore(&stage, &log, start);
    for wanted in ["close", "save true", "whole true"] {
        assert!(found.iter().any(|press| press == wanted), "no {wanted}: {found:?}");
    }
    // Every field is on the page, not behind its edge.
    let mut found = Vec::new();
    let size = stage.panel.window().size().to_logical(SCALE);
    for y in (90..size.height as i32 - 60).step_by(13) {
        for x in (24..size.width as i32 - 16).step_by(24) {
            start();
            stage.settle();
            stage.click(x as f32, y as f32);
            log.borrow_mut().clear();
            stage.write("7");
            stage.key(Key::Return);
            stage.settle();
            found.append(&mut log.borrow_mut());
        }
    }
    for wanted in ["day 7", "start 7", "end 7", "place 7"] {
        assert!(found.iter().any(|entry| entry == wanted), "no {wanted}");
    }
}

/// What is typed into a field counts, although a button does not take the cursor out of it.
#[test]
fn a_field_is_read_before_saving() {
    let stage = Stage::new();
    let page = stage.page();
    let log = follow(&page);
    stage.resize(SIZES[2]);
    page.set_writing(true);
    stage.settle();
    let size = stage.panel.window().size().to_logical(SCALE);
    let mut checked = false;
    // The field of the beginning is somewhere in the row below the line.
    'places: for y in (120..190).step_by(6) {
        for x in (330..size.width as i32 - 20).step_by(12) {
            stage.click(x as f32, y as f32);
            log.borrow_mut().clear();
            stage.write("17");
            if log.borrow().iter().any(|entry| entry.starts_with("typed")) {
                continue;
            }
            for (x, y) in (60..size.height as i32 - 60)
                .rev()
                .step_by(9)
                .map(|y| (size.width - 40.0, y as f32))
            {
                stage.click(x, y);
                if log.borrow().contains(&"save true".to_owned()) {
                    break;
                }
            }
            let log = log.borrow();
            let read = log.iter().position(|entry| entry == "start 17");
            if let Some(read) = read {
                let saved = log.iter().position(|entry| entry == "save true");
                assert!(saved.is_some_and(|saved| read < saved), "{log:?}");
                checked = true;
                break 'places;
            }
        }
    }
    assert!(checked, "the field was not found");
}

/// Nothing is deleted at the first press.
#[test]
fn deleting_asks() {
    assert_eq!(answers(false), ["remove true", "save true"]);
}

/// A repeated event asks which ones are meant, before it is saved as well.
#[test]
fn a_row_of_events_asks() {
    assert_eq!(answers(true), ["remove false", "remove true", "save false", "save true"]);
}

/// What two presses in the lower part of the page can lead to.
fn answers(row: bool) -> Vec<String> {
    let stage = Stage::new();
    let page = stage.page();
    let log = follow(&page);
    stage.resize(SIZES[2]);
    let size = stage.panel.window().size().to_logical(SCALE);
    let columns: Vec<_> = (320..size.width as i32 - 16).step_by(24).collect();
    let start = || {
        page.set_writing(false);
        stage.settle();
        page.set_draft(CalendarDraft { fresh: false, row, ..page.get_draft() });
        page.set_writing(true);
        stage.settle();
        log.borrow_mut().clear();
    };
    let ended = || {
        let log = log.borrow();
        let ends = |entry: &&String| entry.starts_with("save") || entry.starts_with("remove");
        log.iter().find(ends).cloned()
    };
    let mut answers = Vec::new();
    for y in (180..size.height as i32 - 60).step_by(12) {
        for first in &columns {
            start();
            stage.click(*first as f32, y as f32);
            if let Some(end) = ended() {
                assert!(!row && end == "save true", "{end} came without a question");
                answers.push(end);
                continue;
            }
            // The answers are where the button was that has asked.
            for second in &columns {
                start();
                stage.click(*first as f32, y as f32);
                stage.click(*second as f32, y as f32);
                answers.extend(ended());
            }
        }
    }
    answers.sort();
    answers.dedup();
    answers
}
