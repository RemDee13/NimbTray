//! Moving pictures from Giphy and photos from Pexels in the window for emoji.
//!
//! Nothing goes out before the user has turned the search on and has given a key.

use std::{
    fs,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, SystemTime},
};

use nimb_clipboard::Content;
use nimb_core::{files, tiles::Tiles};
use nimb_pictures::{Found, Network, PAGE, Problem, Query, Service};
use nimb_ui::{Picker as Window, PickerState};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::{
    choices::edit,
    controller::Controller,
    gallery::{Drawn, Entry, Gallery, Painter},
    modules::report,
    picker::{Pick, Tab, arrives},
    sticker_tab::picture,
};

const COLUMNS: usize = 2;
/// Points of the list.
const WIDTH: f32 = 324.0;
const GAP: f32 = 6.0;
/// Points of the corners of a picture.
const RADIUS: f64 = 10.0;
/// About 18 MB on a sharp display.
const MOST_PICTURES: usize = 60;
/// The service would have more, but nobody looks that far, and every page counts for the limit.
const MOST_FOUND: usize = 200;
/// The next page is there before the end of the list is seen.
const AHEAD: f32 = 300.0;
/// The user goes on typing.
const TYPING: Duration = Duration::from_millis(450);
/// The pointer only crosses a picture.
const CROSSING: Duration = Duration::from_millis(150);

const MOST_STILL: u64 = 3 * 1024 * 1024;
const MOST_MOVING: u64 = 8 * 1024 * 1024;
const MOST_FULL: u64 = 30 * 1024 * 1024;
/// Pixels of a photo in a message.
const SENT_SIDE: u32 = 1880;

/// Pictures wait here until the application in front has read them.
const FOLDER: &str = "found";
const KEPT_FOR: Duration = Duration::from_hours(24);

/// The keys of the services. They stay in files of their own, because settings are exported.
#[derive(Debug, Clone)]
pub struct Keys {
    folder: Option<PathBuf>,
}

impl Keys {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self { folder }
    }

    fn path(&self, service: Service) -> Option<PathBuf> {
        let name = match service {
            Service::Giphy => "giphy-key",
            Service::Pexels => "pexels-key",
        };
        Some(self.folder.as_ref()?.join(name))
    }

    pub fn read(&self, service: Service) -> Option<String> {
        // Without the file there is no key yet.
        let key = fs::read_to_string(self.path(service)?).ok()?;
        let key = key.trim();
        (!key.is_empty()).then(|| key.to_owned())
    }

    /// An empty key removes the old one.
    pub fn write(&self, service: Service, key: &str) {
        let Some(path) = self.path(service) else { return };
        let kept = match key.trim() {
            "" => files::remove_if_exists(&path),
            key => files::write_atomic(&path, key.as_bytes()),
        };
        report("keep the key", kept);
    }
}

pub fn name(service: Service) -> &'static str {
    match service {
        Service::Giphy => "Giphy",
        Service::Pexels => "Pexels",
    }
}

enum Wish {
    Search { key: String, query: Query, turn: u32, typed: bool },
    Get { address: String, length: Option<u64> },
}

enum Answer {
    Found { turn: u32, found: Result<Vec<Found>, Problem>, skipped: u32 },
    Share(f32),
    Got(Result<Vec<u8>, Problem>),
}

pub struct Web {
    controller: Weak<Controller>,
    window: slint::Weak<Window>,
    network: Network,
    service: Service,
    keys: Keys,
    folder: Option<PathBuf>,
    russian: bool,
    family: bool,
    stickers: bool,
    scale: f32,
    /// Counts the searches. An answer to an older one comes too late.
    turn: u32,
    found: Vec<Found>,
    /// An answer is on its way.
    asking: bool,
    /// So many were asked for, and there may be more.
    skip: u32,
    more: bool,
    gallery: Gallery,
    painter: Painter,
    wishes: Sender<Wish>,
    answers: Receiver<Answer>,
    /// The tile that moves.
    moving: Option<Moving>,
}

struct Moving {
    index: usize,
    stop: Arc<AtomicBool>,
    frames: Receiver<SharedPixelBuffer<Rgba8Pixel>>,
}

