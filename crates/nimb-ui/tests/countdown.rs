//! The row of the timer: its buttons, its digits and its words.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use nimb_ui::{Controls, Countdown, CountdownPhase as Phase, Media, Panel, Theme};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, PlatformError, Rgb8Pixel,
    platform::{
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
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
    height: f32,
}

impl Row {
    fn new() -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let panel = Panel::new().unwrap();
        let window = WINDOW.take().unwrap();
        panel.global::<Theme>().set_reduce_motion(true);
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
        (self.width, self.height) = (width, self.panel.get_content_height());
        set(self.height);
    }

    fn stacked(&self) -> bool {
        self.width < 400.0
    }

    /// The middle of the line with the main button.
    fn line(&self) -> f32 {
        self.height - if self.stacked() { 66.0 } else { 36.0 }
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
    Start(i32),
    Length(i32),
    Toggle,
    Minute,
    Stop,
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
    let starts = log.clone();
    page.on_start(move |minutes| starts.borrow_mut().push(Press::Start(minutes)));
    let lengths = log.clone();
    page.on_change_length(move |step| lengths.borrow_mut().push(Press::Length(step)));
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
            // What has no room beside the title is under it, and comes first elsewhere.
            for x in (16..row.width as i32 - 16).step_by(4) {
                row.click(x as f32, row.height - 30.0);
            }
            presses.splice(0..0, std::mem::take(&mut *log.borrow_mut()));
        }
        presses.dedup();
        presses
    };
    for size in SIZES {
        for phase in [Phase::Idle, Phase::Finished] {
            row.page().set_phase(phase);
            row.resize(size);
            let starts = [5, 10, 25, 60].map(Press::Start);
            let rest = [Press::Length(-1), Press::Length(1), Press::Toggle];
            assert_eq!(sweep(&row), [&starts[..], &rest].concat(), "{size:?}, {phase:?}");
        }
        for phase in [Phase::Running, Phase::Paused] {
            row.page().set_phase(phase);
            row.resize(size);
            let presses = [Press::Minute, Press::Stop, Press::Toggle];
            assert_eq!(sweep(&row), presses, "{size:?}, {phase:?}");
        }
    }
}

#[test]
fn nothing_moves_between_the_phases() {
    let mut row = Row::new();
    let log = follow(&row);
    for size in SIZES {
        let places = [Phase::Idle, Phase::Running, Phase::Paused, Phase::Finished].map(|phase| {
            row.page().set_phase(phase);
            row.page().set_left(1500);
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

#[test]
fn holding_a_step_goes_on_and_gets_faster() {
    let mut row = Row::new();
    let log = follow(&row);
    row.resize((640.0, 2));
    let position = LogicalPosition::new(640.0 - 16.0 - 32.0 - 4.0 - 14.0, row.line());
    let button = PointerEventButton::Left;
    row.send(WindowEvent::PointerMoved { position });
    row.send(WindowEvent::PointerPressed { position, button });
    wait(400);
    assert_eq!(log.take(), [Press::Length(1)], "a short press is one step");
    wait(600);
    assert!(log.take().iter().all(|press| *press == Press::Length(1)));
    wait(1200);
    assert_eq!(log.take().last(), Some(&Press::Length(5)));
    row.send(WindowEvent::PointerReleased { position, button });
    wait(1000);
    assert_eq!(log.take(), []);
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
        row.page().set_left(left);
        let inside = (16.0 * SCALE) as usize..(624.0 * SCALE) as usize;
        row.columns(46.0, 26.0)[inside].to_vec()
    };
    // Only the last digit is different, and a one is the narrowest.
    for (a, b) in [(1200, 1201), (1201, 1204), (601, 608), (3601, 3608), (28_791, 28_798)] {
        let (a, b) = (columns(a), columns(b));
        let differs = |x: &usize| a[*x] != b[*x];
        let first = (0..a.len()).find(differs).unwrap();
        let last = (0..a.len()).rfind(differs).unwrap();
        assert!(last - first < (12.0 * SCALE) as usize, "{first}..{last} changed");
    }
    // The digits end where they ended before, whatever is in front of them.
    let end = |left| {
        let marks = marks(&columns(left), (8.0 * SCALE) as usize);
        // The mark, the title, the digits and three buttons.
        assert_eq!(marks.len(), 6, "{marks:?}");
        marks[2].1
    };
    let ends = [60 * 60 + 8, 25 * 60 + 8, 5 * 60 + 8, 8].map(end);
    assert!(ends.iter().all(|x| *x == ends[0]), "{ends:?}");
}

#[test]
fn no_word_is_cut() {
    let mut row = Row::new();
    // With more room than it needs, and where the row ends.
    let (roomy, roomy_end) = ((720.0, 1), 704.0);
    for language in ["", "ru"] {
        slint::select_bundled_translation(language).unwrap();
        for phase in [Phase::Idle, Phase::Running, Phase::Paused, Phase::Finished] {
            row.page().set_phase(phase);
            row.page().set_left(8 * 60 * 60);
            row.page().set_length(480);
            let mut line = |size, end: f32| {
                row.resize(size);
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
                let case = format!("{language}, {phase:?}, {size:?}");
                assert!(narrow[..title] == wide[..title], "{case}: the title is cut");
                // The narrowest panel has the fixed lengths and one more minute under the title.
                let buttons = match phase {
                    Phase::Idle | Phase::Finished if size.0 < 400.0 => 148.0,
                    Phase::Idle | Phase::Finished => 290.0,
                    _ if size.0 < 400.0 => 68.0,
                    _ => 220.0,
                };
                let last = |line: &[Vec<Rgb8Pixel>]| {
                    line[line.len() - (buttons * SCALE) as usize..].to_vec()
                };
                assert!(last(&narrow) == last(&wide), "{case}: a button is cut");
            }
            // The longest length has room in its field, whose width is fixed.
            if matches!(phase, Phase::Idle | Phase::Finished) {
                let end = wide.len() - ((32.0 + 4.0 + 28.0) * SCALE) as usize;
                let field = &wide[end - (56.0 * SCALE) as usize..end];
                let words = marks(field, space);
                let free = words[0].0 > 1 && words[0].1 < field.len() - 2;
                assert!(words.len() == 1 && free, "{language}: {words:?} of {}", field.len());
            }
        }
    }
}

#[test]
fn the_fixed_lengths_are_not_cut_under_the_title() {
    let mut row = Row::new();
    let lengths = [(309.0, 1), (399.0, 1)].map(|size| {
        row.resize(size);
        let columns = row.columns(40.0, 20.0);
        columns[(16.0 * SCALE) as usize..(200.0 * SCALE) as usize].to_vec()
    });
    assert!(lengths[0] == lengths[1]);
    // Four numbers, of which three have two digits.
    assert_eq!(marks(&lengths[0], (6.0 * SCALE) as usize).len(), 4);
}
