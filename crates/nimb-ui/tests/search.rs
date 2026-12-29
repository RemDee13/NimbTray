//! The search window.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case.
#![allow(clippy::unwrap_used)]

use std::{
    cell::RefCell,
    fs,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use nimb_ui::{
    Calculator, Exchange, SearchAct, SearchDay, SearchFilter, SearchGroup, SearchKind, SearchLine,
    SearchRow, SearchState, SearchTab, SearchTile, SearchView, SearchWindow, Theme, ThemeKind,
};
use slint::{
    ComponentHandle, Image, LogicalPosition, LogicalSize, Model, ModelRc, PlatformError, Rgb8Pixel,
    Rgba8Pixel, SharedPixelBuffer, SharedString,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{
            MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType, TargetPixel,
        },
    },
};

const LANGUAGES: [&str; 3] = ["", "ru", "xx"];
const THEMES: [(ThemeKind, &str); 4] = [
    (ThemeKind::NightGlass, "night"),
    (ThemeKind::DayGlass, "day"),
    (ThemeKind::Ink, "ink"),
    (ThemeKind::Paper, "paper"),
];
const SCALE: f32 = 2.0;
const GEAR: &str = "M12 8 A4 4 0 1 1 12 16 A4 4 0 1 1 12 8 Z";
const TOP: f32 = 58.0;
const ROW: f32 = 44.0;
const CAPTION: f32 = 28.0;
const FOOT: f32 = 41.0;
/// Slint says Command so on macOS.
const COMMAND: Key = Key::Control;

thread_local! {
    static WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
    static START: Instant = Instant::now();
}

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOW.set(Some(window.clone()));
        Ok(window)
    }

    fn duration_since_start(&self) -> Duration {
        START.with(Instant::elapsed)
    }
}

/// What the window has asked for.
#[derive(Debug, Clone, PartialEq)]
enum Said {
    Edited(String),
    Pressed(i32, bool),
    Nth(i32),
    Step(i32),
    Page(i32),
    Dragged(i32),
    Copy,
    CopyRow(i32),
    Path,
    Filter(SearchFilter),
    Next(i32),
    Dismissed,
    Settings,
    Tile(i32),
    Picked(i32, i32),
    Preview(i32),
    Rows,
    Play,
    Place(i32),
    Doubted(i32, i32),
    Wrong,
    Aloud(i32),
    Language(i32),
    NextLanguage(i32),
    Spread,
    Turn(bool),
    Stop,
}

struct Hands {
    search: SearchWindow,
    window: Rc<MinimalSoftwareWindow>,
    said: Rc<RefCell<Vec<Said>>>,
}

fn picture() -> Image {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(60, 60);
    pixels.make_mut_slice().fill(Rgba8Pixel { r: 60, g: 130, b: 230, a: 255 });
    Image::from_rgba8_premultiplied(pixels)
}

fn caption(group: SearchGroup, more: i32) -> SearchRow {
    SearchRow { line: SearchLine::Caption, group, more, ..SearchRow::default() }
}

fn program(title: &str) -> SearchRow {
    SearchRow {
        line: SearchLine::Item,
        title: title.into(),
        kind: SearchKind::Program,
        picture: picture(),
        running: title.len() > 6,
        act: SearchAct::Open,
        other: SearchAct::Folder,
        ..SearchRow::default()
    }
}

fn own(title: &str, note: &str, kind: SearchKind) -> SearchRow {
    SearchRow {
        line: SearchLine::Item,
        title: title.into(),
        note: note.into(),
        kind,
        sign: GEAR.into(),
        act: SearchAct::Open,
        ..SearchRow::default()
    }
}

fn found() -> Vec<SearchRow> {
    vec![
        program("Safari"),
        caption(SearchGroup::Programs, 12),
        program("Preview"),
        program("A program with a name that nobody could ever read to its very end in a window"),
        caption(SearchGroup::Own, 0),
        own("Keep awake", "", SearchKind::Button),
        own("Accent colour", "Appearance", SearchKind::Setting),
        own("Notes", "", SearchKind::Page),
    ]
}

fn sum() -> SearchRow {
    SearchRow {
        line: SearchLine::Sum,
        act: SearchAct::Copy,
        other: SearchAct::Calculator,
        ..SearchRow::default()
    }
}

fn time() -> SearchRow {
    SearchRow {
        line: SearchLine::Fact,
        title: "20:42".into(),
        note: "Tokyo, Japan".into(),
        day: SearchDay::Today,
        ahead: "+6".into(),
        act: SearchAct::Copy,
        other: SearchAct::World,
        ..SearchRow::default()
    }
}

/// The question, the search engine and somebody to ask.
fn internet(kind: SearchKind) -> Vec<SearchRow> {
    let row = |kind, title: &str, other| SearchRow {
        line: SearchLine::Item,
        title: title.into(),
        kind,
        act: SearchAct::Open,
        other,
        ..SearchRow::default()
    };
    vec![
        row(kind, "", SearchAct::Web),
        row(SearchKind::Engine, "Google", SearchAct::Nothing),
        row(SearchKind::Assistant, "Duck.ai", SearchAct::Nothing),
    ]
}

fn answer() -> Vec<SearchRow> {
    vec![
        SearchRow {
            line: SearchLine::Fact,
            title: "62 years".into(),
            note: "born September 2, 1964".into(),
            kind: SearchKind::Data,
            act: SearchAct::Copy,
            other: SearchAct::Article,
            ..SearchRow::default()
        },
        SearchRow {
            line: SearchLine::Item,
            title: "Keanu Reeves".into(),
            kind: SearchKind::Article,
            act: SearchAct::Article,
            other: SearchAct::Copy,
            ..SearchRow::default()
        },
    ]
}

fn article() -> SearchRow {
    SearchRow {
        line: SearchLine::Article,
        title: "Diffuse sky radiation".into(),
        text: "Diffuse sky radiation is solar radiation reaching the Earth’s surface after having \
               been scattered from the direct solar beam by molecules or particulates in the \
               atmosphere. It is also called sky radiation, the determinative process for changing \
               the colors of the sky."
            .into(),
        kind: SearchKind::Wikipedia,
        act: SearchAct::Article,
        other: SearchAct::Copy,
        ..SearchRow::default()
    }
}