impl Drop for Moving {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Web {
    pub fn new(
        controller: &Rc<Controller>,
        window: &Window,
        service: Service,
        network: Network,
        folder: Option<PathBuf>,
    ) -> Self {
        let (wishes, wanted) = mpsc::channel();
        let (done, answers) = mpsc::channel();
        let (own, arrived) = (network.clone(), arrives(window));
        let work = move || work(service, &own, &wanted, &done, &arrived);
        let thread = thread::Builder::new().name("nimb-search".into()).spawn(work);
        report("start the thread for the search", thread);
        let own = network.clone();
        let painter = Painter::of_many(arrives(window), move |keys, take| load(&own, keys, take));
        let family = controller.settings().picker.family;
        if let Some(folder) = &folder {
            tidy(&folder.join(FOLDER));
        }
        Self {
            controller: Rc::downgrade(controller),
            window: window.as_weak(),
            network,
            service,
            keys: Keys::new(folder.clone()),
            folder,
            russian: controller.speaks_russian(),
            family,
            stickers: false,
            scale: window.window().scale_factor(),
            turn: 0,
            found: Vec::new(),
            asking: false,
            skip: 0,
            more: false,
            gallery: Gallery::waiting(MOST_PICTURES),
            painter,
            wishes,
            answers,
            moving: None,
        }
    }

    fn is_on(&self) -> bool {
        self.controller.upgrade().is_some_and(|controller| {
            let picker = &controller.settings().picker;
            match self.service {
                Service::Giphy => picker.gifs,
                Service::Pexels => picker.photos,
            }
        })
    }

    fn ask(&mut self, window: &Window, typed: bool) {
        let Some(key) = self.keys.read(self.service) else {
            return window.set_state(PickerState::NoKey);
        };
        let query = Query {
            text: window.get_query().trim().into(),
            skip: self.skip,
            russian: self.russian,
            family: self.family,
            stickers: self.stickers,
        };
        self.asking = true;
        // Fails only when the thread could not start.
        let _ = self.wishes.send(Wish::Search { key, query, turn: self.turn, typed });
    }

    fn pixels(&self, points: f32) -> u32 {
        (points * self.scale).round() as u32
    }

    /// Gives each picture its place. Those that were there before keep theirs.
    fn arrange(&mut self, window: &Window) {
        let sizes: Vec<_> = self.found.iter().map(|one| one.size).collect();
        let tiles = Tiles::columns(&sizes, COLUMNS, WIDTH, GAP);
        let entry = |(one, place): (&Found, &nimb_core::tiles::Tile)| Entry {
            key: wish(self.pixels(place.width), self.pixels(place.height), &one.still),
            label: one.title.as_str().into(),
            ..Entry::default()
        };
        let entries = self.found.iter().zip(&tiles.places).map(entry).collect();
        window.set_content_height(tiles.height);
        self.moving = None;
        self.gallery.show(entries, tiles);
    }

    /// Empty tiles in the places of the pictures that will come.
    fn hold_places(&mut self, window: &Window) {
        let sizes = [(4, 3), (1, 1), (1, 1), (4, 3), (5, 4), (4, 3)];
        let tiles = Tiles::columns(&sizes, COLUMNS, WIDTH, GAP);
        window.set_content_height(tiles.height);
        self.moving = None;
        self.gallery.show(vec![Entry::default(); sizes.len()], tiles);
    }

    fn show_found(&mut self, window: &Window, found: Result<Vec<Found>, Problem>, skipped: u32) {
        self.asking = false;
        let is_first = skipped == 0;
        match found {
            Ok(found) => {
                // The services repeat some of them on the next page.
                let is_new = |one: &Found| self.found.iter().all(|other| other.still != one.still);
                let new: Vec<_> = found.into_iter().filter(is_new).collect();
                self.more = !new.is_empty();
                self.skip = skipped + PAGE;
                self.found.extend(new);
                let empty = self.found.is_empty();
                window.set_state(if empty { PickerState::Nothing } else { PickerState::List });
                self.arrange(window);
            }
            // What is there stays there.
            Err(_) if !is_first => self.more = false,
            Err(problem) => window.set_state(match problem {
                Problem::NoAnswer => PickerState::Offline,
                Problem::WrongKey => PickerState::WrongKey,
                Problem::Limit => PickerState::Limit,
            }),
        }
        self.fill(window);
    }

    /// What goes into the application in front.
    fn content(&self, bytes: &[u8]) -> Option<Content> {
        if self.service == Service::Pexels {
            return picture(bytes, SENT_SIDE);
        }
        // Only a file keeps the movement.
        let folder = self.folder.as_ref()?.join(FOLDER);
        report("make the folder for pictures", files::create_private_dir(&folder))?;
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let path = folder.join(format!("giphy-{}.gif", now.as_millis()));
        report("keep the picture", files::write_atomic(&path, bytes))?;
        Some(Content::Files(vec![path]))
    }
}

impl Tab for Web {
    fn gallery(&self) -> &Gallery {
        &self.gallery
    }

