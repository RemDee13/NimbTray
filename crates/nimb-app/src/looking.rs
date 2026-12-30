//! Lets a second process of this program look at the pictures and videos of the user, so that the
//! search finds them by what they show.
//!
//! The system needs much memory for it and gives it back only when a process ends. That process
//! ends by itself as soon as somebody is back at the computer. Here is one timer, which runs once
//! and only while there is something that nobody has looked at.

use std::{
    cell::{Cell, RefCell},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{self, ChildStdin, Command, Stdio},
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use nimb_controls::{
    awake::{KeepAwake, Scope},
    battery::{self, PowerMonitor, PowerSource},
};
use nimb_core::{
    search::{Choice, Looking as Rules, Search, alike::Pixels, files::Place, looking::Now},
    settings::Settings,
};
use nimb_describe::{Eye, IS_AVAILABLE};
use nimb_search::{
    look::{self, Describe, End},
    seen::{Progress, Seen},
};
use nimb_shell::QuietWatch;
use nimb_ui::LookState;
use slint::{Timer, TimerMode};

use crate::{
    controller::{Controller, later},
    describing,
    modules::report,
    search::folders,
};

/// The first argument of that process. The folder with the settings follows, the base, and another
/// word if the user has pressed for it.
const ARGUMENT: &str = "--look";
const PRESSED: &str = "now";
/// The file with the names and with everything that was seen.
pub const BASE: &str = "search-files";
/// The program has better things to do right after its start.
const AFTER_START: Duration = Duration::from_secs(60);
/// Nobody needs to know it earlier that a file is new.
const CHECK_AGAIN: Duration = Duration::from_secs(60 * 60);
const COOL_DOWN: Duration = Duration::from_secs(10 * 60);
const PAUSE: Duration = Duration::from_secs(60 * 60);
/// A broken file ends the process twice. More than that is something else.
const MOST_BROKEN: u32 = 3;
/// The system is asked no more often than this between two folders or pictures.
const ASK_EVERY: Duration = Duration::from_millis(250);
const TELL_EVERY: Duration = Duration::from_secs(1);
/// For one picture. The very first time, the system prepares itself for a minute.
const LONGEST: Duration = Duration::from_secs(5 * 60);
/// For the end, after the program that has started this one is gone.
const LAST_WORDS: Duration = Duration::from_secs(20);
const MEGABYTE: u64 = 1_000_000;

#[derive(Default)]
pub struct Looking {
    paths: Option<Paths>,
    told: Arc<Mutex<Told>>,
    run: RefCell<Option<Run>>,
    wait: Timer,
    /// What the user wants, as it was when it was looked at last.
    rules: RefCell<Option<Search>>,
    watches: RefCell<Option<Watches>>,
    paused: Cell<Option<Instant>>,
    /// Something has changed while somebody counted, so that number is not the right one.
    again: Cell<bool>,
}

#[derive(Clone)]
struct Paths {
    /// The folder with the settings.
    settings: PathBuf,
    base: PathBuf,
}

/// What the other process and the threads have said.
#[derive(Default, Clone, Copy)]
struct Told {
    progress: Option<Progress>,
    size: u64,
    end: Option<End>,
    /// Of the last process. What an older one says is of no interest any more.
    run: u32,
    /// So many of them have ended without a word, and saw nothing new.
    broken: u32,
    /// Somebody counts or erases on a thread.
    busy: bool,
    counted: Option<Instant>,
}

/// The process ends when its input is closed, which happens with this.
struct Run {
    _input: ChildStdin,
    pressed: bool,
}

struct Watches {
    _dark: QuietWatch,
    _power: Option<PowerMonitor>,
}

thread_local! {
    /// What the threads wake. The program has one controller.
    static WAKE: RefCell<Option<Weak<Controller>>> = const { RefCell::new(None) };
}

fn wake() {
    // Fails only when the event loop has ended.
    let _ = slint::invoke_from_event_loop(|| {
        let controller = WAKE.with_borrow(|weak| weak.as_ref().and_then(Weak::upgrade));
        if let Some(controller) = controller {
            controller.looking().hear(&controller);
        }
    });
}

impl Looking {
    /// Without both folders nothing is ever looked at.
    pub fn new(settings: Option<PathBuf>, content: Option<PathBuf>) -> Self {
        let paths = settings.zip(content.map(|content| content.join(BASE)));
        let paths = paths.map(|(settings, base)| Paths { settings, base });
        let sees = look::SEES_THINGS || look::SEES_TEXT || IS_AVAILABLE;
        Self { paths: paths.filter(|_| sees), ..Self::default() }
    }

    /// The settings are other ones now, or the program has begun.
    pub fn apply(&self, controller: &Rc<Controller>, settings: &Settings) {
        if self.paths.is_none() || controller.shows_samples() {
            return;
        }
        WAKE.replace(Some(Rc::downgrade(controller)));
        let rules = (settings.modules.search && is_wanted(&settings.search))
            .then(|| settings.search.clone());
        let same =
            |one: &Search, other: &Search| one.files == other.files && one.looking == other.looking;
        let before = self.rules.replace(rules.clone());
        let Some(rules) = rules else {
            self.wait.stop();
            self.run.take();
            self.watches.take();
            return;
        };
        if before.as_ref().is_some_and(|before| same(before, &rules)) {
            return;
        }
        if self.watches.borrow().is_none() {
            self.watches.replace(Some(watch(controller)));
        }
        let pressed = self.run.take().map(|run| run.pressed);
        self.told().end = None;
        match pressed {
            // It begins again with the new rules, where it was.
            Some(pressed) => self.start(controller, pressed),
            None if before.is_none() => {
                let weak = Rc::downgrade(controller);
                self.wait.start(TimerMode::SingleShot, AFTER_START, move || {
                    later(&weak, |controller| controller.looking().count(controller));
                });
            }
            None => self.count(controller),
        }
    }

    fn told(&self) -> std::sync::MutexGuard<'_, Told> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// There may be something new: the window was open, the display went dark, or the computer has
    /// got its charger.
    pub fn look_again(&self, controller: &Rc<Controller>) {
        if self.rules.borrow().is_none() || self.run.borrow().is_some() {
            return;
        }
        let counted = self.told().counted;
        if counted.is_none_or(|counted| counted.elapsed() > CHECK_AGAIN) {
            self.count(controller);
        } else {
            self.follow(controller);
        }
    }

    /// Looks for new files on a thread. The settings also want to know how many there are.
    pub fn count(&self, controller: &Controller) {
        let Some(paths) = &self.paths else { return };
        let describes = describes(controller);
        let rules = rules(&controller.settings().search, &paths.base, describes);
        {
            let mut told = self.told();
            if told.busy || self.run.borrow().is_some() {
                self.again.set(told.busy);
                return;
            }
            told.busy = true;
        }
        let told = self.told.clone();
        let count = move || {
            let counted = report("count the pictures", look::progress(&rules, describes));
            {
                let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
                told.busy = false;
                told.counted = Some(Instant::now());
                if let Some((progress, size)) = counted {
                    (told.progress, told.size) = (Some(progress), size);
                    if told.end == Some(End::Done) && !progress.is_done() {
                        told.end = None;
                    }
                }
            }
            wake();
        };
        report("count the pictures", thread::Builder::new().name("count".into()).spawn(count));
    }

    /// Something was said. The settings show it if they are open.
    fn hear(&self, controller: &Rc<Controller>) {
        if self.told().end.is_some() {
            self.run.take();
        }
        controller.show_looking();
        if self.again.take() {
            self.count(controller);
        }
        self.follow(controller);
    }

    /// Starts the other process, or waits until it may start.
    fn follow(&self, controller: &Rc<Controller>) {
        self.wait.stop();
        let looking = self.rules.borrow().as_ref().map(|rules| rules.looking.clone());
        let Some(looking) = looking.filter(|_| self.run.borrow().is_none()) else { return };
        let told = *self.told();
        let is_done = told.progress.is_none_or(|progress| progress.is_done());
        if is_done || told.busy || matches!(told.end, Some(End::Full | End::Done)) {
            return;
        }
        let now = now();
        let away = Duration::from_secs(u64::from(looking.away) * 60);
        let paused = self
            .paused
            .get()
            .map_or(Duration::ZERO, |begun| PAUSE.saturating_sub(begun.elapsed()))
            .max(if told.broken > MOST_BROKEN { PAUSE } else { Duration::ZERO });
        // Without a charger, the system says when there is one.
        let wait = looking.when.waits_for(now, away, false).or(now.hot.then_some(COOL_DOWN));
        let Some(wait) = wait.map(|wait| wait.max(paused)) else { return };
        if wait.is_zero() {
            return self.start(controller, false);
        }
        let weak = Rc::downgrade(controller);
        // It is never exactly the moment.
        let wait = wait + Duration::from_secs(1);
        self.wait.start(TimerMode::SingleShot, wait, move || {
            later(&weak, |controller| controller.looking().follow(controller));
        });
    }

    fn start(&self, controller: &Rc<Controller>, pressed: bool) {
        let Some(paths) = &self.paths else { return };
        self.wait.stop();
        self.paused.set(None);
        let number = {
            let mut told = self.told();
            told.end = None;
            told.run = told.run.wrapping_add(1);
            told.run
        };
        let input = spawn(paths, pressed, number, self.told.clone());
        let Some(input) = report("look at the pictures", input) else { return };
        self.run.replace(Some(Run { _input: input, pressed }));
        controller.show_looking();
    }

    /// The user does not want to wait.
    pub fn start_now(&self, controller: &Rc<Controller>) {
        if !controller.settings().search.looking.on {
            controller.edit_settings(|settings| settings.search.looking.on = true);
        }
        if self.rules.borrow().is_some() {
            self.run.take();
            self.start(controller, true);
        }
    }

    /// The model is here now, so everything is looked at once more.
    pub fn begin_again(&self, controller: &Rc<Controller>) {
        let pressed = self.run.take().map(|run| run.pressed);
        self.told().end = None;
        match pressed {
            Some(pressed) => self.start(controller, pressed),
            None => self.count(controller),
        }
    }

    /// The computer has too much to do, and this can wait.
    pub fn make_room(&self, controller: &Controller) {
        if self.run.borrow().is_some() {
            self.pause(controller);
        }
    }

    pub fn pause(&self, controller: &Controller) {
        self.wait.stop();
        self.paused.set(Some(Instant::now()));
        self.run.take();
        controller.show_looking();
    }

    /// Forgets everything that was seen.
    pub fn erase(&self, controller: &Controller) {
        self.forget(controller, |seen| seen.erase().map_err(io::Error::other));
    }

    /// Forgets what the model has said. `meanwhile` runs when nobody looks at pictures any more.
    pub fn forget_numbers(&self, controller: &Controller, meanwhile: impl FnOnce()) {
        self.run.take();
        meanwhile();
        self.forget(controller, |seen| seen.forget_numbers().map_err(io::Error::other));
        // What the system has seen is still there.
        self.again.set(true);
    }

    fn forget(&self, controller: &Controller, erase: fn(&mut Seen) -> io::Result<()>) {
        let Some(path) = self.paths.as_ref().map(|paths| paths.base.clone()) else { return };
        self.wait.stop();
        self.run.take();
        {
            let mut told = self.told();
            told.busy = true;
            told.run = told.run.wrapping_add(1);
        }
        controller.show_looking();
        let told = self.told.clone();
        let erase = move || {
            report("forget the pictures", Seen::open(&path).and_then(|mut seen| erase(&mut seen)));
            {
                let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
                (told.busy, told.end, told.counted) = (false, None, None);
                if let Some(progress) = &mut told.progress {
                    (progress.seen_pictures, progress.seen_videos) = (0, 0);
                }
                told.size = Seen::open(&path).ok().and_then(|seen| seen.size().ok()).unwrap_or(0);
            }
            wake();
        };
        report("forget the pictures", thread::Builder::new().name("erase".into()).spawn(erase));
    }

    /// How far it is, how many megabytes the base has, and what happens now.
    pub fn state(&self) -> (Progress, u64, LookState) {
        let told = *self.told();
        let progress = told.progress.unwrap_or_default();
        let state = match (&*self.rules.borrow(), told.end) {
            (None, _) => LookState::Off,
            _ if self.run.borrow().is_some() => LookState::Looks,
            (_, Some(End::Full)) => LookState::Full,
            _ if told.progress.is_some_and(|progress| progress.is_done()) => LookState::Done,
            (Some(rules), _) => {
                let now = now();
                let is_paused = self.paused.get().is_some_and(|begun| begun.elapsed() < PAUSE);
                match rules.looking.when.waits_for(now, Duration::MAX, false) {
                    _ if is_paused => LookState::Waits,
                    None if now.hot => LookState::Hot,
                    None => LookState::Battery,
                    Some(wait) if wait.is_zero() => LookState::Waits,
                    Some(_) => LookState::Here,
                }
            }
        };
        (progress, told.size.div_ceil(MEGABYTE), state)
    }
}

fn is_wanted(rules: &Search) -> bool {
    let looking = &rules.looking;
    rules.files.choice == Choice::On && looking.on && (looking.pictures || looking.videos)
}

fn watch(controller: &Rc<Controller>) -> Watches {
    let weak = Rc::downgrade(controller);
    let dark = nimb_shell::watch_dark(move || {
        later(&weak, |controller| controller.looking().look_again(controller));
    });
    // The system tells every percent, and only the plug is of interest.
    let had_charger = AtomicBool::new(is_charged());
    let power = PowerMonitor::new(move |status| {
        let has_charger = status.source != PowerSource::Battery;
        if has_charger && !had_charger.swap(has_charger, Ordering::Relaxed) {
            wake();
        } else {
            had_charger.store(has_charger, Ordering::Relaxed);
        }
    });
    Watches { _dark: dark, _power: report("follow the charger", power) }
}

/// A computer without a battery always has power.
fn is_charged() -> bool {
    battery::status().map_or(true, |status| status.source != PowerSource::Battery)
}

fn now() -> Now {
    Now {
        untouched: nimb_shell::untouched(),
        display_off: nimb_shell::display_off(),
        charges: is_charged(),
        hot: nimb_shell::is_hot(),
    }
}

/// Whether the model looks at the pictures too.
fn describes(controller: &Controller) -> bool {
    controller.settings().search.looking.describe && controller.describing().is_here()
}

/// What the other process does, from the choices of the user. Some systems see videos only with
/// the model.
fn rules(search: &Search, base: &Path, describes: bool) -> look::Rules {
    let looking = &search.looking;
    let (_, folders) = folders(search);
    let places = |wanted: bool, places: &Option<Vec<Place>>| {
        let own = || places.iter().flatten().filter_map(nimb_shell::path_of).collect();
        wanted.then(|| if places.is_some() { own() } else { folders.clone() })
    };
    look::Rules {
        base: base.to_owned(),
        pictures: places(looking.pictures, &looking.picture_places),
        videos: places(looking.videos && (look::SEES_VIDEOS || describes), &looking.video_places),
        without: search.files.without.clone(),
        step: looking.step,
        limit: u64::from(looking.limit) * MEGABYTE,
        folders,
    }
}

fn spawn(
    paths: &Paths,
    pressed: bool,
    number: u32,
    told: Arc<Mutex<Told>>,
) -> io::Result<ChildStdin> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg(ARGUMENT)
        .args([&paths.settings, &paths.base])
        .args(pressed.then_some(PRESSED))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let (input, lines) = (child.stdin.take(), child.stdout.take());
    let hear = move || {
        // False when another process does this now.
        let tell = |change: &dyn Fn(&mut Told)| {
            let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
            let is_ours = told.run == number;
            if is_ours {
                change(&mut told);
            }
            is_ours
        };
        let mut end = None;
        for line in lines.into_iter().flat_map(|lines| BufReader::new(lines).lines()) {
            let Ok(line) = line else { break };
            match read(&line) {
                Some(Line::Progress(progress, size)) => {
                    let is_ours = tell(&|told| {
                        if told.progress != Some(progress) {
                            told.broken = 0;
                        }
                        (told.progress, told.size) = (Some(progress), size);
                    });
                    if is_ours {
                        wake();
                    }
                }
                Some(Line::End(how)) => end = Some(how),
                None => {}
            }
        }
        report("wait for the end", child.wait());
        let is_ours = tell(&|told| {
            // A broken file can have ended it. The next one goes on behind that file.
            told.broken = if end.is_some() { 0 } else { told.broken + 1 };
            told.end = Some(end.unwrap_or(End::Stopped));
        });
        if is_ours {
            wake();
        }
    };
    thread::Builder::new().name("looking".into()).spawn(hear)?;
    input.ok_or_else(|| io::Error::other("it hears nothing"))
}

