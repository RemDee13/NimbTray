//! The search window: a sum, the time in a city, the programs, everything of NimbTray itself, and
//! the files, and questions to Wikipedia.
//! It exists only while it is open, and so do its lists and the thread that reads them.

mod files;
mod players;
mod preview;
mod small;
pub mod translator;

pub use files::folders;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs, mem,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

use nimb_clipboard::{Board, Content, paste};
use nimb_core::{
    files::write_atomic,
    layout::Rect,
    quick::QuickButtons,
    search::{
        Assistant, Choice, Display, Engine, Filter, Found, Group, Questions, arrange,
        files::Kind,
        fit::{Fit, Wanted, other_keyboard, plain},
        is_sum,
        memory::Memory,
        place, question, server, translate,
    },
    settings::Modules,
    wheel::{Button, Item},
};
use nimb_pictures::Problem;
use nimb_search::{
    finder::{self, File, News, Shown, State, Text},
    web::{self, Web},
};
use nimb_shell::{DragItem, Event, Permission, Program, Screen};
use nimb_system::zones;
use nimb_ui::{
    Calculator, Load, LookState, PageKind, PageLink, PageLinks, Pages, SearchAct, SearchDay,
    SearchFilter, SearchGroup, SearchKind, SearchLine, SearchRow, SearchTile, SearchView,
    SearchWindow as Window, SettingsPage, Speed, WheelWords,
};
use slint::{
    ComponentHandle, Image, Model, ModelRc, PlatformError, SharedString, Timer, TimerMode, VecModel,
};

use files::Files;
use preview::{Preview, TICK};
use small::{Painter, Pixels, Small};
use translator::{Outcome, Translator};

use crate::{
    calculator::Reply,
    calendar,
    controller::{Controller, later, spoken},
    languages::Languages,
    looking::BASE,
    modules::report,
    quick, search_options,
    signs::Signs,
    wheel,
};

/// What was opened, with the letters that have found it.
const OPENED: &str = "search-opened";
/// How the key of a file begins in it.
const FILE: &str = "file:";
/// Slightly longer than the fading in search.slint.
const HIDE_DELAY: Duration = Duration::from_millis(150);
const COPIED_FOR: Duration = Duration::from_millis(1200);
/// In pixels. A display with small points shows them one to one.
const ICON_SIDE: u32 = 60;
/// Of the same kind: the frame of a video in a row, a picture among others, and a moment below the
/// video that is shown.
const FRAME: (u32, u32) = (168, 100);
const PICTURE: (u32, u32) = (228, 168);
const MOMENT: (u32, u32) = (232, 136);
/// In the place of the icon of a picture.
const FACE: (u32, u32) = (ICON_SIDE, ICON_SIDE);
const ROUND: u32 = 20;
/// So many pictures stand beside each other.
const BESIDE: usize = 5;
/// Of the display above the window, so that it stays in the upper third.
const ABOVE: f64 = 0.2;
const HIGHEST: f64 = 560.0;
/// Between the longest list and the lower edge of the display.
const BELOW: f64 = 40.0;
const MOST_RECENT: usize = 8;
/// Beside the one with the answer.
const MORE_ARTICLES: usize = 2;
/// On Windows the system starts them by a name of their own.
const PROGRAMS_HAVE_FOLDERS: bool = cfg!(target_os = "macos");
/// Nobody types any more then.
const STILL: Duration = Duration::from_millis(700);
/// A translation costs nothing, so it does not wait that long.
const SOON: Duration = Duration::from_millis(300);

pub struct Search {
    open: RefCell<Option<Open>>,
    folder: Option<PathBuf>,
    board: Board,
    hide: Timer,
    copied: Timer,
    /// Runs only if the user wants answers without a key.
    still: Timer,
    /// Runs after a letter of a text that has to be translated.
    soon: Timer,
    /// A sample shows the first file as soon as it is found.
    previews: Cell<bool>,
}

struct Open {
    window: Window,
    screen: Screen,
    /// The upper left corner on the display.
    corner: (f64, f64),
    memory: Memory,
    /// `None` until the thread has read them.
    programs: Option<Vec<Named>>,
    incoming: Receiver<Incoming>,
    sender: Sender<Incoming>,
    asked: Option<Asked>,
    translator: Translator,
    /// The system was asked for its languages, which it can lose at any time.
    knows_ready: bool,
    /// What is left of "translate 100 dollars into euros", which is a sum.
    sum: Option<String>,
    running: Vec<PathBuf>,
    own: Vec<Own>,
    files: Files,
    icons: HashMap<PathBuf, Image>,
    painter: Option<Painter>,
    /// What was drawn, or could not be.
    small: HashMap<Small, Option<Image>>,
    /// What the rows need and nobody has drawn yet.
    missing: Vec<Small>,
    /// Shown instead of the rows.
    preview: Option<Preview>,
    /// The file that the user may say something about.
    doubt: Option<PathBuf>,
    /// One for each row. A caption has nothing to open.
    things: Vec<Option<Thing>>,
    /// The empty field shows what was opened last.
    recent: bool,
    /// The user has chosen a row, so it stays the chosen one.
    steered: bool,
    /// Return came before the programs. The value is true with the key for the second thing.
    waits: Option<bool>,
}

/// What other threads have found.
enum Incoming {
    Programs(Vec<Program>),
    /// To this question.
    Answer(String, Result<web::Reply, Problem>),
    News(News),
    Small(Small, Option<Pixels>),
    /// The base knows now that a picture shows something else.
    Corrected,
    Translated(Outcome),
    /// The languages of the system that are on this computer.
    Ready(Vec<String>),
    /// Whether the system can read this language aloud.
    Voice(String, bool),
}

/// A question that has gone to Wikipedia.
struct Asked {
    text: String,
    /// `None` until it is there.
    came: Option<Result<web::Reply, Problem>>,
}

struct Named {
    /// As [`plain`] writes them.
    names: Vec<String>,
    program: Program,
}

/// A page, a setting or a button of NimbTray.
struct Own {
    name: String,
    row: SearchRow,
    thing: Thing,
}

