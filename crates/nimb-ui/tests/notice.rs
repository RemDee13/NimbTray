//! The banner of a notification: its layout in every size, and what the pointer does to it.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
    time::Duration,
};

use nimb_ui::{Banner, NoticeButton, NoticeContent, NoticeSource, ServiceKind, Theme, ThemeKind};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    platform::{
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const THEMES: [(ThemeKind, &str); 4] = [
    (ThemeKind::NightGlass, "night"),
    (ThemeKind::DayGlass, "day"),
    (ThemeKind::Ink, "ink"),
    (ThemeKind::Paper, "paper"),
];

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

fn banner() -> (Banner, Rc<MinimalSoftwareWindow>) {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let banner = Banner::new().unwrap();
    let window = WINDOW.take().unwrap();
    banner.set_words(1.0);
    banner.show().unwrap();
    (banner, window)
}

fn content(source: NoticeSource) -> NoticeContent {
    NoticeContent { source, share: -1.0, minutes: -1, ..NoticeContent::default() }
}

/// What the sources say, with their longest numbers.
fn usual() -> Vec<(&'static str, NoticeContent)> {
    let more = |minutes| NoticeButton { minutes, ..NoticeButton::default() };
    vec![
        (
            "ai",
            NoticeContent {
                service: ServiceKind::ChatGpt,
                text: "garden-planner".into(),
                minutes: 1439,
                ..content(NoticeSource::AiFinished)
            },
        ),
        (
            "limit",
            NoticeContent {
                service: ServiceKind::ChatGpt,
                share: 0.92,
                minutes: 8700,
                ..content(NoticeSource::LimitAlmostUsed)
            },
        ),
        (
            "reset",
            NoticeContent {
                service: ServiceKind::ChatGpt,
                share: 1.0,
                ..content(NoticeSource::LimitReset)
            },
        ),
        (
            "timer",
            NoticeContent {
                buttons: ModelRc::from([more(5)]),
                minutes: 25,
                text: "14:58".into(),
                ..content(NoticeSource::Timer)
            },
        ),
        (
            "awake",
            NoticeContent {
                buttons: ModelRc::from([more(60)]),
                share: 0.2,
                ..content(NoticeSource::KeepAwakeEnded)
            },
        ),
        ("low", NoticeContent { share: 0.2, minutes: 119, ..content(NoticeSource::BatteryLow) }),
        ("full", NoticeContent { share: 1.0, ..content(NoticeSource::BatteryFull) }),
        (
            "keys",
            NoticeContent { buttons: ModelRc::from([more(0)]), ..content(NoticeSource::Keys) },
        ),
        (
            "reads",
            NoticeContent {
                buttons: ModelRc::from([more(0)]),
                share: 1.0,
                ..content(NoticeSource::Keys)
            },
        ),
        ("hot", NoticeContent { text: "203 °F".into(), ..content(NoticeSource::ProcessorHot) }),
        ("disk", NoticeContent { minutes: 999, ..content(NoticeSource::DiskLow) }),
        ("memory", NoticeContent { share: 1.0, ..content(NoticeSource::MemoryLow) }),
        (
            "memory with names",
            NoticeContent {
                text: "Google Chrome 118 GB, Claude Code 5.1 GB".into(),
                ..content(NoticeSource::MemoryLow)
            },
        ),
        (
            "relief",
            NoticeContent {
                text: "cargo, rustc".into(),
                buttons: ModelRc::from([NoticeButton {
                    label: "Give back".into(),
                    ..NoticeButton::default()
                }]),
                ..content(NoticeSource::Relief)
            },
        ),
        (
            "text",
            NoticeContent {
                text: "The Lighthouse, open every day".into(),
                share: 1.0,
                minutes: 112,
                buttons: ModelRc::from([NoticeButton {
                    label: "Show it".into(),
                    ..NoticeButton::default()
                }]),
                ..content(NoticeSource::PictureText)
            },
        ),
        ("no text", NoticeContent { share: 0.0, ..content(NoticeSource::PictureText) }),
        ("reading", content(NoticeSource::PictureText)),
        ("preview", content(NoticeSource::App)),
        (
            "microphone",
            NoticeContent {
                text: "MacBook Air Microphone".into(),
                share: 0.0,
                ..content(NoticeSource::Microphone)
            },
        ),
        (
            "microphone-on",
            NoticeContent {
                text: "MacBook Air Microphone".into(),
                share: 1.0,
                ..content(NoticeSource::Microphone)
            },
        ),
        ("heard", NoticeContent { text: "iPhone".into(), ..content(NoticeSource::Microphone) }),
        (
            "headphones",
            NoticeContent {
                title: "Music".into(),
                text: "No sound, headphones are gone".into(),
                buttons: ModelRc::from([NoticeButton {
                    label: "Turn on".into(),
                    ..NoticeButton::default()
                }]),
                ..content(NoticeSource::Sound)
            },
        ),
        (
            "call",
            NoticeContent {
                title: "Meetings".into(),
                text: "Call, volume 100".into(),
                ..content(NoticeSource::Sound)
            },
        ),
        (
            "language",
            NoticeContent {
                title: "Greek is downloaded".into(),
                text: "translate hello to greek".into(),
                ..content(NoticeSource::Language)
            },
        ),
        (
            "level",
            NoticeContent {
                text: "A program keeps changing the level".into(),
                ..content(NoticeSource::Sound)
            },
        ),
        ("focus", NoticeContent { share: 1.0, ..content(NoticeSource::Focus) }),
        ("focus-off", NoticeContent { share: 0.0, ..content(NoticeSource::Focus) }),
    ]
}

/// Somebody has written something in another application.
fn written(text: &str) -> NoticeContent {
    let mut icon = slint::SharedPixelBuffer::new(64, 64);
    icon.make_mut_slice().fill(slint::Rgba8Pixel { r: 111, g: 182, b: 255, a: 255 });
    NoticeContent {
        title: "Northern Lights".into(),
        text: text.into(),
        picture: slint::Image::from_rgba8(icon),
        ..content(NoticeSource::Message)
    }
}

/// More than any banner can show.
fn overflowing() -> (&'static str, NoticeContent) {
    let long = "An unusually long text that never seems to end ".repeat(4);
    let button = |label: &str| NoticeButton { label: label.into(), minutes: 0 };
    (
        "long",
        NoticeContent {
            title: long.clone().into(),
            text: long.into(),
            share: 1.0,
            buttons: ModelRc::from([
                button("Remind me again in an hour"),
                button("Open the application"),
            ]),
            ..content(NoticeSource::Timer)
        },
    )
}

/// Stands still in a window of its own size.
fn fit(banner: &Banner, scale: f32, (width, height): (f32, f32)) {
    let window = banner.window();
    window
        .dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor: scale })
        .unwrap();
    window.set_size(LogicalSize::new(width, height));
    banner.set_full_width(width);
    banner.set_full_height(height);
    banner.set_shape_width(width);
    banner.set_shape_height(height);
    banner.set_shape_radius(15.0);
    nimb_ui::settle(window);
}