#[derive(Debug, PartialEq, Eq)]
enum Line {
    Progress(Progress, u64),
    End(End),
}

fn write(progress: &Progress, size: u64) -> String {
    let Progress { pictures, videos, seen_pictures, seen_videos } = progress;
    format!("{seen_pictures} {pictures} {seen_videos} {videos} {size}")
}

fn read(line: &str) -> Option<Line> {
    match line {
        "done" => return Some(Line::End(End::Done)),
        "full" => return Some(Line::End(End::Full)),
        "stopped" => return Some(Line::End(End::Stopped)),
        _ => {}
    }
    let mut numbers = line.split(' ').map(|number| number.parse::<u64>().ok());
    let mut count = || usize::try_from(numbers.next()??).ok();
    let (seen_pictures, pictures) = (count()?, count()?);
    let (seen_videos, videos) = (count()?, count()?);
    let progress = Progress { pictures, videos, seen_pictures, seen_videos };
    Some(Line::Progress(progress, numbers.next()??))
}

/// Answers if this process was started to look.
pub fn helper(mut arguments: impl Iterator<Item = String>) -> Option<bool> {
    if arguments.next()? != ARGUMENT {
        return None;
    }
    let paths = Paths { settings: arguments.next()?.into(), base: arguments.next()?.into() };
    let pressed = arguments.next().is_some_and(|word| word == PRESSED);
    let end = report("look at the pictures", work(&paths, pressed))?;
    println!(
        "{}",
        match end {
            End::Done => "done",
            End::Full => "full",
            End::Stopped => "stopped",
        }
    );
    Some(true)
}