#[derive(Debug, Clone, PartialEq)]
enum Thing {
    Program(PathBuf),
    /// With the name of the setting, if it is not the page itself.
    Setting(SettingsPage, String),
    Page(PageKind),
    Button(Item),
    Sum(Reply),
    Time(String),
    /// Goes to Wikipedia.
    Ask,
    /// Goes to the browser.
    Web(String),
    /// A text to copy, and the address of its article.
    Fact(String, String),
    Article(String, String),
    Translation(String),
    /// It is not there yet.
    Translating,
    /// Nothing came of it, and here is the address where the browser translates.
    Again(String),
    /// Gets these languages, or opens the browser. Without an address it cannot help either.
    Download(Vec<&'static str>, String),
    /// They are on their way.
    Loading(String),
    /// There is no room for them on the disk.
    NoRoom(String),
    File(PathBuf, State),
    /// Beside each other in one row.
    Pictures(Vec<(PathBuf, State)>),
    /// With the seconds when it shows what was typed.
    Video(PathBuf, State, Vec<u32>),
    /// With the line that was found in it.
    Text(PathBuf, State, String),
    /// Lets NimbTray look into something.
    Allow(Permission),
    /// Looks at the pictures and videos without waiting for the user to go away.
    Look,
}

/// Where a row comes from.
enum Source {
    Program(usize),
    Own(usize),
    File(File),
    Text(Text),
    /// With words on it, or a video.
    Shown(Shown),
    Pictures(Vec<Shown>),
}

impl Source {
    /// So many files are in the row.
    fn count(&self) -> usize {
        if let Self::Pictures(pictures) = self { pictures.len() } else { 1 }
    }
}

type Line = (SearchRow, Option<Thing>);
type After = Box<dyn FnOnce(&Rc<Controller>)>;

impl Thing {
    /// For [`Memory`]. `None` for an answer, which is another one tomorrow.
    fn key(&self) -> Option<String> {
        Some(match self {
            Self::Program(path) => format!("program:{}", path.to_str()?),
            Self::Setting(page, name) => format!("setting:{page:?}:{name}"),
            Self::Page(page) => format!("page:{page:?}"),
            Self::Button(item) => format!("button:{item}"),
            Self::File(path, _) | Self::Text(path, ..) | Self::Video(path, ..) => {
                format!("{FILE}{}", path.to_str()?)
            }
            Self::Sum(_)
            | Self::Time(_)
            | Self::Ask
            | Self::Web(_)
            | Self::Fact(..)
            | Self::Article(..)
            | Self::Translation(_)
            | Self::Translating
            | Self::Again(_)
            | Self::Download(..)
            | Self::Loading(_)
            | Self::NoRoom(_)
            | Self::Allow(_)
            | Self::Look
            | Self::Pictures(_) => return None,
        })
    }
}

impl Search {
    pub fn new(folder: Option<PathBuf>, board: Board) -> Self {
        Self {
            open: RefCell::default(),
            folder,
            board,
            hide: Timer::default(),
            copied: Timer::default(),
            still: Timer::default(),
            soon: Timer::default(),
            previews: Cell::new(false),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.borrow().is_some()
    }

    pub fn toggle(&self, controller: &Rc<Controller>) {
        if self.is_open() {
            self.close(controller, None);
        } else {
            report("open the search", self.show(controller));
        }
    }

    /// Types a text for the user, which only a sample does.
    pub fn find(&self, controller: &Rc<Controller>, text: &str, previews: bool) {
        self.previews.set(previews);
        self.change(|open| {
            open.window.set_query(text.into());
            open.window.invoke_go_to_end();
            open.edited(controller);
        });
    }

    fn show(&self, controller: &Rc<Controller>) -> Result<(), PlatformError> {
        let rest = controller.rest().window();
        let screen = match controller.settings().search.display {
            Display::Pointer => nimb_shell::pointer(rest).map(|(screen, _, _)| screen),
            Display::Main => nimb_shell::main_screen(rest),
        };
        let Some(screen) = screen else { return Ok(()) };
        let sample = controller.shows_samples();
        let window = Window::new()?;
        controller.dress(&window.global());
        window.set_fades_itself(!nimb_shell::FADES_WINDOWS);
        window.set_command(if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" }.into());
        window.set_rows(ModelRc::new(VecModel::<SearchRow>::default()));
        let theme = controller.theme();
        nimb_shell::set_bubbles(window.window(), theme.is_glass().into(), theme.is_dark());

        let wide = f64::from(window.get_wide());
        let y = screen.top_inset + (screen.height - screen.top_inset) * ABOVE;
        // Beside the screen a sample is in nobody's way. One point of it has to be visible.
        let x = if sample { screen.width - 1.0 } else { (screen.width - wide) / 2.0 };
        window.set_most_high((screen.height - y - BELOW).min(HIGHEST) as f32);

        let (sender, incoming) = mpsc::channel();
        look(&window, &sender, "programs", || Incoming::Programs(nimb_shell::programs()));
        let tell = teller(&window, &sender);
        let rules = controller.settings().search.clone();
        let files =
            Files::new(&rules, self.folder.as_deref(), move |news| tell(Incoming::News(news)));
        let tell = teller(&window, &sender);
        let painter = Painter::start(move |small, picture| tell(Incoming::Small(small, picture)));

        let remembers = controller.settings().search.remember;
        let open = Open {
            screen,
            corner: (x, y),
            memory: self.memory().filter(|_| remembers).unwrap_or_default(),
            programs: None,
            incoming,
            sender,
            asked: None,
            translator: Translator::new(
                spoken(controller.settings().language),
                controller.languages().store().clone(),
            ),
            knows_ready: false,
            sum: None,
            running: nimb_shell::running_programs(),
            own: own(controller, &window),
            files,
            icons: HashMap::new(),
            painter,
            small: HashMap::new(),
            missing: Vec::new(),
            preview: None,
            doubt: None,
            things: Vec::new(),
            recent: false,
            steered: false,
            waits: None,
            window: window.clone_strong(),
        };
        open.fit();
        nimb_ui::settle(window.window());
        connect(controller, &window);
        let weak = Rc::downgrade(controller);
        controller.modules().calculator.welcome(move || {
            later(&weak, |controller| controller.search().refresh(controller));
        });
        controller.languages().forget_troubles();
        self.hide.stop();
        self.open.replace(Some(open));

        nimb_shell::set_opacity(window.window(), 0.0);
        nimb_shell::prepare_banner(window.window());
        window.show()?;
        if !sample {
            nimb_shell::once_there(&window, |window| {
                nimb_shell::watch_presses(window.window(), true);
                nimb_shell::take_keyboard(window.window());
            });
        }
        window.invoke_begin();
        window.set_open(true);
        Ok(())
    }

    pub fn hide(&self, controller: &Controller) {
        self.still.stop();
        self.soon.stop();
        controller.modules().calculator.dismiss();
        // Hiding a window that is already hidden is harmless.
        let _ = self.open.take().map(|open| open.window.hide());
    }

    /// `after` runs when the window is gone, and the application in front has the keyboard again.
    fn close(&self, controller: &Rc<Controller>, after: Option<After>) {
        // Nobody wants to hear a video that is gone.
        self.change(|open| {
            if let Some(preview) = &open.preview {
                preview.mute();
            }
        });
        let open = self.open.borrow();
        // It may be closing already, and what comes after that must not be forgotten.
        let Some(open) = open.as_ref().filter(|_| !self.hide.running()) else { return };
        nimb_shell::watch_presses(open.window.window(), false);
        open.window.set_open(false);
        let weak = Rc::downgrade(controller);
        let after = RefCell::new(after);
        self.hide.start(TimerMode::SingleShot, controller.takes(HIDE_DELAY), move || {
            let Some(controller) = weak.upgrade() else { return };
            controller.search().remember_language(&controller);
            controller.search().hide(&controller);
            controller.looking().look_again(&controller);
            if let Some(after) = after.take() {
                after(&controller);
            }
        });
    }

    fn change(&self, action: impl FnOnce(&mut Open)) {
        if let Some(open) = &mut *self.open.borrow_mut() {
            action(open);
        }
    }

    /// Something has come after the user has typed.
    fn refresh(&self, controller: &Controller) {
        self.change(|open| open.fill(controller));
    }

    /// The other process has looked at more pictures.
    pub fn show_looking(&self, controller: &Controller) {
        self.change(|open| {
            if open.things.contains(&Some(Thing::Look)) {
                open.fill(controller);
            }
        });
    }

    /// Opens the window with a text in it.
    pub fn open_with(&self, controller: &Rc<Controller>, text: &str) {
        if !self.is_open() {
            report("open the search", self.show(controller));
        }
        self.find(controller, text, false);
    }

    /// A language is on its way, or there.
    pub fn show_languages(&self, controller: &Controller) {
        self.change(|open| {
            if open.translator.try_again(controller.languages()) {
                open.translate(controller);
            }
            if open.translator.is_on() {
                open.fill(controller);
            }
        });
    }

    /// Whether the user sees what becomes of these languages.
    pub fn waits_for(&self, languages: &[&str]) -> bool {
        let open = self.open.borrow();
        let missing = open.as_ref().and_then(|open| open.translator.missing());
        missing.is_some_and(|codes| codes.iter().any(|code| languages.contains(code)))
    }

    fn arrive(&self, controller: &Rc<Controller>) {
        let (mut press, mut preview) = (None, None);
        self.change(|open| {
            match open.incoming.try_recv() {
                Ok(Incoming::Programs(programs)) => {
                    open.programs = Some(programs.into_iter().map(Named::from).collect());
                }
                Ok(Incoming::News(news)) => open.files.arrive(news),
                Ok(Incoming::Small(small, picture)) => return open.paint(small, picture),
                Ok(Incoming::Corrected) => {
                    if let Some(wanted) = Wanted::new(&open.window.get_query()) {
                        open.files.ask_again(&wanted, &controller.settings().search.groups);
                    }
                    return;
                }
                Ok(Incoming::Answer(text, answer)) => {
                    // The user may have asked something else since then.
                    let asked = open.asked.as_mut().filter(|asked| asked.text == text);
                    let Some(asked) = asked else { return };
                    asked.came = Some(answer);
                }
                Ok(Incoming::Translated(outcome)) => {
                    let rules = controller.settings().search.translate.clone();
                    if !open.translator.arrive(outcome, &rules, controller.languages()) {
                        // Nobody has pressed Return for a page in the browser.
                        open.waits = None;
                    }
                    if !self.soon.running() {
                        open.translate(controller);
                    }
                    open.look_for_voice();
                    open.look_for_languages();
                }
                Ok(Incoming::Ready(ready)) => {
                    if controller.languages().hear_system(ready) {
                        let rules = controller.settings().search.translate.clone();
                        open.translator.sort(&rules, controller.languages());
                    }
                }
                Ok(Incoming::Voice(language, speaks)) => open.translator.speaks(language, speaks),
                Err(_) => return,
            }
            open.fill(controller);
            if open.is_ready() {
                press = open.waits.take();
            }
            if self.previews.get() {
                preview = open.window.get_rows().iter().position(|row| row.previews);
            }
        });
        if preview.is_some() {
            self.previews.set(false);
            self.show_preview(controller, preview);
            self.play(controller);
        }
        if let Some(other) = press {
            self.press(controller, None, other);
        }
    }

    /// Does what the row is for, or the chosen one without an `index`.
    fn press(&self, controller: &Rc<Controller>, index: Option<usize>, other: bool) {
        // The second half of a double press.
        if self.hide.running() {
            return;
        }
        let mut thing = None;
        let mut shown = None;
        self.change(|open| {
            shown = open.preview.as_ref().map(|preview| (preview.path.clone(), preview.second()));
            let index = index.or_else(|| usize::try_from(open.window.get_chosen()).ok());
            // The row that was pressed is the chosen one now, and so is the picture in it.
            thing = index.and_then(|index| open.thing(index));
            let answers = matches!(
                thing,
                Some(
                    Thing::Sum(_)
                        | Thing::Time(_)
                        | Thing::Fact(..)
                        | Thing::Article(..)
                        | Thing::Translation(_)
                        | Thing::Again(_)
                        | Thing::Download(..)
                        | Thing::Loading(_)
                        | Thing::NoRoom(_)
                )
            );
            let is_early = !open.is_ready() && !open.steered && !answers;
            if is_early || thing == Some(Thing::Translating) {
                // Something better may be about to come.
                open.waits = Some(other);
                thing = None;
            }
        });
        let Some(thing) = thing else { return };
        if let Some((path, second)) = shown {
            // The user has seen it here, and wants the application now.
            return self.open_shown(controller, thing, path, second);
        }
        if let (Thing::Video(path, State::Here, times), false) = (&thing, other)
            && !times.is_empty()
            && !players::takes_time(path)
        {
            // Other applications begin at the beginning.
            self.remember(controller, &thing);
            return self.show_preview(controller, index);
        }
        // A download stays in the folder of the sample.
        let inside = !other && matches!(thing, Thing::Download(..) | Thing::Again(_));
        if controller.shows_samples() && !inside {
            return println!("a sample opens nothing: {thing:?}");
        }
        if thing == Thing::Ask && !other {
            return self.change(|open| open.ask(controller));
        }
        self.remember(controller, &thing);
        self.act(controller, thing, other);
    }

    fn open_shown(&self, controller: &Rc<Controller>, thing: Thing, path: PathBuf, second: u32) {
        if controller.shows_samples() {
            return println!("a sample opens nothing: {thing:?} at {second}");
        }
        self.remember(controller, &thing);
        let is_open = matches!(thing, Thing::Video(..)) && players::open_at(&path, second);
        if !is_open {
            open_file(&path, false);
        }
        self.close(controller, None);
    }

    /// Shows a file in the window, the chosen one without an `index`.
    fn show_preview(&self, controller: &Rc<Controller>, index: Option<usize>) {
        let is_quiet = controller.shows_samples();
        self.change(|open| {
            let index = index.or_else(|| usize::try_from(open.window.get_chosen()).ok());
            if let Some(index) = index {
                open.show_preview(index, is_quiet);
            }
        });
    }

    fn end_preview(&self, controller: &Controller) {
        self.change(|open| {
            open.end_preview();
            open.fill(controller);
        });
    }

    /// Starts the video or stops it. A timer runs only while it plays.
    fn play(&self, controller: &Rc<Controller>) {
        let weak = Rc::downgrade(controller);
        self.change(|open| {
            let Some(preview) = &open.preview else { return };
            if !preview.toggle(&open.window) {
                return preview.tick.stop();
            }
            preview.tick.start(TimerMode::Repeated, TICK, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.search().change(|open| {
                        let Some(preview) = &open.preview else { return };
                        if !preview.follow(&open.window) {
                            preview.tick.stop();
                        }
                    });
                }
            });
        });
    }

