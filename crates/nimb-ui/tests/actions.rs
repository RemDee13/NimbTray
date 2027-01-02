//! Moves a pointer over the pages and checks that each press does what the user expects.
#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use nimb_ui::{
    Clip, Clips, ItemKind, LimitWindow, Limits, LimitsProblem, Load, LoadLine, LoadReason, Notes,
    PageKind, Panel, Readouts, ServiceBrief, ServiceCard, Shelf, ShelfItem, Speed, SpeedGrade,
    SpeedMark, SpeedPast, SpeedState, SpeedTask, System, Theme, Typing, Usage,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, ModelRc, PlatformError, SharedString,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const LEFT: PointerEventButton = PointerEventButton::Left;

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

struct Pointer<'a>(&'a Panel);

impl Pointer<'_> {
    fn send(&self, event: WindowEvent) {
        slint::platform::update_timers_and_animations();
        self.0.window().dispatch_event_with_result(event).unwrap();
        slint::platform::update_timers_and_animations();
    }

    fn move_to(&self, x: f32, y: f32) {
        self.send(WindowEvent::PointerMoved { position: LogicalPosition::new(x, y) });
    }

    /// One of the `count` pages at the lower edge.
    fn press_tab(&self, index: usize, count: usize) {
        let size = self.0.window().size().to_logical(self.0.window().scale_factor());
        let step = ((size.width - 28.0) / count as f32).min(88.0);
        let middle = (count - 1) as f32 / 2.0;
        self.click(size.width / 2.0 + (index as f32 - middle) * step, size.height - 30.0);
    }

    fn click(&self, x: f32, y: f32) {
        // Twice, because the buttons of a row appear only under the pointer.
        self.move_to(x, y);
        self.move_to(x, y);
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerPressed { position, button: LEFT });
        self.send(WindowEvent::PointerReleased { position, button: LEFT });
    }

    fn drag(&self, from: (f32, f32), to: (f32, f32)) {
        self.move_to(from.0, from.1);
        let position = LogicalPosition::new(from.0, from.1);
        self.send(WindowEvent::PointerPressed { position, button: LEFT });
        self.move_to(to.0, to.1);
        self.move_to(to.0 + 1.0, to.1);
        let position = LogicalPosition::new(to.0, to.1);
        self.send(WindowEvent::PointerReleased { position, button: LEFT });
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }
}

type Log = Rc<RefCell<Vec<String>>>;

fn follow(panel: &Panel) -> Log {
    let log = Log::default();
    let index = |name: &'static str| {
        let log = log.clone();
        move |index: i32| log.borrow_mut().push(format!("{name} {index}"))
    };
    let text = |name: &'static str| {
        let log = log.clone();
        move |text: SharedString| log.borrow_mut().push(format!("{name} {text}"))
    };
    let plain = |name: &'static str| {
        let log = log.clone();
        move || log.borrow_mut().push(name.to_owned())
    };
    let clips = panel.global::<Clips>();
    clips.on_copy(index("copy"));
    clips.on_keep(index("keep"));
    clips.on_read(index("read"));
    clips.on_remove(index("delete"));
    clips.on_search(text("search"));
    clips.on_pin({
        let log = log.clone();
        move |index, on| log.borrow_mut().push(format!("pin {index} {on}"))
    });
    clips.on_allow(plain("allow"));
    let shelf = panel.global::<Shelf>();
    shelf.on_open(index("open"));
    shelf.on_drag(index("drag"));
    shelf.on_read(index("read"));
    shelf.on_remove(index("take off"));
    shelf.on_clear(plain("clear"));
    shelf.on_paste(plain("paste"));
    shelf.on_put(text("put"));
    shelf.on_rename({
        let log = log.clone();
        move |index, name| log.borrow_mut().push(format!("rename {index} {name}"))
    });
    let notes = panel.global::<Notes>();
    notes.on_create(text("create"));
    notes.on_pick(index("pick"));
    notes.on_edited(text("edited"));
    notes.on_renamed(text("renamed"));
    notes.on_remove(plain("delete note"));
    let limits = panel.global::<Limits>();
    limits.on_refresh(plain("refresh"));
    limits.on_copy_command(index("copy command"));
    limits.on_set_up(plain("set up"));
    limits.on_pick_used({
        let log = log.clone();
        move |used| log.borrow_mut().push(format!("used {used}"))
    });
    panel.global::<Usage>().on_pick_period(index("period"));
    panel.global::<Typing>().on_started(plain("typing"));
    panel.on_dismissed(plain("dismissed"));
    log
}

