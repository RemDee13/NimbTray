//! Arranging the buttons of the wheel on their settings page.
//!
//! Set `NIMB_SNAPSHOT_DIR` to also save a picture of each case.
#![allow(clippy::unwrap_used)]

use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
};

use nimb_core::{
    icons,
    look::{Colour, Look, colour_wheel},
    tiles::Tiles,
    wheel::{Aim, COLOURS, aim},
};
use nimb_ui::{
    Colours, ProgramOptions, Settings, SettingsPage, SignOptions, SignTab, Theme, ThemeKind, Tile,
    WheelAim, WheelItem, WheelKind, WheelOptions,
};
use slint::{
    Color, ComponentHandle, Image, LogicalPosition, LogicalSize, Model, ModelRc, PlatformError,
    Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer, SharedString,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

/// The size in settings.slint.
const SIZE: (f32, f32) = (760.0, 660.0);
/// The middle of the page, beside the list of pages.
const MIDDLE: f32 = 483.0;
/// From the middle of the sample to its drops.
const RING: f32 = 92.0;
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

/// The page with what it asked for.
struct Page {
    settings: Settings,
    window: Rc<MinimalSoftwareWindow>,
    asked: Rc<RefCell<Vec<String>>>,
}

fn item(kind: WheelKind) -> WheelItem {
    WheelItem { kind, ..WheelItem::default() }
}

impl Page {
    fn new() -> Self {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let settings = Settings::new().unwrap();
        let window = WINDOW.take().unwrap();
        let scale = WindowEvent::ScaleFactorChanged { scale_factor: SCALE };
        window.window().dispatch_event_with_result(scale).unwrap();
        window.set_size(LogicalSize::new(SIZE.0, SIZE.1));
        settings.global::<Theme>().set_pace(0.0);
        settings.global::<Theme>().set_kind(ThemeKind::Ink);
        settings.set_page(SettingsPage::Wheel);
        let asked = Rc::new(RefCell::new(Vec::new()));
        let options = settings.global::<WheelOptions>();
        options.set_available(true);
        options.set_fingers_available(true);
        let kinds = [
            WheelKind::Emoji,
            WheelKind::Phrases,
            WheelKind::Folder,
            WheelKind::Notes,
            WheelKind::Timer,
        ];
        options.set_items(ModelRc::from(kinds.map(item)));
        options.set_more(ModelRc::from([WheelKind::Limits, WheelKind::Clipboard].map(item)));
        let note = |name: &'static str| {
            let asked = asked.clone();
            move |values: &[i32]| asked.borrow_mut().push(format!("{name} {values:?}"))
        };
        let (moved, into) = (note("move"), note("into"));
        options.on_move(move |from, to| moved(&[from, to]));
        options.on_move_into(move |from, folder| into(&[from, folder]));
        let (out, removed, opened) = (note("out"), note("remove"), note("open"));
        options.on_move_out(move |from| out(&[from]));
        options.on_remove(move |index| removed(&[index]));
        options.on_open_folder(move |index| opened(&[index]));
        options.on_rename({
            let asked = asked.clone();
            move |index, name| asked.borrow_mut().push(format!("rename {index} {name}"))
        });
        options.on_aim({
            let weak = settings.as_weak();
            move |from, to, x, y, ring| {
                let items = weak.unwrap().global::<WheelOptions>().get_items();
                let folders: Vec<_> =
                    items.iter().map(|item| item.kind == WheelKind::Folder).collect();
                let place = (f64::from(x), f64::from(y));
                match aim(&folders, from as usize, to as usize, place, ring.into(), 26.0) {
                    Aim::Place(place) => WheelAim { place: place as i32, folder: -1 },
                    Aim::Folder(folder) => WheelAim { place: to, folder: folder as i32 },
                }
            }
        });
        settings.show().unwrap();
        let page = Self { settings, window, asked };
        page.draw();
        page
    }

    fn send(&self, event: WindowEvent) {
        self.settings.window().dispatch_event_with_result(event).unwrap();
    }

    fn to(&self, x: f32, y: f32) {
        self.send(WindowEvent::PointerMoved { position: LogicalPosition::new(x, y) });
        self.draw();
    }

    fn down(&self, x: f32, y: f32) {
        self.to(x, y);
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    }

    fn up(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        self.draw();
    }

    fn press(&self, x: f32, y: f32) {
        self.down(x, y);
        self.up(x, y);
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
        self.draw();
    }

    /// The middle of the sample: whatever is dragged asks where it is, seen from there.
    fn middle(&self) -> f32 {
        let options = self.settings.global::<WheelOptions>();
        let found = Rc::new(Cell::new(None));
        let y = Rc::new(Cell::new(0.0));
        let before = (0..40).find_map(|step| {
            options.on_aim({
                let (found, y) = (found.clone(), y.clone());
                move |_, to, _, down, _| {
                    found.set(Some(y.get() - down));
                    WheelAim { place: to, folder: -1 }
                }
            });
            let from = 80.0 + step as f32 * 8.0;
            y.set(from + 8.0);
            self.down(MIDDLE, from);
            self.to(MIDDLE + 6.0, from + 8.0);
            self.up(MIDDLE + 6.0, from + 8.0);
            found.get()
        });
        self.asked.take();
        before.expect("the sample was not found")
    }

    fn draw(&self) -> (usize, usize, Vec<Rgb8Pixel>) {
        slint::platform::update_timers_and_animations();
        self.window.request_redraw();
        let size = self.window.window().size();
        let (width, height) = (size.width as usize, size.height as usize);
        let mut pixels = vec![Rgb8Pixel::default(); width * height];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width);
        });
        (width, height, pixels)
    }

    /// A picture that needs no library.
    fn save(&self, name: &str) {
        let Some(folder) = std::env::var_os("NIMB_SNAPSHOT_DIR") else { return };
        for language in ["", "ru", "xx"] {
            slint::select_bundled_translation(language).unwrap();
            self.draw();
            let (width, height, pixels) = self.draw();
            let mut file = format!("P6\n{width} {height}\n255\n").into_bytes();
            file.extend(pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
            fs::write(Path::new(&folder).join(format!("{name}-{language}.ppm")), file).unwrap();
        }
        slint::select_bundled_translation("").unwrap();
    }
}

