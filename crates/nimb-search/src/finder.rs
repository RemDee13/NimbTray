//! Finds files while the search window is open. There are three threads: one has the names of the
//! folders that the user has chosen, one knows what is on pictures and videos, and one asks the
//! index of the system. All end with the [`Finder`].

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use nimb_core::search::{
    Filter,
    alike::{Numbers, is_phrase},
    files::{Kind, is_shown},
    fit::{Excerpt, Fit, Wanted},
    things::Things,
};

use crate::{
    names::{Counts, Names},
    seen::{Found, Seen, Span},
    text,
};

/// Files of which the window hears. It shows fewer, but the user can have chosen one of them often.
const MOST: usize = 60;
/// The index of the system is slower than somebody who types.
const STILL: Duration = Duration::from_millis(120);
/// Each letter would be another phrase, and the model needs a tenth of a second for one.
const THOUGHT: Duration = Duration::from_millis(250);
/// Of those that only look similar. Below them nobody finds anything.
const MOST_SIMILAR: usize = 12;
/// While folders are read for the first time, the list grows so often.
const NEWS: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Default)]
pub struct Rules {
    /// The file with the names. Without it only the system is asked.
    pub base: Option<PathBuf>,
    /// The folders to look into.
    pub folders: Vec<PathBuf>,
    /// Folders and applications that the user never wants to see.
    pub without: Vec<PathBuf>,
    /// The home folder, if the index of the system may be asked.
    pub home: Option<PathBuf>,
    /// Whether the base also has what is on pictures and videos.
    pub sees: bool,
}

/// Whether a file can be opened now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Here,
    /// Its contents are in the cloud. Opening it loads them.
    Far,
    /// The disk is not connected.
    Away,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    pub kind: Kind,
    pub fit: Fit,
    /// Seconds since 1970, or zero.
    pub modified: i64,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub file: File,
    /// `None` if the document could not be read.
    pub excerpt: Option<Excerpt>,
    pub page: Option<u32>,
}

/// A picture or a video that shows what was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub file: File,
    /// When it can be seen, in order. A picture has one of them.
    pub spans: Vec<Span>,
    /// Of a video, in seconds.
    pub length: u32,
    /// The text on it, if that is what was typed.
    pub text: Option<Excerpt>,
    /// The model is not sure.
    pub is_similar: bool,
}

/// Turns what was typed into numbers. `None` if the model does not work.
pub type Read = Box<dyn FnMut(&str) -> Option<Numbers> + Send>;

/// An answer to what was typed, which is [`Wanted::text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// Folders of the user that the system keeps closed.
    Closed(Vec<PathBuf>),
    /// From the folders of the user, of the kinds that were asked for, with the number of all.
    Names(String, Filter, Vec<File>, Counts),
    /// From the rest of the disk.
    Elsewhere(String, Vec<File>),
    /// The newest documents with the words inside, and the number of all of them. It comes again
    /// when more of them were read.
    Texts(String, Vec<Text>, usize),
    /// The surest pictures and videos, and the number of all of them, without those that are only
    /// similar. With `true` the model has not answered yet, and all of it comes again.
    Shown(String, Vec<Shown>, Counts, bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub wanted: Wanted,
    pub filter: Filter,
    /// Of so many documents the line with the words is shown.
    pub lines: usize,
}

pub struct Finder(Vec<Sender<Ask>>);

/// Whether the system knows the text of documents.
pub const KNOWS_TEXT: bool = cfg!(any(target_os = "macos", windows));