#[test]
fn presses_do_what_the_page_shows() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    let title = |text: &str| SharedString::from(text);
    let clips = panel.global::<Clips>();
    clips.set_enabled(true);
    clips.set_items(ModelRc::from([
        Clip { title: title("one"), ..Clip::default() },
        Clip { kind: ItemKind::Picture, pinned: true, ..Clip::default() },
    ]));
    let shelf = panel.global::<Shelf>();
    shelf.set_enabled(true);
    shelf.set_items(ModelRc::from([
        ShelfItem { title: title("a file"), ..ShelfItem::default() },
        ShelfItem { title: title("gone"), missing: true, ..ShelfItem::default() },
    ]));
    let notes = panel.global::<Notes>();
    notes.set_enabled(true);
    notes.set_names(ModelRc::from([title("First"), title("Second")]));
    notes.set_current(0);
    notes.set_name("First".into());
    panel.set_open(true);
    panel.show().unwrap();
    panel.window().set_size(LogicalSize::new(640.0, 392.0));

    let log = follow(&panel);
    let take = || std::mem::take(&mut *log.borrow_mut());
    let pointer = Pointer(&panel);

    pointer.press_tab(1, 4);
    assert_eq!(panel.get_page(), PageKind::Clipboard);

    pointer.click(200.0, 128.0);
    assert_eq!(take(), ["copy 0"]);
    pointer.click(539.0, 128.0);
    pointer.click(565.0, 128.0);
    pointer.click(591.0, 128.0);
    assert_eq!(take(), ["keep 0", "pin 0 true", "delete 0"]);
    // A picture cannot go to the shelf, so its row has two buttons.
    pointer.click(539.0, 176.0);
    pointer.click(565.0, 176.0);
    assert_eq!(take(), ["copy 1", "pin 1 false"]);
    // Where text can be read, it has a third one.
    clips.set_reads(true);
    pointer.click(539.0, 176.0);
    assert_eq!(take(), ["read 1"]);
    pointer.click(539.0, 128.0);
    assert_eq!(take(), ["keep 0"]);

    pointer.click(300.0, 78.0);
    pointer.key("a");
    pointer.key(Key::Return);
    assert_eq!(take(), ["typing", "search a", "copy 0"]);
    pointer.key(Key::Escape);
    assert_eq!(take(), ["dismissed"]);

    // The first press after a list that cannot be read asks for the permission.
    clips.set_items(ModelRc::default());
    clips.set_access_needed(true);
    let hits = (100..300).step_by(10).any(|y| {
        pointer.click(320.0, y as f32);
        take().contains(&"allow".to_owned())
    });
    assert!(hits, "the button that asks for the permission was not found");

    panel.set_page(PageKind::Shelf);
    pointer.click(60.0, 192.0);
    pointer.drag((60.0, 192.0), (90.0, 212.0));
    // The file is gone, so there is nothing to drag.
    pointer.drag((180.0, 192.0), (200.0, 212.0));
    let events = take();
    assert!(events.starts_with(&["open 0".to_owned(), "drag 0".to_owned()]), "{events:?}");
    assert!(!events.contains(&"drag 1".to_owned()), "{events:?}");

    // Clearing takes two presses in different places, unless the user wants it at once.
    pointer.click(600.0, 124.0);
    pointer.click(600.0, 124.0);
    assert_eq!(take(), [""; 0], "a double click clears the shelf");
    let clears = (300..600).step_by(6).any(|x| {
        pointer.click(600.0, 124.0);
        pointer.click(x as f32, 124.0);
        take() == ["clear"]
    });
    assert!(clears, "the shelf cannot be cleared");
    shelf.set_ask_first(false);
    pointer.click(600.0, 124.0);
    assert_eq!(take(), ["clear"]);

    // The same button takes the clipboard, or what is typed.
    pointer.click(600.0, 82.0);
    assert_eq!(take(), ["paste"]);
    pointer.click(200.0, 82.0);
    pointer.key("a");
    pointer.click(600.0, 82.0);
    pointer.key("b");
    pointer.key(Key::Return);
    assert_eq!(take(), ["typing", "put a", "put ab"]);
    shelf.set_typed("".into());
    // Otherwise the next letters go into the same field.
    panel.invoke_stop_typing();

    // Only what has no name of its own gets one here.
    shelf.set_items(ModelRc::from([
        ShelfItem { kind: ItemKind::File, title: title("a file"), ..ShelfItem::default() },
        ShelfItem { kind: ItemKind::Link, title: title("a page"), ..ShelfItem::default() },
    ]));
    let name = |left: f32| {
        pointer.move_to(left + 40.0, 192.0);
        pointer.click(left + 15.0, 163.0);
        take();
        pointer.key("c");
        pointer.key(Key::Return);
        take()
    };
    assert_eq!(name(16.0), [""; 0]);
    assert_eq!(name(138.0), ["rename 1 c"]);
    // A picture has a button there that copies its text.
    shelf.set_items(ModelRc::from([
        ShelfItem { kind: ItemKind::File, readable: true, ..ShelfItem::default() },
        ShelfItem { kind: ItemKind::File, readable: true, missing: true, ..ShelfItem::default() },
    ]));
    for left in [16.0, 138.0] {
        pointer.move_to(left + 40.0, 192.0);
        pointer.click(left + 15.0, 163.0);
    }
    assert_eq!(take(), ["read 0", "open 1"]);

    panel.set_page(PageKind::Notes);
    pointer.click(60.0, 146.0);
    assert_eq!(take(), ["pick 1"]);
    pointer.click(400.0, 200.0);
    pointer.key("b");
    assert_eq!(take(), ["typing", "edited b"]);
    // Deleting takes two presses in different places.
    pointer.click(605.0, 82.0);
    assert!(!take().contains(&"delete note".to_owned()));
    pointer.click(590.0, 82.0);
    assert_eq!(take(), ["delete note"]);

    // Keys open a page whose field takes the cursor, also when the page is there already.
    for (page, typed) in [(PageKind::Notes, "edited"), (PageKind::Clipboard, "search")] {
        for before in [PageKind::Home, page] {
            clips.set_access_needed(false);
            notes.set_text("".into());
            clips.set_query("".into());
            panel.set_page(before);
            pointer.move_to(1.0, 1.0);
            panel.invoke_stop_typing();
            take();
            panel.set_page(page);
            panel.global::<Typing>().set_wanted(true);
            pointer.move_to(2.0, 2.0);
            pointer.key("c");
            assert_eq!(take().last(), Some(&format!("{typed} c")), "{before:?} {page:?}");
        }
    }

    let limits = panel.global::<Limits>();
    limits.set_enabled(true);
    let card = |problem| ServiceCard { age: -1, problem, ..ServiceCard::default() };
    limits.set_cards(ModelRc::from([
        card(LimitsProblem::NotInstalled),
        card(LimitsProblem::SignedOut),
        card(LimitsProblem::Failed),
    ]));
    limits.set_briefs(ModelRc::from([ServiceBrief { used: 0.5, ..ServiceBrief::default() }]));
    // The second tab now.
    pointer.press_tab(1, 5);
    assert_eq!(panel.get_page(), PageKind::Limits);
    // Each card has one button, somewhere under its text.
    for (x, expected) in [(50.0, "set up"), (260.0, "copy command 1"), (470.0, "refresh")] {
        let hits = (60..260).step_by(12).find(|y| {
            pointer.click(x, *y as f32);
            !log.borrow().is_empty()
        });
        assert!(hits.is_some(), "no button for `{expected}`");
        assert_eq!(take(), [expected]);
    }
    // The button next to the settings.
    pointer.click(576.0, 32.0);
    assert_eq!(take(), ["refresh"]);
    // A press on a window turns it from what is left to what is used.
    let window = LimitWindow { used: 0.4, current: true, length: 300, ..LimitWindow::default() };
    limits.set_cards(ModelRc::from([ServiceCard {
        windows: ModelRc::from([window]),
        ..ServiceCard::default()
    }]));
    pointer.click(90.0, 108.0);
    assert_eq!(take(), ["used true"]);
    // The periods are under the windows, which would take the presses here.
    limits.set_cards(ModelRc::from([ServiceCard::default()]));
    panel.global::<Usage>().set_enabled(true);
    let hits = (60..290).step_by(8).any(|y| {
        pointer.click(590.0, y as f32);
        !log.borrow().is_empty()
    });
    assert!(hits, "the periods were not found");
    assert_eq!(take(), ["period 2"]);
    // The short view on the home page leads to the cards.
    panel.set_page(PageKind::Home);
    let hits = (60..330).step_by(10).any(|y| {
        pointer.click(320.0, y as f32);
        panel.get_page() == PageKind::Limits
    });
    assert!(hits, "the short view does not open the page");
}