/// Where a drop is, seen from the middle.
fn drop(place: usize, count: usize) -> (f32, f32) {
    let angle = std::f32::consts::TAU * place as f32 / count as f32;
    (RING * angle.sin(), -RING * angle.cos())
}

#[test]
fn buttons_are_dragged() {
    let page = Page::new();
    let middle = page.middle();
    // The search for the middle has replaced it.
    let options = page.settings.global::<WheelOptions>();
    options.on_aim(|from, to, x, y, ring| {
        let folders = [false, false, true, false, false];
        let place = (f64::from(x), f64::from(y));
        match aim(&folders, from as usize, to as usize, place, ring.into(), 26.0) {
            Aim::Place(place) => WheelAim { place: place as i32, folder: -1 },
            Aim::Folder(folder) => WheelAim { place: to, folder: folder as i32 },
        }
    });
    let at = |place: usize| {
        let (x, y) = drop(place, 5);
        (MIDDLE + x, middle + y)
    };
    let drag = |from: usize, way: &[(f32, f32)], name: &str| {
        let (x, y) = at(from);
        page.down(x, y);
        way.iter().for_each(|(x, y)| page.to(*x, *y));
        page.save(&format!("drag-{name}"));
        let (x, y) = way[way.len() - 1];
        page.up(x, y);
        page.asked.take()
    };
    assert_eq!(drag(0, &[at(4)], "place"), ["move [0, 4]"]);
    assert_eq!(drag(0, &[at(1), at(2)], "folder"), ["into [0, 2]"]);
    let past = (at(2).0 - 34.0, at(2).1 + 10.0);
    assert_eq!(drag(0, &[at(1), at(2), past], "past"), ["move [0, 2]"], "the folder makes room");
    let bin = (736.0 - 30.0, middle + 132.0 - 30.0);
    assert_eq!(drag(3, &[bin], "bin"), ["remove [3]"]);
    let path = (230.0 + 30.0, middle - 132.0 + 22.0);
    let on_wheel = drag(1, &[path], "corner");
    assert!(on_wheel[0].starts_with("move [1,"), "there is no way out of the wheel: {on_wheel:?}");
    options.set_folder(2);
    options.set_opened(WheelItem { name: "Work".into(), ..item(WheelKind::Folder) });
    page.draw();
    assert_eq!(drag(1, &[path], "out"), ["out [1]"]);
    page.press(path.0, path.1);
    assert_eq!(page.asked.take(), ["open [-1]"], "the path leads back");
}

