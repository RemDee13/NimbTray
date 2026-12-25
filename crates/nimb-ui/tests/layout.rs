//! Lays out the panel and the settings for every size, style, language and set of modules.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case, and `NIMB_SNAPSHOT_CASES` to a
//! part of the names when only some of them are needed.
#![allow(clippy::unwrap_used)]

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use nimb_core::layout::{Display, Placement, ShellStyle, place};
use nimb_ui::{
    Clip, Clips, Controls, ItemKind, LimitWindow, Limits, LimitsProblem, Media, Notes, Options,
    PageKind, Panel, Readouts, ServiceBrief, ServiceCard, ServiceKind, Settings, Shelf, ShelfItem,
    Theme, ThemeKind,
};
use slint::{
    ComponentHandle, LogicalSize, ModelRc, PlatformError, Rgb8Pixel,
    platform::{
        Platform, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const SCALE: f32 = 2.0;
const THEMES: [(ThemeKind, &str); 4] = [
    (ThemeKind::NightGlass, "night"),
    (ThemeKind::DayGlass, "day"),
    (ThemeKind::Ink, "ink"),
    (ThemeKind::Paper, "paper"),
];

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

/// Bundled translations. `xx` makes every text 40% longer than English.
const LANGUAGES: [&str; 3] = ["", "ru", "xx"];

/// What the panel has to show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Content {
    Full,
    /// Nothing plays, and the computer has neither a battery nor a dimmable display.
    Sparse,
    /// Every module is off.
    Empty,
}

fn fill(panel: &Panel, content: Content, language: &str) {
    let full = content == Content::Full;
    let media = panel.global::<Media>();
    media.set_enabled(content != Content::Empty);
    media.set_available(full);
    media.set_playing(true);
    media.set_progress(0.42);
    media.set_elapsed("1:02:38".into());
    media.set_duration("2:13:54".into());
    let (title, artist) = match language {
        "ru" => ("Северное сияние".into(), "Пример исполнителя".into()),
        "xx" => (
            "An unusually long track title that never seems to end ".repeat(3),
            "Künstlergemeinschaft für zeitgenössische Musik ".repeat(3),
        ),
        _ => ("Northern Lights".into(), "Sample Artist".into()),
    };
    media.set_title(title.into());
    media.set_artist(artist.into());

    let controls = panel.global::<Controls>();
    controls.set_volume_available(content != Content::Empty);
    controls.set_brightness_available(full);
    controls.set_volume(1.0);
    controls.set_brightness(0.35);

    let readouts = panel.global::<Readouts>();
    let show = |visible: bool, text: &str| if visible { text.into() } else { "".into() };
    readouts.set_battery(show(full, "100%"));
    readouts.set_processor(show(content != Content::Empty, "100%"));
    readouts.set_memory(show(content != Content::Empty, "100%"));
}

const PAGES: [(PageKind, &str); 5] = [
    (PageKind::Home, "home"),
    (PageKind::Limits, "limits"),
    (PageKind::Clipboard, "clipboard"),
    (PageKind::Shelf, "shelf"),
    (PageKind::Notes, "notes"),
];

/// Full: ordinary readings, a saved one with a problem, and one that is over.
/// Sparse: nothing but problems.
fn fill_limits(panel: &Panel, content: Content, language: &str) {
    let limits = panel.global::<Limits>();
    limits.set_enabled(content != Content::Empty);
    limits.set_show_used(language == "ru");
    let window = |scope: &str, used, length, reset, even, runs_out| LimitWindow {
        scope: if language == "xx" { scope.repeat(4).into() } else { scope.into() },
        used,
        length,
        reset,
        even,
        runs_out,
        current: true,
    };
    let old = |length| LimitWindow { current: false, ..window("", 0.4, length, -1, -1.0, -1) };
    let card = |kind, windows: &[LimitWindow], problem| ServiceCard {
        kind,
        windows: ModelRc::from(windows),
        age: if windows.is_empty() { -1 } else { 1200 },
        problem,
        ..ServiceCard::default()
    };
    let (claude, chat_gpt, gemini) =
        (ServiceKind::Claude, ServiceKind::ChatGpt, ServiceKind::Gemini);
    let cards = if content == Content::Full {
        [
            card(claude, &[old(300), window("", 1.0, 10080, -1, -1.0, -1)], LimitsProblem::TooOld),
            ServiceCard {
                plan: "Enterprise".into(),
                busy: true,
                ..card(
                    chat_gpt,
                    &[
                        window("", 0.13, 300, 161, 0.46, -1),
                        window("", 0.82, 10080, 4127, 0.59, 1322),
                        window("Small model", 0.0, 10080, 10079, -1.0, -1),
                    ],
                    LimitsProblem::None,
                )
            },
            card(gemini, &[window("Gemini Models", 0.0, 0, 8640, -1.0, -1)], LimitsProblem::None),
        ]
    } else {
        [
            card(claude, &[], LimitsProblem::SignedOut),
            card(chat_gpt, &[], LimitsProblem::Failed),
            card(gemini, &[], LimitsProblem::NotInstalled),
        ]
    };
    limits.set_cards(ModelRc::from(cards));
    let brief = |kind, used, warning| ServiceBrief { kind, used, warning };
    let briefs = [brief(claude, 1.0, true), brief(chat_gpt, 0.82, true), brief(gemini, 0.0, false)];
    limits.set_briefs(if content == Content::Full {
        ModelRc::from(briefs)
    } else {
        ModelRc::default()
    });
}

fn fill_pages(panel: &Panel, content: Content, language: &str) {
    fill_limits(panel, content, language);
    let on = content != Content::Empty;
    let full = content == Content::Full;
    let long = language == "xx";
    let title = |text: &str| if long { text.repeat(8).into() } else { text.into() };

    let clips = panel.global::<Clips>();
    clips.set_enabled(on);
    clips.set_access_needed(!full);
    clips.set_copied(1);
    let entry = |kind, text: &str, source: &str, age_unit, pinned| Clip {
        kind,
        title: title(text),
        source: title(source),
        width: 12800,
        height: 7200,
        age_unit,
        age: 28,
        pinned,
        ..Clip::default()
    };
    let entries = [
        entry(ItemKind::Text, "The quick brown fox jumps over the lazy dog", "Notes", 0, false),
        entry(
            ItemKind::Link,
            "https://example.com/some/long/address?with=query",
            "Safari",
            1,
            true,
        ),
        entry(ItemKind::Picture, "", "Preview", 2, false),
        entry(ItemKind::File, "Report 2026.pdf, Photo.jpg", "Finder", 3, false),
        entry(ItemKind::Text, "+7 900 000-00-00", "", 3, true),
        entry(ItemKind::Text, "Съешь же ещё этих мягких французских булок", "Safari", 3, false),
    ];
    clips.set_items(if full { ModelRc::from(entries) } else { ModelRc::default() });

    let shelf = panel.global::<Shelf>();
    shelf.set_enabled(on);
    shelf.set_drop_target(false);
    let item = |kind, text: &str, missing| ShelfItem {
        kind,
        title: title(text),
        missing,
        ..ShelfItem::default()
    };
    let items = [
        item(ItemKind::File, "Report for the third quarter.pdf", false),
        item(ItemKind::Folder, "Project", false),
        item(ItemKind::Link, "example.com", false),
        item(ItemKind::Text, "Remember to buy milk", false),
        item(ItemKind::File, "Old.txt", true),
        item(ItemKind::File, "Averyveryverylongnamewithoutanyspaces.tar.gz", false),
    ];
    shelf.set_items(if full { ModelRc::from(items) } else { ModelRc::default() });

    let notes = panel.global::<Notes>();
    notes.set_enabled(on);
    let names = [title("Shopping"), title("Ideas for the trip"), title("Заметка")];
    notes.set_names(if full { ModelRc::from(names) } else { ModelRc::default() });
    notes.set_current(if full { 1 } else { -1 });
    notes.set_name(title("Ideas for the trip"));
    notes.set_text(title("Lake, then the old town.\n\nBook the train before Friday. "));
}

// The interface platform belongs to a thread, and every test has its own, so these run in parallel.

#[test]
fn nothing_overflows_in_english() {
    check(|folder, problems| check_panel("", folder, problems));
}

#[test]
fn nothing_overflows_in_russian() {
    check(|folder, problems| check_panel("ru", folder, problems));
}

#[test]
fn nothing_overflows_with_long_texts() {
    check(|folder, problems| check_panel("xx", folder, problems));
}

#[test]
fn nothing_overflows_in_the_settings() {
    check(check_settings);
}

fn check(matrix: impl FnOnce(Option<&Path>, &mut Vec<String>)) {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let folder = std::env::var_os("NIMB_SNAPSHOT_DIR").map(PathBuf::from);
    let mut problems = Vec::new();
    matrix(folder.as_deref(), &mut problems);
    assert!(problems.is_empty(), "{problems:#?}");
}

fn check_panel(language: &str, folder: Option<&Path>, problems: &mut Vec<String>) {
    let widths = [341.0, 512.0, 720.0, 1024.0, 1280.0, 1470.0, 1920.0, 3440.0];
    let mut slots: Vec<Placement> = Vec::new();
    for style in ShellStyle::ALL {
        for width in widths {
            let display = Display { width, height: 900.0, cutout: None, top_inset: 24.0 };
            let slot = place(style, display, 0.0);
            if !slots.iter().any(|s| s.open.width == slot.open.width && s.columns == slot.columns) {
                slots.push(slot);
            }
        }
    }
    assert!(slots.len() >= 6, "the matrix lost its variety: {slots:?}");

    // One panel goes through all cases, as it does when settings or the display change.
    let panel = Panel::new().unwrap();
    let window = WINDOW.take().unwrap();
    panel.global::<Theme>().set_reduce_motion(true);
    panel.set_open(true);
    panel.show().unwrap();
    slint::select_bundled_translation(language).unwrap();
    for content in [Content::Full, Content::Sparse, Content::Empty] {
        fill(&panel, content, language);
        fill_pages(&panel, content, language);
        // Without modules there are no other pages to go to.
        let pages = if content == Content::Empty { &PAGES[..1] } else { &PAGES[..] };
        for (slot, (page, name)) in slots.iter().flat_map(|s| pages.iter().map(move |p| (s, p))) {
            let width = slot.open.width as f32;
            let case = format!("{name}-{width}x{}-{content:?}-{language}", slot.columns);
            panel.set_page(*page);
            panel.set_columns(slot.columns.into());
            panel.set_compact(slot.compact);
            resize(&window, width, 1.0);
            nimb_ui::settle(panel.window());
            let height = panel.get_content_height();
            resize(&window, width, height);
            draw(&window);

            let needed = panel.get_content_min_width();
            if needed > width {
                problems.push(format!("{case}: content needs {needed} of {width}"));
            }
            let drawn = panel.get_content_height();
            if (drawn - height).abs() > 0.5 {
                problems.push(format!("{case}: height was {height} before drawing, then {drawn}"));
            }
            let Some(folder) = folder else { continue };
            let themes = if content == Content::Full { &THEMES[..] } else { &THEMES[..1] };
            for (kind, theme) in themes {
                panel.global::<Theme>().set_kind(*kind);
                save(&window, &folder.join(format!("{case}-{theme}.bmp")));
            }
        }
    }
}

fn check_settings(folder: Option<&Path>, problems: &mut Vec<String>) {
    let settings = Settings::new().unwrap();
    let window = WINDOW.take().unwrap();
    settings.show().unwrap();
    let options = settings.global::<Options>();
    options.set_version("0.1.0".into());
    options.set_music_unavailable(true);
    // The longest form of the pages: the history is on, but not allowed.
    options.set_clipboard(true);
    options.set_clipboard_allowed(false);
    settings.set_title_bar(28.0);
    options.set_history_length(500);
    let (width, height) = (640.0, 480.0);
    for language in LANGUAGES {
        slint::select_bundled_translation(language).unwrap();
        for page in 0..7 {
            settings.set_page(page);
            resize(&window, width, height);
            nimb_ui::settle(settings.window());
            draw(&window);
            let case = format!("settings-{page}-{language}");
            let needed = (settings.get_content_min_width(), settings.get_content_min_height());
            if needed.0 > width || needed.1 > height {
                problems.push(format!("{case}: needs {needed:?} of {width}x{height}"));
            }
            let Some(folder) = folder else { continue };
            for (kind, theme) in THEMES {
                settings.global::<Theme>().set_kind(kind);
                save(&window, &folder.join(format!("{case}-{theme}.bmp")));
            }
        }
    }
}

fn resize(window: &MinimalSoftwareWindow, width: f32, height: f32) {
    let window = window.window();
    window
        .dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor: SCALE })
        .unwrap();
    window.set_size(LogicalSize::new(width, height));
}

fn draw(window: &Rc<MinimalSoftwareWindow>) -> (usize, usize, Vec<Rgb8Pixel>) {
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let size = window.window().size();
    let (width, height) = (size.width as usize, size.height as usize);
    let mut pixels = vec![Rgb8Pixel::default(); width * height];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    (width, height, pixels)
}

/// Writes an uncompressed 24-bit BMP, which needs no image library.
fn save(window: &Rc<MinimalSoftwareWindow>, path: &Path) {
    let wanted = std::env::var("NIMB_SNAPSHOT_CASES").unwrap_or_default();
    if !path.file_name().unwrap().to_str().unwrap().contains(&wanted) {
        return;
    }
    let (width, height, pixels) = draw(window);
    let row = (width * 3).next_multiple_of(4);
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
        file.extend(line.iter().flat_map(|p| [p.b, p.g, p.r]));
        file.resize(start + row, 0);
    }
    fs::write(path, file).unwrap();
}