#[test]
fn readings_lead_to_their_page() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    let readouts = panel.global::<Readouts>();
    readouts.set_battery("82%".into());
    readouts.set_processor("14%".into());
    readouts.set_memory("61%".into());
    let system = panel.global::<System>();
    system.set_enabled(true);
    panel.set_open(true);
    panel.show().unwrap();
    let pointer = Pointer(&panel);

    // The second tab, then back.
    panel.window().set_size(LogicalSize::new(640.0, 392.0));
    pointer.press_tab(1, 2);
    assert_eq!(panel.get_page(), PageKind::System);
    pointer.press_tab(0, 2);
    assert_eq!(panel.get_page(), PageKind::Home);

    // Each number of the first row, and nothing to the right of it.
    for x in [40.0, 180.0, 320.0] {
        panel.set_page(PageKind::Home);
        pointer.click(x, 32.0);
        assert_eq!(panel.get_page(), PageKind::System, "at {x}");
    }
    panel.set_page(PageKind::Home);
    pointer.click(540.0, 32.0);
    assert_eq!(panel.get_page(), PageKind::Home);

    // They are in the same row, or on the home page.
    for (width, columns, compact, x) in
        [(560.0, 1, false, 40.0), (341.0, 1, true, 40.0), (1000.0, 3, false, 40.0)]
    {
        panel.set_page(PageKind::Home);
        panel.set_columns(columns);
        panel.set_compact(compact);
        panel.window().set_size(LogicalSize::new(width, 392.0));
        let hits = (20..330).step_by(10).any(|y| {
            pointer.click(x, y as f32);
            panel.get_page() == PageKind::System
        });
        assert!(hits, "the readings at {width} do not open the page");
    }

    // Without the module only the battery is left, and there is no page to open.
    system.set_enabled(false);
    readouts.set_processor("".into());
    readouts.set_memory("".into());
    panel.set_page(PageKind::Home);
    panel.set_columns(2);
    panel.window().set_size(LogicalSize::new(640.0, 392.0));
    for x in (20..560).step_by(20) {
        pointer.click(x as f32, 32.0);
    }
    assert_eq!(panel.get_page(), PageKind::Home);
}

