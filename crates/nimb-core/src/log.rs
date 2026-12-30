//! What the program writes down about itself, so that a mistake can be found afterwards.
//!
//! Only what has happened: parts, kinds, numbers and errors of the system. Never what somebody
//! typed, copied, searched for or was sent, and no names of files. What still gets into an error
//! by accident is taken out in [`clean`].

use std::{
    fmt::Arguments,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    panic::{self, PanicHookInfo},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, Once, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{calendar::date::Date, files};

pub const FILE: &str = "nimbtray.log";
/// What was in the file before it was full.
pub const OLD_FILE: &str = "nimbtray.old.log";

/// Both files together stay under twice as much, which is some weeks.
const FULL: u64 = 1024 * 1024;
/// Errors are short. Anything longer has something in it that does not belong here.
const LONGEST: usize = 300;
/// Enough to look for a mistake, and little enough for a message to somebody.
const COPIED: usize = 200_000;
/// Whether a run always says how it has ended. On the other systems nobody tells a program that
/// the user signs out or that the computer goes off, so a missing word means nothing there.
const SAYS_ITS_END: bool = cfg!(target_os = "macos");
const STARTED: &str = "started";
const ENDED: &str = "ended";
const ERROR: &str = "  ERROR ";
const NO_ERROR: &str = "        ";
/// Of the time at the beginning of a line.
const DAY: usize = 10;
const TIME: usize = 23;

/// The seconds that the clock on the wall is ahead at a moment.
type Offset = fn(i64) -> i64;

static PLACE: Mutex<Option<Place>> = Mutex::new(None);

/// What the user wants to have written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Choices {
    pub on: bool,
    /// Not only errors, also what has happened before them.
    pub events: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self { on: true, events: true }
    }
}

/// The errors of a day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Errors {
    pub count: u32,
    /// The time of the last one, such as "12:36".
    pub last: String,
    /// There is a log at all, also from other days.
    pub is_there: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Something did not work.
    Error,
    /// Something has happened, which helps to understand an error after it.
    Event,
    /// The start and the end, which errors need as well.
    Run,
}

/// Writes down that something did not work.
#[macro_export]
macro_rules! log_error {
    ($($text:tt)*) => {
        $crate::log::write($crate::log::Level::Error, ::std::format_args!($($text)*))
    };
}

/// Writes down that something has happened.
#[macro_export]
macro_rules! log_event {
    ($($text:tt)*) => {
        $crate::log::write($crate::log::Level::Event, ::std::format_args!($($text)*))
    };
}

struct Place {
    folder: PathBuf,
    offset: Offset,
    events: bool,
    /// Only while the user wants it.
    log: Option<Log>,
}

struct Log {
    folder: PathBuf,
    file: File,
    size: u64,
    full: u64,
    offset: Offset,
    /// Of the user, whose name is in it.
    home: Option<String>,
    last: String,
    /// The last line came so many more times.
    again: u32,
}

/// Writes into the folder from now on, also when the program crashes. Without this call errors go
/// only to the terminal. `about` says what has started.
pub fn open(folder: &Path, offset: Offset, choices: Choices, about: &str) -> io::Result<()> {
    let place = Place { folder: folder.to_owned(), offset, events: choices.events, log: None };
    *place_of_log() = Some(place);
    static CRASHES: Once = Once::new();
    CRASHES.call_once(|| {
        let before = panic::take_hook();
        panic::set_hook(Box::new(move |panic| {
            let text = format!("crashed {}", describe(panic));
            // Whoever crashes while writing a line still has the lock, and must not wait for it.
            if let Ok(mut place) = PLACE.try_lock() {
                store(&mut place, Level::Error, &text);
            }
            before(panic);
        }));
    });
    if choices.on { begin_run(about) } else { Ok(()) }
}

fn begin_run(about: &str) -> io::Result<()> {
    let ended = {
        let mut place = place_of_log();
        let Some(place) = &mut *place else { return Ok(()) };
        place.log = Some(Log::open(&place.folder, place.offset, FULL)?);
        ended(&place.folder.join(FILE))?
    };
    write(Level::Run, format_args!("{STARTED}: {about}"));
    if !ended {
        // A crash of the program, or somebody has ended it from outside, or the computer was off.
        let level = if SAYS_ITS_END { Level::Error } else { Level::Run };
        write(level, format_args!("the run before this one has ended without a word"));
    }
    Ok(())
}

/// The user has changed the settings, perhaps.
pub fn choose(choices: Choices) -> io::Result<()> {
    let is_on = {
        let mut place = place_of_log();
        let Some(place) = &mut *place else { return Ok(()) };
        place.events = choices.events;
        place.log.is_some()
    };
    if is_on && !choices.on {
        end("the log is switched off");
        if let Some(place) = &mut *place_of_log() {
            place.log = None;
        }
    } else if !is_on && choices.on {
        return begin_run("the log is switched on");
    }
    Ok(())
}