    /// The user says that a picture or a video shows something else.
    fn correct(&self) {
        let Some(base) = self.folder.as_ref().map(|folder| folder.join(BASE)) else { return };
        self.change(|open| {
            open.window.set_doubts(false);
            let Some(wanted) = Wanted::new(&open.window.get_query()) else { return };
            let Some(path) = open.doubt.take() else { return };
            look(&open.window, &open.sender, "correct", move || {
                report("correct the base", finder::is_wrong(&base, &path, &wanted));
                Incoming::Corrected
            });
        });
    }

    /// Asks without a key when nobody types any more.
    fn ask_soon(&self, controller: &Rc<Controller>, query: &str) {
        self.still.stop();
        let at_once = controller.settings().search.questions == Questions::AtOnce;
        if !at_once || question::read(query).is_none() {
            return;
        }
        let weak = Rc::downgrade(controller);
        self.still.start(TimerMode::SingleShot, STILL, move || {
            if let Some(controller) = weak.upgrade() {
                controller.search().change(|open| {
                    if open.things.contains(&Some(Thing::Ask)) {
                        open.ask(&controller);
                    }
                });
            }
        });
    }

    /// Translates when nobody types any more.
    fn translate_soon(&self, controller: &Rc<Controller>) {
        let weak = Rc::downgrade(controller);
        self.soon.start(TimerMode::SingleShot, SOON, move || {
            if let Some(controller) = weak.upgrade() {
                controller.search().change(|open| open.translate(&controller));
            }
        });
    }

    /// Does something with the languages below the translation.
    fn change_language(
        &self,
        controller: &Controller,
        change: impl FnOnce(&mut Translator, &translate::Translate, &Languages),
    ) {
        let rules = controller.settings().search.translate.clone();
        self.change(|open| {
            change(&mut open.translator, &rules, controller.languages());
            open.waits = None;
            open.translate(controller);
            open.fill(controller);
        });
    }

    /// The next time, the languages that were used last are the first ones.
    fn remember_language(&self, controller: &Rc<Controller>) {
        let open = self.open.borrow();
        let used = open.as_ref().and_then(|open| open.translator.used()).map(str::to_owned);
        drop(open);
        if let Some(language) = used {
            controller.edit_settings(|settings| settings.search.translate.remember(&language));
        }
    }

    /// Reads the translation aloud, or stops that.
    fn say(&self, controller: &Controller) {
        let open = self.open.borrow();
        let Some(translator) = open.as_ref().map(|open| &open.translator) else { return };
        let Some((text, language)) = translator.done() else { return };
        if controller.shows_samples() {
            return println!("a sample says nothing: {text:?} in {language}");
        }
        let (text, language) = (text.to_owned(), language.to_owned());
        let session = translator.session();
        // The first time, the system looks for its voices.
        let say = move || {
            session.say(&text, &language);
        };
        report("read a translation", thread::Builder::new().name("say".into()).spawn(say));
    }

    fn act(&self, controller: &Rc<Controller>, thing: Thing, other: bool) {
        let open = self.open.borrow();
        let query = open.as_ref().map(|open| open.window.get_query()).unwrap_or_default();
        let sum = open.as_ref().and_then(|open| open.sum.clone());
        drop(open);
        // Of a sum, the page of the calculator wants only the numbers.
        let query = sum.map_or(query, SharedString::from);
        let after: Option<After> = match thing {
            Thing::Program(path) => {
                open_file(&path, other && PROGRAMS_HAVE_FOLDERS);
                None
            }
            Thing::Setting(page, _) => {
                Some(Box::new(move |controller| controller.open_settings(Some(page))))
            }
            Thing::Page(page) => Some(Box::new(move |controller| controller.open_page(page))),
            Thing::Button(item) => {
                Some(Box::new(move |controller| quick::press(controller, &item)))
            }
            Thing::Sum(_) if other => Some(Box::new(move |controller| {
                let page = controller.panel().global::<Calculator>();
                page.set_text(query.clone());
                controller.open_page(PageKind::Calculator);
                page.invoke_typed(query);
            })),
            Thing::Time(_) if other => {
                Some(Box::new(|controller| controller.open_page(PageKind::World)))
            }
            Thing::Translation(text) => {
                let inserts = controller.settings().search.translate.inserts != other;
                if !inserts || !nimb_shell::TYPES {
                    self.copy(Content::text(text));
                    None
                } else {
                    if !nimb_shell::keys_allowed() {
                        // The system asks for the permission now, and nothing is lost meanwhile.
                        self.copy(Content::text(&text));
                    }
                    Some(Box::new(move |controller| {
                        let weak = Rc::downgrade(controller);
                        wheel::type_soon(&weak, move || nimb_shell::type_text(&text));
                    }))
                }
            }
            Thing::Again(address)
            | Thing::Download(_, address)
            | Thing::Loading(address)
            | Thing::NoRoom(address)
                if other && !address.is_empty() =>
            {
                open_address(&address);
                None
            }
            // The window stays and shows how far it is.
            Thing::Download(languages, _) => {
                return controller.languages().get(controller, &languages, &query);
            }
            Thing::Again(_) => return self.change(|open| open.translate_again(controller)),
            Thing::NoRoom(_) => {
                if !nimb_shell::open_storage() {
                    eprintln!("cannot open the settings of the system");
                }
                None
            }
            // It cannot be copied before it is there.
            Thing::Sum(Reply::Waits) | Thing::Translating | Thing::Loading(_) => return,
            Thing::Sum(Reply::Answer(text)) => {
                controller.modules().calculator.keep(&query);
                self.copy(Content::text(text));
                None
            }
            Thing::Ask => {
                open_address(&controller.settings().search.engine.address(&query));
                None
            }
            Thing::Web(address) => {
                open_address(&address);
                None
            }
            Thing::Fact(_, address) if other => {
                open_address(&address);
                None
            }
            Thing::Article(_, address) if !other => {
                open_address(&address);
                None
            }
            Thing::Time(text) | Thing::Fact(text, _) | Thing::Article(text, _) => {
                self.copy(Content::text(text));
                None
            }
            Thing::File(_, State::Away)
            | Thing::Text(_, State::Away, _)
            | Thing::Video(_, State::Away, _) => {
                return self.change(|open| open.window.invoke_refuse());
            }
            Thing::Video(path, _, times) if !other && !times.is_empty() => {
                let tile = self.open.borrow().as_ref().map(|open| open.window.get_tile());
                let tile = tile.and_then(|tile| usize::try_from(tile).ok()).unwrap_or(0);
                let second = times.get(tile).copied().unwrap_or(times[0]);
                if !players::open_at(&path, second) {
                    open_file(&path, false);
                }
                None
            }
            Thing::File(path, _) | Thing::Text(path, ..) | Thing::Video(path, ..) => {
                open_file(&path, other);
                None
            }
            // One of them was chosen before.
            Thing::Pictures(_) => return,
            Thing::Allow(permission) => {
                self.allow(controller, permission);
                None
            }
            // The window stays and shows how far it is.
            Thing::Look => return controller.looking().start_now(controller),
        };
        self.close(controller, after);
    }

    /// Asks the system for the folders of the user. It does that once, and later the user can
    /// change it only in its settings.
    fn allow(&self, controller: &Rc<Controller>, permission: Permission) {
        if permission == Permission::Folders {
            search_options::allow_folders(controller, || {});
        } else if !nimb_shell::open_permission(permission) {
            eprintln!("cannot open the settings of the system");
        }
    }

    /// Whether something that was opened is remembered.
    pub fn remembers(&self) -> bool {
        self.path().is_some_and(|path| path.exists())
    }

