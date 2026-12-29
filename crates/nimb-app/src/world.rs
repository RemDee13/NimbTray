//! The page with the time in other places.
//!
//! Everything it needs is read when the page comes to the front and dropped when it goes: the
//! zones, the pictures of the map and the one timer, which waits for the next full minute.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use nimb_clipboard::{Board, Content, paste};
use nimb_core::{
    settings::World as Rules,
    world::{
        self,
        codes::Service,
        date::Wall,
        map::{Map, Mask},
        places::{self, Places},
        search::{self, Hit},
        typed,
        zone::Zone,
    },
};
use nimb_system::zones;
use nimb_ui::{CodeKind, Panel, World as Page, WorldFavourite, WorldHit, WorldSide};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};

use crate::modules::report;

/// A time that was typed is still there after a look at another application, but not tomorrow.
const KEEP_TIME: Duration = Duration::from_secs(10 * 60);
const COPIED_FOR: Duration = Duration::from_millis(1500);
/// A bit after the full minute, or rounding would show the old one again.
const LATE: Duration = Duration::from_millis(50);
/// Between two dots of the map, in points, for a map of the usual width.
const STEP: f32 = 4.05;
const RADIUS: f32 = 1.4;
const BRIGHT_RADIUS: f32 = 1.6;
/// Cities named for the zone under the pointer.
const NAMED: usize = 3;
/// Compared with the own place when nobody has chosen another one, the first that differs.
const FIRST: [&str; 2] = ["GB London", "US New York"];

type Edit = Rc<dyn Fn(&dyn Fn(&mut Rules))>;

pub struct World {
    panel: slint::Weak<Panel>,
    board: Board,
    rules: RefCell<Rules>,
    russian: Cell<bool>,
    shown: Cell<bool>,
    /// Time that passes in sleep counts as well.
    hidden_at: Cell<Option<SystemTime>>,
    zones: RefCell<HashMap<String, Option<Rc<Zone>>>>,
    /// The moment that was typed. `None` is the present.
    planned: Cell<Option<i64>>,
    /// Another own place until the user goes back.
    away: Cell<Option<usize>>,
    /// Where the clock of the computer is.
    here: RefCell<Option<String>>,
    hits: RefCell<Vec<Hit>>,
    size: Cell<(f32, f32)>,
    map: RefCell<Option<Map>>,
    /// Seconds from Greenwich of the zone under the pointer, and the nearest city.
    lit: Cell<Option<(i32, usize)>>,
    /// Where the pointer is on the map, from 0 to 1.
    pointer: Cell<Option<(f32, f32)>>,
    minute: Timer,
    drawing: Timer,
    copied: Timer,
    edit: RefCell<Option<Edit>>,
}

/// The time in a city, in words that need no page.
#[derive(Debug)]
pub struct Elsewhere {
    pub time: String,
    /// With the country.
    pub name: String,
    /// Between the calendar there and the one here.
    pub days: i64,
    /// Hours, such as "+6", or nothing.
    pub ahead: String,
}

/// One of the two places.
struct Side {
    city: Option<usize>,
    /// Of the zone, for a place that is not in the list.
    name: String,
    zone: Rc<Zone>,
}

