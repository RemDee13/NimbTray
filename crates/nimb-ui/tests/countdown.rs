//! The row of the timer: its buttons, its digits and its words.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use nimb_ui::{
    Controls, Countdown, CountdownMode as Mode, CountdownOptions, CountdownPart as Part,
    CountdownPhase as Phase, Media, PageKind, Panel, Settings, SettingsPage, Theme,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, PlatformError, Rgb8Pixel,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const SCALE: f32 = 2.0;
/// The narrowest panel, one column on a small display, two columns, and wide sheets.
const SIZES: [(f32, i32); 6] =
    [(309.0, 1), (480.0, 1), (560.0, 1), (640.0, 2), (992.0, 3), (1438.0, 3)];

thread_local! {
    static WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
    static TIME: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOW.set(Some(window.clone()));
        Ok(window)
    }

    fn duration_since_start(&self) -> Duration {
        TIME.get()
    }
}

/// An open panel with nothing but this row, on one flat colour.
struct Row {
    panel: Panel,
    window: Rc<MinimalSoftwareWindow>,
    width: f32,
    /// Down to 16 under the content. The tabs come after it.
    height: f32,
}

impl Row {
    fn new() -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let panel = Panel::new().unwrap();
        let window = WINDOW.take().unwrap();
        panel.global::<Theme>().set_pace(0.0);
        panel.global::<Media>().set_enabled(false);
        panel.global::<Controls>().set_volume_available(false);
        panel.global::<Controls>().set_brightness_available(false);
        panel.global::<Countdown>().set_enabled(true);
        panel.set_open(true);
        panel.show().unwrap();
        Self { panel, window, width: 0.0, height: 0.0 }
    }

    fn page(&self) -> Countdown<'_> {
        self.panel.global::<Countdown>()
    }

    fn resize(&mut self, (width, columns): (f32, i32)) {
        self.panel.set_columns(columns);
        self.panel.set_compact(width < 400.0);
        let set = |height| {
            let event = WindowEvent::ScaleFactorChanged { scale_factor: SCALE };
            self.panel.window().dispatch_event_with_result(event).unwrap();
            self.panel.window().set_size(LogicalSize::new(width, height));
        };
        set(1.0);
        nimb_ui::settle(self.panel.window());
        let height = self.panel.get_content_height();
        (self.width, self.height) = (width, height - self.panel.get_tabs_height() + 2.0);
        set(height);
    }

    fn stacked(&self) -> bool {
        self.width < 400.0
    }

    /// The middle of the line with the main button.
    fn line(&self) -> f32 {
        self.height - if self.stacked() { 74.0 } else { 36.0 }
    }

    fn send(&self, event: WindowEvent) {
        self.panel.window().dispatch_event_with_result(event).unwrap();
    }

    fn click(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    /// The columns of a line, which is given by its distance from the lower edge.
    fn columns(&self, top: f32, bottom: f32) -> Vec<Vec<Rgb8Pixel>> {
        slint::platform::update_timers_and_animations();
        self.window.request_redraw();
        let size = self.window.window().size();
        let width = size.width as usize;
        let mut pixels = vec![Rgb8Pixel::default(); width * size.height as usize];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width);
        });
        let row = |y: f32| ((self.height - y) * SCALE) as usize;
        let rows = row(top)..row(bottom);
        (0..width).map(|x| rows.clone().map(|y| pixels[y * width + x]).collect()).collect()
    }
}

