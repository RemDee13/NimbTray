//! Counted tokens, and how far every log has been read.
//!
//! The file on disk holds numbers, names of models and names of project folders. Paths and
//! requests are there only as hashes.

use std::{
    collections::HashMap,
    fs,
    hash::{BuildHasherDefault, Hasher},
    io::{self, Write},
    path::Path,
};

use super::{
    Tokens,
    logs::{Answer, Event},
    prices::{self, Rate, plain_model},
};
use crate::{Service, short_name};

const FILE: &str = "ai-usage.bin";
const TEMPORARY: &str = "ai-usage.bin.tmp";
const MAGIC: &[u8; 8] = b"NIMBUSE1";
pub const DAY: u32 = 24 * 60 * 60;
/// Time zones differ by half hours, so this is enough to cut days at midnight.
pub const SLOT: u32 = 30 * 60;
/// Thirteen weeks are shown, and the current one is not over.
pub const KEEP: u32 = 98 * DAY;
/// A pause of this length means that the next answer is new work.
const PAUSE: u32 = 30 * 60;
const NONE: u16 = u16::MAX;

/// For keys that are hashes already.
#[derive(Default)]
pub struct Same(u64);

impl Hasher for Same {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(*byte);
        }
    }
    fn write_u64(&mut self, number: u64) {
        self.0 = number;
    }
}

type ByHash<T> = HashMap<u64, T, BuildHasherDefault<Same>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub slot: u32,
    pub service: Service,
    pub rate: Rate,
    pub model: u16,
    pub project: u16,
}

/// A request that is counted already.
#[derive(Clone, Copy)]
struct Seen {
    output: u32,
    day: u16,
}

/// How far a log has been read, and the work that it describes last.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub read: u64,
    pub project: u16,
    pub model: u16,
    /// The log names every request, so its running totals are not needed.
    exact: bool,
    pub run: Run,
}

/// Answers from one question of the user to the end of the work on it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Run {
    pub service: Option<Service>,
    pub started: u32,
    pub last: u32,
    pub output: u64,
    pub dollars: f64,
    pub over: bool,
}

impl Default for Mark {
    fn default() -> Self {
        Self { read: 0, project: NONE, model: NONE, exact: false, run: Run::default() }
    }
}

#[derive(Default)]
pub struct Store {
    models: Vec<String>,
    projects: Vec<String>,
    pub buckets: HashMap<Key, Tokens>,
    seen: ByHash<Seen>,
    pub marks: ByHash<Mark>,
    pub changed: bool,
}

impl Store {
    pub fn model(&self, index: u16) -> &str {
        self.models.get(usize::from(index)).map_or("", String::as_str)
    }

    pub fn project(&self, index: u16) -> &str {
        self.projects.get(usize::from(index)).map_or("", String::as_str)
    }

    /// Counts what a log says. Moments before `oldest` are of no interest.
    pub fn take(&mut self, service: Service, mark: &mut Mark, event: Event<'_>, oldest: u32) {
        match event {
            Event::Setting { model, folder } => {
                if let Some(model) = model {
                    mark.model = self.model_index(&model);
                }
                self.belongs(mark, folder.as_deref());
            }
            Event::Turn { at, over } => {
                if over {
                    mark.run.over = true;
                } else {
                    mark.run =
                        Run { service: Some(service), started: at, last: at, ..Run::default() };
                }
            }
            Event::Answer(answer) => {
                mark.exact = true;
                self.count(service, mark, answer, oldest);
            }
            Event::Count(answer) => {
                if !mark.exact {
                    self.count(service, mark, answer, oldest);
                }
            }
        }
    }

    fn count(&mut self, service: Service, mark: &mut Mark, answer: Answer<'_>, oldest: u32) {
        let Answer { id, at, model, rate, mut tokens, folder, over } = answer;
        self.belongs(mark, folder.as_deref());
        if at < oldest {
            return;
        }
        if tokens == Tokens::default() {
            // The program itself has written this, for example that a limit is used up. There is
            // no model behind it, but the question is over.
            mark.run.over |= over;
            return;
        }
        if let Some(model) = model {
            mark.model = self.model_index(&model);
        }
        let output = tokens.output.try_into().unwrap_or(u32::MAX);
        let day = (at / DAY).try_into().unwrap_or(u16::MAX);
        let again = match self.seen.get_mut(&id) {
            // An answer is written down in parts, and the number grows until the last one.
            Some(seen) => {
                let grown = output.saturating_sub(seen.output);
                seen.output += grown;
                tokens = Tokens { output: grown.into(), ..Tokens::default() };
                true
            }
            None => {
                self.seen.insert(id, Seen { output, day });
                false
            }
        };
        let run = &mut mark.run;
        if !again && (run.over || run.last == 0 || at > run.last.saturating_add(PAUSE)) {
            *run = Run { started: at, ..Run::default() };
        }
        run.service = Some(service);
        run.last = run.last.max(at);
        run.over |= over;
        run.output += tokens.output;
        let key = Key { slot: at / SLOT, service, rate, model: mark.model, project: mark.project };
        run.dollars +=
            prices::dollars(service, self.model(mark.model), rate, &tokens).unwrap_or(0.0);
        if tokens != Tokens::default() {
            *self.buckets.entry(key).or_default() += tokens;
            self.changed = true;
        }
    }