impl Finder {
    /// `tell` runs on all threads, and says with `false` that nobody listens any more. With `read`
    /// the pictures are also found by a description.
    pub fn start(
        rules: Rules,
        read: Option<Read>,
        tell: impl Fn(News) -> bool + Send + Clone + 'static,
    ) -> Self {
        let mut asks = Vec::new();
        let mut start = |name: &str, work: Box<dyn FnOnce(Receiver<Ask>) + Send>| {
            let (ask, asked) = mpsc::channel();
            let work = move || work(asked);
            match thread::Builder::new().name(name.into()).spawn(work) {
                Ok(_) => asks.push(ask),
                Err(error) => nimb_core::log_error!("cannot look for files: {error}"),
            }
        };
        if let Some(base) = rules.base {
            let (folders, tell) = (rules.folders.clone(), tell.clone());
            let without = rules.without.clone();
            if rules.sees {
                let places = (folders.clone(), without.clone());
                let (base, tell) = (base.clone(), tell.clone());
                start(
                    "seen",
                    Box::new(move |asked| look_at_pictures(&base, &places, read, &asked, &tell)),
                );
            }
            start(
                "names",
                Box::new(move |asked| {
                    look_at_names(&base, &folders, without, &asked, &tell);
                }),
            );
        }
        if let Some(home) = rules.home.filter(|_| KNOWS_TEXT) {
            let index = Index::new(home, rules.folders, rules.without);
            start("index", Box::new(move |asked| ask_the_system(index, &asked, &tell)));
        }
        Self(asks)
    }

    pub fn ask(&self, ask: &Ask) {
        for thread in &self.0 {
            // It has ended early only if something is broken, and has said so.
            let _ = thread.send(ask.clone());
        }
    }
}