fn file(title: &str, note: &str) -> SearchRow {
    SearchRow {
        line: SearchLine::Item,
        title: title.into(),
        note: note.into(),
        kind: SearchKind::File,
        date_day: 14,
        date_month: 3,
        picture: picture(),
        act: SearchAct::Open,
        other: SearchAct::Folder,
        ..SearchRow::default()
    }
}

/// Everything that a row about files can be.
fn files() -> Vec<SearchRow> {
    let closed = |kind, note: &str| SearchRow {
        line: SearchLine::Item,
        kind,
        title: note.into(),
        act: SearchAct::Allow,
        ..SearchRow::default()
    };
    let long = "A very long name of a file about the lease of a flat by the sea in 2025.pages";
    vec![
        caption(SearchGroup::Files, 57),
        SearchRow { previews: true, ..file("Lease agreement.pdf", "Documents") },
        SearchRow { state: SearchState::Cloud, date_year: 2024, ..file("Lease.docx", "iCloud") },
        SearchRow { state: SearchState::Away, ..file(long, "Archive ▸ 2025 ▸ Flats") },
        caption(SearchGroup::Text, 0),
        SearchRow {
            kind: SearchKind::Text,
            page: 12,
            before: "The parties sign this ".into(),
            found: "lease".into(),
            after: " for the term of eleven months, and nobody pays before the keys are there."
                .into(),
            ..file("Flat.pdf", "Documents")
        },
        closed(SearchKind::Closed, "Desktop, Documents, Downloads"),
        closed(SearchKind::Disk, ""),
        SearchRow { act: SearchAct::Open, ..closed(SearchKind::Offer, "") },
    ]
}

fn tiles(names: &[&str]) -> ModelRc<SearchTile> {
    let tile = |(index, name): (usize, &&str)| SearchTile {
        picture: if index == 1 { Image::default() } else { picture() },
        name: SharedString::from(*name),
        place: (index as f32 + 0.5) / names.len() as f32,
        ..SearchTile::default()
    };
    ModelRc::from(names.iter().enumerate().map(tile).collect::<Vec<_>>().as_slice())
}

fn video(title: &str, times: &[&str]) -> SearchRow {
    SearchRow {
        line: SearchLine::Video,
        minutes: 48,
        tiles: tiles(times),
        doubtful: true,
        previews: true,
        ..file(title, "Films")
    }
}

/// What the computer has seen.
fn seen() -> Vec<SearchRow> {
    vec![
        caption(SearchGroup::Videos, 0),
        video("Holiday in the south.mp4", &["12:34", "14:02", "31:10", "40:05", "44:44", "47:00"]),
        SearchRow {
            before: "Deposit: ".into(),
            found: "45 000".into(),
            after: " for two months, and the rest on the day when the keys are there".into(),
            ..video("A call about the flat.mov", &["1:04:18"])
        },
        caption(SearchGroup::Pictures, 7),
        SearchRow {
            line: SearchLine::Pictures,
            tiles: tiles(&["one.jpg", "two.jpg", "three.png", "four.heic", "five.jpg"]),
            doubtful: true,
            previews: true,
            act: SearchAct::Open,
            other: SearchAct::Folder,
            ..SearchRow::default()
        },
    ]
}

/// What the model has found. A time makes a video of a tile, and a number says how often after that.
fn described() -> Vec<SearchRow> {
    let several = |line, files: &[(&str, &str, i32)]| {
        let tile = |(index, (name, time, more)): (usize, &(&str, &str, i32))| SearchTile {
            picture: if index == 1 { Image::default() } else { picture() },
            name: SharedString::from(*name),
            time: SharedString::from(*time),
            more: *more,
            ..SearchTile::default()
        };
        let tiles = files.iter().enumerate().map(tile).collect::<Vec<_>>();
        SearchRow {
            line,
            tiles: ModelRc::from(tiles.as_slice()),
            doubtful: true,
            previews: true,
            act: SearchAct::Open,
            other: SearchAct::Folder,
            ..SearchRow::default()
        }
    };
    let videos = [
        ("By the sea in August.mov", "4:12", 0),
        ("DJI_0482.mp4", "1:04:18", 3),
        ("A holiday with a very long name of its own.mp4", "0:00", 12),
    ];
    let pictures = ["one.jpg", "two.jpg", "three.png", "four.heic", "five.jpg"];
    let similar =
        ["6.jpg", "7.jpg", "8.jpg", "9.jpg", "10.jpg", "11.jpg"].map(|name| (name, "", 0));
    let similar: Vec<_> = [("Autumn.mov", "0:48", 1)].into_iter().chain(similar).collect();
    vec![
        caption(SearchGroup::Videos, 0),
        several(SearchLine::Videos, &videos),
        caption(SearchGroup::Pictures, 23),
        several(SearchLine::Pictures, &pictures.map(|name| (name, "", 0))),
        caption(SearchGroup::Similar, 0),
        several(SearchLine::Similar, &similar),
    ]
}

/// Where a tile of such a row is, in the order of [`described`].
fn tile_at(row: usize, tile: usize) -> (f32, f32) {
    let (captions, above, wide) = match row {
        1 => (1.0, 0.0, 193.0),
        3 => (2.0, 160.0, 112.0),
        _ => (3.0, 160.0 + 122.0, 72.0),
    };
    (20.0 + (wide + 10.0) * tile as f32 + wide / 2.0, TOP + CAPTION * captions + above + 40.0)
}

fn languages(names: &[&str], current: i32) -> SearchRow {
    let spread = names.len() > 4;
    let (line, tiles) = (SearchLine::Languages, tiles(names));
    SearchRow { line, tiles, current, spread, ..SearchRow::default() }
}

const FEW: [&str; 4] = ["Portuguese", "English", "Spanish", "Thai"];
/// As many as macOS translates.
const ALL: [&str; 27] = [
    "Arabic",
    "Chinese, Simplified",
    "Chinese, Traditional",
    "Czech",
    "Danish",
    "Dutch",
    "English",
    "English (United Kingdom)",
    "Finnish",
    "French",
    "German",
    "Hebrew",
    "Hindi",
    "Indonesian",
    "Italian",
    "Japanese",
    "Korean",
    "Norwegian Bokmål",
    "Polish",
    "Portuguese (Brazil)",
    "Portuguese (Portugal)",
    "Russian",
    "Spanish",
    "Swedish",
    "Thai",
    "Turkish",
    "Vietnamese",
];

