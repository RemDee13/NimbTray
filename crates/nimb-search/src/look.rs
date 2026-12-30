//! Looks at the pictures and videos of the user, one after another, and writes down what is there.
//!
//! It belongs to a process of its own: the system needs much memory for it and gives it back only
//! at the end, and a broken file can end a process.

use std::{
    collections::HashMap,
    io, mem,
    path::{Path, PathBuf},
};

use nimb_core::search::{
    alike::{Numbers, Pixels},
    files::Kind,
    looking::{is_same, without_secrets},
};

use crate::{
    names::Names,
    seen::{Part, Progress, Seen, Sight, Span, Task},
};

/// Less sure than this is nothing.
const LEAST: f32 = 0.25;
/// Things that are hardly ever what somebody looks for, because they are nearly everywhere.
const MOST_THINGS: usize = 24;
/// Of the text of one picture, in letters.
const MOST_TEXT: usize = 20_000;
/// The model takes so many at once. That is faster than one after another, and more would only need
/// more memory.
const TOGETHER: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    pub base: PathBuf,
    /// Where the search looks for files.
    pub folders: Vec<PathBuf>,
    pub without: Vec<PathBuf>,
    /// Only below these. `None` for no pictures or videos at all.
    pub pictures: Option<Vec<PathBuf>>,
    pub videos: Option<Vec<PathBuf>>,
    /// Seconds between two pictures of a video.
    pub step: u32,
    /// Bytes of the base.
    pub limit: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Done,
    /// The base has as much as it may have.
    Full,
    /// Somebody has ended it, and there is more.
    Stopped,
}

/// What a system sees on one picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// How sure it is goes from 0 to 1.
    pub things: Vec<(String, f32)>,
    pub lines: Vec<String>,
    /// For the model: the whole picture, and then parts of it that would be too small in it.
    pub pixels: Vec<Pixels>,
}

/// Turns pictures into numbers. `None` if it does not work.
pub type Describe<'a> = &'a dyn Fn(&[Pixels]) -> Option<Vec<Numbers>>;

/// One picture of a video.
pub trait Frame {
    /// See [`is_same`].
    fn signature(&self) -> Vec<u8>;
    /// Only what this part of the work needs.
    fn view(&self, part: Part) -> View;
}

/// What the system can do.
pub trait Eyes {
    /// `None` if the file cannot be read.
    fn picture(&self, path: &Path, part: Part) -> Option<View>;
    /// Opens a video.
    fn video(&self, path: &Path) -> Option<Box<dyn Video>>;
}

/// Whether this system can say what is on a picture, and whether it can read the text there.
pub const SEES_THINGS: bool = cfg!(target_os = "macos");
pub const SEES_TEXT: bool = cfg!(any(target_os = "macos", windows));
/// Whether it finds something in a video without the model.
pub const SEES_VIDEOS: bool = cfg!(target_os = "macos");

/// `languages` are the codes of those that the user reads. Windows knows them by itself. `None` if
/// this system cannot do it.
pub fn eyes(languages: Vec<String>) -> Option<Box<dyn Eyes>> {
    #[cfg(target_os = "macos")]
    return Some(Box::new(crate::macos::eyes::Mac::new(languages)));
    #[cfg(windows)]
    {
        let _ = languages;
        Some(Box::new(crate::windows::eyes::Windows::new()))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = languages;
        None
    }
}

/// Whether the system has a language to read with. Only Windows can be without one.
pub fn can_read() -> bool {
    #[cfg(windows)]
    return crate::windows::eyes::Windows::new().can_read();
    #[cfg(not(windows))]
    return SEES_TEXT;
}

pub trait Video {
    /// In seconds.
    fn length(&self) -> u32;
    fn frame(&self, second: u32) -> Option<Box<dyn Frame>>;
}