fn look_at_names(
    base: &Path,
    folders: &[PathBuf],
    without: Vec<PathBuf>,
    asked: &Receiver<Ask>,
    tell: &dyn Fn(News) -> bool,
) {
    let mut names = match Names::open(base) {
        Ok(names) => names.without(without),
        Err(error) => {
            nimb_core::log_error!("cannot open the names of files: {error}");
            // Without an answer the window would wait for it.
            return answer_all(asked, |Ask { wanted, filter, .. }| {
                let text = wanted.text().to_owned();
                tell(News::Names(text, *filter, Vec::new(), Counts::default()))
            });
        }
    };
    let say = |names: &Names, Ask { wanted, filter, .. }: &Ask| {
        let (found, mut counts) = names.find(wanted, *filter, MOST);
        let files: Vec<_> = found
            .into_iter()
            .filter_map(|name| {
                let Some(state) = state(&name.path) else {
                    // It is gone since the last look.
                    *counts.of(name.kind) -= 1;
                    return None;
                };
                let modified = state.1.unwrap_or(name.modified);
                Some(File {
                    modified,
                    state: state.0,
                    path: name.path,
                    kind: name.kind,
                    fit: name.fit,
                })
            })
            .collect();
        tell(News::Names(wanted.text().to_owned(), *filter, files, counts))
    };
    let mut wanted: Option<Ask> = None;
    let mut told = Instant::now();
    let mut is_new = false;
    let whole = names.refresh(folders, &mut |names, changed| {
        is_new |= changed;
        let mut is_other = false;
        loop {
            match asked.try_recv() {
                Ok(next) => {
                    is_other |= wanted.as_ref() != Some(&next);
                    wanted = Some(next);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
        if is_other || (is_new && told.elapsed() > NEWS) {
            (told, is_new) = (Instant::now(), false);
            return wanted.as_ref().is_none_or(|wanted| say(names, wanted));
        }
        true
    });
    if !whole || (is_new && wanted.is_some_and(|wanted| !say(&names, &wanted))) {
        return;
    }
    if !names.closed().is_empty() && !tell(News::Closed(names.closed().to_vec())) {
        return;
    }
    answer_all(asked, |next| say(&names, next));
}

/// Answers until nobody listens any more.
fn answer_all(asked: &Receiver<Ask>, mut answer: impl FnMut(&Ask) -> bool) {
    while let Ok(next) = asked.recv() {
        // Only the last one is still of interest.
        if !answer(&asked.try_iter().last().unwrap_or(next)) {
            return;
        }
    }
}

/// Answers at once with the words, and a moment later also with the model.
fn look_at_pictures(
    base: &Path,
    places: &(Vec<PathBuf>, Vec<PathBuf>),
    mut read: Option<Read>,
    asked: &Receiver<Ask>,
    tell: &dyn Fn(News) -> bool,
) {
    let mut open = None;
    let mut next = asked.recv().ok();
    while let Some(ask) = next.take() {
        // Only the last one is still of interest.
        let Ask { wanted, .. } = asked.try_iter().last().unwrap_or(ask);
        let (seen, things) = match &open {
            Some(open) => open,
            None => match Seen::open(base) {
                Ok(seen) => open.insert((seen, Things::default())),
                Err(error) => {
                    nimb_core::log_error!("cannot open what was seen: {error}");
                    let nothing = |wanted: &Wanted| {
                        let text = wanted.text().to_owned();
                        tell(News::Shown(text, Vec::new(), Counts::default(), false))
                    };
                    if nothing(&wanted) {
                        answer_all(asked, |ask| nothing(&ask.wanted));
                    }
                    return;
                }
            },
        };
        let say = |phrase: Option<&Numbers>, more: bool| {
            // One letter begins half of all things.
            let is_enough = wanted.text().chars().nth(1).is_some();
            let found = if is_enough { seen.find(things, &wanted, phrase) } else { Ok(Vec::new()) };
            let found = found.unwrap_or_else(|error| {
                nimb_core::log_error!("cannot look for pictures: {error}");
                Vec::new()
            });
            let (shown, counts) = there(found, places);
            tell(News::Shown(wanted.text().to_owned(), shown, counts, more))
        };
        let thinks = read.is_some() && is_phrase(wanted.text());
        if !say(None, thinks) {
            return;
        }
        if thinks {
            match asked.recv_timeout(THOUGHT) {
                Ok(newer) => {
                    next = Some(newer);
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let phrase = read.as_mut().and_then(|read| read(wanted.text()));
            if phrase.is_none() {
                nimb_core::log_error!("the model does not read any more");
                read = None;
            }
            // Something newer has its own answer soon.
            next = asked.try_iter().last();
            if next.is_none() && !say(phrase.as_ref(), false) {
                return;
            }
        }
        next = next.or_else(|| asked.recv().ok());
    }
}

/// Those that are still there, and how many are sure. The base can have what was seen in a folder
/// that the user has taken away since then.
fn there(
    found: Vec<Found>,
    (folders, without): &(Vec<PathBuf>, Vec<PathBuf>),
) -> (Vec<Shown>, Counts) {
    let (mut shown, mut counts, mut similar) = (Vec::new(), Counts::default(), 0);
    for found in found {
        let is_below = |folder: &PathBuf| found.path.starts_with(folder);
        if !folders.iter().any(is_below) || without.iter().any(is_below) {
            continue;
        }
        let (count, most) = if found.is_similar {
            (&mut similar, MOST_SIMILAR)
        } else {
            (counts.of(found.kind), MOST)
        };
        *count += 1;
        if *count > most {
            continue;
        }
        let Some((state, modified)) = state(&found.path) else {
            *count -= 1;
            continue;
        };
        let file = File {
            path: found.path,
            kind: found.kind,
            fit: Fit::Inside,
            modified: modified.unwrap_or(0),
            state,
        };
        let Found { spans, length, text, is_similar, .. } = found;
        shown.push(Shown { file, spans, length, text, is_similar });
    }
    (shown, counts)
}

/// The user says that this picture or video does not show what was typed.
pub fn is_wrong(base: &Path, path: &Path, wanted: &Wanted) -> io::Result<()> {
    let seen = Seen::open(base)?;
    seen.is_wrong(path, &Things::default(), wanted).map_err(io::Error::other)
}

/// What the system knows about the words that were typed last.
struct Index {
    home: PathBuf,
    folders: Vec<PathBuf>,
    without: Vec<PathBuf>,
    wanted: Option<Wanted>,
    texts: Vec<Text>,
    /// So many of them were read.
    read: usize,
}

fn ask_the_system(mut index: Index, asked: &Receiver<Ask>, tell: &dyn Fn(News) -> bool) {
    let mut next = asked.recv().ok();
    while let Some(mut ask) = next {
        loop {
            match asked.recv_timeout(STILL) {
                Ok(newer) => ask = newer,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        next = match index.answer(&ask, asked, tell) {
            Ok(None) => asked.recv().ok(),
            Ok(newer) => newer,
            Err(NobodyListens) => return,
        };
    }
}

struct NobodyListens;

impl Index {
    fn new(home: PathBuf, folders: Vec<PathBuf>, without: Vec<PathBuf>) -> Self {
        Self { home, folders, without, wanted: None, texts: Vec::new(), read: 0 }
    }

    fn hides(&self, file: &File) -> bool {
        self.without.iter().any(|without| file.path.starts_with(without))
    }

    /// Ends early when something else was typed, and returns it.
    fn answer(
        &mut self,
        ask: &Ask,
        asked: &Receiver<Ask>,
        tell: &dyn Fn(News) -> bool,
    ) -> Result<Option<Ask>, NobodyListens> {
        let wanted = &ask.wanted;
        let tell = |news| if tell(news) { Ok(()) } else { Err(NobodyListens) };
        let text = || wanted.text().to_owned();
        if self.wanted.as_ref() != Some(wanted) {
            self.wanted = None;
            self.texts.clear();
            self.read = 0;
            // One letter begins half of all words.
            let is_enough = wanted.text().chars().nth(1).is_some();
            let mut names = Vec::new();
            if is_enough {
                names = files(with_name(wanted, &self.home), &self.home, wanted);
                // Those are in the other list, which is newer.
                let is_known = |path: &Path| self.folders.iter().any(|own| path.starts_with(own));
                names.retain(|file| !is_known(&file.path) && !self.hides(file));
            }
            tell(News::Elsewhere(text(), names))?;
            if let Some(newer) = asked.try_iter().last() {
                return Ok(Some(newer));
            }
            if is_enough {
                let mut files = files(with_text(wanted, &self.home), &self.home, wanted);
                files.retain(|file| !self.hides(file));
                files.sort_by_key(|file| -file.modified);
                let unread = |file| Text { file, excerpt: None, page: None };
                self.texts = files.into_iter().map(unread).collect();
            }
            self.wanted = Some(wanted.clone());
        }
        let count = self.texts.len();
        let lines = ask.lines.min(count);
        let mut told = Instant::now();
        while self.read < lines {
            let next = &mut self.texts[self.read];
            if next.file.state == State::Here {
                (next.excerpt, next.page) = text::find(&next.file.path, wanted)
                    .map_or((None, None), |(excerpt, page)| (Some(excerpt), page));
            }
            self.read += 1;
            if let Some(newer) = asked.try_iter().last() {
                return Ok(Some(newer));
            }
            if told.elapsed() > NEWS && self.read < lines {
                told = Instant::now();
                tell(News::Texts(text(), self.texts[..self.read].to_vec(), count))?;
            }
        }
        tell(News::Texts(text(), self.texts[..lines].to_vec(), count))?;
        Ok(None)
    }
}

/// Leaves out what the user does not see in the home folder, such as the data of other programs.
fn files(paths: Vec<PathBuf>, home: &Path, wanted: &Wanted) -> Vec<File> {
    let own = |path: &PathBuf| {
        path.strip_prefix(home).is_ok_and(|rest| !rest.starts_with("Library") && is_shown(rest))
    };
    let file = |path: PathBuf| {
        let name = path.file_name()?.to_str()?;
        let (state, modified) = state(&path)?;
        let kind = if path.is_dir() { Kind::Folder } else { Kind::of_file(name) };
        let fit = wanted.fit(name).unwrap_or(Fit::Inside);
        Some(File { kind, fit, modified: modified.unwrap_or(0), state, path })
    };
    paths.into_iter().filter(own).filter_map(file).collect()
}

/// `None` if it is gone. The date is that of now, because the base has the one of the last look.
fn state(path: &Path) -> Option<(State, Option<i64>)> {
    match fs::symlink_metadata(path) {
        Ok(data) => {
            let since = data.modified().ok().and_then(|date| date.duration_since(UNIX_EPOCH).ok());
            let modified = since.and_then(|since| since.as_secs().try_into().ok());
            let is_far = crate::names::is_far(&data);
            Some((if is_far { State::Far } else { State::Here }, modified))
        }
        Err(_) if is_away(path) => Some((State::Away, None)),
        Err(_) => None,
    }
}

/// The same file again, such as one that was opened before. `None` if it is gone.
pub fn look(path: &Path) -> Option<File> {
    let (state, modified) = state(path)?;
    let name = path.file_name()?.to_str()?;
    let kind = if path.is_dir() { Kind::Folder } else { Kind::of_file(name) };
    let modified = modified.unwrap_or(0);
    Some(File { path: path.to_owned(), kind, fit: Fit::Exact, modified, state })
}

/// Makes the system ask the user about each of these folders, one after another. It waits for the
/// answers, and tells which folders stay closed.
pub fn knock(folders: &[PathBuf]) -> Vec<PathBuf> {
    let is_closed = |folder: &&PathBuf| {
        let error = fs::read_dir(folder).err();
        error.is_some_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
    };
    folders.iter().filter(is_closed).cloned().collect()
}

/// Whether asking about this file can take seconds, because it is on another disk than the user,
/// and a server may not answer.
pub fn can_wait(path: &Path, home: &Path) -> bool {
    disk(path).is_some_and(|other| disk(home) != Some(other))
}

/// Whether the disk of a path is not connected.
pub fn is_away(path: &Path) -> bool {
    disk(path).is_some_and(|disk| !disk.exists())
}

/// The disk of a path. `None` for the one of the system, which is always there.
pub fn disk(path: &Path) -> Option<&Path> {
    let parts = if cfg!(windows) {
        1
    } else if path.starts_with("/Volumes") {
        3
    } else {
        return None;
    };
    let above = path.ancestors().count().checked_sub(parts)?;
    path.ancestors().nth(above)
}

#[cfg(target_os = "macos")]
use crate::macos::index;
#[cfg(windows)]
use crate::windows::index;
#[cfg(any(target_os = "macos", windows))]
fn with_name(wanted: &Wanted, home: &Path) -> Vec<PathBuf> {
    index::with_name(wanted, home, 4 * MOST)
}
#[cfg(any(target_os = "macos", windows))]
fn with_text(wanted: &Wanted, home: &Path) -> Vec<PathBuf> {
    index::with_text(wanted, home, 4 * MOST)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn with_name(_wanted: &Wanted, _home: &Path) -> Vec<PathBuf> {
    Vec::new()
}
#[cfg(not(any(target_os = "macos", windows)))]
fn with_text(_wanted: &Wanted, _home: &Path) -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{base::tests::Folder, seen::Sight};

    #[test]
    fn names_come_while_the_folders_are_read() {
        let folder = Folder::new("finder");
        for index in 0..30 {
            folder.write(&format!("d/{index}/Report {index}.txt"), "");
        }
        let (sender, news) = mpsc::channel();
        let rules = Rules {
            base: Some(folder.0.join("base")),
            folders: vec![folder.0.join("d")],
            without: Vec::new(),
            home: None,
            sees: false,
        };
        let finder = Finder::start(rules, None, move |news| sender.send(news).is_ok());
        let ask = |text: &str| {
            finder.ask(&Ask { wanted: Wanted::new(text).unwrap(), filter: Filter::All, lines: 3 });
        };
        ask("rep");
        ask("report 7");
        let next = || news.recv_timeout(Duration::from_secs(20)).unwrap();
        loop {
            let News::Names(text, _, files, counts) = next() else { panic!("only names") };
            // The number is inside 17 and 27 too.
            if text == "report 7" && counts.files == 3 {
                assert!(files[0].path.ends_with("7/Report 7.txt"));
                assert_eq!((files[0].kind, files[0].state), (Kind::Document, State::Here));
                assert!(files[0].modified > 1_700_000_000);
                break;
            }
        }
        // The folder is not read again before the next start, but a file that is gone is not shown.
        fs::remove_file(folder.0.join("d/8/Report 8.txt")).unwrap();
        ask("report 8");
        loop {
            let News::Names(text, _, files, counts) = next() else { panic!("only names") };
            if text == "report 8" {
                assert_eq!((files.len(), counts.files), (2, 2), "18 and 28");
                break;
            }
        }
        drop(finder);
        assert!(news.recv_timeout(Duration::from_secs(20)).is_err(), "the thread has ended");
    }

    #[test]
    fn what_was_seen_is_told_until_it_is_wrong() {
        let folder = Folder::new("finder-seen");
        let base = folder.0.join("base");
        let files =
            ["own/a.jpg", "own/gone.jpg", "own/hidden/b.jpg", "own/film.mov", "other/c.jpg"];
        let files = files.map(|name| folder.write(name, name));
        let kind = |path: &PathBuf| Kind::of_file(path.file_name().unwrap().to_str().unwrap());
        let mut seen = Seen::open(&base).unwrap();
        let all = files.iter().map(|path| (path.clone(), kind(path)));
        let (tasks, _) = seen.plan(all, false, true).unwrap();
        assert_eq!(tasks.len(), files.len());
        for task in &tasks {
            let span = Span { from: if task.kind == Kind::Video { 34 } else { 0 }, to: 41 };
            let things = vec![("pineapple".to_owned(), span, 80)];
            let sight = Sight { things, length: 60, reached: 60, ..Sight::default() };
            seen.begin(task).unwrap();
            seen.finish(task, Some(&sight)).unwrap();
        }
        fs::remove_file(&files[1]).unwrap();

        let (sender, news) = mpsc::channel();
        let rules = Rules {
            base: Some(base.clone()),
            folders: vec![folder.0.join("own")],
            without: vec![folder.0.join("own/hidden")],
            home: None,
            sees: true,
        };
        let finder = Finder::start(rules, None, move |news| sender.send(news).is_ok());
        let shown = |text: &str| {
            let wanted = Wanted::new(text).unwrap();
            finder.ask(&Ask { wanted, filter: Filter::All, lines: 3 });
            loop {
                let next = news.recv_timeout(Duration::from_secs(20)).unwrap();
                if let News::Shown(told, shown, counts, more) = next
                    && told == text
                    && !more
                {
                    return (shown, counts);
                }
            }
        };
        assert!(shown("а").0.is_empty(), "one letter is too little");
        let (found, counts) = shown("ананас");
        assert_eq!((found.len(), counts.pictures, counts.videos), (2, 1, 1));
        let film = found.iter().find(|shown| shown.file.kind == Kind::Video).unwrap();
        assert_eq!((film.spans[0].from, film.length), (34, 60));

        is_wrong(&base, &files[0], &Wanted::new("ананас").unwrap()).unwrap();
        let (found, counts) = shown("ананасы");
        assert_eq!((found.len(), counts.pictures, counts.videos), (1, 0, 1));
        assert_eq!(found[0].file.path, files[3]);
    }

    #[test]
    fn a_phrase_is_read_when_nobody_types() {
        let folder = Folder::new("finder-phrase");
        let base = folder.0.join("base");
        let files = ["own/red.jpg", "own/reddish.jpg", "own/film.mov"];
        let files = files.map(|name| folder.write(name, name));
        let kind = |path: &PathBuf| Kind::of_file(path.file_name().unwrap().to_str().unwrap());
        let mut seen = Seen::open(&base).unwrap();
        let all = files.iter().map(|path| (path.clone(), kind(path)));
        let (tasks, _) = seen.plan(all, true, true).unwrap();
        for task in &tasks {
            let (alike, from): (f32, _) = match task.path.file_stem().unwrap().to_str().unwrap() {
                "red" => (0.14, 0),
                "reddish" => (0.09, 0),
                _ => (0.12, 34),
            };
            let numbers = Numbers::new(&[alike, (1.0 - alike * alike).sqrt()]).unwrap();
            let views = Some(vec![(numbers, Span { from, to: from })]);
            let sight = Sight { views, length: 60, reached: 60, ..Sight::default() };
            seen.begin(task).unwrap();
            seen.finish(task, Some(&sight)).unwrap();
        }

        let (sender, news) = mpsc::channel();
        let rules = Rules {
            base: Some(base),
            folders: vec![folder.0.join("own")],
            sees: true,
            ..Rules::default()
        };
        let (asks, asked) = mpsc::channel();
        let read: Read = Box::new(move |phrase| {
            asks.send(phrase.to_owned()).unwrap();
            (phrase != "broken").then(|| Numbers::new(&[1.0, 0.0]).unwrap())
        });
        let finder = Finder::start(rules, Some(read), move |news| sender.send(news).is_ok());
        let ask = |text: &str| {
            finder.ask(&Ask { wanted: Wanted::new(text).unwrap(), filter: Filter::All, lines: 3 });
        };
        let hear = |text: &str| loop {
            let next = news.recv_timeout(Duration::from_secs(20)).unwrap();
            if let News::Shown(told, shown, counts, more) = next
                && told == text
            {
                return (shown, counts, more);
            }
        };
        ask("a red");
        ask("a red coat");
        assert_eq!(hear("a red coat"), (Vec::new(), Counts::default(), true));
        let (shown, counts, more) = hear("a red coat");
        assert_eq!((shown.len(), counts.pictures, counts.videos, more), (3, 1, 1, false));
        assert!(shown[2].is_similar && shown[2].file.path == files[1]);
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), ["a red coat"]);

        // Nothing waits for a model that is broken.
        ask("broken");
        assert!(hear("broken").2 && !hear("broken").2);
        ask("a red coat");
        assert_eq!(hear("a red coat"), (Vec::new(), Counts::default(), false));
    }

    #[test]
    fn a_disk_can_be_away() {
        assert_eq!(state(Path::new("/this/was/never/here")), None);
        if cfg!(target_os = "macos") {
            let path = Path::new("/Volumes/No such disk/letter.txt");
            assert_eq!(state(path), Some((State::Away, None)));
        }
        if cfg!(windows) {
            assert_eq!(disk(Path::new(r"D:\Photos\2026\beach.jpg")), Some(Path::new(r"D:\")));
            assert_eq!(disk(Path::new(r"D:\letter.txt")), Some(Path::new(r"D:\")));
            let shared = Path::new(r"\\server\music\song.mp3");
            assert_eq!(disk(shared), Some(Path::new(r"\\server\music\")));
            let home = Path::new(r"C:\Users\somebody");
            assert!(can_wait(shared, home) && can_wait(Path::new(r"D:\letter.txt"), home));
            assert!(!can_wait(Path::new(r"C:\letter.txt"), home));
        }
    }

    #[test]
    fn the_data_of_programs_is_not_shown() {
        let folder = Folder::new("shown");
        let paths = ["Library/x.txt", "Documents/x.txt", ".cache/x.txt", "Documents/x.pem"];
        let paths = paths.map(|name| folder.write(name, "")).to_vec();
        let found = files(paths, &folder.0, &Wanted::new("x").unwrap());
        let found: Vec<_> = found.iter().map(|file| file.path.clone()).collect();
        assert_eq!(found, [folder.0.join("Documents/x.txt")]);
    }
}