fn translation(text: &str) -> SearchRow {
    SearchRow {
        line: SearchLine::Translation,
        title: text.into(),
        note: "Russian → Portuguese (Brazil)".into(),
        speaks: true,
        act: SearchAct::Copy,
        other: SearchAct::Insert,
        ..SearchRow::default()
    }
}

fn no_translation(kind: SearchKind, title: &str) -> SearchRow {
    let (act, other) = match kind {
        SearchKind::Same => (SearchAct::Nothing, SearchAct::Nothing),
        _ => (SearchAct::Copy, SearchAct::Insert),
    };
    SearchRow { kind, act, other, speaks: false, note: "".into(), ..translation(title) }
}

/// All languages, with those in front that are here or that are not.
fn all_languages(shows_away: bool) -> SearchRow {
    let sizes = if shows_away { [26, 122, 47] } else { [0; 3] };
    let tile = |(index, name): (usize, &&str)| SearchTile {
        name: SharedString::from(*name),
        size: sizes[index % 3],
        ..SearchTile::default()
    };
    SearchRow {
        tiles: ModelRc::new(ALL.iter().enumerate().map(tile).collect::<slint::VecModel<_>>()),
        ready: 28,
        away: 31,
        shows_away,
        ..languages(&ALL, 19)
    }
}

/// A row about languages that are not here.
fn away(kind: SearchKind) -> SearchRow {
    let row = SearchRow {
        line: SearchLine::Item,
        title: "russian".into(),
        text: "portuguese (Brazil)".into(),
        kind,
        count: 80,
        act: SearchAct::Open,
        other: SearchAct::Web,
        ..SearchRow::default()
    };
    match kind {
        SearchKind::Download => {
            SearchRow { note: "Russian → Portuguese (Brazil)".into(), text: "".into(), ..row }
        }
        SearchKind::NotTranslated => {
            SearchRow { note: "Russian → Portuguese (Brazil)".into(), ..row }
        }
        SearchKind::CutOff => SearchRow { other: SearchAct::Nothing, ..row },
        SearchKind::NoRoom => SearchRow { seen: 20, ..row },
        SearchKind::Loading | SearchKind::Waiting => SearchRow {
            line: SearchLine::Loading,
            title: "Russian".into(),
            seen: 37,
            share: 0.46,
            act: SearchAct::Nothing,
            ..row
        },
        _ => row,
    }
}

/// The browser can do it, too.
fn elsewhere(note: &str) -> SearchRow {
    SearchRow {
        line: SearchLine::Item,
        title: "Google".into(),
        note: note.into(),
        kind: SearchKind::Translator,
        act: SearchAct::Open,
        ..SearchRow::default()
    }
}

/// What the window shows while a language is not here.
fn without(kind: SearchKind) -> Vec<SearchRow> {
    let mut rows = vec![away(kind)];
    let stopped = matches!(kind, SearchKind::CutOff | SearchKind::NoRoom | SearchKind::NotLoaded);
    if kind != SearchKind::CutOff {
        rows.push(elsewhere(""));
    }
    if !stopped {
        let mut few = tiles(&FEW).iter().collect::<Vec<_>>();
        few[0].size = 26;
        few[3].size = 47;
        rows.push(SearchRow { tiles: ModelRc::from(few.as_slice()), ..languages(&FEW, 0) });
    }
    rows
}

const WITHOUT: [SearchKind; 7] = [
    SearchKind::Download,
    SearchKind::Loading,
    SearchKind::Waiting,
    SearchKind::CutOff,
    SearchKind::NoRoom,
    SearchKind::NotLoaded,
    SearchKind::NotTranslated,
];

fn tabs() -> ModelRc<SearchTab> {
    let tab = |filter, count| SearchTab { filter, count };
    ModelRc::from([
        tab(SearchFilter::All, 0),
        tab(SearchFilter::Files, 58),
        tab(SearchFilter::Pictures, 12),
        tab(SearchFilter::Videos, 0),
        tab(SearchFilter::Text, 1),
    ])
}

impl Hands {
    fn new() -> Self {
        let search = SearchWindow::new().unwrap();
        let window = WINDOW.take().unwrap();
        search.global::<Theme>().set_pace(0.0);
        let said = Rc::new(RefCell::new(Vec::new()));
        let plain = |what: Said| {
            let said = said.clone();
            move || said.borrow_mut().push(what.clone())
        };
        search.on_copy(plain(Said::Copy));
        search.on_copy_path(plain(Said::Path));
        search.on_dismissed(plain(Said::Dismissed));
        search.on_open_settings(plain(Said::Settings));
        let say = |what: fn(i32) -> Said| {
            let said = said.clone();
            move |number| said.borrow_mut().push(what(number))
        };
        search.on_play_pressed(plain(Said::Play));
        search.on_end_preview(plain(Said::Rows));
        search.on_is_wrong(plain(Said::Wrong));
        let two = |what: fn(i32, i32) -> Said| {
            let said = said.clone();
            move |one, other| said.borrow_mut().push(what(one, other))
        };
        search.on_pick_tile(two(Said::Picked));
        search.on_doubted(two(Said::Doubted));
        search.on_seeked({
            let said = said.clone();
            move |place| said.borrow_mut().push(Said::Place((place * 100.0).round() as i32))
        });
        search.on_step_tile(say(Said::Tile));
        search.on_show_preview(say(Said::Preview));
        search.on_step(say(Said::Step));
        search.on_page(say(Said::Page));
        search.on_copy_row(say(Said::CopyRow));
        search.on_pressed_nth(say(Said::Nth));
        search.on_say_row(say(Said::Aloud));
        search.on_pick_language(say(Said::Language));
        search.on_next_language(say(Said::NextLanguage));
        search.on_spread_languages(plain(Said::Spread));
        search.on_stop_loading(plain(Said::Stop));
        search.on_turn_languages({
            let said = said.clone();
            move |away| said.borrow_mut().push(Said::Turn(away))
        });
        search.on_dragged(say(Said::Dragged));
        search.on_next_filter(say(Said::Next));
        search.on_pick_filter({
            let said = said.clone();
            move |filter| said.borrow_mut().push(Said::Filter(filter))
        });
        search.on_pressed({
            let said = said.clone();
            move |index, other| said.borrow_mut().push(Said::Pressed(index, other))
        });
        search.on_edited({
            let (said, search) = (said.clone(), search.as_weak());
            move || said.borrow_mut().push(Said::Edited(search.unwrap().get_query().into()))
        });
        let scale = WindowEvent::ScaleFactorChanged { scale_factor: SCALE };
        search.window().dispatch_event_with_result(scale).unwrap();
        let this = Self { search, window, said };
        this.settle();
        this.search.show().unwrap();
        this.send(WindowEvent::WindowActiveChanged(true));
        this.search.set_open(true);
        this.search.invoke_begin();
        this.settle();
        this
    }