    pub fn forget(&self) {
        if let Some(path) = self.path().filter(|path| path.exists()) {
            report("forget what was opened", fs::remove_file(path));
        }
    }

    fn copy(&self, content: Content) -> bool {
        report("copy what was found", paste::put(&self.board, &content)).is_some()
    }

    /// Copies the chosen row and stays.
    fn copy_chosen(&self, controller: &Rc<Controller>, only_path: bool) {
        let open = self.open.borrow();
        let content = open.as_ref().and_then(|open| {
            let path = || open.path_of_chosen()?.to_str().map(Content::text);
            if only_path { path() } else { open.content_of_chosen() }
        });
        drop(open);
        if content.is_none_or(|content| !self.copy(content)) {
            return;
        }
        self.change(|open| open.window.set_copied(true));
        let weak = Rc::downgrade(controller);
        self.copied.start(TimerMode::SingleShot, COPIED_FOR, move || {
            if let Some(controller) = weak.upgrade() {
                controller.search().change(|open| open.window.set_copied(false));
            }
        });
    }

    /// Shows only one kind of what fits, or everything.
    fn pick(&self, controller: &Rc<Controller>, filter: Filter) {
        self.change(|open| {
            if !open.files.is_on() || open.files.filter == filter {
                return;
            }
            open.files.filter = filter;
            open.edited(controller);
        });
    }

    fn next_filter(&self, controller: &Rc<Controller>, forward: bool) {
        let filters = Filter::ALL;
        let now = self.open.borrow().as_ref().map(|open| open.files.filter);
        let now = filters.iter().position(|filter| Some(*filter) == now).unwrap_or(0);
        let step = if forward { 1 } else { filters.len() - 1 };
        self.pick(controller, filters[(now + step) % filters.len()]);
    }

    fn path(&self) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(OPENED))
    }

    fn memory(&self) -> Option<Memory> {
        // Without the file nothing was opened yet.
        Some(Memory::read(&fs::read_to_string(self.path()?).ok()?))
    }

    fn remember(&self, controller: &Controller, thing: &Thing) {
        let (Some(key), Some(path)) = (thing.key(), self.path()) else { return };
        if !controller.settings().search.remember {
            return;
        }
        self.change(|open| {
            let wanted = Wanted::new(&open.window.get_query());
            open.memory.remember(&key, wanted.as_ref().map(Wanted::text).unwrap_or_default());
            let kept = write_atomic(&path, open.memory.write().as_bytes());
            report("remember what was opened", kept);
        });
    }
}

impl From<Program> for Named {
    /// The system shows a name in the language of the user, and some know only the other one.
    fn from(program: Program) -> Self {
        let file = program.path.file_stem().and_then(|name| name.to_str());
        let file = file.filter(|_| cfg!(target_os = "macos"));
        let mut names = vec![plain(&program.name)];
        names.extend(file.map(plain).filter(|name| *name != names[0]));
        Self { names, program }
    }
}

impl Open {
    /// Gives the window its size and its place.
    fn fit(&self) {
        let (width, height) = (self.window.get_wide(), self.window.get_high());
        let (width, height) = (width.into(), height.into());
        let (x, y) = self.corner;
        nimb_shell::place_on(self.window.window(), &self.screen, Rect { x, y, width, height });
        let glass = Rect { x: 0.0, y: 0.0, width, height };
        nimb_shell::move_bubble(self.window.window(), 0, glass, self.window.get_radius().into());
        if let Some(preview) = &self.preview {
            preview.place(&self.window);
        }
    }

    /// What is in a row. Of several pictures it is the chosen one.
    fn thing(&self, index: usize) -> Option<Thing> {
        let thing = self.things.get(index)?.as_ref()?;
        if let Thing::Pictures(pictures) = thing {
            let (path, state) = pictures.get(usize::try_from(self.window.get_tile()).ok()?)?;
            return Some(Thing::File(path.clone(), *state));
        }
        Some(thing.clone())
    }

    fn show_preview(&mut self, index: usize, is_quiet: bool) {
        let Some(row) = self.window.get_rows().row_data(index).filter(|row| row.previews) else {
            return;
        };
        let (path, times) = match self.thing(index) {
            Some(Thing::Video(path, State::Here, times)) => (path, times),
            Some(Thing::File(path, State::Here) | Thing::Text(path, State::Here, _)) => {
                (path, Vec::new())
            }
            _ => return,
        };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
        let name = name.unwrap_or_default();
        let is_video = Kind::of_file(&name) == Kind::Video && nimb_shell::PLAYS_VIDEOS;
        let folder = path.parent().map(nimb_shell::folder_name).unwrap_or_default();
        let row = SearchRow { title: name.into(), note: folder.into(), ..row };
        self.choose(Some(index));
        self.steered = true;
        self.missing.clear();
        for (tile, second) in times.iter().enumerate() {
            let Some(shown) = row.tiles.row_data(tile) else { break };
            let picture = self.small(&path, Some(*second), MOMENT);
            row.tiles.set_row_data(tile, SearchTile { picture, ..shown });
        }
        self.draw();
        self.end_preview();
        self.window.set_opens_at_time(is_video && players::takes_time(&path));
        let tile = usize::try_from(self.window.get_tile()).unwrap_or(0);
        self.preview = Preview::open(&self.window, path, is_video, row, (times, tile));
        if let Some(preview) = self.preview.as_ref().filter(|_| is_quiet) {
            preview.mute();
        }
    }

    fn end_preview(&mut self) {
        if self.preview.take().is_some() {
            self.window.set_view(SearchView::Rows);
            self.window.set_playing(false);
        }
    }

    /// To another picture or time in the chosen row, or in the video that is shown.
    fn step_tile(&mut self, step: i32) {
        if let Some(preview) = &self.preview {
            if let Some(tile) = preview.next(&self.window, step) {
                preview.go_to(&self.window, tile);
            }
            return;
        }
        let Some(index) = usize::try_from(self.window.get_chosen()).ok() else { return };
        let tiles = self.window.get_rows().row_data(index).map_or(0, |row| row.tiles.row_count());
        let next = self.window.get_tile() + step;
        if usize::try_from(next).is_ok_and(|next| next < tiles) {
            self.steered = true;
            self.window.set_tile(next);
        }
    }

    /// Without an `index`, it is a time of the video that is shown.
    fn pick_tile(&mut self, index: Option<usize>, tile: usize) {
        match (index, &self.preview) {
            (Some(index), _) => {
                self.steered = true;
                self.choose(Some(index));
                self.window.set_tile(tile.try_into().unwrap_or(0));
            }
            (None, Some(preview)) => preview.go_to(&self.window, tile),
            (None, None) => {}
        }
    }

    /// The right button of the mouse, on something that was found by what it shows.
    fn doubt(&mut self, index: usize, tile: usize) {
        self.pick_tile(Some(index), tile);
        self.doubt = match self.thing(index) {
            Some(Thing::File(path, _) | Thing::Video(path, ..)) => Some(path),
            _ => None,
        };
        self.window.set_doubts(self.doubt.is_some());
    }

    /// The small picture, or an empty one until it is drawn.
    fn small(&mut self, path: &Path, second: Option<u32>, size: (u32, u32)) -> Image {
        let radius = if size == FACE { ROUND / 2 } else { ROUND };
        let small = Small { path: path.to_owned(), second, size, radius };
        if let Some(picture) = self.small.get(&small) {
            return picture.clone().unwrap_or_default();
        }
        self.missing.push(small);
        Image::default()
    }

    /// Asks for everything that the rows are still without.
    fn draw(&mut self) {
        let missing = std::mem::take(&mut self.missing);
        if let Some(painter) = self.painter.as_ref().filter(|_| !missing.is_empty()) {
            painter.paint(missing);
        }
    }

    /// Puts a picture into its rows, without a look at anything else.
    fn paint(&mut self, small: Small, picture: Option<Pixels>) {
        let picture = picture.map(Image::from_rgba8_premultiplied);
        if let Some(picture) = &picture {
            let fill = |tiles: &ModelRc<SearchTile>, place: usize| {
                if let Some(tile) = tiles.row_data(place) {
                    tiles.set_row_data(place, SearchTile { picture: picture.clone(), ..tile });
                }
            };
            let rows = self.window.get_rows();
            for (index, thing) in self.things.iter().enumerate() {
                let Some(row) = rows.row_data(index) else { break };
                match thing {
                    Some(Thing::Pictures(files)) if small.size == PICTURE => {
                        let own = files.iter().position(|(path, _)| *path == small.path);
                        own.into_iter().for_each(|place| fill(&row.tiles, place));
                    }
                    Some(Thing::Video(path, ..)) if small.size == FRAME && *path == small.path => {
                        rows.set_row_data(index, SearchRow { picture: picture.clone(), ..row });
                    }
                    Some(Thing::File(path, _) | Thing::Text(path, ..))
                        if small.size == FACE && *path == small.path =>
                    {
                        rows.set_row_data(index, SearchRow { picture: picture.clone(), ..row });
                    }
                    _ => {}
                }
            }
            if self.preview.as_ref().is_some_and(|shown| shown.path == small.path)
                && small.size == MOMENT
                && let Some(Thing::Video(_, _, times)) = self.chosen().map(|(_, thing)| thing)
                && let Some(place) = times.iter().position(|time| Some(*time) == small.second)
            {
                fill(&self.window.get_preview().tiles, place);
            }
        }
        self.small.insert(small, picture);
    }

