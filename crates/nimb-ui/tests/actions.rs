//! Moves a pointer over the pages and checks that each press does what the user expects.
#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, rc::Rc};

use nimb_ui::{
    Clip, Clips, ItemKind, LimitWindow, Limits, LimitsProblem, Notes, PageKind, Panel, Readouts,
    ServiceBrief, ServiceCard, Shelf, ShelfItem, System, Theme, Typing, Usage,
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