/// Looks at everything that nobody has looked at yet, and describes it if there is a model.
/// `goes_on` runs between two pictures, and `tell` hears after each file how far it has come and
/// how large the base is.
pub fn look(
    rules: &Rules,
    eyes: &dyn Eyes,
    mut describe: Option<Describe>,
    goes_on: &dyn Fn() -> bool,
    tell: &mut dyn FnMut(Progress, u64),
) -> io::Result<End> {
    let mut names = Names::open(&rules.base)?.without(rules.without.clone());
    let whole = names.refresh(&rules.folders, &mut |_, _| goes_on());
    if !whole {
        return Ok(End::Stopped);
    }
    let mut seen = Seen::open(&rules.base)?;
    let plan = seen.plan(wanted(rules, &names), describe.is_some(), true);
    let (tasks, mut progress) = plan.map_err(io::Error::other)?;
    // Much memory for many files, and nobody needs it any more.
    drop(names);
    for (index, task) in tasks.iter().enumerate() {
        if !goes_on() {
            return Ok(End::Stopped);
        }
        let size = seen.size().map_err(io::Error::other)?;
        tell(progress, size);
        if size >= rules.limit {
            return Ok(End::Full);
        }
        let mut task = task.clone();
        if describe.is_none() {
            // The model does not work any more, and another time it can.
            match task.part {
                Part::Numbers => continue,
                Part::Words | Part::Both => task.part = Part::Words,
            }
        }
        seen.begin(&task).map_err(io::Error::other)?;
        let own = describe.filter(|_| task.part.has_numbers());
        let sight = match task.kind {
            Kind::Video => eyes.video(&task.path).map(|video| {
                let begun = Film::new(rules.step.max(1), task.part, own);
                begun.watch(&*video, &task, goes_on)
            }),
            _ => eyes.picture(&task.path, task.part).map(|view| still(view, own)),
        };
        if own.is_some() && sight.as_ref().is_some_and(|sight| sight.views.is_none()) {
            nimb_core::log_error!("the model does not work, so nothing more is described");
            describe = None;
        }
        let is_stopped = sight.as_ref().is_some_and(|sight| sight.reached < sight.length);
        seen.finish(&task, sight.as_ref()).map_err(io::Error::other)?;
        if is_stopped {
            return Ok(End::Stopped);
        }
        // The other half of the same file comes next.
        if tasks.get(index + 1).is_some_and(|next| next.path == task.path) {
            continue;
        }
        match task.kind {
            Kind::Video => progress.seen_videos += 1,
            _ => progress.seen_pictures += 1,
        }
    }
    tell(progress, seen.size().map_err(io::Error::other)?);
    Ok(End::Done)
}

/// How far it has come, without looking at any picture. `describes` if there is a model.
pub fn progress(rules: &Rules, describes: bool) -> io::Result<(Progress, u64)> {
    let mut names = Names::open(&rules.base)?.without(rules.without.clone());
    names.refresh(&rules.folders, &mut |_, _| true);
    let mut seen = Seen::open(&rules.base)?;
    let plan = seen.plan(wanted(rules, &names), describes, false);
    let (_, progress) = plan.map_err(io::Error::other)?;
    Ok((progress, seen.size().map_err(io::Error::other)?))
}

fn wanted<'a>(rules: &'a Rules, names: &'a Names) -> impl Iterator<Item = (PathBuf, Kind)> + 'a {
    let of = move |kind, places: &'a Option<Vec<PathBuf>>| {
        let files = places.iter().flat_map(move |_| names.all(kind));
        let below = move |path: &PathBuf| {
            places.iter().flatten().any(|place| path.starts_with(place))
                && !rules.without.iter().any(|without| path.starts_with(without))
        };
        files.filter(below).map(move |path| (path, kind))
    };
    of(Kind::Picture, &rules.pictures).chain(of(Kind::Video, &rules.videos))
}

fn still(mut view: View, describe: Option<Describe>) -> Sight {
    let now = Span { from: 0, to: 0 };
    let pixels = mem::take(&mut view.pixels);
    let views = describe.and_then(|describe| {
        let numbers = if pixels.is_empty() { Vec::new() } else { describe(&pixels)? };
        Some(numbers.into_iter().map(|numbers| (numbers, now)).collect())
    });
    let (things, text) = tidy(view);
    let things = things.into_iter().map(|(name, sure)| (name, now, sure)).collect();
    let texts = if text.is_empty() { Vec::new() } else { vec![(text, now)] };
    Sight { things, texts, views, length: 0, reached: 0 }
}