#[test]
fn the_chosen_button_can_be_changed() {
    let page = Page::new();
    let middle = page.middle();
    let options = page.settings.global::<WheelOptions>();
    let (x, y) = drop(2, 5);
    let folder = (MIDDLE + x, middle + y);
    let elsewhere = (MIDDLE, middle - RING);
    page.press(elsewhere.0, elsewhere.1);
    page.press(folder.0, folder.1);
    assert!(page.asked.take().is_empty(), "the first press only chooses");
    page.save("chosen");
    let card = middle + 132.0 + 8.0 + 25.0;
    page.press(MIDDLE, card);
    for letter in ["H", "i"] {
        page.key(letter);
    }
    assert_eq!(page.asked.take(), ["rename 2 H", "rename 2 Hi"]);
    page.press(folder.0, folder.1);
    assert_eq!(page.asked.take(), ["open [2]"], "the second press opens it");

    // The keys: choose the next one, move it, remove it.
    page.press(elsewhere.0, elsewhere.1);
    page.key(Key::RightArrow);
    page.key(Key::Delete);
    assert_eq!(page.asked.take(), ["remove [1]"]);
    let alt = SharedString::from(Key::Alt);
    page.send(WindowEvent::KeyPressed { text: alt.clone() });
    page.key(Key::LeftArrow);
    page.send(WindowEvent::KeyReleased { text: alt });
    assert_eq!(page.asked.take(), ["move [1, 0]"]);

    options.set_items(ModelRc::from(&[] as &[WheelItem]));
    options.set_restorable(true);
    page.draw();
    page.save("empty");
}

#[test]
fn an_icon_is_chosen() {
    let page = Page::new();
    let middle = page.middle();
    let options = page.settings.global::<SignOptions>();
    options.set_chooses_files(true);
    let started = Rc::new(Cell::new(-1));
    options.on_start({
        let started = started.clone();
        move |index| started.set(index)
    });
    let picked = Rc::new(Cell::new(-1));
    options.on_picked({
        let (picked, weak) = (picked.clone(), page.settings.as_weak());
        move |index| {
            picked.set(index);
            weak.unwrap().global::<SignOptions>().invoke_closed();
        }
    });
    let icons = icons::all();
    let side = 324.0 / 7.0;
    let tiles = Tiles::grid(&[49], 7, (side, side), 0.0);
    let tile = |(at, place): (usize, &nimb_core::tiles::Tile)| Tile {
        index: at as i32,
        x: place.x,
        y: place.y,
        width: place.width,
        height: place.height,
        sign: icons[at].outline.into(),
        chosen: at == 3,
        ..Tile::default()
    };
    options
        .set_tiles(ModelRc::from(&*tiles.places.iter().enumerate().map(tile).collect::<Vec<_>>()));
    options.set_content_height(tiles.height);
    options.set_chosen(true);

    let (x, y) = drop(1, 5);
    page.press(MIDDLE + x, middle + y);
    let (left, top) = (230.0, middle - 132.0);
    page.press(left + 27.0, top + 272.0 + 25.0);
    assert_eq!(started.get(), 1);
    page.save("icons");
    // The second tile of the second row, below the tabs and the search.
    page.press(MIDDLE - 162.0 + side * 1.5, top + 10.0 + 34.0 + 8.0 + 34.0 + 8.0 + side * 1.5);
    assert_eq!(picked.get(), 8);
    page.draw();
    page.draw();
    page.press(left + 27.0, top + 272.0 + 25.0);
    options.set_tab(SignTab::File);
    page.draw();
    page.save("file");
    options.set_tab(SignTab::Emoji);
    options.set_nothing(true);
    page.draw();
    page.save("nothing");
}