    /// A log belongs to the folder where it began, wherever the work went from there.
    fn belongs(&mut self, mark: &mut Mark, folder: Option<&str>) {
        if mark.project == NONE
            && let Some(name) = folder.and_then(project_name)
        {
            mark.project = index(&mut self.projects, &name);
        }
    }

    fn model_index(&mut self, model: &str) -> u16 {
        short_name(plain_model(model)).map_or(NONE, |name| index(&mut self.models, &name))
    }

    /// Forgets what is no longer shown, and logs that are gone.
    pub fn forget(&mut self, oldest: u32, exists: impl Fn(u64) -> bool) {
        self.buckets.retain(|key, _| key.slot >= oldest / SLOT);
        self.seen.retain(|_, seen| u32::from(seen.day) >= oldest / DAY);
        self.marks.retain(|id, _| exists(*id));
    }

    /// Anything wrong with the file only means that the logs are read again.
    pub fn load(folder: &Path) -> Self {
        let read = || {
            let bytes = fs::read(folder.join(FILE)).ok()?;
            let mut input = Input(bytes.strip_prefix(MAGIC)?);
            input.store().filter(|_| input.0.is_empty())
        };
        read().unwrap_or_default()
    }

    pub fn save(&mut self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        let temporary = folder.join(TEMPORARY);
        // A leftover of a crash would keep its own access mode.
        remove(&temporary)?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = options
            .open(&temporary)
            .and_then(|mut file| file.write_all(&self.bytes()))
            .and_then(|()| fs::rename(&temporary, folder.join(FILE)));
        if written.is_err() {
            let _ = fs::remove_file(temporary);
        }
        self.changed &= written.is_err();
        written
    }

    pub fn erase(folder: &Path) -> io::Result<()> {
        // Both are tried, and then the first problem is reported.
        let removed = [FILE, TEMPORARY].map(|name| remove(&folder.join(name)));
        removed.into_iter().collect()
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        let mut put = |number: u64, size: usize| {
            bytes.extend_from_slice(&number.to_le_bytes()[..size]);
        };
        for names in [&self.models, &self.projects] {
            put(names.len() as u64, 2);
            for name in names {
                put(name.len() as u64, 2);
                name.bytes().for_each(|byte| put(byte.into(), 1));
            }
        }
        put(self.buckets.len() as u64, 4);
        for (key, tokens) in &self.buckets {
            put(key.slot.into(), 4);
            put(number(Some(key.service)), 1);
            put(u64::from(key.rate.fast) | u64::from(key.rate.long) << 1, 1);
            put(key.model.into(), 2);
            put(key.project.into(), 2);
            for count in
                [tokens.input, tokens.write[0], tokens.write[1], tokens.read, tokens.output]
            {
                put(count, 8);
            }
        }
        put(self.seen.len() as u64, 4);
        for (id, seen) in &self.seen {
            put(*id, 8);
            put(seen.output.into(), 4);
            put(seen.day.into(), 2);
        }
        put(self.marks.len() as u64, 4);
        for (id, mark) in &self.marks {
            put(*id, 8);
            put(mark.read, 8);
            put(mark.project.into(), 2);
            put(mark.model.into(), 2);
            put(u64::from(mark.exact) | u64::from(mark.run.over) << 1, 1);
            put(number(mark.run.service), 1);
            put(mark.run.started.into(), 4);
            put(mark.run.last.into(), 4);
            put(mark.run.output, 8);
            put(mark.run.dollars.to_bits(), 8);
        }
        bytes
    }
}

fn number(service: Option<Service>) -> u64 {
    match service {
        None => 0,
        Some(Service::Claude) => 1,
        Some(Service::ChatGpt) => 2,
        Some(Service::Gemini) => 3,
    }
}

struct Input<'a>(&'a [u8]);