    /// Gives the window the height that it asks for, as the program does.
    fn settle(&self) {
        for _ in 0..3 {
            nimb_ui::settle(self.search.window());
            slint::platform::update_timers_and_animations();
            let size = LogicalSize::new(self.search.get_wide(), self.search.get_high());
            self.window.window().set_size(size);
            self.draw();
        }
    }

    fn show(&self, query: &str, rows: &[SearchRow]) {
        self.search.set_query(query.into());
        self.search.invoke_go_to_end();
        self.search.set_rows(ModelRc::from(rows));
        let has_languages = rows.iter().any(|row| row.line == SearchLine::Languages);
        self.search.set_has_languages(has_languages);
        let first = rows.iter().position(|row| row.line != SearchLine::Caption);
        self.search.set_chosen(first.map_or(-1, |index| index as i32));
        self.settle();
        self.said.take();
    }

    fn draw(&self) -> Vec<Rgb8Pixel> {
        self.draw_on(Rgb8Pixel::default())
    }

    fn draw_on<T: TargetPixel>(&self, nothing: T) -> Vec<T> {
        let size = self.window.window().size();
        let mut pixels = vec![nothing; (size.width * size.height) as usize];
        self.window.request_redraw();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, size.width as usize);
        });
        pixels
    }

    fn send(&self, event: WindowEvent) {
        self.search.window().dispatch_event_with_result(event).unwrap();
    }

    fn key(&self, text: impl Into<SharedString>) -> Vec<Said> {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
        self.said.take()
    }

    fn with_command(&self, text: impl Into<SharedString>) -> Vec<Said> {
        self.send(WindowEvent::KeyPressed { text: COMMAND.into() });
        let said = self.key(text);
        self.send(WindowEvent::KeyReleased { text: COMMAND.into() });
        said
    }

    fn press(&self, x: f32, y: f32) -> Vec<Said> {
        self.press_with(PointerEventButton::Left, x, y)
    }

    fn press_with(&self, button: PointerEventButton, x: f32, y: f32) -> Vec<Said> {
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
        self.said.take()
    }

    fn save(&self, name: &str) {
        let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") else { return };
        let (size, pixels) = (self.window.window().size(), self.draw());
        let mut file = format!("P6 {} {} 255\n", size.width, size.height).into_bytes();
        file.extend(pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
        fs::write(Path::new(&folder).join(format!("search-{name}.ppm")), file).unwrap();
    }
}

fn start() {
    // Every test runs on its own thread, and so does the platform.
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
}

#[test]
fn the_window_is_as_high_as_what_it_shows() {
    start();
    let hands = Hands::new();
    assert_eq!(hands.search.get_high(), TOP, "one line and nothing else");
    hands.show("nothing", &[caption(SearchGroup::Nothing, 0)]);
    assert_eq!(hands.search.get_high(), TOP + CAPTION + 8.0, "it says that there is nothing");

    // Without a second thing to do there is no line at the lower edge.
    hands.show("notes", &[own("Notes", "", SearchKind::Page)]);
    assert_eq!(hands.search.get_high(), TOP + ROW + 8.0);
    hands.show("safari", &[program("Safari")]);
    assert_eq!(hands.search.get_high(), TOP + ROW + 8.0 + 41.0);

    let many: Vec<_> = (0..40).map(|index| program(&format!("Program {index}"))).collect();
    hands.show("program", &many);
    assert_eq!(hands.search.get_high(), hands.search.get_most_high());
}

#[test]
fn every_key_does_its_thing() {
    start();
    let hands = Hands::new();
    assert_eq!(hands.key("s"), [Said::Edited("s".into())]);
    assert_eq!(hands.key(Key::Return), [Said::Pressed(-1, false)], "it may still come");
    hands.show("s", &found());
    assert_eq!(hands.key(Key::DownArrow), [Said::Step(1)]);
    assert_eq!(hands.key(Key::UpArrow), [Said::Step(-1)]);
    assert_eq!(hands.key(Key::Return), [Said::Pressed(0, false)]);
    assert_eq!(hands.with_command(Key::Return), [Said::Pressed(0, true)]);
    assert_eq!(hands.with_command("3"), [Said::Nth(2)]);
    assert_eq!(hands.with_command(","), [Said::Settings]);
    assert_eq!(hands.with_command("c"), [Said::Copy]);
    assert_eq!(hands.key(Key::Tab), [Said::Next(1)]);
    assert_eq!(hands.key("a"), [Said::Edited("sa".into())], "the cursor stays in the field");
    // The first Escape takes the text away, and the second one the window.
    assert_eq!(hands.key(Key::Escape), [Said::Edited("".into())]);
    assert_eq!(hands.key(Key::Escape), [Said::Dismissed]);
}

#[test]
fn a_selected_text_is_copied_by_the_field() {
    start();
    let hands = Hands::new();
    hands.show("safari", &found());
    hands.search.invoke_select_all();
    assert_eq!(hands.with_command("c"), []);
}