fn colour(Colour([red, green, blue]): Colour) -> Color {
    Color::from_rgb_u8(red, green, blue)
}

fn circle(side: u32) -> Image {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    pixels.make_mut_bytes().copy_from_slice(&colour_wheel(side as usize));
    Image::from_rgba8_premultiplied(pixels)
}

#[test]
fn a_colour_is_chosen() {
    let page = Page::new();
    let middle = page.middle();
    let options = page.settings.global::<WheelOptions>();
    options.set_colours(ModelRc::from(COLOURS.map(colour)));
    let colours = page.settings.global::<Colours>();
    colours.set_rainbow(circle(44));
    colours.on_want_wheel({
        let weak = page.settings.as_weak();
        move |wanted| {
            let picture = if wanted { circle(272) } else { Image::default() };
            weak.unwrap().global::<Colours>().set_wheel(picture);
        }
    });
    colours
        .on_written(|shown| Colour([shown.red(), shown.green(), shown.blue()]).to_string().into());
    // Keeps what is chosen, as the settings do.
    let keep = {
        let (weak, asked) = (page.settings.as_weak(), page.asked.clone());
        move |index: i32, wanted: Option<Color>| {
            let shown = |c: Color| Colour([c.red(), c.green(), c.blue()]).to_string();
            let name = wanted.map_or("usual".into(), shown);
            asked.borrow_mut().push(format!("{index} {name}"));
            let settings = weak.unwrap();
            let options = settings.global::<WheelOptions>();
            let mut items: Vec<_> = options.get_items().iter().collect();
            items[index as usize].tinted = wanted.is_some();
            items[index as usize].tint = wanted.unwrap_or_default();
            options.set_items(ModelRc::from(&*items));
        }
    };
    options.on_set_colour({
        let keep = keep.clone();
        move |index, wanted| keep(index, Some(wanted))
    });
    options.on_clear_colour({
        let keep = keep.clone();
        move |index| keep(index, None)
    });
    options.on_type_colour(move |index, text| {
        let wanted = text.parse().ok();
        if wanted.is_some() {
            keep(index, wanted.map(colour));
        }
        wanted.is_some()
    });
    let pixel = |x: f32, y: f32| {
        let (width, _, pixels) = page.draw();
        let pixel = pixels[(y * SCALE) as usize * width + (x * SCALE) as usize];
        [pixel.r, pixel.g, pixel.b]
    };
    let near = |found: [u8; 3], Colour(wanted): Colour| {
        found.iter().zip(wanted).all(|(found, wanted)| found.abs_diff(wanted) < 14)
    };

    let (left, top) = (230.0, middle - 132.0);
    let button = |place: usize| {
        let (x, y) = drop(place, 5);
        (MIDDLE + x, middle + y)
    };
    page.press(button(1).0, button(1).1);
    let opener = (left + 69.0, top + 272.0 + 25.0);
    page.press(opener.0, opener.1);
    page.draw();
    page.save("colour-none");
    let centre = (left + 14.0 + 68.0, top + 330.0 + 14.0 + 68.0);
    assert!(near(pixel(centre.0, centre.1 - 60.0), Colour([143, 31, 255])), "the circle is there");

    // Beside the sign, still on the drop.
    let on_drop = (button(1).0 - 17.0, button(1).1);
    page.down(centre.0, centre.1 + 20.0);
    page.to(centre.0 + 67.0, centre.1);
    assert!(page.asked.borrow().is_empty(), "nothing is stored on the way");
    assert!(near(pixel(on_drop.0, on_drop.1), Colour([255, 4, 4])), "but the button shows it");
    page.to(centre.0 + 300.0, centre.1);
    page.up(centre.0 + 300.0, centre.1);
    assert_eq!(page.asked.take(), ["1 #ff0000"], "beyond the edge it is the full colour");
    assert!(near(pixel(on_drop.0, on_drop.1), Colour([255, 0, 0])));

    let column = left + 14.0 + 136.0 + 18.0;
    let row = |number: usize| top + 330.0 + 14.0 + 14.0 + 36.0 * number as f32;
    page.press(column + 13.0 + 26.0 * 5.0, row(0));
    assert_eq!(page.asked.take(), [format!("1 {}", COLOURS[5])]);
    options.set_own_colours(ModelRc::from([Colour([0xb0, 0x20, 0x60])].map(colour)));
    page.save("colour-ready");
    page.press(column + 13.0, row(3));
    assert_eq!(page.asked.take(), ["1 #b02060"], "one that another button has");

    // The brightness: from its end to the beginning, which is black.
    let slider = left + 506.0 - 10.0 - 8.0;
    page.down(slider - 95.0, row(1));
    page.to(slider - 300.0, row(1));
    page.up(slider - 300.0, row(1));
    assert_eq!(page.asked.take(), ["1 #000000"]);

    page.press(column + 40.0, row(2));
    for letter in ["#", "3", "c", "6"] {
        page.key(letter);
    }
    page.key(Key::Return);
    assert_eq!(page.asked.take(), ["1 #33cc66"]);

    // Another button takes the place, and the circle goes on with its keys.
    page.press(button(4).0, button(4).1);
    page.draw();
    assert!(page.asked.take().is_empty());
    page.press(centre.0 + 34.0, centre.1);
    page.asked.take();
    page.key(Key::RightArrow);
    page.key(Key::UpArrow);
    let asked = page.asked.take();
    assert!(asked.len() == 2 && asked.iter().all(|line| line.starts_with("4 ")), "{asked:?}");
    page.press(button(1).0, button(1).1);
    page.draw();
    for kind in [ThemeKind::Ink, ThemeKind::Paper, ThemeKind::NightGlass, ThemeKind::DayGlass] {
        page.settings.global::<Theme>().set_kind(kind);
        page.save(&format!("colour-{kind:?}"));
    }
    page.press(column + 8.0 + 84.0 + 40.0, row(2));
    assert_eq!(page.asked.take(), ["1 usual"]);
    page.press(opener.0, opener.1);
    page.draw();
    assert_eq!(colours.get_wheel().size().width, 0, "the large picture is gone");
}