    fn edited(&mut self, controller: &Rc<Controller>) {
        self.recent = false;
        self.steered = false;
        self.waits = None;
        self.window.set_copied(false);
        self.window.set_tile(0);
        self.end_preview();
        if let Some(wanted) = Wanted::new(&self.window.get_query()) {
            self.files.ask(&wanted, &controller.settings().search.groups);
        } else {
            self.files.filter = Filter::All;
        }
        self.read_wish(controller);
        self.fill(controller);
        self.window.invoke_go_to_top();
        controller.search().ask_soon(controller, &self.window.get_query());
    }

    /// Finds out whether the text is a wish for a translation.
    fn read_wish(&mut self, controller: &Rc<Controller>) {
        let rules = controller.settings().search.clone();
        let wish = translate::read(&self.window.get_query()).filter(|_| rules.translate.on);
        let (sum, wish) = match wish {
            // "translate 100 dollars into euros"
            Some(wish)
                if rules.answers
                    && wish.to.is_none()
                    && wish.text.contains(|letter: char| letter.is_ascii_digit())
                    && self.sum(controller, &wish.text).is_some() =>
            {
                (Some(wish.text), None)
            }
            wish => (None, wish),
        };
        self.sum = sum;
        self.translator.wants(wish, &rules.translate, controller.languages());
        if !self.translator.is_on() {
            controller.search().soon.stop();
        } else if self.translator.works() {
            controller.search().translate_soon(controller);
        } else {
            self.translate(controller);
        }
    }

    /// Asks the system for the translation that is still missing.
    fn translate(&mut self, controller: &Controller) {
        let Some(request) = self.translator.next() else { return };
        let session = self.translator.session();
        let rules = controller.settings().search.translate.clone();
        let (home, languages) = (self.translator.home().to_owned(), controller.languages());
        let ready: Vec<_> = languages.installed().iter().map(|one| one.code.clone()).collect();
        let work = move || translator::work(&session, &request, &rules, &home, &ready);
        if self.translator.works() {
            let work = move || Incoming::Translated(work());
            look(&self.window, &self.sender, "translate", work);
        } else {
            let rules = &controller.settings().search.translate;
            self.translator.arrive(work(), rules, languages);
        }
    }

    /// The same text once more.
    fn translate_again(&mut self, controller: &Controller) {
        self.translator.forget();
        self.translate(controller);
        self.fill(controller);
    }

    /// Asks the system once which of its languages are here. It comes after the first translation,
    /// because it takes half a second.
    fn look_for_languages(&mut self) {
        if !nimb_translate::has_system() || mem::replace(&mut self.knows_ready, true) {
            return;
        }
        let session = self.translator.session();
        look(&self.window, &self.sender, "languages", move || {
            Incoming::Ready(translator::of_system(&session))
        });
    }

    fn look_for_voice(&self) {
        if let Some(language) = self.translator.voice() {
            let session = self.translator.session();
            look(&self.window, &self.sender, "voice", move || {
                let speaks = session.speaks(&language);
                Incoming::Voice(language, speaks)
            });
        }
    }

    /// Shows what fits the text now.
    fn fill(&mut self, controller: &Controller) {
        // The rows below a video wait until it is gone.
        if self.preview.is_some() {
            return;
        }
        self.missing.clear();
        self.doubt = None;
        self.window.set_doubts(false);
        let query = self.window.get_query();
        let chosen = usize::try_from(self.window.get_chosen()).ok();
        let chosen = chosen.and_then(|index| self.things.get(index).cloned().flatten());
        let wanted = Wanted::new(&query);
        // Then nobody looks for a file or for an answer from the internet.
        let is_wish = self.translator.is_alone();
        let lines = match &wanted {
            None if self.recent => self.last_opened(),
            None => Vec::new(),
            Some(wanted) => {
                let all = self.files.filter == Filter::All;
                let mut lines = Vec::new();
                if all {
                    let rules = &controller.settings().search.translate;
                    lines.extend(self.translator.lines(rules, controller.languages()));
                }
                if all && lines.is_empty() {
                    lines.extend(self.answer());
                    if controller.settings().search.answers {
                        let sum = self.sum.as_deref().unwrap_or(&query);
                        lines.extend(self.sum(controller, sum));
                        lines.extend(self.time(controller, &query));
                    }
                }
                lines.extend(self.found(controller, wanted));
                let mut known = self.programs.is_some() && self.files.knows_all(wanted);
                if lines.is_empty() && !is_wish {
                    (lines, known) = self.retyped(controller, &query, known);
                }
                // A question is for the internet.
                let is_question = is_wish || question::read(&query).is_some();
                if lines.is_empty() && known && !(all && is_question) {
                    let group = SearchGroup::Nothing;
                    lines.push(caption(SearchRow { group, ..SearchRow::default() }));
                    lines.extend(unseen(controller));
                }
                lines.extend(self.closed());
                if all && !is_wish {
                    lines.extend(self.internet(controller, &query));
                    lines.extend(offer(controller));
                }
                lines
            }
        };
        let has_tabs = wanted.is_some() && self.files.is_on() && !is_wish;
        let tabs = if has_tabs { self.files.tabs() } else { vec![] };
        self.window.set_translates(self.translator.is_on());
        let is_languages = |(row, _): &Line| row.line == SearchLine::Languages;
        self.window.set_has_languages(lines.iter().any(is_languages));
        let filter = tabs.iter().zip(Filter::ALL).find(|(_, own)| *own == self.files.filter);
        self.window.set_filter(filter.map(|(tab, _)| tab.filter).unwrap_or_default());
        self.window.set_tabs(ModelRc::new(VecModel::from(tabs)));
        let (rows, things): (Vec<_>, Vec<_>) = lines.into_iter().unzip();
        self.things = things;
        quick::follow(&self.window.get_rows(), rows);
        let first = || self.things.iter().position(Option::is_some);
        let same = chosen.filter(|_| self.steered);
        let same = same
            .and_then(|thing| self.things.iter().position(|other| other.as_ref() == Some(&thing)));
        if same.is_none() {
            self.window.set_tile(0);
        }
        self.choose(same.or_else(first));
        self.draw();
    }

    fn choose(&self, index: Option<usize>) {
        self.window.set_chosen(index.and_then(|index| index.try_into().ok()).unwrap_or(-1));
    }

    fn sum(&self, controller: &Controller, query: &str) -> Option<Line> {
        let page = self.window.global::<Calculator>();
        // A unit alone is no question, and a currency alone must not load the rates.
        if !is_sum(query) {
            return None;
        }
        let reply = controller.modules().calculator.answer(&page, query)?;
        let row = SearchRow {
            line: SearchLine::Sum,
            act: SearchAct::Copy,
            other: SearchAct::Calculator,
            ..SearchRow::default()
        };
        Some((row, Some(Thing::Sum(reply))))
    }

    fn time(&self, controller: &Controller, query: &str) -> Option<Line> {
        let city = place::read(query)?;
        let there = controller.modules().world.elsewhere(city)?;
        let opens = controller.settings().modules.world;
        let row = SearchRow {
            line: SearchLine::Fact,
            title: (&there.time).into(),
            note: there.name.into(),
            day: match there.days {
                0 => SearchDay::Today,
                1.. => SearchDay::Tomorrow,
                _ => SearchDay::Yesterday,
            },
            ahead: there.ahead.into(),
            act: SearchAct::Copy,
            other: if opens { SearchAct::World } else { SearchAct::Nothing },
            ..SearchRow::default()
        };
        Some((row, Some(Thing::Time(there.time))))
    }

    /// Sends the question to Wikipedia. Only the last one is waited for.
    fn ask(&mut self, controller: &Controller) {
        let text = self.window.get_query().trim().to_owned();
        let waits = |asked: &Asked| asked.text == text && asked.came.is_none();
        if self.asked.as_ref().is_some_and(waits) {
            return;
        }
        let (question, today) = (question::about(&text), calendar::now().date);
        look(&self.window, &self.sender, "question", {
            let text = text.clone();
            move || Incoming::Answer(text, Web::default().ask(&question, today))
        });
        self.asked = Some(Asked { text, came: None });
        self.fill(controller);
    }

    /// What has come for the question that stands there now.
    fn reply(&self) -> Option<&Result<web::Reply, Problem>> {
        let asked = self.asked.as_ref()?;
        asked.came.as_ref().filter(|_| asked.text == self.window.get_query().trim())
    }

    fn answer(&self) -> Vec<Line> {
        let Some(Ok(reply)) = self.reply() else { return Vec::new() };
        let mut lines = Vec::new();
        let article = reply.told.as_ref().map_or(0, |told| told.1);
        let Some(first) = reply.articles.get(article) else { return Vec::new() };
        let (text, address) = (first.text.clone(), first.address.clone());
        let line = |article: &web::Article| {
            let row = SearchRow {
                line: SearchLine::Item,
                title: (&article.title).into(),
                kind: SearchKind::Article,
                act: SearchAct::Article,
                other: SearchAct::Copy,
                ..SearchRow::default()
            };
            (row, Some(Thing::Article(article.text.clone(), article.address.clone())))
        };
        if let Some((told, _)) = &reply.told {
            let row = SearchRow {
                line: SearchLine::Fact,
                title: (&told.text).into(),
                note: (&told.note).into(),
                kind: SearchKind::Data,
                act: SearchAct::Copy,
                other: SearchAct::Article,
                ..SearchRow::default()
            };
            lines.push((row, Some(Thing::Fact(told.text.clone(), address))));
            lines.push(line(first));
        } else {
            let row = SearchRow {
                line: SearchLine::Article,
                title: (&first.title).into(),
                text: (&text).into(),
                kind: SearchKind::Wikipedia,
                act: SearchAct::Article,
                other: SearchAct::Copy,
                ..SearchRow::default()
            };
            lines.push((row, Some(Thing::Article(text, address))));
            lines.extend(reply.articles.iter().skip(1).take(MORE_ARTICLES).map(line));
        }
        lines
    }