    fn search(&mut self, window: &Window) {
        window.set_service(name(self.service).into());
        window.set_set(self.stickers.into());
        self.turn += 1;
        self.found.clear();
        window.set_author("".into());
        (self.skip, self.more, self.asking) = (0, false, false);
        window.set_getting(false);
        if !self.is_on() {
            return window.set_state(PickerState::Off);
        }
        window.set_state(PickerState::List);
        self.hold_places(window);
        self.ask(window, !window.get_query().is_empty());
    }

    fn fill(&mut self, window: &Window) {
        let (top, height) = (window.get_top(), window.get_visible_height());
        let mut missing = self.gallery.fill(top, height.max(1.0));
        // Those of the last page, because they are seen next.
        let last = self.found.len().saturating_sub(PAGE as usize);
        let next = (last..self.found.len()).filter_map(|at| self.gallery.key(at));
        let next = next.filter(|key| self.gallery.picture(key).is_none());
        let next: Vec<_> = next.filter(|key| !missing.contains(key)).collect();
        missing.extend(next);
        self.painter.ask(missing);
        let end = self.gallery.tiles().height;
        if self.more && !self.asking && self.found.len() < MOST_FOUND && top + height + AHEAD > end
        {
            self.ask(window, false);
        }
    }

    fn take(&mut self, window: &Window) -> Option<Pick> {
        if self.gallery.take(&self.painter) {
            self.fill(window);
        }
        if let Some(moving) = &self.moving
            && let Some(frame) = moving.frames.try_iter().last()
        {
            let frame = Image::from_rgba8_premultiplied(frame);
            self.gallery.set_moving(Some((moving.index, frame)));
        }
        while let Ok(answer) = self.answers.try_recv() {
            match answer {
                Answer::Found { turn, found, skipped } if turn == self.turn => {
                    self.show_found(window, found, skipped);
                }
                Answer::Found { .. } => {}
                Answer::Share(share) => window.set_getting_share(share),
                Answer::Got(_) if !window.get_getting() => {}
                Answer::Got(got) => {
                    window.set_getting(false);
                    match got {
                        Ok(bytes) => return self.content(&bytes).map(Pick::Content),
                        Err(_) => window.set_state(PickerState::Offline),
                    }
                }
            }
        }
        None
    }

    fn pick(&mut self, window: &Window, index: usize) -> Option<Pick> {
        let one = self.found.get(index)?;
        if window.get_getting() {
            return None;
        }
        self.moving = None;
        let key = self.gallery.key(index)?;
        window.set_getting_picture(self.gallery.picture(&key).unwrap_or_default());
        window.set_getting_share(-1.0);
        window.set_getting(true);
        let _ = self.wishes.send(Wish::Get { address: one.full.clone(), length: one.length });
        None
    }

    /// Only the picture under the pointer moves. Below the list there is who made it.
    fn point(&mut self, window: &Window, index: Option<usize>) {
        let author = index.and_then(|index| self.found.get(index)).map(|one| one.author.as_str());
        window.set_author(author.unwrap_or_default().into());
        if self.moving.as_ref().map(|moving| moving.index) == index {
            return;
        }
        self.moving = None;
        self.gallery.set_moving(None);
        let Some(index) = index.filter(|_| !nimb_shell::reduce_motion()) else { return };
        let Some(address) = self.found.get(index).and_then(|one| one.moving.clone()) else {
            return;
        };
        let place = self.gallery.tiles().places[index];
        let size = (self.pixels(place.width), self.pixels(place.height));
        let radius = RADIUS * f64::from(self.scale);
        let (frame, frames) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.moving = Some(Moving { index, stop: stop.clone(), frames });
        let network = self.network.clone();
        let Some(window) = self.window.upgrade() else { return };
        let arrived = arrives(&window);
        let work = move || {
            let goes_on = || !stop.load(Ordering::Relaxed);
            thread::sleep(CROSSING);
            if !goes_on() {
                return;
            }
            let Ok(bytes) = network.get(&address, MOST_MOVING, |_| goes_on()) else { return };
            nimb_shell::animate(&bytes, size, radius, |picture, stays| {
                let shown = goes_on() && frame.send(picture).is_ok() && arrived();
                if shown {
                    thread::sleep(stays);
                }
                shown
            });
        };
        let thread = thread::Builder::new().name("nimb-moving".into()).spawn(work);
        report("start the thread for a moving picture", thread);
    }