/// Presses everywhere on a page, and starts each time from the same state.
fn press_everywhere(panel: &Panel, log: &Log, prepare: impl Fn()) -> BTreeSet<String> {
    let pointer = Pointer(panel);
    for y in (20..330).step_by(9) {
        for x in (12..630).step_by(11) {
            prepare();
            pointer.click(x as f32, y as f32);
        }
    }
    // The pointer must not stay over something.
    pointer.move_to(1.0, 1.0);
    log.take().into_iter().collect()
}

fn expect(done: &BTreeSet<String>, wanted: &[&str]) {
    for wanted in wanted {
        assert!(done.contains(*wanted), "no place for `{wanted}` among {done:#?}");
    }
}

#[test]
fn the_list_of_programs_holds_them_back() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    panel.global::<System>().set_enabled(true);
    panel.set_columns(2);
    panel.set_open(true);
    panel.show().unwrap();
    panel.window().set_size(LogicalSize::new(640.0, 392.0));
    let load = panel.global::<Load>();
    load.set_available(true);
    load.set_total(8.0);
    load.set_held(2);
    let line = |key: &str| LoadLine {
        key: key.into(),
        name: key.into(),
        share: 0.5,
        memory: 1.0,
        limit: -1,
        shares: true,
        windowed: true,
        ..LoadLine::default()
    };
    load.set_lines(ModelRc::from([
        line("cargo"),
        LoadLine { limit: 25, ..line("Notes") },
        LoadLine { reason: LoadReason::Untouchable, ..line("Finder") },
    ]));
    let log = Log::default();
    let note = |name: &'static str| {
        let log = log.clone();
        move |key: SharedString| log.borrow_mut().push(format!("{name} {key}"))
    };
    load.on_give_back(note("give back"));
    load.on_show(note("show"));
    load.on_quit(note("quit"));
    load.on_limit({
        let log = log.clone();
        move |key, limit, lasting| log.borrow_mut().push(format!("{key} {limit} {lasting}"))
    });
    load.on_give_all_back({
        let log = log.clone();
        move || log.borrow_mut().push("give all back".into())
    });

    let opened = |open: &'static str| {
        let load = panel.global::<Load>();
        press_everywhere(&panel, &log, || {
            let now = load.get_opened();
            if now != open {
                log.borrow_mut().push(format!("opened {now}"));
            }
            panel.set_page(PageKind::Load);
            load.set_opened(open.into());
        })
    };
    let done = opened("");
    expect(&done, &["opened cargo", "opened Notes", "give back Notes", "give all back"]);
    assert!(!done.contains("opened Finder"), "nothing can be done with it");
    let done = opened("cargo");
    let choices = ["cargo -1 false", "cargo 0 false", "cargo 25 false", "cargo 50 false"];
    expect(&done, &choices);
    expect(&done, &["show cargo", "quit cargo"]);
    assert!(!done.contains("cargo -1 true"), "nothing lasts without a limit");
    // The same limit, but from now on whenever it runs.
    expect(&opened("Notes"), &["Notes 25 true"]);
}