    /// The rows that go out of this computer. They come last.
    fn internet(&self, controller: &Controller, query: &str) -> Vec<Line> {
        let rules = controller.settings().search.clone();
        let mut lines = Vec::new();
        let row = |kind, title: &str| SearchRow {
            line: SearchLine::Item,
            title: title.into(),
            kind,
            act: SearchAct::Open,
            ..SearchRow::default()
        };
        let answered = matches!(self.reply(), Some(Ok(reply)) if !reply.articles.is_empty());
        if rules.questions != Questions::Off && !answered {
            let waits = |asked: &Asked| asked.came.is_none() && asked.text == query.trim();
            let kind = match self.reply() {
                Some(Ok(_)) => SearchKind::Unknown,
                Some(Err(_)) => SearchKind::Offline,
                None if self.asked.as_ref().is_some_and(waits) => SearchKind::Asked,
                None => SearchKind::Ask,
            };
            let row = SearchRow { other: SearchAct::Web, ..row(kind, "") };
            lines.push((row, Some(Thing::Ask)));
        }
        let name = match &rules.engine {
            Engine::Own(form) => server(form),
            ready => ready.name().unwrap_or_default(),
        };
        let address = Thing::Web(rules.engine.address(query));
        lines.push((row(SearchKind::Engine, name), Some(address)));
        if answered || question::read(query).is_some() || rules.questions == Questions::Off {
            let name = match &rules.assistant {
                Assistant::Own(form) => server(form),
                ready => ready.name().unwrap_or_default(),
            };
            if let Some(address) = rules.assistant.address(query) {
                let row = row(SearchKind::Assistant, name);
                lines.push((row, Some(Thing::Web(address))));
            }
        }
        lines
    }

    fn found(&mut self, controller: &Controller, wanted: &Wanted) -> Vec<Line> {
        let mut found = Vec::new();
        let mut offer = |group, names: &[String], thing: Option<String>, item| {
            let fit = names.iter().filter_map(|name| wanted.fit_plain(name)).min();
            if let Some(fit) = fit {
                let weight = thing.map(|key| self.memory.weight(&key, wanted.text()));
                found.push(Found { group, fit, weight: weight.unwrap_or(0), item });
            }
        };
        let rules = controller.settings().search.files.clone();
        for (index, named) in self.programs.iter().flatten().enumerate() {
            if !rules.shows(&named.program.path) {
                continue;
            }
            let key = Thing::Program(named.program.path.clone()).key();
            offer(Group::Programs, &named.names, key, Source::Program(index));
        }
        for (index, own) in self.own.iter().enumerate() {
            let names = std::slice::from_ref(&own.name);
            offer(Group::Own, names, own.thing.key(), Source::Own(index));
        }
        let mut offer = |group, fit, path: &Path, item| {
            let key = path.to_str().map(|path| format!("{FILE}{path}"));
            let weight = key.map_or(0, |key| self.memory.weight(&key, wanted.text()));
            found.push(Found { group, fit, weight, item });
        };
        let names: Vec<_> = self.files.names(wanted).collect();
        // A document with the words in its name does not need a second row.
        let is_named = |text: &&Text| !names.iter().any(|file| file.path == text.file.path);
        for text in self.files.texts(wanted).iter().filter(is_named) {
            // The words are only inside, so it is never better than a name.
            offer(Group::Text, Fit::Inside, &text.file.path, Source::Text(text.clone()));
        }
        let mut pictures = Vec::new();
        let mut seen = Vec::new();
        for shown in self.files.shown(wanted) {
            // With the words in its name too, it is as good as that name.
            let named = names.iter().find(|file| file.path == shown.file.path);
            let fit = named.map_or(Fit::Inside, |file| file.fit);
            seen.push(shown.file.path.clone());
            if shown.file.kind == Kind::Picture && shown.text.is_none() && named.is_none() {
                pictures.push(shown.clone());
            } else {
                let source = Source::Shown(shown.clone());
                offer(Group::of(shown.file.kind), fit, &shown.file.path, source);
            }
        }
        for file in names.into_iter().filter(|file| !seen.contains(&file.path)) {
            let path = file.path.clone();
            offer(Group::of(file.kind), file.fit, &path, Source::File(file));
        }
        let filter = self.files.filter;
        // One row of them is enough beside everything else.
        let rows = if filter == Filter::All { 1 } else { usize::MAX };
        for beside in pictures.chunks(BESIDE).take(rows) {
            let item = Source::Pictures(beside.to_vec());
            found.push(Found { group: Group::Pictures, fit: Fit::Inside, weight: 0, item });
        }
        let group_of = |source: &Source| match source {
            Source::Program(_) => Group::Programs,
            Source::Own(_) => Group::Own,
            Source::Text(_) => Group::Text,
            Source::File(file) => Group::of(file.kind),
            Source::Shown(shown) => Group::of(shown.file.kind),
            Source::Pictures(_) => Group::Pictures,
        };
        let groups = controller.settings().search.groups.only(filter);
        let sections = arrange(found, &groups);
        let mut lines = Vec::new();
        let all: Vec<(Group, usize)> = sections
            .iter()
            .flat_map(|section| &section.items)
            .map(|source| (group_of(source), source.count()))
            .collect();
        for section in sections {
            // With one group only, its name is on the button above.
            if let Some(own) = section.group.filter(|_| filter == Filter::All) {
                let group = search_options::shown_group(own);
                let own_ones = all.iter().filter(|(group, _)| *group == own);
                let shown: usize = own_ones.map(|(_, count)| count).sum();
                // Of files, the finder knows how many there are.
                let more = section.more.max(self.files.count(own).saturating_sub(shown));
                let more = more.try_into().unwrap_or(i32::MAX);
                lines.push(caption(SearchRow { group, more, ..SearchRow::default() }));
            }
            lines.extend(section.items.into_iter().map(|source| self.line(source)));
        }
        lines
    }

    fn line(&mut self, source: Source) -> Line {
        match source {
            Source::Program(index) => {
                let program = &self.programs.as_deref().unwrap_or_default()[index].program;
                let icon = self.icons.entry(program.path.clone()).or_insert_with(|| {
                    let icon = nimb_shell::file_icon(&program.path, ICON_SIDE);
                    icon.map(Image::from_rgba8_premultiplied).unwrap_or_default()
                });
                let row = SearchRow {
                    line: SearchLine::Item,
                    title: (&program.name).into(),
                    kind: SearchKind::Program,
                    picture: icon.clone(),
                    running: self.running.contains(&program.path),
                    act: SearchAct::Open,
                    other: if PROGRAMS_HAVE_FOLDERS {
                        SearchAct::Folder
                    } else {
                        SearchAct::Nothing
                    },
                    ..SearchRow::default()
                };
                (row, Some(Thing::Program(program.path.clone())))
            }
            Source::Own(index) => {
                let own = &self.own[index];
                (own.row.clone(), Some(own.thing.clone()))
            }
            Source::File(file) => {
                let picture = self.face(&file);
                let row = SearchRow { picture, ..files::row(&file, calendar::now()) };
                (row, Some(Thing::File(file.path, file.state)))
            }
            Source::Shown(shown) if shown.file.kind == Kind::Video => {
                let times = files::starts(&shown);
                let (path, state) = (shown.file.path.clone(), shown.file.state);
                let picture = if state == State::Here {
                    self.small(&path, Some(times.first().copied().unwrap_or(0)), FRAME)
                } else {
                    Image::default()
                };
                let row = files::video_row(&shown, calendar::now(), picture);
                (row, Some(Thing::Video(path, state, times)))
            }
            Source::Shown(shown) => {
                let picture = self.face(&shown.file);
                let row = SearchRow { picture, ..files::picture_row(&shown, calendar::now()) };
                let line = format!("{}{}{}", row.before, row.found, row.after);
                (row, Some(Thing::Text(shown.file.path, shown.file.state, line)))
            }
            Source::Pictures(pictures) => {
                let small = |shown: &Shown| match shown.file.state {
                    State::Here => self.small(&shown.file.path, None, PICTURE),
                    _ => Image::default(),
                };
                let small: Vec<_> = pictures.iter().map(small).collect();
                let row = files::pictures_row(&pictures, small);
                let files = pictures.into_iter().map(|shown| (shown.file.path, shown.file.state));
                (row, Some(Thing::Pictures(files.collect())))
            }
            Source::Text(text) => {
                let picture = self.icon(&text.file);
                let row = SearchRow { picture, ..files::text_row(&text, calendar::now()) };
                let line = format!("{}{}{}", row.before, row.found, row.after);
                (row, Some(Thing::Text(text.file.path, text.file.state, line)))
            }
        }
    }

    /// What is on a picture says more than the icon that all of them have.
    fn face(&mut self, file: &File) -> Image {
        if file.kind == Kind::Picture && file.state == State::Here {
            let small = self.small(&file.path, None, FACE);
            if small.size().width > 0 {
                return small;
            }
        }
        self.icon(file)
    }