fn work(paths: &Paths, pressed: bool) -> io::Result<End> {
    nimb_shell::step_back();
    let search = Settings::load(&paths.settings)?.search;
    let model = search.looking.describe.then(|| describing::model(paths.settings.clone()));
    let eye = model.flatten().and_then(|folder| Eye::open(&folder));
    let rules = rules(&search, &paths.base, eye.is_some());
    let languages = nimb_shell::read_languages().into_iter().map(Into::into).collect();
    let Some(eyes) = look::eyes(languages) else { return Ok(End::Done) };
    let begun = Instant::now();
    let is_over = Arc::new(AtomicBool::new(false));
    // Seconds since the beginning when it was last known to be alive.
    let alive = Arc::new(AtomicU64::new(0));
    watch_input(paths.base.clone(), is_over.clone(), alive.clone(), begun)?;

    let Rules { when, awake, .. } = search.looking;
    let hold = |charges: bool| {
        let hold = (awake && charges).then(|| KeepAwake::new(Scope::System));
        hold.and_then(|hold| report("keep the computer awake", hold))
    };
    // With the state of the charger, so that a system that refuses is asked once for each.
    let charges = is_charged();
    let held = RefCell::new((charges, hold(charges)));
    let (asked, answer) = (Cell::new(None::<Instant>), Cell::new(true));
    let goes_on = || {
        alive.store(begun.elapsed().as_secs(), Ordering::Relaxed);
        if is_over.load(Ordering::Relaxed) {
            return false;
        }
        if asked.get().is_none_or(|asked| asked.elapsed() > ASK_EVERY) {
            asked.set(Some(Instant::now()));
            let now = now();
            if now.charges != held.borrow().0 {
                held.replace((now.charges, hold(now.charges)));
            }
            answer.set(when.may_go_on(now, begun.elapsed(), pressed));
        }
        answer.get()
    };
    let mut told = None::<Instant>;
    let mut last = String::new();
    let describe = |pictures: &[Pixels]| eye.as_ref()?.describe(pictures);
    let describe = eye.is_some().then_some(&describe as Describe);
    let end = look::look(&rules, &*eyes, describe, &goes_on, &mut |progress, size| {
        last = write(&progress, size);
        if told.is_none_or(|told| told.elapsed() > TELL_EVERY) {
            told = Some(Instant::now());
            // Nobody may listen any more, and then the input is closed too.
            let _ = writeln!(io::stdout(), "{last}");
        }
    })?;
    if !last.is_empty() {
        let _ = writeln!(io::stdout(), "{last}");
    }
    Ok(end)
}