/// A field that goes away while it has the cursor takes neither the number nor the next key with
/// it.
#[test]
fn a_number_is_kept_when_another_program_is_opened() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    panel.global::<System>().set_enabled(true);
    panel.set_columns(2);
    panel.set_open(true);
    panel.show().unwrap();
    panel.window().set_size(LogicalSize::new(640.0, 392.0));
    let load = panel.global::<Load>();
    load.set_available(true);
    let line = |key: &str| LoadLine {
        key: key.into(),
        name: key.into(),
        limit: -1,
        shares: true,
        ..LoadLine::default()
    };
    load.set_lines(ModelRc::from([line("Notes"), line("cargo")]));
    let log = Log::default();
    load.on_limit({
        let log = log.clone();
        move |key, limit, _| log.borrow_mut().push(format!("{key} {limit}"))
    });
    panel.set_page(PageKind::Load);
    let pointer = Pointer(&panel);
    let type_number = |x: f32, y: f32, number: &str| {
        panel.invoke_stop_typing();
        load.set_opened("Notes".into());
        log.take();
        pointer.click(x, y);
        number.chars().for_each(|digit| pointer.key(digit));
        // The field waits for more digits, and nothing else wants them.
        load.get_opened() == "Notes" && load.get_asked() < 0 && log.borrow().is_empty()
    };
    let places = (120..330).step_by(9).flat_map(|y| (12..630).step_by(11).map(move |x| (x, y)));
    let field = places.map(|(x, y)| (x as f32, y as f32)).find(|(x, y)| {
        let is_quiet = type_number(*x, *y, "30");
        pointer.key(Key::Return);
        is_quiet && log.take() == ["Notes 30"]
    });
    let (x, y) = field.expect("a field for the own number");

    assert!(type_number(x, y, "40"));
    let other = (120..330).step_by(6).find(|y| {
        // Between the choices on the left and the button on the right.
        pointer.click(470.0, *y as f32);
        load.get_opened() == "cargo"
    });
    assert!(other.is_some());
    assert_eq!(log.take(), ["Notes 40"]);
    pointer.key(Key::Escape);
    assert_eq!(panel.get_page(), PageKind::System);

    // One key takes back the question, and the next one leaves the page.
    panel.set_page(PageKind::Load);
    assert!(type_number(x, y, "5"));
    load.set_asked(0);
    pointer.move_to(1.0, 1.0);
    pointer.key(Key::Escape);
    assert_eq!((load.get_asked(), panel.get_page()), (-1, PageKind::Load));
    pointer.key(Key::Escape);
    assert_eq!(panel.get_page(), PageKind::System);
}

