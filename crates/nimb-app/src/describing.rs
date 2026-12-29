//! Gets the model that finds pictures and videos by a description, because the user wants it, and
//! knows whether it is here.
//!
//! This process never opens it. The one that looks at pictures does, and one that reads phrases
//! while the search window is open. Nothing runs here without a download.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use nimb_core::search::{Choice, Search};
use nimb_describe::{IS_AVAILABLE, Reader, Stop, Store, Trouble, package, place, store};
use nimb_search::finder::Read;

use crate::{controller::Controller, languages, modules::report};

/// Beside the settings.
const FOLDER: &str = "models";
/// Nobody sees more steps of a bar.
const TELL_EVERY: Duration = Duration::from_millis(200);

pub struct Describing {
    /// `None` where nothing can be described, and for samples.
    store: Option<Store>,
    is_here: Cell<bool>,
    run: RefCell<Option<Run>>,
    trouble: Cell<Option<Trouble>>,
}

/// The model is on its way.
struct Run {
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

/// How it is with the model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    Rests,
    /// In bytes.
    Comes {
        bytes: u64,
    },
    Stopped(Trouble),
    Here,
}

thread_local! {
    /// What the thread wakes. The program has one controller.
    static WAKE: RefCell<Option<Weak<Controller>>> = const { RefCell::new(None) };
}

fn wake() {
    // Fails only when the event loop has ended.
    let _ = slint::invoke_from_event_loop(|| {
        let controller = WAKE.with_borrow(|weak| weak.as_ref().and_then(Weak::upgrade));
        if let Some(controller) = controller {
            controller.describing().hear(&controller);
        }
    });
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the model is, for the process that looks at pictures. `settings` is the folder with the
/// settings.
pub fn model(settings: PathBuf) -> Option<PathBuf> {
    IS_AVAILABLE.then(|| place(&store(settings.join(FOLDER), None))).flatten()
}

impl Describing {
    /// Without a `folder`, only samples are shown. The files come from somewhere else than usual
    /// if there is a `server`.
    pub fn new(folder: Option<PathBuf>, server: Option<String>) -> Self {
        let store = folder.filter(|_| IS_AVAILABLE).map(|folder| {
            let store = store(folder.join(FOLDER), server);
            store.tidy();
            store
        });
        let is_here = store.as_ref().and_then(place).is_some();
        Self {
            store,
            is_here: Cell::new(is_here),
            run: RefCell::default(),
            trouble: Cell::default(),
        }
    }

    pub fn is_here(&self) -> bool {
        self.is_here.get()
    }

    /// Nobody has asked for it yet, but it could come.
    pub fn rests(&self) -> bool {
        self.store.is_some() && self.way() == Way::Rests
    }

    pub fn way(&self) -> Way {
        if self.is_here() {
            return Way::Here;
        }
        if let Some(run) = self.run.borrow().as_ref().filter(|run| !run.is_over) {
            return Way::Comes { bytes: lock(&run.told).bytes };
        }
        self.trouble.get().map_or(Way::Rests, Way::Stopped)
    }

    /// To download, or what it takes on the disk.
    pub fn megabytes(&self) -> i32 {
        let model = package();
        languages::megabytes(if self.is_here() { model.size() } else { model.download() })
    }

    /// Reads phrases while the search window is open.
    pub fn reader(&self, rules: &Search) -> Option<Read> {
        let wanted = rules.looking.on && rules.looking.describe && self.is_here();
        let reader = Reader::new(self.store.as_ref().filter(|_| wanted).and_then(place)?);
        Some(Box::new(move |phrase| reader.describe(phrase)))
    }

    /// The user wants to find by a description, so pictures have to be looked at too.
    pub fn get(&self, controller: &Rc<Controller>) {
        let Some(store) = self.store.clone().filter(|_| self.run.borrow().is_none()) else {
            return;
        };
        WAKE.replace(Some(Rc::downgrade(controller)));
        self.trouble.set(None);
        controller.edit_settings(|settings| {
            settings.search.files.choice = Choice::On;
            settings.search.looking.on = true;
            settings.search.looking.describe = true;
        });
        let (stop, told) = (Stop::default(), Arc::<Mutex<Told>>::default());
        let work = {
            let (stop, told) = (stop.clone(), told.clone());
            move || {
                let mut last = Instant::now();
                let end = store.get(package(), &stop, &mut |bytes| {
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
        let thread = thread::Builder::new().name("model".into()).spawn(work);
        if report("get the model", thread).is_some() {
            self.run.replace(Some(Run { stop, told, is_over: false }));
        } else {
            self.trouble.set(Some(Trouble::Failed));
        }
        controller.show_looking();
    }

    pub fn stop(&self, controller: &Controller) {
        if let Some(run) = &mut *self.run.borrow_mut() {
            run.is_over = true;
            run.stop.now();
        }
        controller.show_looking();
    }

    /// Without the model its numbers are of no use, so they go too.
    pub fn remove(&self, controller: &Rc<Controller>) {
        let Some(store) = &self.store else { return };
        // The process that looks at pictures has the files open.
        controller.looking().forget_numbers(controller, || {
            report("remove the model", store.remove(package().code));
        });
        self.is_here.set(place(store).is_some());
        controller.show_looking();
    }

    /// The thread has said something.
    fn hear(&self, controller: &Rc<Controller>) {
        let end = self.run.borrow().as_ref().and_then(|run| lock(&run.told).end.take());
        if let Some(end) = end {
            self.run.take();
            self.trouble.set(end.err().filter(|trouble| *trouble != Trouble::Stopped));
            let is_here = self.store.as_ref().and_then(place).is_some();
            if is_here && !self.is_here.replace(is_here) {
                // Everything is looked at once more.
                controller.looking().begin_again(controller);
            }
        }
        controller.show_looking();
    }
}

/// What has not come to its end begins anew the next time.
impl Drop for Describing {
    fn drop(&mut self) {
        if let Some(run) = &*self.run.borrow() {
            run.stop.now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_gets_nothing() {
        let describing = Describing::new(None, None);
        assert_eq!((describing.way(), describing.rests()), (Way::Rests, false));
        assert!(describing.reader(&Search::default()).is_none());
        assert!((100..200).contains(&describing.megabytes()));
    }

    #[test]
    fn the_bar_goes_away_at_once() {
        let describing = Describing::new(None, None);
        let told = Arc::new(Mutex::new(Told { bytes: 7, end: None }));
        describing.run.replace(Some(Run { stop: Stop::default(), told, is_over: false }));
        assert_eq!(describing.way(), Way::Comes { bytes: 7 });
        if let Some(run) = &mut *describing.run.borrow_mut() {
            run.is_over = true;
        }
        assert_eq!(describing.way(), Way::Rests);
        describing.trouble.set(Some(Trouble::Offline));
        assert_eq!(describing.way(), Way::Stopped(Trouble::Offline));
        let before = describing.megabytes();
        describing.is_here.set(true);
        assert_eq!(describing.way(), Way::Here);
        assert!(describing.megabytes() > before, "it is packed on its way");
    }
}
