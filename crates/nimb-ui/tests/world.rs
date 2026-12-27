//! Moves a pointer over the page with the times of other places. Every part is looked for where it
//! has to be, so a part that has lost its height is found here.
#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, rc::Rc};

use nimb_ui::{CodeKind, PageKind, Panel, Theme, World, WorldFavourite, WorldHit, WorldSide};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, ModelRc, PlatformError, SharedString,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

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

    fn click(&self, x: f32, y: f32) {
        self.move_to(x, y);
        self.move_to(x, y);
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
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
    let world = panel.global::<World>();
    macro_rules! note {
        ($on:ident, [$($name:ident),*] $text:expr) => {{
            let log = log.clone();
            world.$on(move |$($name),*| log.borrow_mut().push($text));
        }};
    }
    note!(on_pressed, [x, y] format!("map {x:.2} {y:.2}"));
    note!(on_search, [text] format!("search {text}"));
    note!(on_choose, [index] format!("choose {index}"));
    note!(on_choose_favourite, [index] format!("favourite {index}"));
    note!(on_toggle_favourite, [] "star".to_owned());
    note!(on_moved, [own, minute] format!("moved {own} {minute}"));
    note!(on_go_home, [] "home".to_owned());
    note!(on_go_now, [] "now".to_owned());
    note!(on_copy, [text] format!("copy {text}"));
    let typed = log.clone();
    world.on_typed_time(move |own, text| {
        typed.borrow_mut().push(format!("time {own} {text}"));
        true
    });
    let typed = log.clone();
    world.on_typed_date(move |own, text| {
        typed.borrow_mut().push(format!("date {own} {text}"));
        true
    });
    log
}

fn fill(panel: &Panel) {
    let side = |name: &str, country: &str, time: &str, minute| WorldSide {
        name: name.into(),
        country: country.into(),
        time: time.into(),
        minute,
        day: 28,
        month: 12,
        weekday: 1,
        ..WorldSide::default()
    };
    let world = panel.global::<World>();
    world.set_enabled(true);
    world.set_own(side("Bangkok", "Thailand", "15:00", 900));
    world.set_other(side("Lisbon", "Portugal", "08:00", 480));
    world.set_at_home(false);
    world.set_at_now(false);
    world.set_ahead("−7".into());
    let favourite = |name: &str| WorldFavourite { name: name.into(), ..WorldFavourite::default() };
    world.set_favourites(ModelRc::from([favourite("Tokyo"), favourite("Delhi")]));
    let hit =
        |name: &str| WorldHit { kind: CodeKind::Country, name: name.into(), ..WorldHit::default() };
    world.set_hits(ModelRc::from([hit("Portugal"), hit("Portland")]));
}

/// The left edge, the width and the upper edge of a card.
type Card = (f32, f32, f32);

/// A width of the panel, its columns, and where both cards are from the lower edge of the page.
fn places(width: f32) -> (i32, Card, Card) {
    if width < 512.0 {
        // One above the other.
        let inner = width - 32.0;
        return (1, (16.0, inner, 240.0), (16.0, inner, 104.0));
    }
    if width < 1000.0 {
        let card = (width - 32.0 - 72.0) / 2.0;
        return (2, (16.0, card, 104.0), (16.0 + card + 72.0, card, 104.0));
    }
    // To the right of the map, in the middle of 330: a row of 26, a gap of 10 and the cards.
    let left = width - 16.0 - 32.0 - 28.0 - 340.0;
    let below = (330.0 - 276.0) / 2.0;
    (3, (left, 340.0, 240.0 + below), (left, 340.0, 104.0 + below))
}

#[test]
fn every_part_of_the_page_answers() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    panel.global::<Theme>().set_pace(0.0);
    fill(&panel);
    panel.set_open(true);
    panel.set_page(PageKind::World);
    panel.show().unwrap();
    let log = follow(&panel);
    let take = || std::mem::take(&mut *log.borrow_mut());
    let pointer = Pointer(&panel);

    for width in [341.0_f32, 640.0, 1248.0] {
        let (columns, own, other) = places(width);
        panel.set_columns(columns);
        panel.set_compact(width < 400.0);
        panel.window().set_size(LogicalSize::new(width, 100.0));
        nimb_ui::settle(panel.window());
        let height = panel.get_content_height();
        panel.window().set_size(LogicalSize::new(width, height));
        nimb_ui::settle(panel.window());
        let bottom = height - panel.get_tabs_height() - 14.0;
        take();

        for (card, name) in [(own, true), (other, false)] {
            let (left, card, top) = (card.0, card.1, bottom - card.2);
            // The strip of the day: the hand takes the middle of an hour.
            let cell = (card - 24.0 + 2.0) / 24.0;
            pointer.click(left + 12.0 + 18.5 * cell, top + 84.0);
            assert_eq!(take(), [format!("moved {name} 1080")], "{width}");
            // Either time can be typed, and either date.
            pointer.click(left + 30.0, top + 53.0);
            pointer.key("9");
            pointer.key(Key::Return);
            assert_eq!(take(), [format!("time {name} 9")], "{width}");
            pointer.click(left + card - 30.0, top + 59.0);
            pointer.key("5");
            pointer.key(Key::Return);
            assert_eq!(take(), [format!("date {name} 5")], "{width}");
            // The button at the right of the name.
            pointer.click(left + card - 25.0, top + 20.0);
            assert_eq!(take(), [if name { "home" } else { "star" }], "{width}");
            // The name asks for another place, and the letters go into the search.
            pointer.click(left + 25.0, top + 20.0);
            assert_eq!(panel.global::<World>().get_for_own(), name, "{width}");
            pointer.key("p");
            assert_eq!(take(), ["search p"], "{width}");
            pointer.key(Key::Escape);
            assert_eq!(take(), ["search "], "{width}");
        }

        // Between the cards: back to the present time, and both times for a message.
        let (x, y) = if columns == 2 {
            (width / 2.0, bottom - 104.0 + 62.0)
        } else {
            (own.0 + own.1 - 32.0, bottom - other.2 - 16.0)
        };
        pointer.click(x - 13.0, y);
        pointer.click(x + 13.0, y);
        assert_eq!(take(), ["now", "copy 15:00 Bangkok, 08:00 Lisbon, Mon Dec 28"], "{width}");

        let chips = if columns == 3 { own.2 + 23.0 } else { own.2 + 12.0 + 13.0 };
        pointer.click(own.0 + 20.0, bottom - chips);
        assert_eq!(take(), ["favourite 0"], "{width}");

        // The middle of the map, which is as wide as its place or a bit narrower.
        let top = if columns == 3 { 16.0 } else { 64.0 };
        let (map_right, map_bottom) = match columns {
            3 => (own.0 - 28.0, bottom),
            _ => (width - 16.0, bottom - own.2 - 12.0 - 26.0 - 12.0),
        };
        pointer.click((16.0 + map_right) / 2.0, (top + map_bottom) / 2.0);
        assert_eq!(take(), ["map 0.50 0.50"], "{width}");

        // The search is above the map, and the first line is the one that Return takes.
        pointer.click(120.0, top + 17.0);
        pointer.key("p");
        pointer.key(Key::Return);
        assert_eq!(take(), ["search p", "choose 0"], "{width}");
        pointer.click(120.0, top + 40.0 + 38.0 + 19.0);
        assert_eq!(take(), ["choose 1"], "{width}");
        panel.global::<World>().set_query("".into());
    }
}
