//! Gets the languages for translations, one after another, because the user wants them, and tells
//! the windows how far it is.
//!
//! Nothing runs here without a download. One thread works for each language, and the program that
//! brings the files ends with it.

use std::{
    cell::{Ref, RefCell},
    collections::{HashMap, VecDeque},
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use nimb_core::search::translate::{of_system, same};
use nimb_translate::{Installed, Language, Session, Stop, Store, Trouble, find, has_system};
use nimb_ui::{NoticeWords, SettingsPage};
use slint::ComponentHandle;

use crate::{
    controller::{Controller, spoken},
    modules::report,
    notices::{Action, Notice, Source},
    search::translator::{self, home, name, spoken_name},
};

/// Beside the settings.
const FOLDER: &str = "languages";
/// Nobody sees more steps of a bar.
const TELL_EVERY: Duration = Duration::from_millis(200);
const MEGABYTE: u64 = 1_000_000;

pub struct Languages {
    store: Store,
    /// Sample data is shown, so nothing comes.
    is_sample: bool,
    installed: RefCell<Vec<Installed>>,
    /// Those of the system that are on this computer, as it said the last time.
    system: RefCell<Option<Vec<String>>>,
    /// Its answer to a thread.
    answer: Arc<Mutex<Option<Vec<String>>>>,
    queue: RefCell<VecDeque<&'static Language>>,
    run: RefCell<Option<Run>>,
    troubles: RefCell<HashMap<&'static str, Trouble>>,
    wishes: RefCell<Vec<Wish>>,
}

/// The language that is on its way.
struct Run {
    language: &'static Language,
    stop: Stop,
    told: Arc<Mutex<Told>>,
    /// The thread has not noticed it yet.
    is_over: bool,
}

/// What the thread has said.
#[derive(Default)]
struct Told {
    bytes: u64,
    end: Option<Result<(), Trouble>>,
}

/// The languages that one press was for, and what the user wanted to translate.
struct Wish {
    codes: Vec<&'static str>,
    phrase: String,
}

/// How it is with one language, or with two that are needed together. In bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    Rests,
    Waits,
    Comes { bytes: u64, total: u64 },
    Stopped(Trouble),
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
            controller.languages().hear(&controller);
        }
    });
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Rounded, but never nothing.
pub fn megabytes(bytes: u64) -> i32 {
    ((bytes + MEGABYTE / 2) / MEGABYTE).max(1).try_into().unwrap_or(i32::MAX)
}