    fn icon(&mut self, file: &File) -> Image {
        let icon = self.icons.entry(files::icon_key(file)).or_insert_with(|| {
            let icon = nimb_shell::file_icon(&file.path, ICON_SIDE);
            icon.map(Image::from_rgba8_premultiplied).unwrap_or_default()
        });
        icon.clone()
    }

    /// What the system does not let this program see.
    fn closed(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        if self.files.filter == Filter::Text {
            if self.files.is_text_closed {
                lines.push((files::text_closed_row(), Some(Thing::Allow(Permission::WholeDisk))));
            }
        } else if !self.files.closed.is_empty() {
            let row = files::closed_row(&self.files.closed);
            lines.push((row, Some(Thing::Allow(Permission::Folders))));
        }
        lines
    }

    /// Nothing fits, but maybe the keyboard was the wrong one. Also tells whether that is known
    /// now, because the files are asked again.
    fn retyped(&mut self, controller: &Controller, query: &str, known: bool) -> (Vec<Line>, bool) {
        let Some(other) = other_keyboard(query) else { return (Vec::new(), known) };
        let Some(wanted) = Wanted::new(&other) else { return (Vec::new(), known) };
        if known && !self.files.was_asked(&wanted) {
            self.files.ask(&wanted, &controller.settings().search.groups);
        }
        let known = self.programs.is_some() && self.files.knows_all(&wanted);
        let mut lines = self.found(controller, &wanted);
        if !lines.is_empty() {
            let title = other.trim().into();
            let row = SearchRow { group: SearchGroup::Retyped, title, ..SearchRow::default() };
            lines.insert(0, caption(row));
        }
        (lines, known)
    }

    fn last_opened(&mut self) -> Vec<Line> {
        let mut sources = Vec::new();
        for key in self.memory.recent() {
            let is_program = |named: &Named| {
                Thing::Program(named.program.path.clone()).key().as_deref() == Some(key)
            };
            let program = self.programs.iter().flatten().position(is_program);
            let own = || self.own.iter().position(|own| own.thing.key().as_deref() == Some(key));
            // What is gone since then has no row.
            let file = || Some(Source::File(finder::look(Path::new(key.strip_prefix(FILE)?))?));
            let source = program.map(Source::Program).or_else(|| own().map(Source::Own));
            sources.extend(source.or_else(file));
            if sources.len() == MOST_RECENT {
                break;
            }
        }
        if sources.is_empty() {
            return Vec::new();
        }
        let row = SearchRow { group: SearchGroup::Recent, ..SearchRow::default() };
        let mut lines = vec![caption(row)];
        lines.extend(sources.into_iter().map(|source| self.line(source)));
        lines
    }

    fn step(&mut self, controller: &Controller, down: i32) {
        if self.things.is_empty() {
            if down > 0 && self.window.get_query().trim().is_empty() {
                self.recent = true;
                self.fill(controller);
            }
            return;
        }
        let chosen = usize::try_from(self.window.get_chosen()).ok();
        let next = match chosen {
            Some(chosen) if down < 0 => self.things[..chosen].iter().rposition(Option::is_some),
            Some(chosen) => {
                let below = self.things[chosen + 1..].iter().position(Option::is_some);
                below.map(|index| chosen + 1 + index)
            }
            None => self.things.iter().position(Option::is_some),
        };
        if next.is_some() {
            self.steered = true;
            self.window.set_tile(0);
            self.choose(next);
        }
    }

    fn nth(&self, nth: usize) -> Option<usize> {
        let shown = self.things.iter().enumerate().filter(|(_, thing)| thing.is_some());
        shown.map(|(index, _)| index).nth(nth)
    }

    /// Whether nothing better can come for what was typed.
    fn is_ready(&self) -> bool {
        let wanted = Wanted::new(&self.window.get_query());
        let knows = |wanted: &Wanted| {
            // The files may be asked for the other keyboard already.
            !self.files.was_asked(wanted) || self.files.knows_names(wanted)
        };
        self.programs.is_some() && wanted.as_ref().is_none_or(knows)
    }

    fn chosen(&self) -> Option<(usize, Thing)> {
        let index = usize::try_from(self.window.get_chosen()).ok()?;
        Some((index, self.thing(index)?))
    }

    fn path_of_chosen(&self) -> Option<PathBuf> {
        match self.chosen()?.1 {
            Thing::Program(path) if PROGRAMS_HAVE_FOLDERS => Some(path),
            Thing::File(path, _) | Thing::Text(path, ..) | Thing::Video(path, ..) => Some(path),
            _ => None,
        }
    }

    fn content_of_chosen(&self) -> Option<Content> {
        let (index, thing) = self.chosen()?;
        Some(Content::text(match thing {
            Thing::Program(path) if PROGRAMS_HAVE_FOLDERS => path.to_str()?.to_owned(),
            Thing::Sum(Reply::Answer(text)) | Thing::Time(text) => text,
            Thing::Fact(text, _) | Thing::Article(text, _) | Thing::Translation(text) => text,
            Thing::Text(_, _, text) if !text.is_empty() => text,
            Thing::File(path, State::Here)
            | Thing::Text(path, State::Here, _)
            | Thing::Video(path, State::Here, _) => {
                return Some(Content::Files(vec![path]));
            }
            Thing::Sum(Reply::Waits)
            | Thing::Translating
            | Thing::Again(_)
            | Thing::Download(..)
            | Thing::Loading(_)
            | Thing::NoRoom(_)
            | Thing::Ask
            | Thing::Allow(_)
            | Thing::Look => return None,
            Thing::Web(address) => address,
            _ => self.window.get_rows().row_data(index)?.title.into(),
        }))
    }

    /// The user pulls a row out of the window.
    fn drag(&self, index: usize) {
        let item = match self.thing(index) {
            Some(
                Thing::Program(path)
                | Thing::File(path, State::Here | State::Far)
                | Thing::Text(path, State::Here | State::Far, _)
                | Thing::Video(path, State::Here | State::Far, _),
            ) if nimb_shell::DRAGS_OUT => DragItem::File(path),
            Some(
                Thing::Sum(Reply::Answer(text))
                | Thing::Time(text)
                | Thing::Fact(text, _)
                | Thing::Article(text, _)
                | Thing::Translation(text),
            ) => DragItem::Text(text),
            _ => return,
        };
        nimb_shell::start_drag(self.window.window(), &item);
    }
}

/// Sends something to the window and wakes it. False if it is gone, and nobody waits any more.
fn teller(
    window: &Window,
    sender: &Sender<Incoming>,
) -> impl Fn(Incoming) -> bool + Send + Clone + use<> {
    let (shown, sender) = (window.as_weak(), sender.clone());
    move |incoming| {
        let wake = |window: Window| window.invoke_arrived();
        sender.send(incoming).is_ok() && shown.upgrade_in_event_loop(wake).is_ok()
    }
}

/// Does something slow on a thread of its own and wakes the window with the result.
fn look(
    window: &Window,
    sender: &Sender<Incoming>,
    name: &str,
    work: impl FnOnce() -> Incoming + Send + 'static,
) {
    let tell = teller(window, sender);
    let work = move || {
        tell(work());
    };
    report("look for something", thread::Builder::new().name(name.into()).spawn(work));
}

fn open_address(address: &str) {
    if !nimb_shell::open_link(address) {
        eprintln!("cannot open the browser");
    }
}

fn open_file(path: &Path, in_folder: bool) {
    let done = if in_folder { nimb_shell::show_file(path) } else { nimb_shell::open_file(path) };
    if !done {
        eprintln!("cannot open a file");
    }
}

/// The first time, the user learns here that files can be found too.
fn offer(controller: &Controller) -> Option<Line> {
    let row = SearchRow {
        line: SearchLine::Item,
        kind: SearchKind::Offer,
        act: SearchAct::Open,
        ..SearchRow::default()
    };
    let is_open = controller.settings().search.files.choice == Choice::Open;
    is_open.then(|| (row, Some(Thing::Setting(SettingsPage::Looking, String::new()))))
}

/// What was not found may be on a picture that nobody has looked at yet.
fn unseen(controller: &Controller) -> Option<Line> {
    let (progress, _, state) = controller.looking().state();
    let seen = progress.seen_pictures + progress.seen_videos;
    let count = progress.pictures + progress.videos;
    let is_open = !matches!(state, LookState::Off | LookState::Full | LookState::Done);
    let row = SearchRow {
        line: SearchLine::Item,
        kind: SearchKind::Look,
        seen: seen.try_into().unwrap_or(i32::MAX),
        count: count.try_into().unwrap_or(i32::MAX),
        act: if state == LookState::Looks { SearchAct::Nothing } else { SearchAct::Open },
        ..SearchRow::default()
    };
    (is_open && seen < count).then_some((row, Some(Thing::Look)))
}

fn caption(row: SearchRow) -> Line {
    (SearchRow { line: SearchLine::Caption, ..row }, None)
}