/// Says that the program ends as it should. A few lines may still come after it.
pub fn end(reason: &str) {
    write(Level::Run, format_args!("{ENDED}: {reason}"));
}

pub fn write(level: Level, text: Arguments) {
    let text = text.to_string();
    store(&mut place_of_log(), level, &text);
    if level == Level::Error {
        // The terminal may be gone, and `eprintln` would end the program because of that.
        let _ = writeln!(io::stderr(), "{text}");
    }
}

/// The file, if there is one.
pub fn file() -> Option<PathBuf> {
    let file = place_of_log().as_ref()?.folder.join(FILE);
    file.exists().then_some(file)
}

/// How many errors there were today.
pub fn errors_today() -> Errors {
    let Some((text, now)) = read() else { return Errors::default() };
    errors(&text, now.get(..DAY).unwrap_or_default())
}

/// The latest lines.
pub fn latest() -> String {
    read().map(|(text, _)| end_of(&text, COPIED).to_owned()).unwrap_or_default()
}

/// Forgets everything that is written there.
pub fn clear() -> io::Result<()> {
    let (is_on, removed) = {
        let mut place = place_of_log();
        let Some(place) = &mut *place else { return Ok(()) };
        let is_on = place.log.take().is_some();
        let remove = |file| match fs::remove_file(place.folder.join(file)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        (is_on, remove(FILE).and(remove(OLD_FILE)))
    };
    // Also if another program holds a file, because the user still wants a log.
    if is_on {
        begin_run("the log was cleared")?;
    }
    removed
}

fn place_of_log() -> MutexGuard<'static, Option<Place>> {
    PLACE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn store(place: &mut Option<Place>, level: Level, text: &str) {
    let Some(place) = place else { return };
    if let Some(log) = place.log.as_mut().filter(|_| level != Level::Event || place.events) {
        // There is no other place where this could be told.
        let _ = log.write(level, text, SystemTime::now());
    }
}

/// Both files, and the time of the wall.
fn read() -> Option<(String, String)> {
    let place = place_of_log();
    let place = place.as_ref()?;
    let text = |file| fs::read(place.folder.join(file)).unwrap_or_default();
    let all = [text(OLD_FILE), text(FILE)].concat();
    Some((String::from_utf8_lossy(&all).into_owned(), time(SystemTime::now(), place.offset)))
}

fn errors(text: &str, day: &str) -> Errors {
    let is_error = |line: &&str| {
        line.starts_with(day) && line.get(TIME..).is_some_and(|rest| rest.starts_with(ERROR))
    };
    let count = text.lines().filter(is_error).count();
    let last = text.lines().rfind(is_error).and_then(|line| line.get(DAY + 1..DAY + 6));
    Errors {
        count: u32::try_from(count).unwrap_or(u32::MAX),
        last: last.unwrap_or_default().to_owned(),
        is_there: !text.is_empty(),
    }
}

/// Whole lines from the end, which have together at most so many bytes.
fn end_of(text: &str, most: usize) -> &str {
    let Some(first) = text.len().checked_sub(most).filter(|first| *first > 0) else { return text };
    let line = text.as_bytes().iter().skip(first).position(|byte| *byte == b'\n');
    line.and_then(|line| text.get(first + line + 1..)).unwrap_or_default()
}

impl Log {
    fn open(folder: &Path, offset: Offset, full: u64) -> io::Result<Self> {
        let (file, size) = begin(folder)?;
        let home = ["HOME", "USERPROFILE"].iter().find_map(|name| std::env::var(name).ok());
        Ok(Self {
            folder: folder.to_owned(),
            file,
            size,
            full,
            offset,
            home: home.filter(|home| home.len() > 1),
            last: String::new(),
            again: 0,
        })
    }

    fn write(&mut self, level: Level, text: &str, at: SystemTime) -> io::Result<()> {
        let text = clean(text, self.home.as_deref());
        if text == self.last {
            // An error that comes with every frame must not fill the disk.
            self.again += 1;
            return Ok(());
        }
        let time = time(at, self.offset);
        let mut lines = String::new();
        match std::mem::take(&mut self.again) {
            0 => {}
            again => lines.push_str(&format!("{time}{NO_ERROR}the same {again} more times\n")),
        }
        let mark = if level == Level::Error { ERROR } else { NO_ERROR };
        lines.push_str(&format!("{time}{mark}{text}\n"));
        self.last = text;
        if self.size > self.full {
            let moved = fs::rename(self.folder.join(FILE), self.folder.join(OLD_FILE));
            if moved.is_err() {
                // Somebody holds the old one. The disk must not fill up because of that.
                self.file.set_len(0)?;
            }
            (self.file, self.size) = begin(&self.folder)?;
        }
        self.file.write_all(lines.as_bytes())?;
        self.size += lines.len() as u64;
        Ok(())
    }
}

fn begin(folder: &Path) -> io::Result<(File, u64)> {
    files::create_private_dir(folder)?;
    let path = folder.join(FILE);
    files::ensure_private_file(&path)?;
    let file = OpenOptions::new().append(true).open(path)?;
    let size = file.metadata()?.len();
    Ok((file, size))
}

/// Whether [`end`] was called after the last start. A new file counts as well.
fn ended(path: &Path) -> io::Result<bool> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(4 * LONGEST as u64)))?;
    let mut end = Vec::new();
    file.read_to_end(&mut end)?;
    let end = String::from_utf8_lossy(&end);
    let last = |what| end.rfind(&format!("{NO_ERROR}{what}: "));
    Ok(length == 0 || last(ENDED) > last(STARTED))
}