#[test]
fn any_accent_comes_from_the_circle() {
    let page = Page::new();
    page.settings.set_page(SettingsPage::Appearance);
    let options = page.settings.global::<ProgramOptions>();
    options.set_accents(ModelRc::from(Colour::ALL.map(colour)));
    let colours = page.settings.global::<Colours>();
    colours.set_rainbow(circle(44));
    let open = Rc::new(Cell::new(None));
    colours.on_want_wheel({
        let (weak, open) = (page.settings.as_weak(), open.clone());
        move |wanted| {
            open.set(Some(wanted));
            let picture = if wanted { circle(272) } else { Image::default() };
            weak.unwrap().global::<Colours>().set_wheel(picture);
        }
    });
    // The program shows it at once.
    let show = {
        let weak = page.settings.as_weak();
        move |accent: Color| {
            let settings = weak.unwrap();
            let options = settings.global::<ProgramOptions>();
            let chosen = Colour([accent.red(), accent.green(), accent.blue()]);
            options.set_accent(chosen.to_string().into());
            options.set_accent_tone(accent);
            let ready = Colour::ALL.iter().position(|ready| *ready == chosen);
            options.set_accent_index(ready.map_or(-1, |ready| ready as i32));
            let mut look = Look::default();
            look.pick_accent(chosen);
            let (on_dark, on_light) = look.accents();
            settings.global::<Theme>().set_accent_on_dark(colour(on_dark));
            settings.global::<Theme>().set_accent_on_light(colour(on_light));
            chosen.to_string()
        }
    };
    options.on_move_accent({
        let (asked, show) = (page.asked.clone(), show.clone());
        move |accent| asked.borrow_mut().push(show(accent))
    });
    options.on_keep_accent({
        let asked = page.asked.clone();
        move || asked.borrow_mut().push("kept".into())
    });
    page.draw();

    // The last one before the field with the colour.
    let dot = 623.0;
    let answers = |y: &f32| {
        page.press(dot, *y);
        open.take().is_some()
    };
    let rows: Vec<_> = (120..330).step_by(4).map(|y| y as f32).filter(answers).collect();
    assert!((5..=8).contains(&rows.len()), "{rows:?}");
    let row = f32::midpoint(rows[0], rows[rows.len() - 1]);
    if rows.len() % 2 == 0 {
        page.press(dot, row);
    }
    let centre = (229.0 + 13.0 + 68.0, row + 21.0 + 4.0 + 68.0);
    page.asked.take();
    page.save("accent-usual");

    page.down(centre.0, centre.1 + 20.0);
    page.to(centre.0 + 40.0, centre.1);
    page.to(centre.0 + 300.0, centre.1);
    assert!(!page.asked.borrow().contains(&"kept".to_owned()), "the hand is still on the way");
    page.up(centre.0 + 300.0, centre.1);
    let asked = page.asked.take();
    assert!(asked.len() > 3, "it follows all the way: {asked:?}");
    let red = &asked[asked.len() - 2];
    // The row was found to a point or two.
    assert!(red.starts_with("#ff00") && asked.ends_with(&["kept".to_owned()]), "{asked:?}");
    page.save("accent-red");

    // The knob stands at its end, and black is at the beginning.
    let slider = (229.0 + 506.0 - 13.0 - 9.0, centre.1 - 68.0 + 36.0 + 14.0);
    page.down(slider.0, slider.1);
    page.to(slider.0 - 300.0, slider.1);
    page.up(slider.0 - 300.0, slider.1);
    assert_eq!(page.asked.take(), ["#000000", "kept"]);
    page.press(slider.0, slider.1);
    assert_eq!(page.asked.take(), [red.as_str(), "kept"], "black forgets no colour");

    // One of the ready ones, and the circle goes on from there.
    show(colour(Colour([0x00, 0x80, 0xff])));
    page.draw();
    page.down(slider.0, slider.1);
    page.to(slider.0 - 300.0, slider.1);
    page.to(slider.0 + 20.0, slider.1);
    page.up(slider.0 + 20.0, slider.1);
    assert_eq!(page.asked.take(), ["#000000", "#0080ff", "kept"]);
    page.press(centre.0 + 34.0, centre.1);
    page.asked.take();
    page.key(Key::RightArrow);
    page.key(Key::UpArrow);
    let asked = page.asked.take();
    assert!(asked.len() == 4 && asked[1] == "kept" && asked[3] == "kept", "{asked:?}");
    for kind in [ThemeKind::Ink, ThemeKind::Paper, ThemeKind::NightGlass, ThemeKind::DayGlass] {
        page.settings.global::<Theme>().set_kind(kind);
        page.save(&format!("accent-{kind:?}"));
    }

    page.key(Key::Escape);
    assert_eq!(open.take(), Some(false), "the circle is gone, and its picture with it");
}