/// Beside the answer is a button that copies it, and the rest of the row closes the window.
#[test]
fn an_answer_has_a_button_that_copies_it() {
    start();
    let hands = Hands::new();
    let calculator = hands.search.global::<Calculator>();
    let button = hands.search.get_wide() - 22.0 - 17.0;
    calculator.set_result("".into());
    hands.show("1 usd in eur", &[sum()]);
    assert_eq!(hands.press(button, TOP + 30.0), [Said::Pressed(0, false)], "nothing to copy yet");
    calculator.set_result("50".into());
    for rows in [vec![sum()], vec![time()], answer(), vec![article()]] {
        hands.show("what", &rows);
        let others = (rows.len() - 1) as f32 * ROW;
        let middle = TOP + (hands.search.get_high() - TOP - FOOT - others) / 2.0;
        let line = rows[0].line;
        assert_eq!(hands.press(button, middle), [Said::CopyRow(0)], "{line:?}");
        assert_eq!(hands.press(60.0, middle), [Said::Pressed(0, false)], "{line:?}");
        hands.search.set_copied(true);
        hands.settle();
        hands.save(&format!("copied-{line:?}"));
        hands.search.set_copied(false);
    }
}

#[test]
fn a_translation_is_heard_copied_and_goes_to_another_language() {
    start();
    let hands = Hands::new();
    hands.search.set_translates(true);
    hands.show("translate вода", &[translation("água"), languages(&FEW, 0)]);
    let copy = hands.search.get_wide() - 22.0 - 17.0;
    let chips = 9.0 + 31.0;
    let bottom = hands.search.get_high() - FOOT - 8.0;
    let middle = (TOP + bottom - chips) / 2.0;
    assert_eq!(hands.press(copy, middle), [Said::CopyRow(0)]);
    assert_eq!(hands.press(copy - 42.0, middle), [Said::Aloud(0)]);
    assert_eq!(hands.press(60.0, middle), [Said::Pressed(0, false)]);
    assert_eq!(hands.key(Key::Tab), [Said::NextLanguage(1)]);
    assert_eq!(hands.key(Key::Backtab), [Said::NextLanguage(-1)]);
    let line = bottom - 31.0 + 12.0;
    assert_eq!(hands.press(40.0, line), [Said::Language(0)]);
    let mut pressed = Vec::new();
    for x in (20..hands.search.get_wide() as i32 - 20).step_by(8) {
        pressed.extend(hands.press(x as f32, line));
    }
    pressed.dedup();
    let others = [0, 1, 2, 3].map(Said::Language).into_iter().chain([Said::Spread]);
    assert_eq!(pressed, others.collect::<Vec<_>>(), "each has a place of its own");

    // Without a voice there is one button, and a text that is on its way has none.
    let silent = SearchRow { speaks: false, ..translation("água") };
    hands.show("translate вода", &[silent, languages(&FEW, 0)]);
    assert_eq!(hands.press(copy - 42.0, middle), [Said::Pressed(0, false)]);
    for kind in [SearchKind::Translating, SearchKind::Same] {
        hands.show("translate вода", &[no_translation(kind, "…"), languages(&FEW, 0)]);
        assert_eq!(hands.press(copy, middle), [Said::Pressed(0, false)], "{kind:?}");
    }
    hands.search.set_translates(false);
    assert_eq!(hands.key(Key::Tab), [Said::Next(1)]);
}

#[test]
fn every_language_can_be_picked() {
    start();
    let hands = Hands::new();
    hands.search.set_translates(true);
    hands.show("translate вода", &[translation("água"), languages(&ALL, 19)]);
    let bottom = hands.search.get_high() - FOOT - 8.0;
    let third = (hands.search.get_wide() - 32.0) / 3.0;
    for (index, language) in ALL.iter().enumerate() {
        let x = 16.0 + third * ((index % 3) as f32 + 0.5);
        let y = bottom - 31.0 * (9 - index / 3) as f32 + 12.0;
        assert_eq!(hands.press(x, y), [Said::Language(index as i32)], "{language}");
    }
}

#[test]
fn the_languages_that_are_not_here_have_a_tab() {
    start();
    let hands = Hands::new();
    hands.search.set_translates(true);
    hands.show("translate вода", &[translation("água"), all_languages(false)]);
    let bottom = hands.search.get_high() - FOOT - 8.0;
    let table = bottom - 9.0 * 31.0;
    let tabs = table - 39.0 + 14.0;
    assert_eq!(hands.press(40.0, tabs), [Said::Turn(false)]);
    let mut pressed = Vec::new();
    for x in (20..300).step_by(8) {
        pressed.extend(hands.press(x as f32, tabs));
    }
    pressed.dedup();
    assert_eq!(pressed, [Said::Turn(false), Said::Turn(true)]);
    assert_eq!(hands.press(40.0, table + 12.0), [Said::Language(0)]);
}

#[test]
fn a_download_can_be_stopped_and_tried_again() {
    start();
    let hands = Hands::new();
    hands.search.set_translates(true);
    let right = hands.search.get_wide() - 34.0;
    let rows = without(SearchKind::Download);
    hands.show("translate вода", &rows);
    assert_eq!(hands.press(60.0, TOP + ROW / 2.0), [Said::Pressed(0, false)]);
    assert_eq!(hands.press(60.0, TOP + ROW * 1.5), [Said::Pressed(1, false)]);
    assert_eq!(hands.with_command(Key::Return), [Said::Pressed(0, true)]);
    hands.show("translate вода", &without(SearchKind::Loading));
    assert_eq!(hands.press(right, TOP + 26.0), [Said::Stop]);
    hands.show("translate вода", &without(SearchKind::Waiting));
    assert_eq!(hands.press(right, TOP + 26.0), [Said::Stop]);
    for kind in [SearchKind::CutOff, SearchKind::NoRoom, SearchKind::NotLoaded] {
        let rows = without(kind);
        hands.show("translate вода", &rows);
        assert_eq!(hands.press(right, TOP + ROW / 2.0), [Said::Pressed(0, false)], "{kind:?}");
        let high = TOP + ROW * rows.len() as f32 + 8.0;
        assert_eq!(hands.search.get_high(), high, "nothing below it, {kind:?}");
    }
}

#[test]
fn a_press_opens_the_row_under_it() {
    start();
    let hands = Hands::new();
    hands.show("a", &found());
    let middle = hands.search.get_wide() / 2.0;
    assert_eq!(hands.press(middle, TOP + ROW / 2.0), [Said::Pressed(0, false)]);
    assert_eq!(hands.press(middle, TOP + ROW + CAPTION / 2.0), [], "a caption does nothing");
    let third = TOP + ROW + CAPTION + ROW * 1.5;
    assert_eq!(hands.press(middle, third), [Said::Pressed(3, false)]);
}