/// Pixels of a whole window, row by row.
struct Picture {
    width: usize,
    scale: f32,
    pixels: Vec<Rgb8Pixel>,
}

impl Picture {
    fn take(window: &MinimalSoftwareWindow) -> Self {
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        let size = window.window().size();
        let width = size.width as usize;
        // Something behind the glass and the round corners.
        let mut pixels = vec![Rgb8Pixel::new(111, 151, 192); width * size.height as usize];
        window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width);
        });
        Self { width, scale: window.window().scale_factor(), pixels }
    }

    /// Columns between two heights, given in logical pixels.
    fn columns(&self, top: f32, bottom: f32) -> Vec<Vec<Rgb8Pixel>> {
        let rows = (top * self.scale) as usize..(bottom * self.scale) as usize;
        (0..self.width)
            .map(|x| rows.clone().map(|y| self.pixels[y * self.width + x]).collect())
            .collect()
    }

    /// Nothing is drawn between two columns.
    fn is_empty(&self, left: f32, right: f32) -> bool {
        let height = (self.pixels.len() / self.width) as f32 / self.scale;
        // Not in the round corners.
        let columns = self.columns(height / 2.0 - 2.0, height / 2.0 + 2.0);
        let range = (left * self.scale) as usize..(right * self.scale) as usize;
        let first = columns[range.start].clone();
        columns[range].iter().all(|column| *column == first)
    }

    /// An uncompressed 24-bit BMP, which needs no image library.
    fn save(&self, path: &Path) {
        let height = self.pixels.len() / self.width;
        let row = (self.width * 3).next_multiple_of(4);
        let mut file = Vec::with_capacity(54 + row * height);
        file.extend(b"BM");
        file.extend(((54 + row * height) as u32).to_le_bytes());
        file.extend([0; 4]);
        file.extend(54_u32.to_le_bytes());
        file.extend(40_u32.to_le_bytes());
        file.extend((self.width as i32).to_le_bytes());
        file.extend((-(height as i32)).to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(24_u16.to_le_bytes());
        file.extend([0; 24]);
        for line in self.pixels.chunks(self.width) {
            let start = file.len();
            file.extend(line.iter().flat_map(|p| [p.b, p.g, p.r]));
            file.resize(start + row, 0);
        }
        fs::write(path, file).unwrap();
    }
}