/// The surest things of a hundred, and the text without secrets.
fn tidy(view: View) -> (Vec<(String, u8)>, String) {
    let mut things: Vec<_> = view.things.into_iter().filter(|(_, sure)| *sure >= LEAST).collect();
    things.sort_by(|one, other| other.1.total_cmp(&one.1));
    things.truncate(MOST_THINGS);
    let things = things.into_iter().map(|(name, sure)| (name, (sure * 100.0) as u8)).collect();
    let mut text = without_secrets(view.lines.iter().map(String::as_str));
    if let Some((end, _)) = text.char_indices().nth(MOST_TEXT) {
        text.truncate(end);
    }
    (things, text)
}

/// Puts together what follows each other in a video.
struct Film<'a> {
    step: u32,
    part: Part,
    sight: Sight,
    /// What is still there: where it stands in the sight.
    things: HashMap<String, usize>,
    text: Option<usize>,
    signature: Vec<u8>,
    /// `None` without a model, and also after it has failed.
    describe: Option<Describe<'a>>,
    /// Pictures that wait for the others, so that the model gets several at once.
    waiting: Vec<(Span, Vec<Pixels>)>,
    /// What the model has said about the last picture: where it stands in the sight.
    described: Vec<usize>,
}

impl<'a> Film<'a> {
    fn new(step: u32, part: Part, describe: Option<Describe<'a>>) -> Self {
        let sight = Sight { views: describe.map(|_| Vec::new()), ..Sight::default() };
        Self {
            step,
            part,
            sight,
            things: HashMap::new(),
            text: None,
            signature: Vec::new(),
            describe,
            waiting: Vec::new(),
            described: Vec::new(),
        }
    }

    fn watch(mut self, video: &dyn Video, task: &Task, goes_on: &dyn Fn() -> bool) -> Sight {
        self.sight.length = video.length();
        let mut second = task.from;
        while second < self.sight.length {
            // The first one always counts, so every try brings it further.
            if second > task.from && !goes_on() {
                self.sight.reached = second;
                self.describe_waiting();
                return self.sight;
            }
            if let Some(frame) = video.frame(second) {
                self.add(second, &*frame);
            }
            if self.part == Part::Numbers && self.describe.is_none() {
                // Nobody would hear what is in the rest.
                break;
            }
            second += self.step;
        }
        self.sight.reached = self.sight.length;
        self.describe_waiting();
        self.sight
    }

    fn add(&mut self, second: u32, frame: &dyn Frame) {
        let end = (second + self.step).min(self.sight.length);
        let signature = frame.signature();
        if is_same(&self.signature, &signature) {
            // The picture that it is compared with stays, so a slow change is seen too.
            self.things.values().for_each(|place| self.sight.things[*place].1.to = end);
            self.text.iter().for_each(|place| self.sight.texts[*place].1.to = end);
            if let Some((span, _)) = self.waiting.last_mut() {
                span.to = end;
            } else if let Some(views) = &mut self.sight.views {
                self.described.iter().for_each(|place| views[*place].1.to = end);
            }
            return;
        }
        self.signature = signature;
        let mut view = frame.view(self.part);
        if self.describe.is_some() {
            self.waiting.push((Span { from: second, to: end }, mem::take(&mut view.pixels)));
            if self.waiting.iter().map(|(_, pixels)| pixels.len()).sum::<usize>() >= TOGETHER {
                self.describe_waiting();
            }
        }
        let (things, text) = tidy(view);
        let mut there = HashMap::new();
        for (name, sure) in things {
            let place = self.things.remove(&name).unwrap_or_else(|| {
                let span = Span { from: second, to: end };
                self.sight.things.push((name.clone(), span, sure));
                self.sight.things.len() - 1
            });
            let known = &mut self.sight.things[place];
            known.1.to = end;
            known.2 = known.2.max(sure);
            there.insert(name, place);
        }
        self.things = there;
        let goes_on = self.text.filter(|place| self.sight.texts[*place].0 == text);
        self.text = goes_on.or_else(|| {
            (!text.is_empty()).then(|| {
                self.sight.texts.push((text, Span { from: second, to: end }));
                self.sight.texts.len() - 1
            })
        });
        if let Some(place) = self.text {
            self.sight.texts[place].1.to = end;
        }
    }