/// The program that has started this one closes the input when nobody should look any longer, and
/// so does the system when that program is gone. A picture can also take forever.
fn watch_input(
    base: PathBuf,
    is_over: Arc<AtomicBool>,
    alive: Arc<AtomicU64>,
    begun: Instant,
) -> io::Result<()> {
    thread::Builder::new().name("input".into()).spawn(move || {
        // Nothing ever comes, so this is the end.
        let _ = io::stdin().read_to_end(&mut Vec::new());
        is_over.store(true, Ordering::Relaxed);
        thread::sleep(LAST_WORDS);
        // The first picture of all takes a minute or two, because the system prepares itself.
        let pardon = Seen::open(&base).and_then(|seen| seen.pardon().map_err(io::Error::other));
        report("end in the middle of a picture", pardon);
        process::exit(1);
    })?;
    thread::Builder::new().name("clock".into()).spawn(move || {
        loop {
            thread::sleep(LAST_WORDS);
            let alive = Duration::from_secs(alive.load(Ordering::Relaxed));
            if begun.elapsed().saturating_sub(alive) > LONGEST {
                nimb_core::log_error!("a picture takes too long");
                process::exit(1);
            }
        }
    })?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn what_was_said_comes_through() {
        let progress = Progress { pictures: 40, videos: 3, seen_pictures: 12, seen_videos: 0 };
        assert_eq!(read(&write(&progress, 5_000_000)), Some(Line::Progress(progress, 5_000_000)));
        assert_eq!(read("full"), Some(Line::End(End::Full)));
        for broken in ["", "1 2 3", "1 2 3 4 x", "-1 2 3 4 5"] {
            assert_eq!(read(broken), None, "{broken}");
        }
    }

    #[test]
    fn only_its_own_argument_starts_it() {
        let started = |arguments: &[&str]| helper(arguments.iter().map(|word| (*word).to_owned()));
        assert_eq!(started(&[]), None);
        assert_eq!(started(&["--demo", ARGUMENT]), None);
    }

    #[test]
    fn nothing_is_looked_at_before_the_user_wants_it() {
        let mut search = Search::default();
        assert!(!is_wanted(&search));
        search.looking.on = true;
        assert!(!is_wanted(&search), "the files are not searched at all");
        search.files.choice = Choice::On;
        assert!(is_wanted(&search));
        let rules = rules(&search, Path::new("/data/base"), false);
        assert_eq!((rules.limit, rules.step), (500_000_000, 2));
        assert_eq!(rules.pictures.as_ref(), Some(&rules.folders));
    }
}