impl World {
    pub fn new(panel: &Panel, board: Board) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            board,
            rules: RefCell::default(),
            russian: Cell::default(),
            shown: Cell::default(),
            hidden_at: Cell::default(),
            zones: RefCell::default(),
            planned: Cell::default(),
            away: Cell::default(),
            here: RefCell::default(),
            hits: RefCell::default(),
            size: Cell::default(),
            map: RefCell::default(),
            lit: Cell::default(),
            pointer: Cell::default(),
            minute: Timer::default(),
            drawing: Timer::default(),
            copied: Timer::default(),
            edit: RefCell::default(),
        });
        this.connect(&panel.global::<Page>());
        this
    }

    fn connect(self: &Rc<Self>, page: &Page) {
        // The page belongs to the panel, and the panel does not own this.
        macro_rules! on {
            ($connect:ident, |$this:ident $(, $argument:ident)*| $run:expr) => {{
                let weak = Rc::downgrade(self);
                page.$connect(move |$($argument),*| {
                    if let Some($this) = weak.upgrade() { $run } else { Default::default() }
                });
            }};
        }
        on!(on_sized, |this, width, height| this.fit(width, height));
        on!(on_pointed, |this, x, y| this.point(x, y));
        on!(on_pointed_away, |this| this.point_away());
        on!(on_pressed, |this, x, y| this.press(x, y));
        on!(on_search, |this, text| this.search(&text));
        on!(on_choose, |this, index| this.choose(index));
        on!(on_choose_favourite, |this, index| this.choose_favourite(index));
        on!(on_toggle_favourite, |this| this.toggle_favourite());
        on!(on_typed_time, |this, own, text| this.type_time(own, &text));
        on!(on_typed_date, |this, own, text| this.type_date(own, &text));
        on!(on_moved, |this, own, minute| this.move_to(own, minute));
        on!(on_go_home, |this| {
            this.away.set(None);
            this.show();
        });
        on!(on_go_now, |this| {
            this.planned.set(None);
            this.show();
        });
        on!(on_copy, |this, text| this.copy(&text));
    }

    /// How a choice on the page gets into the settings.
    pub fn on_edit(&self, edit: impl Fn(&dyn Fn(&mut Rules)) + 'static) {
        self.edit.replace(Some(Rc::new(edit)));
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, rules: &Rules, russian: bool) {
        let enabled = enabled && zones::support().is_available();
        if *self.rules.borrow() != *rules {
            self.rules.replace(rules.clone());
        }
        self.russian.set(russian);
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_enabled(enabled);
            page.set_work_from(rules.work_from.try_into().unwrap_or_default());
            page.set_work_to(rules.work_to.try_into().unwrap_or_default());
        }
        self.show();
    }

    pub fn set_shown(self: &Rc<Self>, shown: bool) {
        if self.shown.replace(shown) == shown {
            return;
        }
        if shown {
            let is_over = |since: SystemTime| since.elapsed().map_or(true, |time| time > KEEP_TIME);
            if self.hidden_at.take().is_some_and(is_over) {
                self.planned.set(None);
                self.away.set(None);
            }
            // The computer may have travelled since the last time.
            self.here.replace(zones::local());
            self.show();
            self.draw_later();
        } else {
            self.hidden_at.set(Some(SystemTime::now()));
            self.minute.stop();
            self.drawing.stop();
            self.zones.take();
            self.map.take();
            self.hits.take();
            self.point_away();
            if let Some(panel) = self.panel.upgrade() {
                let page = panel.global::<Page>();
                page.set_dots(Image::default());
                page.set_lit(Image::default());
                page.set_query("".into());
                page.set_for_own(false);
                page.set_hits(ModelRc::default());
            }
        }
    }

    fn zone(&self, name: &str) -> Option<Rc<Zone>> {
        if let Some(zone) = self.zones.borrow().get(name) {
            return zone.clone();
        }
        let zone = read(name).map(Rc::new);
        self.zones.borrow_mut().insert(name.to_owned(), zone.clone());
        zone
    }

    /// Seconds from Greenwich at the moment that the page shows.
    fn offset(&self, zone: &str) -> Option<i32> {
        self.zone(zone).map(|zone| zone.offset(self.moment()))
    }

    fn moment(&self) -> i64 {
        self.planned.get().unwrap_or_else(now)
    }

    fn city(&self, city: usize) -> Option<Side> {
        let zone = self.zone(Places::get().cities[city].zone())?;
        Some(Side { city: Some(city), name: String::new(), zone })
    }

    /// Where the user lives, from the settings or from the clock of the computer.
    fn home(&self) -> Option<Side> {
        let places = Places::get();
        if let Some(city) = places.find(&self.rules.borrow().home) {
            return self.city(city);
        }
        let here = self.here.borrow();
        let name = here.as_deref()?;
        // The file of the system may be newer than the list, so it decides about the time.
        let zone = self.zone(name)?;
        Some(Side { city: places.of_zone(name), name: places::city_of(name), zone })
    }

    /// What the clock on the wall of a city shows now, for the search window.
    pub fn elsewhere(&self, city: usize) -> Option<Elsewhere> {
        let zone = read(Places::get().cities[city].zone())?;
        let home = Places::get().find(&self.rules.borrow().home);
        let here = match home {
            Some(home) => read(Places::get().cities[home].zone()),
            None => read(&zones::local()?),
        }?;
        let (at, places, russian) = (now(), Places::get(), self.russian.get());
        let (wall, own) = (zone.wall(at), here.wall(at));
        let (place, country) = (&places.cities[city], places.country(city));
        let mut name = place.name(russian).to_owned();
        if name != country.name(russian) {
            name = format!("{name}, {}", country.name(russian));
        }
        Some(Elsewhere {
            time: clock(wall),
            name,
            days: wall.date.days() - own.date.days(),
            ahead: signed(world::ahead(&here, &zone, at)),
        })
    }

    fn own(&self) -> Option<Side> {
        self.away.get().and_then(|city| self.city(city)).or_else(|| self.home())
    }

    fn other(&self, own: &Side) -> Option<Side> {
        let places = Places::get();
        let chosen = places.find(&self.rules.borrow().other);
        if let Some(side) = chosen.and_then(|city| self.city(city)) {
            return Some(side);
        }
        let at = self.moment();
        let mut first = FIRST.iter().filter_map(|key| self.city(places.find(key)?));
        first.find(|side| world::ahead(&own.zone, &side.zone, at) != 0)
    }

    fn side(&self, own: bool) -> Option<Side> {
        let side = self.own()?;
        if own { Some(side) } else { self.other(&side) }
    }

    fn describe(&self, side: &Side, at: i64) -> WorldSide {
        let (places, russian) = (Places::get(), self.russian.get());
        let wall = side.zone.wall(at);
        let mut shown = WorldSide {
            name: side.name.as_str().into(),
            // With two digits, so the large number does not jump.
            time: format!("{:02}:{:02}", wall.minute / 60, wall.minute % 60).into(),
            minute: small(wall.minute),
            day: small(wall.date.day),
            month: small(wall.date.month),
            weekday: small(wall.date.weekday()),
            ..WorldSide::default()
        };
        if let Some(city) = side.city {
            let (place, country) = (&places.cities[city], places.country(city));
            shown.name = place.name(russian).into();
            // A city that is its own country does not need to be named twice.
            if place.name(russian) != country.name(russian) {
                shown.country = country.name(russian).into();
            }
            shown.code = format!("+{}", country.dial).into();
            // Of a map that is one wide and one high.
            let (x, y) = Map::share(place.point.longitude, place.point.latitude);
            (shown.placed, shown.x, shown.y) = ((0.0..=1.0).contains(&y), x, y);
        }
        shown
    }

    /// Fills everything that depends on the moment and on the places.
    fn show(self: &Rc<Self>) {
        let Some(panel) = self.panel.upgrade().filter(|_| self.shown.get()) else { return };
        let page = panel.global::<Page>();
        let at = self.moment();
        if let Some(own) = self.own() {
            page.set_own(self.describe(&own, at));
            if let Some(other) = self.other(&own) {
                page.set_other(self.describe(&other, at));
                page.set_ahead(signed(world::ahead(&own.zone, &other.zone, at)).into());
                let key = other.city.map(|city| Places::get().key(city));
                page.set_favourite(key.is_some_and(|key| self.is_favourite(&key)));
            }
        }
        page.set_at_home(self.away.get().is_none());
        page.set_at_now(self.planned.get().is_none());
        self.show_favourites(&page, at);
        self.show_hits(&page, at);
        // The time and the difference of the zone under the pointer are other ones now.
        if let Some((x, y)) = self.pointer.get() {
            self.lit.set(None);
            self.point(x, y);
        }
        self.wait_for_minute();
    }

    fn is_favourite(&self, key: &str) -> bool {
        self.rules.borrow().favourites.iter().any(|favourite| favourite == key)
    }

    /// Those that the list knows, in the order of the settings.
    fn favourites(&self) -> Vec<usize> {
        let rules = self.rules.borrow();
        rules.favourites.iter().filter_map(|key| Places::get().find(key)).collect()
    }

    fn show_favourites(&self, page: &Page, at: i64) {
        let places = Places::get();
        let other = places.find(&self.rules.borrow().other);
        let row = |city: usize| {
            let side = self.city(city)?;
            Some(WorldFavourite {
                name: places.cities[city].name(self.russian.get()).into(),
                time: clock(side.zone.wall(at)).into(),
                chosen: other == Some(city),
            })
        };
        // A place without a zone keeps its line, or a press would choose another one.
        let rows: Vec<_> =
            self.favourites().into_iter().map(|city| row(city).unwrap_or_default()).collect();
        page.set_favourites(ModelRc::from(&*rows));
    }

    /// The next full minute changes the clocks, unless they show a time that was typed.
    fn wait_for_minute(self: &Rc<Self>) {
        if self.planned.get().is_some() {
            self.minute.stop();
            return;
        }
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let passed = Duration::from_millis((since.as_millis() % 60_000) as u64);
        let weak = Rc::downgrade(self);
        let wait = Duration::from_secs(60) - passed + LATE;
        self.minute.start(TimerMode::SingleShot, wait, move || {
            if let Some(this) = weak.upgrade() {
                this.show();
            }
        });
    }

    fn search(&self, text: &str) {
        let hits = search::search(text, &|zone| self.offset(zone).unwrap_or_default());
        self.hits.replace(hits);
        if let Some(panel) = self.panel.upgrade() {
            self.show_hits(&panel.global::<Page>(), self.moment());
        }
    }

    fn show_hits(&self, page: &Page, at: i64) {
        let hits = self.hits.borrow();
        if hits.is_empty() && slint::Model::row_count(&page.get_hits()) == 0 {
            return;
        }
        let rows: Vec<_> = hits.iter().map(|hit| self.row(hit, at)).collect();
        page.set_hits(ModelRc::from(&*rows));
    }

    fn row(&self, hit: &Hit, at: i64) -> WorldHit {
        let (places, russian) = (Places::get(), self.russian.get());
        let mut row = WorldHit::default();
        if let Hit::Service(service) = hit {
            row.kind = match service {
                Service::Free => CodeKind::Free,
                Service::Shared => CodeKind::Shared,
                Service::Paid => CodeKind::Paid,
                Service::Personal => CodeKind::Personal,
                Service::Satellite => CodeKind::Satellite,
                Service::Network => CodeKind::Network,
                Service::Antarctica => CodeKind::Antarctica,
            };
        }
        let Some(city) = hit.city() else { return row };
        let country = places.country(city);
        let (name, more) = match hit {
            Hit::Country(cities) => {
                let cities = cities.iter().map(|city| places.cities[*city].name(russian));
                (country.name(russian), cities.collect::<Vec<_>>().join(", "))
            }
            _ => (places.cities[city].name(russian), country.name(russian).to_owned()),
        };
        row.name = name.into();
        row.more = more.into();
        row.code = format!("+{}", country.dial).into();
        row.time = self.city(city).map(|side| clock(side.zone.wall(at))).unwrap_or_default().into();
        row
    }

    fn choose(self: &Rc<Self>, index: i32) {
        let city = usize::try_from(index)
            .ok()
            .and_then(|index| self.hits.borrow().get(index).and_then(Hit::city));
        let (Some(city), Some(panel)) = (city, self.panel.upgrade()) else { return };
        let page = panel.global::<Page>();
        let own = page.get_for_own();
        self.hits.take();
        page.set_query("".into());
        page.set_for_own(false);
        page.set_hits(ModelRc::default());
        if own {
            let home = self.home().and_then(|side| side.city);
            self.away.set((home != Some(city)).then_some(city));
            self.show();
        } else {
            self.compare(city);
        }
    }

    /// Puts a place at the right.
    fn compare(self: &Rc<Self>, city: usize) {
        let key = Places::get().key(city);
        self.change(&|rules| rules.other.clone_from(&key));
    }

    fn change(self: &Rc<Self>, change: &dyn Fn(&mut Rules)) {
        let edit = self.edit.borrow().clone();
        // The settings come back through `apply`. Without them the choice lasts until the end.
        if let Some(edit) = edit {
            edit(change);
        } else {
            change(&mut self.rules.borrow_mut());
            self.show();
        }
    }

    fn choose_favourite(self: &Rc<Self>, index: i32) {
        let favourites = self.favourites();
        if let Some(city) = usize::try_from(index).ok().and_then(|index| favourites.get(index)) {
            self.compare(*city);
        }
    }

    fn toggle_favourite(self: &Rc<Self>) {
        if let Some(city) = self.side(false).and_then(|side| side.city) {
            let key = Places::get().key(city);
            self.change(&|rules| rules.toggle_favourite(&key));
        }
    }

    fn type_time(self: &Rc<Self>, own: bool, text: &str) -> bool {
        let Some(minute) = typed::time(text) else { return false };
        self.move_to(own, small(minute));
        true
    }

    fn type_date(self: &Rc<Self>, own: bool, text: &str) -> bool {
        let (Some(side), at) = (self.side(own), self.moment()) else { return false };
        let today = side.zone.wall(now()).date;
        let Some(date) = typed::date(text, today) else { return false };
        self.planned.set(Some(world::at_date(&side.zone, at, date)));
        self.show();
        true
    }

    fn move_to(self: &Rc<Self>, own: bool, minute: i32) {
        let (Some(side), Ok(minute)) = (self.side(own), minute.try_into()) else { return };
        let moment = world::at_minute(&side.zone, self.moment(), minute);
        if self.planned.replace(Some(moment)) != Some(moment) {
            self.show();
        }
    }

    fn copy(self: &Rc<Self>, text: &str) {
        if report("copy the times", paste::put(&self.board, &Content::text(text))).is_none() {
            return;
        }
        let Some(panel) = self.panel.upgrade() else { return };
        panel.global::<Page>().set_copied(true);
        let weak = self.panel.clone();
        self.copied.start(TimerMode::SingleShot, COPIED_FOR, move || {
            if let Some(panel) = weak.upgrade() {
                panel.global::<Page>().set_copied(false);
            }
        });
    }

    fn fit(self: &Rc<Self>, width: f32, height: f32) {
        if self.size.replace((width, height)) != (width, height) {
            self.draw_later();
        }
    }

    /// Both sides of the map change one after the other, and one picture is enough.
    fn draw_later(self: &Rc<Self>) {
        if !self.shown.get() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.drawing.start(TimerMode::SingleShot, Duration::ZERO, move || {
            if let Some(this) = weak.upgrade() {
                this.draw();
            }
        });
    }

    fn draw(&self) {
        let (width, height) = self.size.get();
        let Some(panel) = self.panel.upgrade() else { return };
        // The page is laid out before it has a size.
        if width < 1.0 || height < 1.0 {
            return;
        }
        let same = self
            .map
            .borrow()
            .as_ref()
            .is_some_and(|map| (map.width, map.height) == (width, height));
        if !same {
            // Fewer dots on a small map and larger ones on a big map look the same.
            let step = (width / 150.0).clamp(3.2, STEP * 1.6);
            self.map.replace(Some(Map::new(width, height, step)));
        }
        if let Some(map) = &*self.map.borrow() {
            let scale = panel.window().scale_factor();
            let radius = RADIUS * map.step / STEP;
            panel.global::<Page>().set_dots(picture(&map.draw(scale, radius, &|_| true)));
        }
    }

    fn point(&self, x: f32, y: f32) {
        let Some(panel) = self.panel.upgrade() else { return };
        self.pointer.set(Some((x, y)));
        let found = self.map.borrow().as_ref().and_then(|map| {
            let (x, y) = (x * map.width, y * map.height);
            let offset = self.offset(map.zone(x, y)?)?;
            let (longitude, latitude) = map.point(x, y);
            Some((offset, self.nearest(longitude, latitude, offset)?))
        });
        let Some((offset, city)) = found else { return self.put_out() };
        let before = self.lit.replace(Some((offset, city)));
        if before == found {
            return;
        }
        let page = panel.global::<Page>();
        if before.is_none_or(|(before, _)| before != offset)
            && let Some(map) = &*self.map.borrow()
        {
            let scale = panel.window().scale_factor();
            let radius = BRIGHT_RADIUS * map.step / STEP;
            let lit = map.draw(scale, radius, &|zone| self.offset(zone) == Some(offset));
            page.set_lit(picture(&lit));
        }
        let at = self.moment();
        page.set_lit_offset(match offset {
            0 => "+0".into(),
            _ => signed(offset).into(),
        });
        // UTC+13 is on the other side of the date line, where UTC−11 is.
        let middle = 0.5 + offset as f32 / (24.0 * 3600.0);
        page.set_lit_middle(if middle > 1.0 { middle - 1.0 } else { middle });
        page.set_lit_cities(self.names_with(city, offset).into());
        page.set_lit_time(clock(Wall::from_seconds(at + i64::from(offset))).into());
        let ahead = self.own().map(|own| offset - own.zone.offset(at)).unwrap_or_default();
        page.set_lit_ahead(signed(ahead).into());
        page.set_lights(true);
    }

    /// The nearest city that has this offset.
    fn nearest(&self, longitude: f32, latitude: f32, offset: i32) -> Option<usize> {
        let far = |city: usize| {
            let point = Places::get().cities[city].point;
            let across = (longitude - point.longitude).abs();
            let across = across.min(360.0 - across) * latitude.to_radians().cos();
            across.powi(2) + (latitude - point.latitude).powi(2)
        };
        let cities = 0..Places::get().cities.len();
        cities
            // Of a map this small somebody means a city that everybody knows.
            .filter(|city| Places::get().cities[*city].main)
            .filter(|city| self.offset(Places::get().cities[*city].zone()) == Some(offset))
            .min_by(|a, b| far(*a).total_cmp(&far(*b)))
    }

    /// The city and the best known ones with the same time, each of another country.
    fn names_with(&self, city: usize, offset: i32) -> String {
        let places = Places::get();
        let mut named = vec![city];
        for rank in (0..=3).rev() {
            for (index, place) in places.cities.iter().enumerate() {
                let new = |city: &usize| places.cities[*city].country != place.country;
                if named.len() < NAMED
                    && place.rank == rank
                    && named.iter().all(new)
                    && self.offset(place.zone()) == Some(offset)
                {
                    named.push(index);
                }
            }
        }
        let names = named.iter().map(|city| places.cities[*city].name(self.russian.get()));
        names.collect::<Vec<_>>().join(", ")
    }

    fn point_away(&self) {
        self.pointer.set(None);
        self.put_out();
    }

    fn put_out(&self) {
        self.lit.set(None);
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().set_lights(false);
        }
    }

    fn press(self: &Rc<Self>, x: f32, y: f32) {
        self.point(x, y);
        if let Some((_, city)) = self.lit.get() {
            self.compare(city);
        }
    }
}