impl Input<'_> {
    fn number(&mut self, size: usize) -> Option<u64> {
        let (part, rest) = self.0.split_at_checked(size)?;
        self.0 = rest;
        let mut bytes = [0; 8];
        bytes[..size].copy_from_slice(part);
        Some(u64::from_le_bytes(bytes))
    }

    fn short(&mut self) -> Option<u16> {
        Some(self.number(2)? as u16)
    }

    fn int(&mut self) -> Option<u32> {
        Some(self.number(4)? as u32)
    }

    fn service(&mut self) -> Option<Option<Service>> {
        Some(match self.number(1)? {
            0 => None,
            1 => Some(Service::Claude),
            2 => Some(Service::ChatGpt),
            3 => Some(Service::Gemini),
            _ => return None,
        })
    }

    fn names(&mut self) -> Option<Vec<String>> {
        let count = self.short()?;
        (0..count)
            .map(|_| {
                let length = self.short()?;
                let (name, rest) = self.0.split_at_checked(length.into())?;
                self.0 = rest;
                String::from_utf8(name.to_vec()).ok()
            })
            .collect()
    }

    fn store(&mut self) -> Option<Store> {
        let mut store =
            Store { models: self.names()?, projects: self.names()?, ..Store::default() };
        for _ in 0..self.int()? {
            let (slot, service, rate) = (self.int()?, self.service()??, self.number(1)?);
            let rate = Rate { fast: rate & 1 != 0, long: rate & 2 != 0 };
            let key = Key { slot, service, rate, model: self.short()?, project: self.short()? };
            let mut count = || self.number(8);
            let tokens = Tokens {
                input: count()?,
                write: [count()?, count()?],
                read: count()?,
                output: count()?,
            };
            store.buckets.insert(key, tokens);
        }
        let count = self.int()? as usize;
        // The length is checked first, so a damaged file cannot ask for all the memory.
        store.seen.reserve(count.min(self.0.len() / 14));
        for _ in 0..count {
            let id = self.number(8)?;
            store.seen.insert(id, Seen { output: self.int()?, day: self.short()? });
        }
        for _ in 0..self.int()? {
            let id = self.number(8)?;
            let (read, project, model) = (self.number(8)?, self.short()?, self.short()?);
            let flags = self.number(1)?;
            let run = Run {
                service: self.service()?,
                started: self.int()?,
                last: self.int()?,
                output: self.number(8)?,
                dollars: f64::from_bits(self.number(8)?),
                over: flags & 2 != 0,
            };
            store.marks.insert(id, Mark { read, project, model, exact: flags & 1 != 0, run });
        }
        Some(store)
    }
}

fn index(names: &mut Vec<String>, name: &str) -> u16 {
    let found = names.iter().position(|other| other == name);
    let index = found.unwrap_or(names.len()).try_into().unwrap_or(NONE);
    if found.is_none() && index != NONE {
        names.push(name.to_owned());
    }
    index
}

fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The last folder of a path. Copies that the tools make for parallel work count as the project.
pub(crate) fn project_name(folder: &str) -> Option<String> {
    let home = std::env::home_dir();
    if home.is_some_and(|home| home.to_str() == Some(folder)) {
        return Some("~".to_owned());
    }
    let parts = folder.split(['/', '\\']).filter(|part| !part.is_empty());
    let name = parts.take_while(|part| ![".claude", ".codex"].contains(part)).last()?;
    let name: String = name.chars().filter(|letter| !letter.is_control()).take(60).collect();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const NOW: u32 = 1_700_000_000;

    fn answer(id: u64, at: u32, output: u64, over: bool) -> Event<'static> {
        Event::Answer(Answer {
            id,
            at,
            model: Some("claude-opus-5-6".into()),
            rate: Rate::default(),
            tokens: Tokens { input: 1_000_000, output, ..Tokens::default() },
            folder: Some("/home/someone/Garden/.claude/worktrees/x".into()),
            over,
        })
    }

    fn total(store: &Store) -> Tokens {
        let mut total = Tokens::default();
        store.buckets.values().for_each(|tokens| total += *tokens);
        total
    }

    #[test]
    fn a_request_is_counted_once_with_its_last_number() {
        let (mut store, mut mark) = (Store::default(), Mark::default());
        for (id, output) in [(1, 5), (1, 5), (1, 90), (2, 10), (1, 90)] {
            store.take(Service::Claude, &mut mark, answer(id, NOW, output, false), 0);
        }
        assert_eq!(total(&store), Tokens { input: 2_000_000, output: 100, ..Tokens::default() });
        assert_eq!(mark.run.output, 100);
        assert!((mark.run.dollars - (8.0 + 0.002)).abs() < 1e-9);
        assert_eq!(
            (store.project(mark.project), store.model(mark.model)),
            ("Garden", "claude-opus-5-6")
        );
    }

    #[test]
    fn a_message_of_the_program_itself_is_no_model() {
        let (mut store, mut mark) = (Store::default(), Mark::default());
        store.take(Service::Claude, &mut mark, answer(1, NOW, 5, false), 0);
        let own = Event::Answer(Answer {
            id: 2,
            at: NOW + 1,
            model: Some("<synthetic>".into()),
            rate: Rate::default(),
            tokens: Tokens::default(),
            folder: None,
            over: true,
        });
        store.take(Service::Claude, &mut mark, own, 0);
        assert_eq!((store.model(mark.model), mark.run.over), ("claude-opus-5-6", true));
    }

    #[test]
    fn work_ends_with_the_last_answer_or_a_long_pause() {
        let (mut store, mut mark) = (Store::default(), Mark::default());
        let mut take = |mark: &mut Mark, event| store.take(Service::Claude, mark, event, 0);
        take(&mut mark, answer(1, NOW, 5, false));
        take(&mut mark, answer(2, NOW + 60, 5, true));
        // The end of the same answer once more.
        take(&mut mark, answer(2, NOW + 61, 7, true));
        assert_eq!((mark.run.started, mark.run.last, mark.run.over), (NOW, NOW + 61, true));
        take(&mut mark, answer(3, NOW + 90, 5, false));
        assert_eq!((mark.run.started, mark.run.output, mark.run.over), (NOW + 90, 5, false));
        take(&mut mark, answer(4, NOW + 90 + PAUSE + 1, 5, false));
        assert_eq!(mark.run.started, NOW + 90 + PAUSE + 1);
    }

    #[test]
    fn totals_count_only_where_requests_are_not_named() {
        let (mut store, mut mark) = (Store::default(), Mark::default());
        let count = |id| match answer(id, NOW, 5, false) {
            Event::Answer(answer) => Event::Count(answer),
            other => other,
        };
        store.take(Service::ChatGpt, &mut mark, count(1), 0);
        assert_eq!(total(&store).output, 5);
        store.take(Service::ChatGpt, &mut mark, answer(2, NOW, 5, false), 0);
        store.take(Service::ChatGpt, &mut mark, count(3), 0);
        assert_eq!(total(&store).output, 10);
    }

    #[test]
    fn a_saved_store_comes_back() {
        let folder = std::env::temp_dir().join(format!("nimb-usage-store-{}", std::process::id()));
        let (mut store, mut mark) = (Store::default(), Mark::default());
        store.take(Service::Claude, &mut mark, answer(1, NOW, 5, false), 0);
        store.take(Service::ChatGpt, &mut mark, answer(2, NOW + DAY, 7, true), 0);
        mark.read = 1234;
        store.marks.insert(9, mark);
        assert!(store.changed);
        // Left behind by a crash, and readable by others.
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(TEMPORARY), "half").unwrap();
        store.save(&folder).unwrap();
        assert!(!store.changed);
        let mut loaded = Store::load(&folder);
        assert_eq!((&loaded.buckets, &loaded.marks[&9]), (&store.buckets, &mark));
        assert_eq!((&loaded.models, &loaded.projects), (&store.models, &store.projects));
        // Known requests are still known.
        loaded.take(Service::Claude, &mut mark, answer(1, NOW, 5, false), 0);
        assert_eq!(total(&loaded), total(&store));

        let path = folder.join(FILE);
        let bytes = fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("someone"), "only the name of the project folder is stored");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        for damaged in [&bytes[..bytes.len() - 1], &bytes[..40], &b"something else"[..], &[]] {
            fs::write(&path, damaged).unwrap();
            assert!(Store::load(&folder).buckets.is_empty());
        }
        fs::write(folder.join(TEMPORARY), "half").unwrap();
        Store::erase(&folder).unwrap();
        Store::erase(&folder).unwrap();
        fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn old_work_is_forgotten() {
        let (mut store, mut mark) = (Store::default(), Mark::default());
        store.take(Service::Claude, &mut mark, answer(1, NOW - KEEP - DAY, 5, false), NOW - KEEP);
        assert!(store.buckets.is_empty(), "too old from the start");
        store.take(Service::Claude, &mut mark, answer(2, NOW, 5, false), NOW - KEEP);
        store.marks.insert(1, mark);
        store.forget(NOW + 2 * DAY, |_| false);
        assert!(store.buckets.is_empty() && store.seen.is_empty() && store.marks.is_empty());
    }

    #[test]
    fn projects_are_called_by_their_folder() {
        assert_eq!(project_name("/a/My Project/").as_deref(), Some("My Project"));
        assert_eq!(project_name(r"C:\Users\a\Shop").as_deref(), Some("Shop"));
        assert_eq!(project_name("/a/Shop/.claude/worktrees/new-page").as_deref(), Some("Shop"));
        assert_eq!(project_name("/"), None);
        if let Some(home) = std::env::home_dir() {
            assert_eq!(project_name(home.to_str().unwrap()).as_deref(), Some("~"));
        }
    }
}