#[test]
fn a_row_can_be_pulled_out() {
    start();
    let hands = Hands::new();
    hands.show("a", &found());
    let (x, y) = (200.0, TOP + ROW / 2.0);
    let button = PointerEventButton::Left;
    let at = |x| LogicalPosition::new(x, y);
    hands.send(WindowEvent::PointerMoved { position: at(x) });
    hands.send(WindowEvent::PointerPressed { position: at(x), button });
    hands.send(WindowEvent::PointerMoved { position: at(x + 3.0) });
    assert_eq!(hands.said.take(), [], "a hand is never quite still");
    hands.send(WindowEvent::PointerMoved { position: at(x + 20.0) });
    hands.send(WindowEvent::PointerMoved { position: at(x + 40.0) });
    hands.send(WindowEvent::PointerReleased { position: at(x + 40.0), button });
    assert_eq!(hands.said.take(), [Said::Dragged(0)], "once, and it does not open");
}

#[test]
fn the_tabs_choose_what_is_shown() {
    start();
    let hands = Hands::new();
    hands.show("lease", &files());
    let before = hands.search.get_high();
    hands.search.set_tabs(tabs());
    hands.settle();
    assert_eq!(hands.search.get_high(), before + 34.0);
    assert_eq!(hands.press(30.0, 68.0), [Said::Filter(SearchFilter::All)]);
    assert_eq!(hands.press(70.0, 68.0), [Said::Filter(SearchFilter::Files)]);
    assert_eq!(hands.key(Key::Tab), [Said::Next(1)]);
    assert_eq!(hands.key(Key::Backtab), [Said::Next(-1)]);
}

#[test]
fn the_path_has_keys_of_its_own() {
    start();
    let hands = Hands::new();
    hands.show("lease", &files());
    // A Mac writes another letter with Option. Windows takes such a letter as typed.
    let letters: &[&str] =
        if cfg!(target_os = "macos") { &["c", "ç", "с", "≠"] } else { &["c"] };
    for &letter in letters {
        hands.send(WindowEvent::KeyPressed { text: Key::Alt.into() });
        assert_eq!(hands.with_command(letter), [Said::Path], "{letter}");
        hands.send(WindowEvent::KeyReleased { text: Key::Alt.into() });
    }
    hands.send(WindowEvent::KeyPressed { text: Key::Shift.into() });
    for letter in ["C", "С"] {
        assert_eq!(hands.with_command(letter), [Said::Path], "{letter}");
    }
    hands.send(WindowEvent::KeyReleased { text: Key::Shift.into() });
    assert_eq!(hands.with_command("c"), [Said::Copy]);
}

#[test]
fn what_was_found_stays_whole_in_a_long_line() {
    start();
    let hands = Hands::new();
    let width = hands.window.window().size().width as usize;
    // From the upper edge of the row to the lower one, as far as the word goes.
    let word = |after: &str| -> Vec<Rgb8Pixel> {
        let found = SearchRow { found: "agreement".into(), after: after.into(), ..file("a", "") };
        hands.show("agreement", &[found]);
        let (left, right) = (62.0 * SCALE, 110.0 * SCALE);
        let lines = (TOP * SCALE) as usize..((TOP + ROW) * SCALE) as usize;
        let pixels = hands.draw();
        let part = |line| &pixels[line * width + left as usize..line * width + right as usize];
        lines.flat_map(part).copied().collect()
    };
    assert!(word(" for") == word(&" for a very long time".repeat(20)));
}

#[test]
fn a_file_that_is_away_shakes_its_row_and_stops() {
    start();
    let hands = Hands::new();
    hands.show("lease", &files());
    let still = hands.draw();
    hands.search.invoke_refuse();
    nimb_ui::settle(hands.search.window());
    slint::platform::update_timers_and_animations();
    assert_ne!(still, hands.draw(), "it stands aside");
    let end = Instant::now() + Duration::from_secs(5);
    while still != hands.draw() {
        assert!(Instant::now() < end, "it never stops");
        std::thread::sleep(Duration::from_millis(20));
        slint::platform::update_timers_and_animations();
    }
}

#[test]
fn a_time_and_a_picture_can_be_chosen() {
    start();
    let hands = Hands::new();
    hands.show("ананас", &seen());
    assert_eq!(hands.key(Key::RightArrow), [Said::Tile(1)]);
    assert_eq!(hands.key(Key::LeftArrow), [], "there is none before the first, so it is the text");
    assert_eq!(hands.key(Key::RightArrow), [], "the cursor was inside the word");
    assert_eq!(hands.key(Key::RightArrow), [Said::Tile(1)]);
    hands.search.set_tile(2);
    assert_eq!(hands.key(Key::LeftArrow), [Said::Tile(-1)]);
    // The other video has one time only.
    hands.search.set_tile(0);
    hands.search.set_chosen(2);
    assert_eq!(hands.key(Key::RightArrow), []);

    let (first, second) = (20.0 + 56.0, 20.0 + 122.0 + 56.0);
    let y = TOP + CAPTION + 66.0 * 2.0 + CAPTION + 44.0;
    assert_eq!(hands.press(first, y), [Said::Picked(4, 0), Said::Pressed(4, false)]);
    let right = PointerEventButton::Right;
    assert_eq!(hands.press_with(right, second, y), [Said::Doubted(4, 1)], "and it does not open");
    let film = TOP + CAPTION + 33.0;
    assert_eq!(hands.press_with(right, second, film), [Said::Doubted(1, 0)]);
    hands.search.set_doubts(true);
    hands.settle();
    let foot = hands.search.get_high() - 20.0;
    assert_eq!(hands.press(60.0, foot), [Said::Wrong]);
}