/// Lets time pass in small steps, as a timer would see it.
fn wait(milliseconds: u64) {
    for _ in 0..milliseconds / 10 {
        TIME.set(TIME.get() + Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Press {
    Mode(Mode),
    Length(i32),
    Start(i32),
    Toggle,
    Minute,
    Stop,
    Sound(bool),
    ShortBreak(i32),
    LongBreak(i32),
    Sessions(i32),
}

fn follow(row: &Row) -> Rc<RefCell<Vec<Press>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let page = row.page();
    let push = |press: Press| {
        let log = log.clone();
        move || log.borrow_mut().push(press)
    };
    page.on_toggle(push(Press::Toggle));
    page.on_add_minute(push(Press::Minute));
    page.on_stop(push(Press::Stop));
    let sounds = log.clone();
    page.on_set_sound(move |on| sounds.borrow_mut().push(Press::Sound(on)));
    let number = |press: fn(i32) -> Press| {
        let log = log.clone();
        move |number| log.borrow_mut().push(press(number))
    };
    page.on_start(number(Press::Start));
    page.on_pick_short_break(number(Press::ShortBreak));
    page.on_pick_long_break(number(Press::LongBreak));
    page.on_pick_sessions(number(Press::Sessions));
    let modes = log.clone();
    page.on_pick_mode(move |mode| modes.borrow_mut().push(Press::Mode(mode)));
    let (lengths, panel) = (log.clone(), row.panel.as_weak());
    page.on_pick_length(move |minutes| {
        lengths.borrow_mut().push(Press::Length(minutes));
        panel.unwrap().global::<Countdown>().set_length(minutes);
    });
    log
}

#[test]
fn every_button_does_its_own_thing() {
    let mut row = Row::new();
    let log = follow(&row);
    let sweep = |row: &Row| {
        for x in (16..row.width as i32 - 16).step_by(4) {
            row.click(x as f32, row.line());
        }
        let mut presses = std::mem::take(&mut *log.borrow_mut());
        if row.stacked() {
            // What has no room beside the title is under it.
            for x in (16..row.width as i32 - 16).step_by(4) {
                row.click(x as f32, row.height - 36.0);
            }
            presses.splice(0..0, std::mem::take(&mut *log.borrow_mut()));
        }
        presses.dedup();
        presses
    };
    let modes = [Mode::Timer, Mode::Pomodoro, Mode::Stopwatch];
    for (size, mode) in SIZES.into_iter().flat_map(|size| modes.map(|mode| (size, mode))) {
        row.page().set_mode(mode);
        let watch = mode == Mode::Stopwatch;
        for phase in [Phase::Running, Phase::Paused] {
            row.page().set_phase(phase);
            row.resize(size);
            // Nobody waits for the end of a stopwatch, so it has no more minutes.
            let presses = [Press::Minute, Press::Stop, Press::Toggle];
            let expected = &presses[usize::from(watch)..];
            assert_eq!(sweep(&row), expected, "{size:?}, {mode:?}, {phase:?}");
        }
        row.page().set_phase(Phase::Idle);
        row.resize(size);
        let mut presses = sweep(&row);
        let case = format!("{size:?}, {mode:?}: {presses:?}");
        assert_eq!(presses.pop(), Some(Press::Toggle), "{case}");
        let (chosen, lengths): (Vec<_>, Vec<_>) =
            presses.iter().partition(|press| matches!(press, Press::Mode(_)));
        assert_eq!(chosen, modes.map(Press::Mode), "{case}");
        assert!(lengths.iter().all(|press| matches!(press, Press::Length(1..=180))), "{case}");
        assert!(if watch { lengths.is_empty() } else { lengths.len() > 5 }, "{case}");
    }
}

/// The middle of the scale, found by pressing a place that is already chosen.
fn mark(row: &Row) -> f32 {
    let page = row.page();
    let chosen = |x: &i32| {
        page.set_length(90);
        wait(300);
        row.click(*x as f32, row.line());
        page.get_length() == 90
    };
    let places: Vec<_> = (200..450).filter(chosen).collect();
    assert_eq!(places.len(), 8, "one minute is 8 wide: {places:?}");
    (places[0] + places[7] + 1) as f32 / 2.0
}

#[test]
fn a_length_can_be_pressed_dragged_and_scrolled() {
    let mut row = Row::new();
    let log = follow(&row);
    row.resize((640.0, 2));
    let (middle, y) = (mark(&row), row.line());
    let page = row.page();
    let set = |minutes| {
        page.set_length(minutes);
        wait(300);
        log.take();
    };
    let button = PointerEventButton::Left;
    let at = |x: f32| LogicalPosition::new(middle + x, y);

    // A press goes to the minute under the pointer.
    set(15);
    row.click(middle + 80.0, y);
    assert_eq!(log.take(), [Press::Length(25)]);

    // The scale follows the hand and stops at a full minute.
    set(25);
    row.send(WindowEvent::PointerMoved { position: at(40.0) });
    row.send(WindowEvent::PointerPressed { position: at(40.0), button });
    for x in [20.0, 0.0, -20.0, -41.0] {
        row.send(WindowEvent::PointerMoved { position: at(x) });
    }
    row.send(WindowEvent::PointerReleased { position: at(-41.0), button });
    assert_eq!(page.get_length(), 35);

    // It does not move aside when the hours appear.
    set(55);
    row.click(middle + 80.0, y);
    row.click(middle, y);
    assert_eq!(page.get_length(), 65);

    // It does not go beyond its ends.
    for (from, to, end) in [(-90.0, 90.0, 1), (90.0, -90.0, 180)] {
        for _ in 0..12 {
            row.send(WindowEvent::PointerMoved { position: at(from) });
            row.send(WindowEvent::PointerPressed { position: at(from), button });
            row.send(WindowEvent::PointerMoved { position: at(to) });
            row.send(WindowEvent::PointerReleased { position: at(to), button });
        }
        assert_eq!(page.get_length(), end);
    }

    // Two fingers to the left bring later minutes, a wheel up brings more.
    set(25);
    let scroll = |delta_x, delta_y| {
        row.send(WindowEvent::PointerScrolled { position: at(0.0), delta_x, delta_y });
    };
    scroll(-20.0, 0.0);
    scroll(-20.0, 0.0);
    assert_eq!(page.get_length(), 30);
    scroll(0.0, 32.0);
    assert_eq!(page.get_length(), 32);
    // A part of a minute is dropped after a moment.
    scroll(-3.0, 0.0);
    wait(300);
    scroll(-3.0, 0.0);
    assert_eq!(page.get_length(), 32);
}

#[test]
fn nothing_moves_between_the_phases() {
    let mut row = Row::new();
    let log = follow(&row);
    for size in SIZES {
        let places = [Phase::Idle, Phase::Running, Phase::Paused, Phase::Finished].map(|phase| {
            row.page().set_phase(phase);
            row.page().set_seconds(1500);
            row.resize(size);
            // The places where the main button takes a press.
            let taken = |x: &i32| {
                row.click(*x as f32 + 0.5, row.line());
                log.take().contains(&Press::Toggle)
            };
            let places: Vec<_> = (16..row.width as i32 - 16).filter(taken).collect();
            assert!(places.len() >= 28, "{size:?}, {phase:?}: {} wide", places.len());
            (row.height, places)
        });
        assert!(places.iter().all(|place| *place == places[0]), "{size:?}: {places:?}");
    }
}

/// Where something is drawn, as ranges of columns with at most a small gap inside.
fn marks(columns: &[Vec<Rgb8Pixel>], gap: usize) -> Vec<(usize, usize)> {
    let mut marks: Vec<(usize, usize)> = Vec::new();
    for (x, column) in columns.iter().enumerate() {
        if *column == columns[0] {
            continue;
        }
        match marks.last_mut() {
            Some((_, end)) if x - *end <= gap => *end = x,
            _ => marks.push((x, x)),
        }
    }
    marks
}

#[test]
fn a_digit_does_not_move_the_others() {
    let mut row = Row::new();
    row.page().set_phase(Phase::Running);
    row.resize((640.0, 2));
    let columns = |left| {
        row.page().set_seconds(left);
        let inside = (16.0 * SCALE) as usize..(624.0 * SCALE) as usize;
        row.columns(46.0, 26.0)[inside].to_vec()
    };
    // Only the last digit is different, and a one is the narrowest.
    for (a, b) in [(1200, 1201), (1201, 1204), (601, 608), (3601, 3608), (10_791, 10_798)] {
        let (a, b) = (columns(a), columns(b));
        let differs = |x: &usize| a[*x] != b[*x];
        let first = (0..a.len()).find(differs).unwrap();
        let last = (0..a.len()).rfind(differs).unwrap();
        assert!(last - first < (12.0 * SCALE) as usize, "{first}..{last} changed");
    }
    // The digits end where they ended before, whatever is in front of them.
    let end = |left| {
        let marks = marks(&columns(left), (8.0 * SCALE) as usize);
        // The mark, the title, two buttons, the digits and the last button.
        assert_eq!(marks.len(), 6, "{marks:?}");
        (marks[3], marks[4].1)
    };
    let ends = [60 * 60 + 8, 25 * 60 + 8, 5 * 60 + 8, 8].map(end);
    assert!(ends.iter().all(|(_, x)| *x == ends[0].1), "{ends:?}");
    // Below an hour the buttons in front of them stay too.
    assert!(ends[1..].iter().all(|(button, _)| *button == ends[1].0), "{ends:?}");
}

#[test]
fn no_word_is_cut() {
    let mut row = Row::new();
    row.page().set_session(3);
    // With more room than it needs, and where the row ends.
    let (roomy, roomy_end) = ((720.0, 1), 704.0);
    for language in ["", "ru"] {
        slint::select_bundled_translation(language).unwrap();
        for (phase, mode, part) in [
            (Phase::Running, Mode::Timer, Part::Timer),
            (Phase::Running, Mode::Pomodoro, Part::Focus),
            (Phase::Paused, Mode::Pomodoro, Part::ShortBreak),
            (Phase::Running, Mode::Pomodoro, Part::LongBreak),
            (Phase::Running, Mode::Stopwatch, Part::Timer),
            (Phase::Finished, Mode::Timer, Part::Timer),
        ] {
            row.page().set_mode(mode);
            row.page().set_part(part);
            row.page().set_phase(phase);
            // The narrowest panel has no room for hours beside the longest title.
            row.page().set_seconds(30 * 60);
            row.page().set_length(180);
            let mut line = |size, end: f32| {
                row.resize(size);
                wait(300);
                let middle = row.height - row.line();
                let columns = row.columns(middle + 10.0, middle - 10.0);
                columns[(16.0 * SCALE) as usize..(end * SCALE) as usize].to_vec()
            };
            let wide = line(roomy, roomy_end);
            let space = (8.0 * SCALE) as usize;
            let title = marks(&wide, space)[1].1 + (2.0 * SCALE) as usize;
            for (size, end) in [
                ((309.0, 1), 293.0),
                ((480.0, 1), 464.0),
                ((992.0, 3), 576.0),
                ((1438.0, 3), 456.0),
            ] {
                let narrow = line(size, end);
                let case = format!("{language}, {phase:?}, {part:?} of {mode:?}, {size:?}");
                assert!(narrow[..title] == wide[..title], "{case}: the title is cut");
                // The digits and the button, and what is beside them on one line.
                let going = matches!(phase, Phase::Running | Phase::Paused);
                let buttons = match mode {
                    _ if !going || size.0 < 400.0 => 110.0,
                    Mode::Stopwatch => 140.0,
                    _ => 210.0,
                };
                let last = |line: &[Vec<Rgb8Pixel>]| {
                    line[line.len() - (buttons * SCALE) as usize..].to_vec()
                };
                assert!(last(&narrow) == last(&wide), "{case}: the digits or a button are cut");
            }
        }
    }
}

/// Presses every place of the page and types a number where that is possible.
fn explore(row: &Row, log: &RefCell<Vec<Press>>) -> Vec<Press> {
    let mut found = Vec::new();
    // Under the row with the readings, which three columns do not have.
    let top = if row.width > 900.0 { 16.0 } else { 64.0 };
    for y in (0..264).step_by(12) {
        for x in (16..row.width as i32 - 16).step_by(8) {
            // The scale moves with each press, and then other minutes are under the pointer.
            row.page().set_length(90);
            row.click(x as f32, top + y as f32);
            let mut presses = log.take();
            if presses.is_empty() {
                for text in [slint::SharedString::from("7"), Key::Return.into()] {
                    row.send(WindowEvent::KeyPressed { text: text.clone() });
                    row.send(WindowEvent::KeyReleased { text });
                }
                presses = log.take();
            }
            // Which minute of the scale it was does not matter here.
            for press in presses {
                let press = match press {
                    Press::Length(minutes) if minutes != 7 => Press::Length(0),
                    other => other,
                };
                if !found.contains(&press) {
                    found.push(press);
                }
            }
        }
    }
    found
}

#[test]
fn the_page_has_everything() {
    let mut row = Row::new();
    let log = follow(&row);
    let modes = [Mode::Timer, Mode::Pomodoro, Mode::Stopwatch];
    let pomodoro = [Press::ShortBreak(7), Press::LongBreak(7), Press::Sessions(7)];
    for size in [(309.0, 1), (640.0, 2), (992.0, 3)] {
        for mode in modes {
            for going in [false, true] {
                row.panel.set_page(PageKind::Home);
                row.page().set_mode(mode);
                row.page().set_phase(if going { Phase::Running } else { Phase::Idle });
                row.page().set_seconds(3 * 60 * 60);
                row.panel.set_page(PageKind::Timer);
                row.resize(size);
                let found = explore(&row, &log);
                let watch = mode == Mode::Stopwatch;
                let mut expected = vec![Press::Toggle];
                if going {
                    expected.push(Press::Stop);
                    expected.extend((!watch).then_some(Press::Minute));
                } else {
                    expected.extend(modes.map(Press::Mode));
                    if mode == Mode::Timer {
                        expected.extend([5, 15, 25, 60].map(Press::Start));
                    }
                    // The scale, and the field for a number of one's own.
                    expected.extend(
                        (!watch)
                            .then_some([Press::Length(0), Press::Length(7)])
                            .into_iter()
                            .flatten(),
                    );
                }
                expected.extend((!watch).then_some(Press::Sound(false)));
                if mode == Mode::Pomodoro {
                    expected.extend(pomodoro);
                }
                let case = format!("{size:?}, {mode:?}, going {going}");
                for press in &expected {
                    assert!(found.contains(press), "{case}: {press:?} is missing in {found:?}");
                }
                assert_eq!(found.len(), expected.len(), "{case}: {found:?}");
            }
        }
    }
}

#[test]
fn any_number_can_be_typed_in_the_settings() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let settings = Settings::new().unwrap();
    settings.set_page(SettingsPage::Timer);
    settings.show().unwrap();
    let window = settings.window();
    window.set_size(LogicalSize::new(760.0, 660.0));
    let log = Rc::new(RefCell::new(Vec::new()));
    let options = settings.global::<CountdownOptions>();
    let (breaks, weak) = (log.clone(), settings.as_weak());
    options.on_pick_short_break(move |minutes| {
        breaks.borrow_mut().push(minutes);
        weak.unwrap().global::<CountdownOptions>().set_short_break(minutes);
    });
    let send = |event| {
        window.dispatch_event_with_result(event).unwrap();
        slint::platform::update_timers_and_animations();
    };
    let click = |x: f32, y: f32| {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        send(WindowEvent::PointerMoved { position });
        send(WindowEvent::PointerPressed { position, button });
        send(WindowEvent::PointerReleased { position, button });
    };
    let key = |text: slint::SharedString| {
        send(WindowEvent::KeyPressed { text: text.clone() });
        send(WindowEvent::KeyReleased { text });
    };
    // The line of the short break is the one where a press picks 10 minutes.
    let places = (60..400).step_by(5).flat_map(|y| (400..740).step_by(8).map(move |x| (x, y)));
    let (x, y) = places
        .map(|(x, y)| (x as f32, y as f32))
        .find(|(x, y)| {
            click(*x, *y);
            log.take() == [10]
        })
        .unwrap();
    // The field is on the right of the ready numbers.
    let x = (x as i32..740)
        .step_by(8)
        .map(|x| x as f32)
        .find(|x| {
            click(*x, y);
            let is_ready_number = !log.take().is_empty();
            key("7".into());
            log.take() == [7] && !is_ready_number
        })
        .unwrap();
    key("6".into());
    assert_eq!(log.take(), [76]);
    key(Key::Return.into());

    // What is typed replaces the old number and counts at once.
    click(x, y);
    key("7".into());
    assert_eq!(log.take(), [7]);
    key("2".into());
    assert_eq!(log.take(), [72]);
    // Too much becomes the most there is, and letters are not taken at all.
    key("5".into());
    key("a".into());
    assert_eq!((log.take(), options.get_short_break()), (vec![180], 180));
    // One more digit changes nothing any more.
    key("5".into());
    assert_eq!(log.take(), []);
    key(Key::Return.into());
    // Leaving the field without a number brings the last one back, so the next one replaces that.
    click(x, y);
    key(Key::Backspace.into());
    key(Key::Return.into());
    assert_eq!((log.take(), options.get_short_break()), (vec![], 180));
    click(x, y);
    key("4".into());
    assert_eq!(log.take(), [4]);
    // Too little can be the beginning of a longer number, so it waits until the field is left.
    key(Key::Return.into());
    click(x, y);
    key("0".into());
    assert_eq!(log.take(), []);
    key(Key::Return.into());
    assert_eq!(log.take(), [1]);
}
