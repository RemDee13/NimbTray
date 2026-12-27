//! The row that keeps the computer awake: its buttons, its words and the mark on the island.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use nimb_ui::{Awake, AwakeReason, Controls, Limits, Media, Panel, Rest, ServiceBrief, Theme};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    platform::{
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const SCALE: f32 = 2.0;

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

/// Lets time pass in small steps, as a timer would see it.
fn wait(milliseconds: u64) {
    for _ in 0..milliseconds / 10 {
        TIME.set(TIME.get() + Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
    }
}

/// Pixels of a whole window, row by row.
struct Picture {
    width: usize,
    pixels: Vec<Rgb8Pixel>,
}

impl Picture {
    fn take(window: &MinimalSoftwareWindow) -> Self {
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        let size = window.window().size();
        let width = size.width as usize;
        let mut pixels = vec![Rgb8Pixel::default(); width * size.height as usize];
        window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width);
        });
        Self { width, pixels }
    }

    /// The columns of a band, given in logical pixels.
    fn columns(&self, top: f32, bottom: f32) -> Vec<Vec<Rgb8Pixel>> {
        let rows = (top * SCALE) as usize..(bottom * SCALE) as usize;
        (0..self.width)
            .map(|x| rows.clone().map(|y| self.pixels[y * self.width + x]).collect())
            .collect()
    }
}

fn resize(window: &MinimalSoftwareWindow, width: f32, height: f32) {
    let window = window.window();
    let scale_factor = SCALE;
    window.dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor }).unwrap();
    window.set_size(LogicalSize::new(width, height));
}

/// An open panel with nothing but this row, on one flat colour.
fn panel() -> (Panel, Rc<MinimalSoftwareWindow>) {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_reduce_motion(true);
    panel.global::<Media>().set_enabled(false);
    panel.global::<Controls>().set_volume_available(false);
    panel.global::<Controls>().set_brightness_available(false);
    panel.global::<Awake>().set_enabled(true);
    panel.set_open(true);
    panel.show().unwrap();
    (panel, window)
}

fn fit(panel: &Panel, window: &MinimalSoftwareWindow, width: f32, columns: i32) -> f32 {
    panel.set_columns(columns);
    panel.set_compact(width < 400.0);
    resize(window, width, 1.0);
    nimb_ui::settle(panel.window());
    let height = panel.get_content_height();
    resize(window, width, height);
    height
}