/// The first line, without the folder of the user and without anything in quotation marks, where
/// errors repeat what they were given.
fn clean(text: &str, home: Option<&str>) -> String {
    let line = text.lines().next().unwrap_or_default();
    let line = match home {
        Some(home) => line.replace(home, "~"),
        None => line.to_owned(),
    };
    let mut clean = String::new();
    let mut rest = line.as_str();
    while let Some(start) = rest.find(['"', '`', '“', '«']) {
        let (before, quoted) = rest.split_at(start);
        clean.push_str(before);
        clean.push('…');
        let mut letters = quoted.chars();
        let end = match letters.next() {
            Some('“') => '”',
            Some('«') => '»',
            Some(mark) => mark,
            None => break,
        };
        let inside = letters.as_str();
        // A mark behind a backslash is a part of the text.
        let ends = |(at, _): &(usize, &str)| !inside[..*at].ends_with('\\');
        let at = inside.match_indices(end).find(ends);
        rest = at.map_or("", |(at, mark)| &inside[at + mark.len()..]);
    }
    clean.push_str(rest);
    match clean.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &clean[..end]),
        None => clean,
    }
}

fn describe(panic: &PanicHookInfo) -> String {
    let place = panic.location().map(|place| format!("at {}:{}", place.file(), place.line()));
    let text = panic.payload();
    let text = text.downcast_ref::<&str>().copied();
    let text = text.or_else(|| panic.payload().downcast_ref::<String>().map(String::as_str));
    format!("{}: {}", place.unwrap_or_default(), text.unwrap_or("no reason"))
}