    fn describe_waiting(&mut self) {
        let Some((describe, views)) = self.describe.zip(self.sight.views.as_mut()) else { return };
        let (mut spans, mut pixels) = (Vec::new(), Vec::new());
        for (span, own) in self.waiting.drain(..) {
            spans.push((span, own.len()));
            pixels.extend(own);
        }
        if pixels.is_empty() {
            return;
        }
        let Some(mut numbers) = describe(&pixels).map(Vec::into_iter) else {
            // Half of a video would look like all of it.
            (self.describe, self.sight.views) = (None, None);
            return;
        };
        for (span, count) in spans {
            let mut there = Vec::new();
            for numbers in numbers.by_ref().take(count) {
                // Most pictures are nearly the same as the one before, and one of them is enough.
                let goes_on = |place: &usize| {
                    let (known, before) = &views[*place];
                    before.to >= span.from && known.is_same(&numbers)
                };
                match self.described.iter().copied().find(goes_on) {
                    Some(place) => {
                        views[place].1.to = span.to;
                        there.push(place);
                    }
                    None => {
                        there.push(views.len());
                        views.push((numbers, span));
                    }
                }
            }
            self.described = there;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{cell::Cell, fs};

    use nimb_core::search::{fit::Wanted, looking::SIDE, things::Things};

    use super::*;
    use crate::base::tests::Folder;

    /// Sees what the file says: one line for each second of a video.
    struct Reader;

    struct Lines(Vec<String>);

    struct Line(String);

    fn view(line: &str) -> View {
        let (things, text) = line.split_once(':').unwrap_or((line, ""));
        let things = things.split(' ').filter(|name| !name.is_empty());
        View {
            things: things.map(|name| (name.to_owned(), 0.8)).collect(),
            lines: vec![text.to_owned()],
            pixels: vec![Pixels(line.as_bytes().to_vec())],
        }
    }

    /// A model that knows two colours.
    fn colours(text: &str) -> Numbers {
        let has = |colour: &str| if text.contains(colour) { 1.0 } else { 0.0 };
        Numbers::new(&[has("red"), has("blue"), 0.01]).unwrap()
    }

    fn model(pictures: &[Pixels]) -> Option<Vec<Numbers>> {
        assert!(!pictures.is_empty() && pictures.len() < TOGETHER + 2);
        let of = |pixels: &Pixels| colours(str::from_utf8(&pixels.0).unwrap());
        Some(pictures.iter().map(of).collect())
    }

    impl Eyes for Reader {
        fn picture(&self, path: &Path, _: Part) -> Option<View> {
            let text = fs::read_to_string(path).unwrap();
            (text != "broken").then(|| view(&text))
        }

        fn video(&self, path: &Path) -> Option<Box<dyn Video>> {
            let text = fs::read_to_string(path).unwrap();
            Some(Box::new(Lines(text.lines().map(str::to_owned).collect())))
        }
    }

    impl Video for Lines {
        fn length(&self) -> u32 {
            self.0.len() as u32
        }

        fn frame(&self, second: u32) -> Option<Box<dyn Frame>> {
            Some(Box::new(Line(self.0[second as usize].clone())))
        }
    }

    impl Frame for Line {
        fn signature(&self) -> Vec<u8> {
            let light = self.0.bytes().fold(7_u8, |sum, byte| sum.wrapping_mul(31) ^ byte);
            vec![light; SIDE * SIDE]
        }

        fn view(&self, _: Part) -> View {
            view(&self.0)
        }
    }

    fn rules(folder: &Folder) -> Rules {
        let files = folder.0.join("files");
        Rules {
            base: folder.0.join("base"),
            folders: vec![files.clone()],
            without: Vec::new(),
            pictures: Some(vec![files.clone()]),
            videos: Some(vec![files]),
            step: 1,
            limit: 100_000_000,
        }
    }

    fn found(rules: &Rules, text: &str) -> Vec<(String, Vec<Span>)> {
        described(rules, text, None)
    }

    fn described(rules: &Rules, text: &str, phrase: Option<&Numbers>) -> Vec<(String, Vec<Span>)> {
        let seen = Seen::open(&rules.base).unwrap();
        let found = seen.find(&Things::default(), &Wanted::new(text).unwrap(), phrase).unwrap();
        let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_owned();
        found.into_iter().map(|found| (name(&found.path), found.spans)).collect()
    }

    #[test]
    fn everything_is_seen_once() {
        let folder = Folder::new("look");
        folder.write("files/a.jpg", "pineapple:Hello world");
        folder.write("files/broken.png", "broken");
        folder.write("files/below/b.jpg", "cat:4111 1111 1111 1111");
        folder.write("files/film.mov", "\ntable\npineapple table\npineapple table\ncat\npineapple");
        folder.write("files/notes.txt", "pineapple");
        let rules = rules(&folder);
        assert_eq!(look(&rules, &Reader, None, &|| true, &mut |_, _| {}).unwrap(), End::Done);
        let picture = vec![Span { from: 0, to: 0 }];
        let film = vec![Span { from: 2, to: 4 }, Span { from: 5, to: 6 }];
        let mut pineapples = found(&rules, "pineapple");
        pineapples.sort();
        assert_eq!(pineapples, [("a.jpg".into(), picture), ("film.mov".into(), film)]);
        assert_eq!(found(&rules, "hello")[0].0, "a.jpg");
        assert!(found(&rules, "4111").is_empty(), "a card is not written down");
        let (progress, size) = progress(&rules, false).unwrap();
        assert!(progress.is_done() && size > 0, "{progress:?}");
        assert_eq!((progress.pictures, progress.videos), (3, 1));
    }

    #[test]
    fn it_ends_at_once_and_goes_on_later() {
        let folder = Folder::new("later");
        folder.write("files/a.jpg", "dog");
        folder.write("files/film.mov", "cat\ncat dog\ndog\npineapple\npineapple\nsofa");
        let rules = rules(&folder);
        let left = Cell::new(6);
        let goes_on = || {
            left.set(left.get() - 1);
            left.get() > 0
        };
        assert_eq!(look(&rules, &Reader, None, &goes_on, &mut |_, _| {}).unwrap(), End::Stopped);
        assert!(found(&rules, "sofa").is_empty());
        let mut rounds = 0;
        while look(&rules, &Reader, None, &goes_on, &mut |_, _| {}).unwrap() == End::Stopped {
            rounds += 1;
            assert!(rounds < 50, "it never comes to the end");
            left.set(5);
        }
        assert_eq!(found(&rules, "sofa")[0].1, [Span { from: 5, to: 6 }]);
        assert!(!found(&rules, "pineapple").is_empty());
    }

    #[test]
    fn a_full_base_takes_nothing_more() {
        let folder = Folder::new("full");
        folder.write("files/a.jpg", "dog");
        let rules = Rules { limit: 1, ..rules(&folder) };
        assert_eq!(look(&rules, &Reader, None, &|| true, &mut |_, _| {}).unwrap(), End::Full);
        assert!(!progress(&rules, false).unwrap().0.is_done());
    }

    #[test]
    fn only_the_chosen_folders_are_seen() {
        let folder = Folder::new("some");
        folder.write("files/a.jpg", "dog");
        folder.write("files/work/b.jpg", "dog");
        folder.write("files/film.mov", "dog");
        let work = folder.0.join("files/work");
        let only = Rules { pictures: Some(vec![work.clone()]), videos: None, ..rules(&folder) };
        look(&only, &Reader, None, &|| true, &mut |_, _| {}).unwrap();
        assert_eq!(found(&only, "dog").len(), 1);
        let others = Rules { without: vec![work], ..rules(&folder) };
        look(&others, &Reader, None, &|| true, &mut |_, _| {}).unwrap();
        let mut names: Vec<_> = found(&others, "dog").into_iter().map(|(name, _)| name).collect();
        names.sort();
        assert_eq!(names, ["a.jpg", "film.mov"], "the hidden folder is forgotten");
    }

    fn red(rules: &Rules) -> Vec<(String, Vec<Span>)> {
        let mut found = described(rules, "zzz", Some(&colours("red")));
        found.sort();
        found
    }

    #[test]
    fn the_model_sees_what_was_seen_before_it_came() {
        let folder = Folder::new("model");
        folder.write("files/a.jpg", "dog:red coat");
        folder.write("files/film.mov", "blue\nred sea\nred sea\nred sky\nblue\nblue sea\nred");
        let rules = rules(&folder);
        look(&rules, &Reader, None, &|| true, &mut |_, _| {}).unwrap();
        assert!(progress(&rules, false).unwrap().0.is_done() && red(&rules).is_empty());
        assert_eq!(progress(&rules, true).unwrap().0.seen_pictures, 0);

        // It comes, and looks at everything once more. What was known stays.
        let left = Cell::new(4);
        let goes_on = || {
            left.set(left.get() - 1);
            left.get() > 0
        };
        let mut rounds = 0;
        while look(&rules, &Reader, Some(&model), &goes_on, &mut |_, _| {}).unwrap() != End::Done {
            assert!(!found(&rules, "dog").is_empty());
            rounds += 1;
            assert!(rounds < 50, "it never comes to the end");
            left.set(4);
        }
        assert!(rounds > 0 && progress(&rules, true).unwrap().0.is_done());
        let picture = vec![Span { from: 0, to: 0 }];
        let film = vec![Span { from: 1, to: 4 }, Span { from: 6, to: 7 }];
        assert_eq!(red(&rules), [("a.jpg".into(), picture), ("film.mov".into(), film)]);
        assert_eq!(found(&rules, "sky")[0].1, [Span { from: 3, to: 4 }]);

        // Without it only the numbers go.
        Seen::open(&rules.base).unwrap().forget_numbers().unwrap();
        assert!(red(&rules).is_empty() && !found(&rules, "dog").is_empty());
        assert!(progress(&rules, false).unwrap().0.is_done());
    }

    #[test]
    fn a_new_file_is_looked_at_only_once() {
        let folder = Folder::new("both");
        folder.write("files/a.jpg", "red:hello");
        folder.write("files/film.mov", "red\nblue");
        let rules = rules(&folder);
        let count = Cell::new(0);
        let counted = |pictures: &[Pixels]| {
            count.set(count.get() + pictures.len());
            model(pictures)
        };
        for _ in 0..2 {
            look(&rules, &Reader, Some(&counted), &|| true, &mut |_, _| {}).unwrap();
            assert_eq!((count.get(), red(&rules).len()), (3, 2));
        }
        // Another picture with the same name.
        folder.write("files/a.jpg", "blue car");
        look(&rules, &Reader, None, &|| true, &mut |_, _| {}).unwrap();
        assert_eq!(red(&rules).len(), 1, "what the old one showed is gone");
        assert_eq!(progress(&rules, true).unwrap().0.seen_pictures, 0);
    }

    #[test]
    fn a_broken_model_is_tried_another_time() {
        let folder = Folder::new("no-model");
        folder.write("files/a.jpg", "dog");
        folder.write("files/film.mov", "red cat\nsofa\nred");
        let rules = rules(&folder);
        let count = Cell::new(0);
        let broken = |_: &[Pixels]| {
            count.set(count.get() + 1);
            None
        };
        let end = look(&rules, &Reader, Some(&broken), &|| true, &mut |_, _| {}).unwrap();
        assert_eq!((end, count.get()), (End::Done, 1), "once is enough");
        assert_eq!(found(&rules, "sofa").len(), 1);
        assert_eq!(progress(&rules, true).unwrap().0.seen_videos, 0);
        look(&rules, &Reader, Some(&model), &|| true, &mut |_, _| {}).unwrap();
        assert_eq!(red(&rules).len(), 1);
        assert!(progress(&rules, true).unwrap().0.is_done());
    }
}