impl Languages {
    /// Without a `folder`, only samples are shown. The files come from somewhere else than usual
    /// if there is a `server`.
    pub fn new(folder: Option<PathBuf>, server: Option<String>) -> Self {
        let is_sample = folder.is_none();
        let folder = folder.unwrap_or_default().join(FOLDER);
        let store = match server {
            Some(server) => Store::from(folder, server),
            None => Store::new(folder),
        };
        if !is_sample {
            store.tidy();
        }
        Self {
            installed: RefCell::new(store.installed()),
            store,
            is_sample,
            system: RefCell::default(),
            answer: Arc::default(),
            queue: RefCell::default(),
            run: RefCell::default(),
            troubles: RefCell::default(),
            wishes: RefCell::default(),
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Those on this computer.
    pub fn installed(&self) -> Ref<'_, Vec<Installed>> {
        self.installed.borrow()
    }

    pub fn is_here(&self, code: &str) -> bool {
        self.installed.borrow().iter().any(|one| one.code == code)
    }

    /// Whether this computer translates it now. Before the system has answered, it has the ones that
    /// it knows.
    pub fn is_ready(&self, code: &str) -> bool {
        let by_system = || match &*self.system.borrow() {
            Some(system) => system.iter().any(|one| same(one, code)),
            None => has_system() && of_system().any(|one| same(one, code)),
        };
        same(code, "en") || find(code).is_some_and(|one| self.is_here(one.code)) || by_system()
    }

    /// The page with all languages has come to the front. The system may have others than before,
    /// and it takes half a second to say that.
    pub fn begin(&self, controller: &Rc<Controller>) {
        self.look();
        if self.is_sample || !has_system() {
            return;
        }
        WAKE.replace(Some(Rc::downgrade(controller)));
        let (store, answer) = (self.store.clone(), self.answer.clone());
        let ask = move || {
            let session = Session::new(store);
            let ready = translator::of_system(&session);
            session.end();
            *lock(&answer) = Some(ready);
            wake();
        };
        let thread = thread::Builder::new().name("languages".into()).spawn(ask);
        report("ask for the languages of the system", thread);
    }

    /// The system has said which languages are here. True if that is news.
    pub fn hear_system(&self, ready: Vec<String>) -> bool {
        let ready = Some(ready);
        self.system.replace(ready.clone()) != ready
    }

    /// Megabytes to download before there is a translation, or 0.
    pub fn missing(&self, code: &str) -> i32 {
        if self.is_ready(code) { 0 } else { find(code).map_or(0, |one| megabytes(one.download())) }
    }

    /// Whoever comes back tries again.
    pub fn forget_troubles(&self) {
        self.troubles.borrow_mut().clear();
    }

    /// Gets these languages, and says so when nobody looks: with the `phrase` that they are for.
    pub fn get(&self, controller: &Rc<Controller>, codes: &[&'static str], phrase: &str) {
        if self.is_sample {
            return;
        }
        WAKE.replace(Some(Rc::downgrade(controller)));
        for language in codes.iter().filter_map(|code| find(code)) {
            self.troubles.borrow_mut().remove(language.code);
            let mut queue = self.queue.borrow_mut();
            let is_known = queue.iter().any(|other| other.code == language.code)
                || self.comes(language.code)
                || self
                    .installed
                    .borrow()
                    .iter()
                    .any(|one| one.code == language.code && !one.is_old);
            if !is_known {
                queue.push_back(language);
            }
        }
        let mut wishes = self.wishes.borrow_mut();
        wishes.retain(|wish| wish.codes != codes);
        wishes.push(Wish { codes: codes.to_vec(), phrase: phrase.trim().to_owned() });
        drop(wishes);
        self.go_on();
        controller.show_languages();
    }

    /// Nobody wants these languages any more.
    pub fn stop(&self, controller: &Rc<Controller>, codes: &[&str]) {
        self.queue.borrow_mut().retain(|language| !codes.contains(&language.code));
        self.wishes.borrow_mut().retain(|wish| !wish.codes.iter().any(|code| codes.contains(code)));
        if let Some(run) = self.run.borrow_mut().as_mut()
            && codes.contains(&run.language.code)
        {
            run.is_over = true;
            run.stop.now();
        }
        controller.show_languages();
    }

    pub fn remove(&self, controller: &Rc<Controller>, code: &str) {
        if self.is_sample {
            return;
        }
        report("remove a language", self.store.remove(code));
        self.look();
        controller.show_languages();
    }

    /// What there is for a test.
    #[cfg(test)]
    pub fn sample(here: &[&str], system: &[&str]) -> Self {
        let languages = Self::new(None, None);
        let one = |code: &&str| Installed { code: (*code).to_owned(), size: 1, is_old: false };
        languages.installed.replace(here.iter().map(one).collect());
        languages.hear_system(system.iter().map(|code| (*code).to_owned()).collect());
        languages
    }

    /// Looks at what is there now.
    fn look(&self) {
        if !self.is_sample {
            self.installed.replace(self.store.installed());
        }
    }

    fn comes(&self, code: &str) -> bool {
        let run = self.run.borrow();
        run.as_ref().is_some_and(|run| run.language.code == code && !run.is_over)
    }

    pub fn way(&self, codes: &[&str]) -> Way {
        if let Some(run) = &*self.run.borrow()
            && codes.contains(&run.language.code)
            && !run.is_over
        {
            let all = || codes.iter().filter_map(|code| find(code));
            let others = all().filter(|other| other.code != run.language.code);
            let before: u64 =
                others.filter(|other| self.is_here(other.code)).map(Language::download).sum();
            let bytes = before + lock(&run.told).bytes;
            return Way::Comes { bytes, total: all().map(Language::download).sum() };
        }
        if self.queue.borrow().iter().any(|language| codes.contains(&language.code)) {
            return Way::Waits;
        }
        let troubles = self.troubles.borrow();
        let trouble = codes.iter().find_map(|code| troubles.get(code));
        trouble.map_or(Way::Rests, |trouble| Way::Stopped(*trouble))
    }

    /// Starts with the next language, if there is one and nothing is on its way.
    fn go_on(&self) {
        let mut run = self.run.borrow_mut();
        if run.is_some() {
            return;
        }
        let Some(language) = self.queue.borrow_mut().pop_front() else { return };
        let (stop, told) = (Stop::default(), Arc::<Mutex<Told>>::default());
        let work = {
            let (store, stop, told) = (self.store.clone(), stop.clone(), told.clone());
            move || {
                let mut last = Instant::now();
                let end = store.get(language, &stop, &mut |bytes| {
                    lock(&told).bytes = bytes;
                    if last.elapsed() >= TELL_EVERY {
                        last = Instant::now();
                        wake();
                    }
                });
                lock(&told).end = Some(end);
                wake();
            }
        };
        let thread = thread::Builder::new().name("language".into()).spawn(work);
        if report("get a language", thread).is_some() {
            *run = Some(Run { language, stop, told, is_over: false });
        } else {
            self.troubles.borrow_mut().insert(language.code, Trouble::Failed);
        }
    }

    /// The thread has said something.
    fn hear(&self, controller: &Rc<Controller>) {
        if let Some(ready) = lock(&self.answer).take() {
            self.hear_system(ready);
        }
        let end = self.run.borrow().as_ref().and_then(|run| lock(&run.told).end.take());
        let ended = end.and_then(|end| Some((self.run.take()?.language.code, end)));
        if let Some((code, end)) = ended {
            if let Err(trouble) = end
                && trouble != Trouble::Stopped
            {
                self.troubles.borrow_mut().insert(code, trouble);
            }
            self.look();
            self.go_on();
            // The window still shows what it has waited for.
            self.tell(controller);
        }
        controller.show_languages();
    }

    /// Says what became of the wishes that are over, unless the user sees it.
    fn tell(&self, controller: &Rc<Controller>) {
        let is_over =
            |wish: &Wish| !matches!(self.way(&wish.codes), Way::Waits | Way::Comes { .. });
        let mut wishes = self.wishes.borrow_mut();
        let (over, others) = wishes.drain(..).partition(is_over);
        *wishes = others;
        drop(wishes);
        let over: Vec<Wish> = over;
        for wish in over {
            let is_seen = controller.shows_settings_page(SettingsPage::Translation)
                || controller.search().waits_for(&wish.codes);
            if !is_seen {
                controller.notices().show(self.notice(controller, wish));
            }
        }
    }

    fn notice(&self, controller: &Rc<Controller>, wish: Wish) -> Notice {
        let shown_in = home(spoken(controller.settings().language));
        let words = controller.panel().global::<NoticeWords>();
        let first = name(wish.codes.first().copied().unwrap_or_default(), shown_in).into();
        let second = wish.codes.get(1).map(|code| spoken_name(code, shown_in));
        let second = second.unwrap_or_default().into();
        let (title, text) = match self.way(&wish.codes) {
            Way::Stopped(trouble) => {
                let why = match trouble {
                    Trouble::Offline => words.get_no_internet().into(),
                    Trouble::NoRoom { .. } => words.get_no_room().into(),
                    Trouble::Failed | Trouble::Stopped => wish.phrase.clone(),
                };
                (words.invoke_did_not_come(first, second), why)
            }
            _ => (words.invoke_came(first, second), wish.phrase.clone()),
        };
        let weak = Rc::downgrade(controller);
        let open: Action = Rc::new(move || {
            let phrase = wish.phrase.clone();
            crate::controller::later(&weak, move |controller| {
                if phrase.is_empty() {
                    controller.open_settings(Some(SettingsPage::Translation));
                } else {
                    controller.search().open_with(controller, &phrase);
                }
            });
        });
        let (title, action) = (title.into(), Some(open));
        Notice { title, text, action, ..Notice::new(Source::Language) }
    }
}

/// What has not come to its end begins anew the next time.
impl Drop for Languages {
    fn drop(&mut self) {
        if let Some(run) = &*self.run.borrow() {
            run.stop.now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn languages() -> Languages {
        Languages::new(None, None)
    }

    fn run(code: &str, bytes: u64) -> Option<Run> {
        let told = Arc::new(Mutex::new(Told { bytes, end: None }));
        Some(Run { language: find(code)?, stop: Stop::default(), told, is_over: false })
    }

    #[test]
    fn two_languages_share_one_bar() {
        let languages = languages();
        let size = |code| find(code).map_or(0, Language::download);
        assert_eq!(languages.way(&["ru", "el"]), Way::Rests);
        languages.queue.borrow_mut().extend(find("el"));
        assert_eq!(languages.way(&["ru", "el"]), Way::Waits);
        languages.run.replace(run("ru", 5));
        let total = size("ru") + size("el");
        assert_eq!(languages.way(&["ru", "el"]), Way::Comes { bytes: 5, total });
        assert_eq!(languages.way(&["el"]), Way::Waits);
        assert_eq!(languages.way(&["cs"]), Way::Rests);
        languages.installed.borrow_mut().push(Installed {
            code: "ru".to_owned(),
            size: 1,
            is_old: false,
        });
        languages.queue.borrow_mut().clear();
        languages.run.replace(run("el", 7));
        assert_eq!(languages.way(&["ru", "el"]), Way::Comes { bytes: size("ru") + 7, total });
        if let Some(run) = languages.run.borrow_mut().as_mut() {
            run.is_over = true;
        }
        assert_eq!(languages.way(&["ru", "el"]), Way::Rests, "nobody wants it any more");
        languages.troubles.borrow_mut().insert("el", Trouble::Offline);
        assert_eq!(languages.way(&["ru", "el"]), Way::Stopped(Trouble::Offline));
        assert_eq!(languages.way(&["ru"]), Way::Rests);
    }

    #[test]
    fn what_is_ready_needs_no_download() {
        let languages = Languages::sample(&["pt", "el"], &["th", "zh-Hans"]);
        for code in ["en", "en-GB", "pt-BR", "pt-PT", "el", "th", "zh-Hans"] {
            assert!(languages.is_ready(code), "{code}");
            assert_eq!(languages.missing(code), 0, "{code}");
        }
        assert!(!languages.is_ready("zh-Hant"));
        assert!(languages.missing("cs") > 10);
        assert!(!languages.is_ready("ka"));
        assert_eq!(languages.missing("ka"), 0, "nobody has it");
        assert!(!languages.hear_system(vec!["th".to_owned(), "zh-Hans".to_owned()]));
        assert!(languages.hear_system(Vec::new()));
        assert!(!languages.is_ready("th"));
    }

    #[test]
    fn a_size_is_never_nothing() {
        assert_eq!([0, 400_000, 1_499_999, 26_500_000].map(megabytes), [1, 1, 1, 27]);
    }
}