    /// The two kinds that Giphy has.
    fn go_to_set(&mut self, window: &Window, at: usize) {
        self.stickers = at == 1;
        self.search(window);
        window.invoke_scroll_to(0.0);
        self.fill(window);
    }

    fn turn_on(&mut self, window: &Window) {
        let service = self.service;
        edit(&self.controller, |settings| match service {
            Service::Giphy => settings.picker.gifs = true,
            Service::Pexels => settings.picker.photos = true,
        });
        self.search(window);
    }

    fn take_key(&mut self, window: &Window, key: &str) {
        self.keys.write(self.service, key);
        self.search(window);
    }

    fn service(&self) -> Option<Service> {
        Some(self.service)
    }
}

/// What a picture is asked for with: its size and where it is.
fn wish(width: u32, height: u32, address: &str) -> String {
    format!("{width} {height} {address}")
}

fn read_wish(wish: &str) -> Option<((u32, u32), &str)> {
    let mut parts = wish.splitn(3, ' ');
    let size = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some((size, parts.next()?))
}

fn load(network: &Network, keys: &[String], take: &(dyn Fn(Drawn) -> bool + Sync)) {
    let wishes: Vec<_> = keys.iter().filter_map(|key| Some((key, read_wish(key)?))).collect();
    let addresses: Vec<_> = wishes.iter().map(|(_, (_, address))| (*address).to_owned()).collect();
    network.load(&addresses, MOST_STILL, |at, bytes| {
        let (key, (size, _)) = &wishes[at];
        // Every width is the same one, half of the list without the gap.
        let scale = f64::from(size.0) / f64::from((WIDTH - GAP) / 2.0);
        take(((*key).clone(), nimb_shell::cover(&bytes, *size, RADIUS * scale)))
    });
}

/// The thread that asks the service. It ends with the tab.
fn work(
    service: Service,
    network: &Network,
    wishes: &Receiver<Wish>,
    done: &Sender<Answer>,
    arrived: &impl Fn() -> bool,
) {
    let mut next = None;
    loop {
        let Some(mut wish) = next.take().or_else(|| wishes.recv().ok()) else { return };
        // Every letter would be a question of its own.
        while let Wish::Search { typed: true, .. } = wish {
            match wishes.recv_timeout(TYPING) {
                Ok(newer) => wish = newer,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let answer = match wish {
            Wish::Search { key, query, turn, .. } => {
                let found = network.search(service, &key, &query);
                Answer::Found { turn, found, skipped: query.skip }
            }
            Wish::Get { address, length } => {
                let heard = |bytes: u64| {
                    let share = |length| bytes as f32 / length as f32;
                    length.is_none_or(|length| {
                        done.send(Answer::Share(share(length))).is_ok() && arrived()
                    })
                };
                Answer::Got(network.get(&address, MOST_FULL, heard))
            }
        };
        if done.send(answer).is_err() || !arrived() {
            return;
        }
    }
}

/// Removes what nobody reads any more.
fn tidy(folder: &Path) {
    // Without the folder nothing was found yet.
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let written = entry.metadata().and_then(|data| data.modified()).ok();
        if written.and_then(|time| time.elapsed().ok()).is_some_and(|age| age > KEPT_FOR) {
            report("remove an old picture", fs::remove_file(entry.path()));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_private() {
        let folder = std::env::temp_dir().join(format!("nimb-keys-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let keys = Keys::new(Some(folder.clone()));
        assert_eq!(keys.read(Service::Giphy), None);
        keys.write(Service::Giphy, " abc123\n");
        assert_eq!(keys.read(Service::Giphy).as_deref(), Some("abc123"));
        assert_eq!(keys.read(Service::Pexels), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(folder.join("giphy-key")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        keys.write(Service::Giphy, " ");
        assert!(!folder.join("giphy-key").exists());
        fs::remove_dir_all(&folder).unwrap();
        Keys::new(None).write(Service::Giphy, "abc");
    }

    #[test]
    fn a_picture_is_asked_for_with_its_size() {
        let key = wish(318, 240, "https://media.giphy.com/a b.gif");
        assert_eq!(read_wish(&key), Some(((318, 240), "https://media.giphy.com/a b.gif")));
        assert_eq!(read_wish("318 https://x"), None);
    }
}