/// The zone with this name, also under one that the system knew before.
pub fn read(name: &str) -> Option<Zone> {
    std::iter::once(name).chain(places::before(name)).find_map(zones::read)
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_secs().try_into().unwrap_or_default()
}

fn small(number: u32) -> i32 {
    number.try_into().unwrap_or_default()
}

fn clock(wall: Wall) -> String {
    format!("{}:{:02}", wall.minute / 60, wall.minute % 60)
}

/// "+7", "−5:30", or nothing for no difference.
fn signed(seconds: i32) -> String {
    let sign = match seconds {
        0 => return String::new(),
        1.. => '+',
        _ => '−',
    };
    match world::hours_and_minutes(seconds) {
        (hours, 0) => format!("{sign}{hours}"),
        (hours, minutes) => format!("{sign}{hours}:{minutes:02}"),
    }
}

/// White where the mask is, so the theme can give it any colour.
fn picture(mask: &Mask) -> Image {
    let (width, height) = (mask.width as u32, mask.height as u32);
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    for (pixel, covered) in pixels.make_mut_slice().iter_mut().zip(&mask.points) {
        *pixel = Rgba8Pixel::new(*covered, *covered, *covered, *covered);
    }
    Image::from_rgba8_premultiplied(pixels)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use slint::Model;

    use super::*;
    use crate::notices::testing::wait;

    /// Noon in Greenwich on the 28th of December 2026.
    const NOON: i64 = 1_798_459_200;

    fn open(rules: &Rules) -> (Panel, Rc<World>) {
        wait(0);
        let panel = Panel::new().unwrap();
        let world = World::new(&panel, Board::Private("nimb-world-page".into()));
        world.apply(true, rules, false);
        world.set_shown(true);
        world.planned.set(Some(NOON));
        world.show();
        (panel, world)
    }

    fn bangkok_and_lisbon() -> Rules {
        Rules { home: "TH Bangkok".into(), other: "PT Lisbon".into(), ..Rules::default() }
    }

    #[test]
    fn the_search_window_asks_for_the_time_in_any_city() {
        let (_panel, world) = open(&bangkok_and_lisbon());
        let city = |id| Places::get().find(id).unwrap();
        let there = world.elsewhere(city("JP Tokyo")).unwrap();
        assert_eq!((there.name.as_str(), there.ahead.as_str()), ("Tokyo, Japan", "+2"));
        let (hours, minutes) = there.time.split_once(':').unwrap();
        assert!(hours.parse::<u32>().unwrap() < 24 && minutes.len() == 2, "{}", there.time);
        assert!((0..=1).contains(&there.days));
        let own = world.elsewhere(city("TH Bangkok")).unwrap();
        assert_eq!((own.days, own.ahead.as_str()), (0, ""));
    }

    fn times(panel: &Panel) -> [String; 2] {
        let page = panel.global::<Page>();
        [page.get_own().time.into(), page.get_other().time.into()]
    }

    #[test]
    fn either_time_can_be_typed() {
        let (panel, world) = open(&bangkok_and_lisbon());
        let page = panel.global::<Page>();
        assert_eq!(times(&panel), ["19:00", "12:00"]);
        assert_eq!(page.get_ahead(), "−7");
        assert!(page.invoke_typed_time(true, "15:00".into()));
        assert_eq!(times(&panel), ["15:00", "08:00"]);
        assert!(page.invoke_typed_time(false, "23:30".into()));
        assert_eq!(times(&panel), ["06:30", "23:30"]);
        // It is already tomorrow in Bangkok.
        assert_eq!((page.get_own().day, page.get_other().day), (29, 28));
        assert!(!page.invoke_typed_time(true, "soon".into()));
        assert_eq!(times(&panel), ["06:30", "23:30"]);
        page.invoke_go_now();
        assert!(page.get_at_now() && world.planned.get().is_none());
    }

    #[test]
    fn a_date_in_summer_has_summer_time() {
        let (panel, _world) = open(&bangkok_and_lisbon());
        let page = panel.global::<Page>();
        assert!(page.invoke_typed_date(true, "01.07.2027".into()));
        assert_eq!(times(&panel), ["19:00", "13:00"]);
        assert_eq!(page.get_ahead(), "−6");
    }

    #[test]
    fn a_found_place_goes_to_the_right_or_to_the_left() {
        let (panel, world) = open(&bangkok_and_lisbon());
        let page = panel.global::<Page>();
        page.invoke_search("tokyo".into());
        page.invoke_choose(0);
        assert_eq!((page.get_other().name.as_str(), page.get_hits().row_count()), ("Tokyo", 0));
        page.set_for_own(true);
        page.invoke_search("+351".into());
        page.invoke_choose(0);
        assert_eq!(page.get_own().name, "Lisbon");
        assert!(!page.get_at_home());
        // Only for now, so the settings still have the own place.
        assert_eq!(world.rules.borrow().home, "TH Bangkok");
        page.invoke_go_home();
        assert_eq!(page.get_own().name, "Bangkok");
    }

    #[test]
    fn the_map_tells_the_zone_and_takes_a_place() {
        let (panel, world) = open(&bangkok_and_lisbon());
        let page = panel.global::<Page>();
        page.invoke_sized(608.0, 196.0);
        wait(16);
        assert!(page.get_dots().size().width > 0);
        let (x, y) = Map::share(139.7, 35.7);
        page.invoke_pointed(x, y);
        assert!(page.get_lights());
        assert_eq!((page.get_lit_offset().as_str(), page.get_lit_ahead().as_str()), ("+9", "+2"));
        assert!(page.get_lit_cities().starts_with("Tokyo"), "{}", page.get_lit_cities());
        page.invoke_pressed(x, y);
        assert_eq!(page.get_other().name, "Tokyo");
        // The middle of the Pacific belongs to nobody.
        let (x, y) = Map::share(-140.0, 30.0);
        page.invoke_pointed(x, y);
        assert!(!page.get_lights());
        world.set_shown(false);
        assert_eq!(page.get_dots().size().width, 0);
    }

    #[test]
    fn a_hidden_page_costs_nothing() {
        let (panel, world) = open(&bangkok_and_lisbon());
        panel.global::<Page>().invoke_go_now();
        assert!(world.minute.running());
        world.set_shown(false);
        assert!(!world.minute.running() && !world.drawing.running());
        assert!(world.zones.borrow().is_empty() && world.map.borrow().is_none());
        // A change of the settings does not wake it.
        world.apply(true, &Rules::default(), true);
        assert!(!world.minute.running() && world.zones.borrow().is_empty());
    }

    #[test]
    fn a_favourite_can_be_added_and_chosen() {
        let (panel, _world) = open(&bangkok_and_lisbon());
        let page = panel.global::<Page>();
        page.invoke_toggle_favourite();
        assert!(page.get_favourite());
        page.invoke_search("sydney".into());
        page.invoke_choose(0);
        assert!(!page.get_favourite());
        page.invoke_choose_favourite(0);
        assert_eq!(page.get_other().name, "Lisbon");
        page.invoke_toggle_favourite();
        assert_eq!(page.get_favourites().row_count(), 0);
    }

    #[test]
    fn differences_are_short() {
        assert_eq!(signed(0), "");
        assert_eq!(signed(7 * 3600), "+7");
        assert_eq!(signed(-(5 * 3600 + 1800)), "−5:30");
    }
}
