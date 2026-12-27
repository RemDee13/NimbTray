//! The lines of the home page in the order of the user.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
};

use nimb_ui::{
    Awake, Controls, Countdown, Home, HomePart, Limits, Media, PageKind, Panel, Readouts,
    ServiceBrief, SoundOutput, System, Theme,
};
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
}

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOW.set(Some(window.clone()));
        Ok(window)
    }
}

const ALL: [HomePart; 6] = [
    HomePart::Readings,
    HomePart::Music,
    HomePart::Levels,
    HomePart::Awake,
    HomePart::Timer,
    HomePart::Limits,
];

fn fill(panel: &Panel) {
    let media = panel.global::<Media>();
    media.set_enabled(true);
    media.set_available(true);
    media.set_title("Northern Lights".into());
    media.set_artist("Sample Artist".into());
    media.set_progress(0.4);
    let controls = panel.global::<Controls>();
    controls.set_volume_available(true);
    controls.set_brightness_available(true);
    controls.set_volume(0.7);
    controls.set_brightness(0.4);
    let output = |name: &str| SoundOutput { id: name.into(), name: name.into() };
    controls.set_outputs(ModelRc::from([output("Headphones"), output("Loudspeaker")]));
    let readouts = panel.global::<Readouts>();
    readouts.set_battery("100%".into());
    readouts.set_processor("100%".into());
    readouts.set_memory("100%".into());
    panel.global::<System>().set_enabled(true);
    panel.global::<Awake>().set_enabled(true);
    panel.global::<Countdown>().set_enabled(true);
    panel.global::<Countdown>().set_length(25);
    let limits = panel.global::<Limits>();
    limits.set_enabled(true);
    limits.set_briefs(ModelRc::from(
        [0.1, 0.5, 0.9].map(|used| ServiceBrief { used, ..Default::default() }),
    ));
}

/// Every place for every line, and pages with only a few of them.
fn orders() -> Vec<Vec<HomePart>> {
    let mut orders: Vec<Vec<HomePart>> = (0..ALL.len())
        .map(|by| {
            let mut order = ALL.to_vec();
            order.rotate_left(by);
            order
        })
        .collect();
    orders.push(ALL.iter().rev().copied().collect());
    orders.extend(ALL.iter().map(|part| vec![*part]));
    orders
        .extend(ALL.iter().map(|gone| ALL.iter().filter(|part| *part != gone).copied().collect()));
    orders.push(vec![HomePart::Limits, HomePart::Music]);
    orders.push(vec![HomePart::Timer, HomePart::Readings, HomePart::Awake]);
    orders
}

#[test]
fn the_levels_show_what_the_user_wants() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_reduce_motion(true);
    fill(&panel);
    panel.global::<Home>().set_parts(ModelRc::from([HomePart::Levels]));
    panel.set_page(PageKind::Home);
    panel.set_open(true);
    panel.show().unwrap();
    let controls = panel.global::<Controls>();
    let presses = Rc::new(Cell::new(0));
    controls.on_toggle_microphone({
        let presses = presses.clone();
        move || presses.set(presses.get() + 1)
    });
    let nothing = {
        panel.global::<Home>().set_parts(ModelRc::default());
        resize(&window, 640.0, 1.0);
        nimb_ui::settle(panel.window());
        panel.get_content_height()
    };
    panel.global::<Home>().set_parts(ModelRc::from([HomePart::Levels]));
    for (width, columns) in [(341.0, 1), (640.0, 2), (992.0, 3)] {
        panel.set_columns(columns);
        panel.set_compact(width < 400.0);
        for choice in 0..16 {
            let [volume, brightness, outputs, microphone] =
                [1, 2, 4, 8].map(|bit| choice & bit > 0);
            controls.set_shows_volume(volume);
            controls.set_shows_brightness(brightness);
            controls.set_shows_outputs(outputs);
            controls.set_shows_microphone(microphone);
            resize(&window, width, 1.0);
            nimb_ui::settle(panel.window());
            let height = panel.get_content_height();
            resize(&window, width, height);
            draw(&window);
            let case = format!("{width}: {volume} {brightness} {outputs} {microphone}");
            assert!(panel.get_content_min_width() <= width, "{case}");
            if width == 640.0 && choice == 0 {
                assert_eq!(height, nothing, "{case}: the line is empty");
            }
            presses.set(0);
            for (x, y) in (0..height as i32)
                .step_by(20)
                .flat_map(|y| (0..width as i32).step_by(20).map(move |x| (x as f32, y as f32)))
            {
                let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
                for event in [
                    WindowEvent::PointerMoved { position },
                    WindowEvent::PointerPressed { position, button },
                    WindowEvent::PointerReleased { position, button },
                ] {
                    panel.window().dispatch_event_with_result(event).unwrap();
                }
                panel.set_page(PageKind::Home);
            }
            assert_eq!(presses.get() > 0, microphone, "{case}");
        }
    }
}

fn resize(window: &MinimalSoftwareWindow, width: f32, height: f32) {
    let window = window.window();
    let scale_factor = SCALE;
    window.dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor }).unwrap();
    window.set_size(LogicalSize::new(width, height));
}

fn draw(window: &Rc<MinimalSoftwareWindow>) -> (usize, Vec<Rgb8Pixel>) {
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let size = window.window().size();
    let width = size.width as usize;
    let mut pixels = vec![Rgb8Pixel::default(); width * size.height as usize];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    (width, pixels)
}

#[test]
fn every_order_fits() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_reduce_motion(true);
    fill(&panel);
    panel.set_page(PageKind::Home);
    panel.set_open(true);
    panel.show().unwrap();
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR");
    let home = panel.global::<Home>();
    let mut problems = Vec::new();
    for (width, columns) in [(341.0, 1), (560.0, 1), (640.0, 2), (992.0, 3)] {
        panel.set_columns(columns);
        panel.set_compact(width < 400.0);
        let mut height = |parts: &[HomePart], case: &str| {
            home.set_parts(ModelRc::from(parts));
            resize(&window, width, 1.0);
            nimb_ui::settle(panel.window());
            let height = panel.get_content_height();
            resize(&window, width, height);
            let (stride, pixels) = draw(&window);
            let needed = panel.get_content_min_width();
            if needed > width {
                problems.push(format!("{case}: needs {needed} of {width}"));
            }
            let drawn = panel.get_content_height();
            if (drawn - height).abs() > 0.5 {
                problems.push(format!("{case}: height was {height}, then {drawn}"));
            }
            if let Some(folder) = &folder {
                save(&Path::new(folder).join(format!("home-{width}-{case}.bmp")), stride, &pixels);
            }
            height
        };
        let nothing = height(&[], "nothing");
        let mut heights = Vec::new();
        for order in orders() {
            let case =
                order.iter().map(|part| format!("{part:?}").to_lowercase()).collect::<Vec<_>>();
            heights.push((order.len(), height(&order, &case.join("-"))));
        }
        let of = |count: usize| heights.iter().filter(move |(n, _)| *n == count).map(|(_, h)| *h);
        let all = of(6).fold(0.0, f32::max);
        if of(5).any(|less| less > all + 0.5) {
            problems.push(format!("{width}: a page with less on it is higher than {all}"));
        }
        if nothing > all {
            problems.push(format!("{width}: the empty page is {nothing} high, the full one {all}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn save(path: &Path, width: usize, pixels: &[Rgb8Pixel]) {
    let (height, row) = (pixels.len() / width, (width * 3).next_multiple_of(4));
    let mut file = Vec::with_capacity(54 + row * height);
    file.extend(b"BM");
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