/// Everything of NimbTray that can be found: the buttons, the pages of the panel and the settings.
fn own(controller: &Controller, window: &Window) -> Vec<Own> {
    let settings = controller.settings();
    let mut own = Vec::new();
    let mut add = |title: SharedString, note: SharedString, kind, sign: SharedString, thing| {
        let row = SearchRow {
            line: SearchLine::Item,
            title,
            note,
            kind,
            sign,
            act: SearchAct::Open,
            ..SearchRow::default()
        };
        own.push(Own { name: plain(&row.title), row, thing });
    };
    let words = window.global::<WheelWords>();
    let signs = Signs::new(None);
    for item in QuickButtons::READY.into_iter().filter(|item| quick::works(item, &settings)) {
        let look = wheel::look(&Button::from(item.clone()), &signs);
        let sign = words.invoke_sign(look.kind);
        let kind = SearchKind::Button;
        add(words.invoke_name(look), SharedString::default(), kind, sign, Thing::Button(item));
    }
    let pages = window.global::<Pages>();
    for page in pages.get_order().iter().filter(|page| is_on(*page, settings.modules)) {
        let (title, sign) = (pages.invoke_name(page), pages.invoke_icon(page));
        add(title, SharedString::default(), SearchKind::Page, sign, Thing::Page(page));
    }
    // They have no tab of their own.
    let panel = controller.panel();
    let behind = [
        (PageKind::Load, panel.global::<Load>().get_available()),
        (PageKind::Speed, panel.global::<Speed>().get_available()),
    ];
    for (page, _) in behind.into_iter().filter(|(_, here)| *here && settings.modules.system) {
        let (title, sign) = (pages.invoke_name(page), pages.invoke_icon(page));
        add(title, SharedString::default(), SearchKind::Page, sign, Thing::Page(page));
    }
    let links = window.global::<PageLinks>();
    let groups = [links.get_program(), links.get_computer(), links.get_work(), links.get_rest()];
    let links = groups.iter().flat_map(|group| group.iter());
    for PageLink { page, icon, name, words, .. } in links {
        if !is_there(controller, page) {
            continue;
        }
        let kind = SearchKind::Setting;
        let thing = Thing::Setting(page, String::new());
        add(name.clone(), SharedString::default(), kind, icon.clone(), thing);
        for word in words.lines().map(str::trim).filter(|word| !word.is_empty() && name != *word) {
            let thing = Thing::Setting(page, word.to_owned());
            add(word.into(), name.clone(), kind, icon.clone(), thing);
        }
    }
    own
}

fn is_on(page: PageKind, modules: Modules) -> bool {
    match page {
        PageKind::Home => true,
        PageKind::Limits => modules.limits,
        PageKind::System => modules.system,
        PageKind::Timer => modules.timer,
        PageKind::Clipboard => modules.clipboard,
        PageKind::Shelf => modules.shelf,
        PageKind::Notes => modules.notes,
        PageKind::Calendar => modules.calendar,
        PageKind::Calculator => modules.calculator,
        PageKind::World => modules.world && zones::support().is_available(),
        PageKind::Sound | PageKind::Load | PageKind::Speed => false,
    }
}

/// Whether the settings have this page on this computer.
fn is_there(controller: &Controller, page: SettingsPage) -> bool {
    match page {
        SettingsPage::Bar => nimb_shell::HOLDS_READINGS,
        SettingsPage::Shortcuts => nimb_shell::HAS_SHORTCUTS,
        SettingsPage::Awake => controller.modules().awake.is_available(),
        SettingsPage::Wheel => wheel::AVAILABLE,
        SettingsPage::Picker => nimb_shell::DRAWS_EMOJI,
        SettingsPage::World => zones::support().is_available(),
        SettingsPage::Cleaning => nimb_shell::SHIELDS,
        _ => true,
    }
}

fn act_on(weak: &Weak<Controller>, action: fn(&Rc<Controller>, i32)) -> impl Fn(i32) + 'static {
    let weak = weak.clone();
    move |number| later(&weak, move |controller| action(controller, number))
}

fn connect(controller: &Rc<Controller>, window: &Window) {
    let weak = Rc::downgrade(controller);
    let shown = window.as_weak();
    window.on_seen_changed(move |seen| {
        if let Some(window) = shown.upgrade() {
            nimb_shell::set_opacity(window.window(), seen.into());
        }
    });
    // At once, so that Return right after the last letter finds the rows that belong to it.
    let now = |action: fn(&Rc<Controller>, &mut Open)| {
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.search().change(|open| action(&controller, open));
            }
        }
    };
    window.on_edited(now(|controller, open| open.edited(controller)));
    window.on_step({
        let weak = weak.clone();
        move |down| {
            if let Some(controller) = weak.upgrade() {
                controller.search().change(|open| open.step(&controller, down));
            }
        }
    });
    window.on_pressed({
        let weak = weak.clone();
        move |index, other| {
            later(&weak, move |controller| {
                controller.search().press(controller, index.try_into().ok(), other);
            });
        }
    });
    window.on_pressed_nth({
        let weak = weak.clone();
        move |nth| {
            later(&weak, move |controller| {
                let search = controller.search();
                let mut index = None;
                search.change(|open| {
                    index = nth.try_into().ok().and_then(|nth| open.nth(nth));
                });
                if index.is_some() {
                    search.press(controller, index, false);
                }
            });
        }
    });
    window.on_dragged({
        let weak = weak.clone();
        move |index| {
            if let (Some(controller), Ok(index)) = (weak.upgrade(), index.try_into()) {
                controller.search().change(|open| open.drag(index));
            }
        }
    });
    let act = |action: fn(&Rc<Controller>)| {
        let weak = weak.clone();
        move || later(&weak, action)
    };
    window.on_step_tile({
        let weak = weak.clone();
        move |step| {
            if let Some(controller) = weak.upgrade() {
                controller.search().change(|open| open.step_tile(step));
            }
        }
    });
    window.on_pick_tile({
        let weak = weak.clone();
        move |index, tile| {
            if let (Some(controller), Ok(tile)) = (weak.upgrade(), tile.try_into()) {
                controller.search().change(|open| open.pick_tile(index.try_into().ok(), tile));
            }
        }
    });
    window.on_doubted({
        let weak = weak.clone();
        move |index, tile| {
            let places = (usize::try_from(index), usize::try_from(tile));
            if let (Some(controller), (Ok(index), Ok(tile))) = (weak.upgrade(), places) {
                controller.search().change(|open| open.doubt(index, tile));
            }
        }
    });
    window.on_is_wrong(act(|controller| controller.search().correct()));
    window.on_show_preview({
        let weak = weak.clone();
        move |index| {
            later(&weak, move |controller| {
                controller.search().show_preview(controller, index.try_into().ok());
            });
        }
    });
    window.on_end_preview(act(|controller| controller.search().end_preview(controller)));
    window.on_play_pressed(act(|controller| controller.search().play(controller)));
    window.on_seeked({
        let weak = weak.clone();
        move |place| {
            later(&weak, move |controller| {
                controller.search().change(|open| {
                    if let Some(preview) = &open.preview {
                        preview.seek_to(&open.window, place);
                    }
                });
            });
        }
    });
    window.on_grown(act(|controller| controller.search().change(|open| open.fit())));
    window.on_arrived(act(|controller| controller.search().arrive(controller)));
    window.on_copy(act(|controller| controller.search().copy_chosen(controller, false)));
    window.on_copy_row({
        let weak = weak.clone();
        move |index| {
            later(&weak, move |controller| {
                controller.search().change(|open| open.choose(index.try_into().ok()));
                controller.search().copy_chosen(controller, false);
            });
        }
    });
    window.on_say_row(act_on(&weak, |controller, _| controller.search().say(controller)));
    window.on_pick_language(act_on(&weak, |controller, index| {
        if let Ok(index) = index.try_into() {
            let pick = |own: &mut Translator, rules: &_, all: &_| own.pick(index, rules, all);
            controller.search().change_language(controller, pick);
        }
    }));
    window.on_next_language(act_on(&weak, |controller, step| {
        let next = |own: &mut Translator, rules: &_, all: &_| own.step(step, rules, all);
        controller.search().change_language(controller, next);
    }));
    window.on_spread_languages(act(|controller| {
        controller.search().change_language(controller, |own, _, _| own.spread());
    }));
    window.on_turn_languages({
        let weak = weak.clone();
        move |away| {
            later(&weak, move |controller| {
                controller.search().change_language(controller, |own, _, _| own.turn(away));
            });
        }
    });
    window.on_stop_loading(act(|controller| {
        let open = controller.search().open.borrow();
        let missing = open.as_ref().and_then(|open| open.translator.missing());
        let missing = missing.map(<[_]>::to_vec).unwrap_or_default();
        drop(open);
        controller.languages().stop(controller, &missing);
    }));
    window.on_copy_path(act(|controller| controller.search().copy_chosen(controller, true)));
    window.on_pick_filter({
        let weak = weak.clone();
        move |filter| {
            later(&weak, move |controller| {
                let filter = match filter {
                    SearchFilter::All => Filter::All,
                    SearchFilter::Files => Filter::Files,
                    SearchFilter::Pictures => Filter::Pictures,
                    SearchFilter::Videos => Filter::Videos,
                    SearchFilter::Text => Filter::Text,
                };
                controller.search().pick(controller, filter);
            });
        }
    });
    window.on_next_filter({
        let weak = weak.clone();
        move |step| {
            later(&weak, move |controller| {
                controller.search().next_filter(controller, step > 0);
            })
        }
    });
    window.on_dismissed(act(|controller| controller.search().close(controller, None)));
    window.on_open_settings(act(|controller| {
        let open: After =
            Box::new(|controller| controller.open_settings(Some(SettingsPage::Search)));
        controller.search().close(controller, Some(open));
    }));
    nimb_shell::on_event(window.window(), move |event| match event {
        // Another application has the keyboard, or the user has pressed into it.
        Event::PressedOutside | Event::Keyboard(false) => {
            later(&weak, |controller| {
                if !controller.shows_samples() {
                    controller.search().close(controller, None);
                }
            });
        }
        _ => {}
    });
}