#[test]
fn what_was_found_by_a_description_can_be_chosen() {
    start();
    let hands = Hands::new();
    let rows = described();
    hands.show("red coat", &rows);
    let right = PointerEventButton::Right;
    for row in [1, 3, 5] {
        for tile in 0..rows[row].tiles.row_count() {
            let ((x, y), (row, tile)) = (tile_at(row, tile), (row as i32, tile as i32));
            assert_eq!(hands.press(x, y), [Said::Picked(row, tile), Said::Pressed(row, false)]);
            assert_eq!(hands.press_with(right, x, y), [Said::Doubted(row, tile)]);
        }
        hands.search.set_chosen(row as i32);
        hands.search.set_tile(1);
        hands.search.invoke_go_to_list();
        hands.settle();
        assert_eq!(hands.key(Key::RightArrow), [Said::Tile(1)]);
        assert_eq!(hands.key(Key::LeftArrow), [Said::Tile(-1)]);
        assert_eq!(hands.key(" "), [Said::Preview(row as i32)]);
        assert_eq!(hands.key(Key::Return), [Said::Pressed(row as i32, false)]);
    }
    // Each of them looks like the chosen one when it is.
    for row in [1, 3, 5] {
        hands.search.set_chosen(row);
        let looks = [0, 2].map(|tile| {
            hands.search.set_tile(tile);
            hands.settle();
            hands.draw()
        });
        assert_ne!(looks[0], looks[1], "row {row}");
    }
}

#[test]
fn a_video_is_shown_in_the_window() {
    start();
    let hands = Hands::new();
    hands.show("ананас", &seen());
    for letter in ["y", "н"] {
        assert_eq!(hands.with_command(letter), [Said::Preview(1)], "{letter}");
    }
    hands.search.set_preview(video("Holiday in the south.mp4", &["12:34", "14:02", "31:10"]));
    hands.search.set_view(SearchView::Video);
    hands.settle();
    let (x, y) = (hands.search.get_stage_x(), hands.search.get_stage_y());
    let (wide, high) = (hands.search.get_stage_wide(), hands.search.get_stage_high());
    assert_eq!((x, y, wide, high), (16.0, TOP, hands.search.get_wide() - 32.0, 300.0));
    // The program behind the window shines through where the video will be, and only there.
    let size = hands.window.window().size();
    let pixels = hands.draw_on(PremultipliedRgbaColor::default());
    let at =
        |x: f32, y: f32| pixels[(y * SCALE) as usize * size.width as usize + (x * SCALE) as usize];
    assert_eq!(at(x + wide / 2.0, y + 60.0).alpha, 0);
    assert_ne!(at(x + wide / 2.0, y - 10.0).alpha, 0);
    assert_ne!(at(x + 0.5, y + 0.5).alpha, 0, "its corners are round");
    assert_ne!(at(4.0, y + 60.0).alpha, 0);

    for letter in ["k", "л"] {
        assert_eq!(hands.key(letter), [Said::Play], "{letter}");
    }
    assert_eq!(hands.key(Key::RightArrow), [Said::Tile(1)]);
    assert_eq!(hands.key(Key::LeftArrow), [Said::Tile(-1)]);
    assert_eq!(hands.key(Key::DownArrow), [Said::Page(1)]);
    assert_eq!(hands.key(Key::UpArrow), [Said::Page(-1)]);
    for key in [SharedString::from(" "), Key::Escape.into()] {
        assert_eq!(hands.key(key), [Said::Rows]);
    }
    assert_eq!(hands.with_command("y"), [Said::Rows]);
    assert_eq!(hands.press(x + wide / 2.0, y + 60.0), [Said::Play]);
    assert_eq!(hands.press(x + 160.0, y + high + 70.0), [Said::Picked(-1, 1)]);
    let Said::Place(place) = hands.press(x + wide / 2.0, y + high - 29.0)[0] else {
        panic!("the line shows the place")
    };
    assert!((40..60).contains(&place), "{place}");
}

#[test]
fn the_space_bar_shows_a_file_and_the_arrows_go_on() {
    start();
    let hands = Hands::new();
    hands.show("lease", &files());
    assert_eq!(hands.key(" "), [Said::Edited("lease ".into())], "the cursor is in the text");
    hands.show("lease", &files());
    hands.search.invoke_go_to_list();
    hands.settle();
    let shows = hands.search.get_rows().iter().map(|row| row.previews).collect::<Vec<_>>();
    let shown = shows.iter().position(|shows| *shows).unwrap() as i32;
    let other = files().iter().position(|row| row.line == SearchLine::Item && !row.previews);
    hands.search.set_chosen(shown);
    // Nothing is written now, whatever is pressed.
    for text in ["a", "1", "л", "\u{8}"] {
        assert_eq!(hands.key(text), [], "{text:?}");
    }
    for text in ["v", "x", "a"] {
        assert_eq!(hands.with_command(text), [], "{text}");
    }
    assert_eq!(hands.search.get_query(), "lease");
    assert_eq!(hands.key(Key::Return), [Said::Pressed(shown, false)]);
    assert_eq!(hands.with_command("c"), [Said::Copy]);
    assert_eq!(hands.key(" "), [Said::Preview(shown)]);
    hands.send(WindowEvent::KeyPressRepeated { text: " ".into() });
    assert_eq!(hands.said.take(), [], "it is still held");
    if let Some(other) = other {
        hands.search.set_chosen(other as i32);
        assert_eq!(hands.key(" "), [], "there is nothing to show");
    }

    hands.search.set_preview(file("lease.pdf", "Documents"));
    hands.search.set_view(SearchView::Document);
    hands.settle();
    assert_eq!(hands.key("a"), []);
    assert_eq!(hands.key(Key::Tab), []);
    for (key, step) in [(Key::DownArrow, 1), (Key::RightArrow, 1), (Key::UpArrow, -1)] {
        assert_eq!(hands.key(key), [Said::Page(step)]);
    }
    assert_eq!(hands.key(" "), [Said::Rows]);
    // A press on the text is for typing again.
    assert_eq!(hands.press(300.0, 29.0), [Said::Rows]);
    assert!(!hands.search.get_in_list());
    hands.search.set_view(SearchView::Rows);
    hands.settle();
    assert_eq!(hands.key("s").len(), 1, "it is written");

    hands.search.invoke_go_to_list();
    hands.settle();
    assert_eq!(hands.key(Key::Escape), [Said::Edited("".into())]);
    assert!(!hands.search.get_in_list());
    assert_eq!(hands.key("s"), [Said::Edited("s".into())]);
}