/// Name, the number of the look, and its height.
const SHAPES: [(&str, i32, f32); 2] = [("full", 0, 50.0), ("line", 1, 32.0)];
/// The same limits as in `nimb_core::notice`: anywhere, and on a small display.
const MOST: f32 = 360.0;
const SMALL: f32 = 310.0;

#[test]
fn nothing_overflows_in_english() {
    matrix("");
}

#[test]
fn nothing_overflows_in_russian() {
    matrix("ru");
}

#[test]
fn nothing_overflows_with_long_texts() {
    matrix("xx");
}

fn matrix(language: &str) {
    let (banner, window) = banner();
    slint::select_bundled_translation(language).unwrap();
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR");
    let mut problems = Vec::new();
    for (shape, look, height) in SHAPES {
        banner.set_look(look);
        let minimal = look == 1;
        for (name, content) in usual().into_iter().chain([overflowing()]) {
            banner.set_notice(content);
            nimb_ui::settle(banner.window());
            let needed = banner.get_needed_width().ceil();
            // The usual words are never cut, not even on a display of 1366 points.
            // What stands on a picture has any length, as a message has.
            if !["long", "text"].contains(&name) && language != "xx" && needed > MOST {
                problems.push(format!("{shape}-{name}-{language}: needs {needed}"));
            }
            let width = needed.clamp(if minimal { 96.0 } else { 310.0 }, MOST);
            for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
                for width in [width, SMALL.min(width)] {
                    // One flat colour behind the words, so anything on the margin is easy to see.
                    banner.global::<Theme>().set_kind(ThemeKind::Ink);
                    fit(&banner, scale, (width, height));
                    let picture = Picture::take(&window);
                    let case = format!("{shape}-{name}-{width}@{scale}-{language}");
                    if !picture.is_empty(3.0, 10.0) || !picture.is_empty(width - 12.0, width - 3.0)
                    {
                        problems.push(format!("{case}: something is drawn on the margin"));
                    }
                }
            }
            for (kind, theme) in THEMES {
                let Some(folder) = &folder else { break };
                banner.global::<Theme>().set_kind(kind);
                fit(&banner, 2.0, (width, height));
                let file = format!("{shape}-{name}-{language}-{theme}.bmp");
                Picture::take(&window).save(&Path::new(folder).join(file));
            }
            banner.global::<Theme>().set_kind(ThemeKind::Ink);
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn a_long_text_gets_more_lines() {
    let (banner, window) = banner();
    slint::select_bundled_translation("").unwrap();
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR");
    let long = "We meet at the north entrance at half past six and then go on together. ".repeat(4);
    let call = |text: &str| NoticeContent {
        source: NoticeSource::Alert,
        buttons: ModelRc::from(
            ["Decline", "Answer"].map(|label| NoticeButton { label: label.into(), minutes: 0 }),
        ),
        ..written(text)
    };
    let cases = [
        ("nothing", written(""), 1),
        ("short", written("See you at six"), 1),
        ("long", written(&long), 5),
        ("call", call("Incoming call"), 1),
        ("long-call", call(&long), 9),
    ];
    for (name, content, least) in cases {
        for language in ["", "ru"] {
            slint::select_bundled_translation(language).unwrap();
            banner.set_look(0);
            banner.set_notice(content.clone());
            banner.set_full_width(MOST);
            nimb_ui::settle(banner.window());
            let needed = banner.get_needed_lines();
            assert!(needed >= least && (least > 1 || needed == 1), "{name}: {needed} lines");
        }
        for lines in 1..=banner.get_needed_lines().min(3) {
            let height = 50.0 + 15.0 * (lines - 1) as f32;
            for (kind, theme) in THEMES {
                banner.global::<Theme>().set_kind(kind);
                fit(&banner, 2.0, (MOST, height));
                let picture = Picture::take(&window);
                let Some(folder) = &folder else { break };
                let file = format!("message-{name}-{lines}-{theme}.bmp");
                picture.save(&Path::new(folder).join(file));
            }
            // The words keep away from both edges.
            banner.global::<Theme>().set_kind(ThemeKind::Ink);
            fit(&banner, 2.0, (MOST, height));
            let picture = Picture::take(&window);
            let columns = picture.columns(20.0, height - 20.0);
            let empty = |column: &Vec<Rgb8Pixel>| column.iter().all(|pixel| *pixel == column[0]);
            assert!(columns[6..20].iter().all(empty), "{name}: on the left edge");
            let right = columns.len() - 24..columns.len() - 8;
            assert!(columns[right].iter().all(empty), "{name}: on the right edge");
        }
        for (look, size) in [(1, (MOST, 32.0)), (2, (38.0, 38.0))] {
            banner.set_look(look);
            nimb_ui::settle(banner.window());
            assert_eq!(banner.get_needed_lines(), 1);
            fit(&banner, 2.0, size);
            if let Some(folder) = &folder {
                let file = format!("message-{name}-look{look}.bmp");
                Picture::take(&window).save(&Path::new(folder).join(file));
            }
        }
    }
}

/// What happened, in order.
fn log(banner: &Banner) -> Rc<RefCell<Vec<String>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let note = |log: &Rc<RefCell<Vec<String>>>| {
        let log = log.clone();
        move |text: String| log.borrow_mut().push(text)
    };
    let add = note(&log);
    banner.on_pressed(move || add("pressed".into()));
    let add = note(&log);
    banner.on_closed(move || add("closed".into()));
    let add = note(&log);
    banner.on_acted(move |index| add(format!("button {index}")));
    let add = note(&log);
    banner.on_pulled(move |distance| add(format!("pulled {distance}")));
    let add = note(&log);
    banner.on_released(move || add("released".into()));
    let add = note(&log);
    banner.on_scrolled(move |distance| add(format!("scrolled {distance}")));
    let add = note(&log);
    banner.on_hover_changed(move |hovered| add(format!("hovered {hovered}")));
    log
}

#[test]
fn the_pointer_does_what_it_should() {
    for (_, look, height) in SHAPES {
        let minimal = look == 1;
        let (banner, _window) = match WINDOW.take() {
            Some(_) => unreachable!("every banner takes its window"),
            None if TIME.get().is_zero() => banner(),
            None => {
                let banner = Banner::new().unwrap();
                banner.set_words(1.0);
                banner.show().unwrap();
                (banner, WINDOW.take().unwrap())
            }
        };
        banner.set_look(look);
        banner.set_notice(NoticeContent {
            buttons: ModelRc::from(
                [5, 60].map(|minutes| NoticeButton { minutes, ..NoticeButton::default() }),
            ),
            minutes: 25,
            ..content(NoticeSource::Timer)
        });
        fit(&banner, 2.0, (MOST, height));
        let log = log(&banner);
        let send = |event| {
            banner.window().dispatch_event_with_result(event).unwrap();
            TIME.set(TIME.get() + Duration::from_millis(500));
            slint::platform::update_timers_and_animations();
        };
        let at = LogicalPosition::new;
        let button = PointerEventButton::Left;
        let click = |x, y| {
            send(WindowEvent::PointerPressed { position: at(x, y), button });
            send(WindowEvent::PointerReleased { position: at(x, y), button });
        };
        // The sign, which is a cross after the pointer has moved.
        let corner = at(20.0, height / 2.0);

        // Somebody scrolls through a page, and the banner comes in between.
        let wheel =
            |position| WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: -9.0 };
        send(wheel(at(180.0, 20.0)));
        assert_eq!(log.take(), [""; 0], "a pointer that nobody moves does nothing");

        send(WindowEvent::PointerMoved { position: at(100.0, height - 12.0) });
        assert_eq!(log.take(), ["hovered true"]);
        send(wheel(at(100.0, height - 12.0)));
        assert_eq!(log.take(), ["scrolled -9"]);
        click(100.0, height - 12.0);
        assert_eq!(log.take(), ["pressed"]);

        send(WindowEvent::PointerMoved { position: corner });
        click(corner.x, corner.y);
        assert_eq!(log.take(), ["closed"], "minimal {minimal}");
        for (x, name) in [(MOST - 35.0, "button 1"), (MOST - 98.0, "button 0")] {
            if minimal {
                break;
            }
            let y = height / 2.0;
            send(WindowEvent::PointerMoved { position: at(x, y) });
            click(x, y);
            assert_eq!(log.take(), [name], "and it is still under the pointer");
        }

        // By hand, upwards.
        send(WindowEvent::PointerPressed { position: at(60.0, 28.0), button });
        send(WindowEvent::PointerMoved { position: at(60.0, 26.0) });
        assert_eq!(log.take(), [""; 0], "a hand is never quite still");
        send(WindowEvent::PointerMoved { position: at(60.0, 8.0) });
        send(WindowEvent::PointerReleased { position: at(60.0, 8.0), button });
        assert_eq!(log.take(), ["pulled 20", "released"], "it is not a press as well");

        send(WindowEvent::PointerExited);
        assert_eq!(log.take(), ["hovered false"]);
        // The next banner in the same place starts without a pointer again.
        send(WindowEvent::PointerMoved { position: at(60.0, 28.0) });
        banner.invoke_forget_pointer();
        slint::platform::update_timers_and_animations();
        assert_eq!(log.take(), ["hovered true", "hovered false"]);
    }
}

#[test]
fn the_clock_runs_only_during_a_movement() {
    let (banner, window) = banner();
    let ticks = Rc::new(Cell::new(0));
    banner.on_tick({
        let ticks = ticks.clone();
        move || ticks.set(ticks.get() + 1)
    });
    let wait = |milliseconds: u64| {
        for _ in 0..milliseconds / 16 {
            TIME.set(TIME.get() + Duration::from_millis(16));
            slint::platform::update_timers_and_animations();
        }
        ticks.take()
    };
    wait(100);
    banner.set_length(320);
    banner.set_goal(1.0);
    assert!((15..=25).contains(&wait(1000)), "one tick for every frame");
    assert_eq!(banner.get_clock(), 1.0);
    assert!(!window.window().has_active_animations());
    assert_eq!(wait(1000), 0, "nothing runs while the banner stands still");
    // Without a movement there is one tick, so the host still gets its last frame.
    banner.set_length(0);
    banner.set_goal(2.0);
    assert_eq!((wait(100), banner.get_clock()), (1, 2.0));
}