fn time(at: SystemTime, offset: Offset) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = i64::try_from(since.as_secs()).unwrap_or(0);
    let local = seconds + offset(seconds);
    let (year, month, day) = Date::from_days(local.div_euclid(86_400)).parts();
    let second = local.rem_euclid(86_400);
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    let millis = since.subsec_millis();
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{millis:03}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// A folder that disappears with the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("nimb-log-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }

        fn log(&self, full: u64) -> Log {
            Log::open(&self.0, |_| 3600, full).unwrap()
        }

        fn text(&self, file: &str) -> String {
            fs::read_to_string(self.0.join(file)).unwrap_or_default()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn moment() -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(1_798_630_579_361)
    }

    #[test]
    fn lines_have_the_time_of_the_wall_and_the_level() {
        let folder = Folder::new("lines");
        let mut log = folder.log(FULL);
        log.write(Level::Event, "the panel opens", moment()).unwrap();
        log.write(Level::Error, "cannot show the panel: no", moment()).unwrap();
        assert_eq!(
            folder.text(FILE),
            "2026-12-30 12:36:19.361        the panel opens\n\
             2026-12-30 12:36:19.361  ERROR cannot show the panel: no\n"
        );
    }

    #[test]
    fn the_same_line_is_only_counted() {
        let folder = Folder::new("same");
        let mut log = folder.log(FULL);
        for _ in 0..5 {
            log.write(Level::Error, "no", moment()).unwrap();
        }
        log.write(Level::Event, "yes", moment()).unwrap();
        let text = folder.text(FILE);
        assert_eq!(text.lines().count(), 3);
        assert!(text.lines().nth(1).unwrap().ends_with("the same 4 more times"));
    }

    #[test]
    fn two_files_are_kept_at_most() {
        let folder = Folder::new("full");
        let mut log = folder.log(1000);
        for number in 0..200 {
            log.write(Level::Event, &format!("line {number}"), moment()).unwrap();
        }
        let (new, old) = (folder.text(FILE), folder.text(OLD_FILE));
        assert!(new.len() < 1100 && old.len() < 1100 && !old.is_empty());
        assert!(new.ends_with("line 199\n"));
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 2);
    }

    #[test]
    fn a_run_without_its_last_line_is_noticed() {
        let folder = Folder::new("ended");
        let mut log = folder.log(FULL);
        let path = folder.0.join(FILE);
        assert!(ended(&path).unwrap());
        log.write(Level::Event, &format!("{STARTED}: 1.0"), moment()).unwrap();
        assert!(!ended(&path).unwrap());
        log.write(Level::Event, &format!("{ENDED}: quit"), moment()).unwrap();
        assert!(ended(&path).unwrap());
        log.write(Level::Error, "cannot install the update: no", moment()).unwrap();
        assert!(ended(&path).unwrap());
        log.write(Level::Event, &format!("{STARTED}: 1.1"), moment()).unwrap();
        log.write(Level::Error, "the lid has ended: no", moment()).unwrap();
        assert!(!ended(&path).unwrap());
    }

    #[test]
    fn the_errors_of_a_day_are_counted() {
        let folder = Folder::new("errors");
        let mut log = folder.log(FULL);
        let day = Duration::from_secs(86_400);
        log.write(Level::Error, "yesterday", moment() - day).unwrap();
        log.write(Level::Error, "one", moment()).unwrap();
        log.write(Level::Event, "ERROR is only a word here", moment()).unwrap();
        log.write(Level::Error, "two", moment() + Duration::from_secs(600)).unwrap();
        log.write(Level::Event, "three", moment() + Duration::from_secs(900)).unwrap();
        let text = folder.text(FILE);
        let last = "12:46".to_owned();
        assert_eq!(errors(&text, "2026-12-30"), Errors { count: 2, last, is_there: true });
        assert_eq!(errors(&text, "2026-12-31").count, 0);
        assert_eq!(errors("", "2026-12-30"), Errors::default());
        assert_eq!(errors("ж\nжжжжжжжжжжжжжжжж", "ж").count, 0);
    }

    #[test]
    fn whole_lines_are_copied() {
        assert_eq!(end_of("one\ntwo\nthree\n", 100), "one\ntwo\nthree\n");
        assert_eq!(end_of("one\ntwo\nthree\n", 9), "three\n");
        assert_eq!(end_of("жжж\nдва\n", 9), "два\n");
        assert_eq!(end_of("no end", 3), "");
    }

    /// The only test with the log of the whole program, so nothing else may use it.
    #[test]
    fn the_user_decides_what_is_written() {
        let folder = Folder::new("choices");
        let both = Choices::default();
        let has = |text: &str| folder.text(FILE).contains(text);
        open(&folder.0, |_| 0, Choices { on: false, ..both }, "1.0").unwrap();
        crate::log_error!("nobody reads this");
        assert!(file().is_none() && !errors_today().is_there);
        choose(both).unwrap();
        crate::log_event!("an event");
        crate::log_error!("an error");
        assert!(has("the log is switched on") && has("an event") && has("an error"));
        assert!(!has("without a word"));
        choose(Choices { events: false, ..both }).unwrap();
        crate::log_event!("a second event");
        crate::log_error!("a second error");
        assert!(!has("a second event") && has("a second error"));
        assert!(latest().contains("a second error\n"));
        clear().unwrap();
        assert!(has("the log was cleared") && !has("an error"));
        assert_eq!(errors_today().count, 0);
        choose(Choices { on: false, ..both }).unwrap();
        crate::log_error!("a third error");
        assert!(has("switched off") && !has("a third error"));
        choose(both).unwrap();
        assert!(!has("without a word"));
        choose(Choices { on: false, ..both }).unwrap();
        clear().unwrap();
        assert!(file().is_none());
        *place_of_log() = None;
    }

    #[test]
    fn nothing_of_the_user_gets_into_it() {
        let home = Some("/Users/somebody");
        let clean = |text| clean(text, home);
        assert_eq!(clean("cannot run /Users/somebody/a: no"), "cannot run ~/a: no");
        assert_eq!(clean("bad line 3\n  |\n3 | text = 'secret'"), "bad line 3");
        assert_eq!(
            clean("invalid type: string \"my words\", expected a number"),
            "invalid type: string …, expected a number"
        );
        assert_eq!(
            clean("it is inside 'п' (bytes 0..2) of `привет`"),
            "it is inside 'п' (bytes 0..2) of …"
        );
        assert_eq!(clean("«one» and “two” and \"never closed"), "… and … and …");
        assert_eq!(clean(r#"value "say \"secret\" now" is wrong"#), "value … is wrong");
        let long = "я".repeat(500);
        assert_eq!(clean(&long).chars().count(), LONGEST + 1);
        assert_eq!(clean(""), "");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("private");
        let _log = folder.log(FULL);
        let mode = fs::metadata(folder.0.join(FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