#[test]
fn the_chosen_row_can_be_seen() {
    start();
    let hands = Hands::new();
    let many: Vec<_> = (0..40).map(|index| program(&format!("Program {index}"))).collect();
    hands.show("program", &many);
    let before = hands.draw();
    hands.search.set_chosen(30);
    hands.settle();
    assert_ne!(before, hands.draw());
    // It has come to the lower edge of the list.
    let y = hands.search.get_high() - 41.0 - ROW / 2.0;
    assert_eq!(hands.press(200.0, y), [Said::Pressed(30, false)]);
    hands.search.set_chosen(0);
    hands.settle();
    assert_eq!(hands.press(200.0, TOP + ROW / 2.0), [Said::Pressed(0, false)]);
}

#[test]
fn everything_looks_right() {
    start();
    for language in LANGUAGES {
        let hands = Hands::new();
        slint::select_bundled_translation(language).unwrap();
        let page = hands.search.global::<Calculator>();
        for (theme, name) in THEMES {
            hands.search.global::<Theme>().set_kind(theme);
            hands.search.global::<Theme>().set_fill_opacity(1.0);
            let name = format!("{name}-{}", if language.is_empty() { "en" } else { language });
            hands.show("", &[]);
            hands.save(&format!("empty-{name}"));
            hands.show("a", &found());
            hands.save(&format!("found-{name}"));
            let mut rows = vec![caption(SearchGroup::Nothing, 0)];
            rows.extend(internet(SearchKind::Ask));
            hands.show("no such thing", &rows);
            hands.save(&format!("nothing-{name}"));
            hands.search.set_tabs(tabs());
            hands.show("lease", &files());
            hands.save(&format!("files-{name}"));
            hands.search.invoke_go_to_list();
            hands.settle();
            hands.save(&format!("list-{name}"));
            hands.search.invoke_go_to_field();
            hands.show("pineapple", &seen());
            hands.save(&format!("seen-{name}"));
            hands.search.set_doubts(true);
            hands.save(&format!("doubts-{name}"));
            hands.search.set_doubts(false);
            hands.search.set_chosen(4);
            hands.search.set_tile(2);
            hands.settle();
            hands.save(&format!("pictures-{name}"));
            hands.show("red coat", &described());
            hands.search.set_chosen(1);
            hands.search.set_tile(1);
            hands.settle();
            hands.save(&format!("described-{name}"));
            hands.search.set_tile(2);
            let times = ["12:34", "14:02", "31:10", "40:05", "44:44", "47:00"];
            hands.search.set_preview(video("Holiday in the south.mp4", &times));
            hands.search.set_time("31:10".into());
            hands.search.set_length("48:12".into());
            hands.search.set_place(0.62);
            hands.search.set_opens_at_time(true);
            hands.search.set_has_more(true);
            hands.search.set_view(SearchView::Video);
            hands.settle();
            hands.save(&format!("video-{name}"));
            hands.search.set_view(SearchView::Document);
            hands.settle();
            hands.save(&format!("document-{name}"));
            hands.search.set_view(SearchView::Rows);
            hands.search.set_tile(0);
            hands.search.set_tabs(ModelRc::default());
            hands.show("time in Tokyo", &[time()]);
            hands.save(&format!("time-{name}"));

            hands.search.set_translates(true);
            hands.show("translate вода", &[translation("água"), languages(&FEW, 0)]);
            hands.save(&format!("translation-{name}"));
            let long = "Prezados senhores, agradecemos o convite e confirmamos a nossa presença \
                        na reunião de quinta-feira, às dez horas da manhã, no escritório do centro.";
            hands.show("translate письмо", &[translation(long), languages(&ALL, 19)]);
            hands.save(&format!("languages-{name}"));
            let waits = no_translation(SearchKind::Translating, "…");
            hands.show("translate вода", &[waits, languages(&FEW, 1)]);
            hands.save(&format!("translating-{name}"));
            let same = no_translation(SearchKind::Same, "вода");
            hands.show("translate вода", &[same, languages(&FEW, 2)]);
            hands.save(&format!("same-{name}"));
            hands.show("translate вода", &[elsewhere("Russian → Georgian"), languages(&FEW, 0)]);
            hands.save(&format!("elsewhere-{name}"));
            hands.show("translate вода", &[translation("água"), all_languages(true)]);
            hands.save(&format!("to-download-{name}"));
            for kind in WITHOUT {
                hands.show("translate вода", &without(kind));
                hands.save(&format!("{kind:?}-{name}"));
            }
            hands.search.set_translates(false);

            hands.show("how old is Keanu Reeves", &internet(SearchKind::Ask));
            hands.save(&format!("question-{name}"));
            hands.show("how old is Keanu Reeves", &internet(SearchKind::Offline));
            hands.save(&format!("offline-{name}"));
            let mut rows = answer();
            rows.extend(internet(SearchKind::Ask).split_off(1));
            hands.show("how old is Keanu Reeves", &rows);
            hands.save(&format!("answer-{name}"));
            let mut rows = vec![article()];
            rows.extend(answer().split_off(1));
            rows.extend(internet(SearchKind::Ask).split_off(1));
            hands.show("why is the sky blue", &rows);
            hands.save(&format!("article-{name}"));

            page.set_result("1 010".into());
            page.set_rate("".into());
            page.set_others(ModelRc::default());
            hands.show("15% of 4200 + 380", &[sum()]);
            hands.save(&format!("sum-{name}"));
            page.set_result("2 947.10 $".into());
            page.set_rate("1 ฿ = 0.0295 $".into());
            page.set_month(12);
            page.set_day(27);
            page.set_others(ModelRc::from([
                Exchange { name: "Euro".into(), amount: "2 755.80 €".into() },
                Exchange { name: "Rouble".into(), amount: "243 725.50 ₽".into() },
                Exchange { name: "Yuan".into(), amount: "19 728.10 ¥".into() },
            ]));
            hands.show("100000 baht in dollars", &[sum()]);
            hands.save(&format!("money-{name}"));
        }
        let retyped = SearchRow { title: "safari".into(), ..caption(SearchGroup::Retyped, 0) };
        let rows = [retyped, program("Safari"), caption(SearchGroup::Recent, 0), program("Mail")];
        hands.show("ыфафкш", &rows);
        hands.save(&format!("retyped-{}", if language.is_empty() { "en" } else { language }));
    }
}