/// The same with a page that is left with a press on another one.
#[test]
fn escape_works_after_a_page_with_a_field() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    let notes = panel.global::<Notes>();
    notes.set_enabled(true);
    notes.set_names(ModelRc::from([SharedString::from("First")]));
    notes.set_current(0);
    panel.set_open(true);
    panel.show().unwrap();
    panel.window().set_size(LogicalSize::new(640.0, 392.0));
    let log = Log::default();
    panel.on_dismissed({
        let log = log.clone();
        move || log.borrow_mut().push("dismissed".into())
    });
    let pointer = Pointer(&panel);
    pointer.press_tab(1, 2);
    assert_eq!(panel.get_page(), PageKind::Notes);
    panel.global::<Typing>().set_wanted(true);
    pointer.move_to(2.0, 2.0);
    pointer.key("1");
    assert_eq!(notes.get_text(), "1");
    pointer.press_tab(0, 2);
    assert_eq!(panel.get_page(), PageKind::Home);
    pointer.key(Key::Escape);
    assert_eq!(log.take(), ["dismissed"]);
}

/// The program asks for it at the start, because a new window gives the keys to nobody.
#[test]
fn escape_works_before_the_first_press() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    panel.invoke_stop_typing();
    panel.set_open(true);
    panel.show().unwrap();
    panel.window().set_size(LogicalSize::new(640.0, 392.0));
    let log = Log::default();
    panel.on_dismissed({
        let log = log.clone();
        move || log.borrow_mut().push("dismissed".into())
    });
    Pointer(&panel).key(Key::Escape);
    assert_eq!(log.take(), ["dismissed"]);
}

#[test]
fn the_speed_test_answers_to_presses() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    let system = panel.global::<System>();
    system.set_enabled(true);
    system.set_network(true);
    system.set_tests(true);
    panel.set_columns(2);
    panel.set_open(true);
    panel.show().unwrap();
    panel.window().set_size(LogicalSize::new(640.0, 392.0));
    let speed = panel.global::<Speed>();
    let past = SpeedPast { down: 24.0, up: 3.0, idle: 96.0, loaded: 400.0, ..SpeedPast::default() };
    speed.set_past(ModelRc::from([past.clone(), past]));
    let mark = |task| SpeedMark { task, grade: SpeedGrade::Good };
    speed.set_marks(ModelRc::from([mark(SpeedTask::Mail), mark(SpeedTask::Games)]));
    let log = Log::default();
    let simple = |name: &'static str| {
        let log = log.clone();
        move || log.borrow_mut().push(name.into())
    };
    let index = |name: &'static str| {
        let log = log.clone();
        move |index: i32| log.borrow_mut().push(format!("{name} {index}"))
    };
    speed.on_start(simple("start"));
    speed.on_confirm(simple("confirm"));
    speed.on_cancel(simple("cancel"));
    speed.on_stop(simple("stop"));
    speed.on_clear_past(simple("clear"));
    speed.on_leave_past(simple("leave"));
    speed.on_choose(index("choose"));
    speed.on_open_past(index("open"));
    speed.on_remove_past(index("remove"));
    speed.on_pick_limit(index("limit"));

    let pages = press_everywhere(&panel, &log, || {
        if panel.get_page() == PageKind::Speed {
            log.borrow_mut().push("speed".into());
        }
        panel.set_page(PageKind::System);
    });
    expect(&pages, &["speed"]);

    let presses = |state, listing, recalled| {
        press_everywhere(&panel, &log, || {
            let speed = panel.global::<Speed>();
            if speed.get_listing() != listing {
                log.borrow_mut().push(format!("listing {}", speed.get_listing()));
            }
            if panel.get_page() == PageKind::System {
                log.borrow_mut().push("system".into());
            }
            panel.set_page(PageKind::Speed);
            speed.set_state(state);
            speed.set_listing(listing);
            speed.set_recalled(recalled);
        })
    };
    let ready = presses(SpeedState::Ready, false, false);
    expect(&ready, &["start", "open 0", "open 1", "listing true", "system"]);
    let asking = presses(SpeedState::Asking, false, false);
    expect(&asking, &["confirm", "cancel", "limit 300", "limit 1000"]);
    expect(&presses(SpeedState::Running, false, false), &["stop"]);
    let done = presses(SpeedState::Done, false, false);
    expect(&done, &["start", "choose 0", "choose 1", "system"]);
    assert!(!done.contains("leave"));
    expect(&presses(SpeedState::Done, false, true), &["leave"]);
    expect(&presses(SpeedState::Silent, false, false), &["start"]);
    let list = presses(SpeedState::Ready, true, false);
    expect(&list, &["open 0", "remove 0", "remove 1", "clear", "listing false"]);
}