#[test]
fn every_button_does_its_own_thing() {
    let (panel, window) = panel();
    let log = Rc::new(RefCell::new(Vec::new()));
    let page = panel.global::<Awake>();
    let picks = log.clone();
    page.on_pick(move |choice| picks.borrow_mut().push(choice));
    let starts = log.clone();
    page.on_start(move || starts.borrow_mut().push(9));
    let stops = log.clone();
    page.on_stop(move || stops.borrow_mut().push(-1));
    let lengths = log.clone();
    page.on_change_length(move |step| lengths.borrow_mut().push(100 + step));
    let ends = log.clone();
    page.on_change_end(move |step| ends.borrow_mut().push(200 + step));

    let click = |x: f32, y: f32| {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            panel.window().dispatch_event_with_result(event).unwrap();
        }
    };
    // What a row of presses from left to right does, without repetitions.
    let sweep = |width: f32, y: f32| {
        for x in (16..width as i32 - 16).step_by(8) {
            click(x as f32, y);
        }
        let mut events = std::mem::take(&mut *log.borrow_mut());
        events.dedup();
        events
    };
    // The row is the last one. In it the switch comes last, and on means as long as usual.
    let y = fit(&panel, &window, 640.0, 2) - 36.0;
    assert_eq!(sweep(640.0, y), [0, 1, 2, 3, 4, 9]);
    page.set_choice(1);
    click(605.0, y);
    assert_eq!(log.take(), [-1]);
    // The times are under the switch when there is little room.
    let y = fit(&panel, &window, 341.0, 1) - 30.0;
    assert_eq!(sweep(341.0, y - 34.0), [-1]);
    assert_eq!(sweep(341.0, y), [0, 1, 2, 3, 4]);

    // A chosen end has its length and its time instead of the choices.
    page.set_choice(4);
    page.set_left(105);
    page.set_until("18:30".into());
    let steps = [95, 105, 195, 205];
    for width in [341.0, 309.0] {
        let y = fit(&panel, &window, width, 1) - 30.0;
        assert_eq!(sweep(width, y), steps, "{width}");
    }
    let y = fit(&panel, &window, 640.0, 2) - 36.0;
    assert_eq!(sweep(640.0, y), [&steps[..], &[-1]].concat());

    // The buttons do not move under the pointer when the text gets longer.
    let spots = || {
        let spot = |x| {
            click(x as f32, y);
            log.take()
        };
        (300..600).step_by(2).map(spot).collect::<Vec<_>>()
    };
    page.set_left(5);
    let short = spots();
    page.set_left(1435);
    assert_eq!(spots(), short);

    // Holding a button goes on, after a while in larger steps, and ends with the press.
    let (position, button) = (LogicalPosition::new(560.0, y), PointerEventButton::Left);
    let send = |event| panel.window().dispatch_event_with_result(event).unwrap();
    send(WindowEvent::PointerMoved { position });
    send(WindowEvent::PointerPressed { position, button });
    wait(400);
    assert_eq!(log.take(), [205], "a short press is one step");
    wait(600);
    let slow = log.take();
    assert!((4..=6).contains(&slow.len()) && slow.iter().all(|step| *step == 205), "{slow:?}");
    wait(1200);
    assert_eq!(log.take().last(), Some(&230));
    send(WindowEvent::PointerReleased { position, button });
    wait(1000);
    assert_eq!(log.take(), []);
}

/// Compares two widths of one row. Its left and right parts move apart, so the first column that
/// differs is where the space between them ends in the narrow one. A word that is cut reaches it.
fn is_cut(narrow: &[Vec<Rgb8Pixel>], wide: &[Vec<Rgb8Pixel>]) -> bool {
    let space = (8.0 * SCALE) as usize;
    let cut = |pairs: &mut dyn Iterator<Item = (&Vec<Rgb8Pixel>, &Vec<Rgb8Pixel>)>| {
        let same: Vec<_> = pairs.take_while(|(a, b)| a == b).map(|(a, _)| a).collect();
        same.len() < narrow.len() && {
            let end = &same[same.len().saturating_sub(space)..];
            end.iter().any(|column| *column != end[0])
        }
    };
    cut(&mut narrow.iter().zip(wide)) || cut(&mut narrow.iter().rev().zip(wide.iter().rev()))
}

#[test]
fn no_word_is_cut() {
    let (panel, window) = panel();
    let page = panel.global::<Awake>();
    page.set_lid(true);
    page.set_until("20:00".into());
    for language in ["", "ru"] {
        slint::select_bundled_translation(language).unwrap();
        // The longest time left, no end, and a stop by the battery.
        // And a chosen end, almost a day away.
        for (choice, left, low) in [(2, 119, 0), (3, -1, 0), (-1, -1, 30), (4, 1435, 0)] {
            page.set_choice(choice);
            page.set_left(left);
            page.set_low(low);
            let case = format!("{language}, choice {choice}");
            // Counted from the lower edge of the panel.
            let bands = |width, columns, bands: &[(f32, f32)]| {
                let height = fit(&panel, &window, width, columns);
                let picture = Picture::take(&window);
                let band = |band: &(f32, f32)| picture.columns(height - band.0, height - band.1);
                bands.iter().map(band).collect::<Vec<_>>()
            };
            // One line, or a title and a note with the times between them.
            for (narrow, wide, columns, places) in [
                (640.0, 720.0, 2, &[(56.0, 16.0)][..]),
                (341.0, 480.0, 1, &[(98.0, 70.0), (33.0, 16.0)]),
            ] {
                let (a, b) = (bands(narrow, columns, places), bands(wide, columns, places));
                for (index, (a, b)) in a.iter().zip(&b).enumerate() {
                    assert!(!is_cut(a, b), "{case}: a word is cut at {narrow}, line {index}");
                }
            }

            // In the wide sheet the row shares its line with the limits and keeps its size.
            let limits = panel.global::<Limits>();
            let line = |briefs: &[ServiceBrief]| {
                limits.set_enabled(true);
                limits.set_briefs(ModelRc::from(briefs));
                let height = fit(&panel, &window, 992.0, 3);
                Picture::take(&window).columns(height - 16.0 - 40.0, height - 16.0)
            };
            let alone = line(&[]);
            let shared =
                line(&[0.1, 0.2, 0.3].map(|used| ServiceBrief { used, ..Default::default() }));
            limits.set_enabled(false);
            limits.set_briefs(ModelRc::default());
            let place = |end: f32| (16.0 * SCALE) as usize..(end * SCALE) as usize;
            let row = &alone[place(576.0)];
            assert!(*row == shared[place(576.0)], "{case}: the limits take room from the row");
            let wide = bands(720.0, 2, &[(56.0, 16.0)]);
            assert!(
                !is_cut(row, &wide[0][place(704.0)]),
                "{case}: a word is cut in the wide sheet"
            );
            // The same check has to notice a row that is too narrow.
            if choice == 2 {
                let narrow = bands(480.0, 2, &[(56.0, 16.0)]);
                assert!(is_cut(&narrow[0], &wide[0]), "{case}: a cut word is not noticed");
            }
        }
    }
}

#[test]
fn a_reason_is_on_without_a_choice() {
    let (panel, window) = panel();
    let page = panel.global::<Awake>();
    assert!(!page.get_on() && page.get_why().is_empty());
    page.set_app("Mail".into());
    let mut seen = vec![String::new()];
    for reason in [AwakeReason::Ai, AwakeReason::Display, AwakeReason::App] {
        page.set_reason(reason);
        let why = page.get_why().to_string();
        assert!(page.get_on() && !seen.contains(&why), "{reason:?}: {why}");
        seen.push(why);
    }
    assert!(seen[3].contains("Mail"));
    // The switch turns it off, as with a session.
    let stopped = Rc::new(Cell::new(false));
    page.on_stop({
        let stopped = stopped.clone();
        move || stopped.set(true)
    });
    let y = fit(&panel, &window, 640.0, 2) - 36.0;
    let (position, button) = (LogicalPosition::new(605.0, y), PointerEventButton::Left);
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        panel.window().dispatch_event_with_result(event).unwrap();
    }
    assert!(stopped.get());
    page.set_reason(AwakeReason::Nothing);
    assert!(!page.get_on());
}

#[test]
fn the_island_is_marked_only_while_it_is_on() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let rest = Rest::new().unwrap();
    let window = WINDOW.take().unwrap();
    rest.global::<Theme>().set_reduce_motion(true);
    rest.set_capsule(true);
    rest.set_island(true);
    rest.show().unwrap();
    // The capsule is black, so anything brighter is the mark.
    let marked = |on, height| {
        rest.set_awake(on);
        resize(&window, 200.0, height);
        nimb_ui::settle(rest.window());
        let columns = Picture::take(&window).columns(0.0, height);
        let bright = |column: &Vec<Rgb8Pixel>| column.iter().any(|pixel| pixel.r > 120);
        let first = columns.iter().position(bright)?;
        Some((first, columns.iter().rposition(bright)?))
    };
    assert_eq!(marked(false, 28.0), None);
    let (first, last) = marked(true, 28.0).unwrap();
    assert!(first > 340 && last < 392, "the mark is at {first}..{last} of 400");
    rest.set_capsule(false);
    rest.set_island(false);
    assert_eq!(marked(true, 3.0), None, "a thin handle has no room for it");
}
