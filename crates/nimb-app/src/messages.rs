//! The notifications of other applications: caught while the system would show them, told with a
//! banner of ours, and kept in the list below the island.
//!
//! What is in them stays in the memory of this process. It is written nowhere, and it goes with
//! the time that the user has chosen. The system tells when something comes, so nothing is asked
//! regularly.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use nimb_controls::alerts::Alerts;
use nimb_core::{
    messages::{Messages as Choices, Show, Sound, Words},
    settings::Settings,
};
use nimb_shell::{Caught, FrontWatch, Message, MessageWatch};
use nimb_ui::{
    Island as Page, Limits as LimitsPage, MessageLine, NoticeContent, NoticeEvents, PageKind,
    Panel, Rest,
};
use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode, VecModel};

use crate::{
    island::update,
    notices::{Action, Button, Notice, Notices, Quiet, Source, Told},
    pause::Pause,
};

/// Conversations. The older ones are in the list of the system.
const MOST: usize = 50;
/// A title, and a text of a few lines. The rest is in the application.
const MOST_WORDS: usize = 600;
/// Icons are shown at 30 points, on displays with up to 2 pixels per point.
pub const ICON_SIDE: u32 = 60;
/// Ages are shown in minutes.
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
/// What the timer sounds like otherwise.
const BELL: &str = "Glass";
/// The calendar of the system, which reminds of the same events as we do.
const CALENDAR: &str = "Calendar.app";
/// Two reminders of the same event are not further apart than this.
const SAME_TIME: Duration = Duration::from_secs(120);
/// Beside the settings, while the sounds of the system are off.
const VOLUME: &str = "alert-volume";

/// A conversation in another application, or the news of NimbTray about one thing.
struct Entry {
    /// Tells it apart from the others.
    key: String,
    what: What,
    came: SystemTime,
    /// So many have come since the user looked.
    new: u32,
}

enum What {
    Message(Rc<Message>),
    Own { source: Source, content: NoticeContent, action: Option<Action> },
}

impl What {
    fn app(&self) -> Option<&str> {
        match self {
            Self::Message(message) => Some(&message.app),
            Self::Own { .. } => None,
        }
    }

    /// The same one, perhaps with other words.
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Message(message), Self::Message(other)) => message.id == other.id,
            _ => false,
        }
    }
}

impl Entry {
    /// The clock may have been set back.
    fn age(&self) -> Duration {
        self.came.elapsed().unwrap_or_default()
    }
}

/// What has come lately, the newest first.
#[derive(Default)]
struct List(Vec<Entry>);

impl List {
    /// Puts it on top. Returns whether it was there with other words before.
    fn add(&mut self, key: String, what: What, new: u32) -> bool {
        let same = |entry: &Entry| entry.what.is(&what);
        let changed = self.0.iter().any(same);
        let known = self.0.iter().position(|entry| same(entry) || entry.key == key);
        let before = known.map_or(0, |index| self.0.remove(index).new);
        let new = if changed { before } else { before + new };
        self.0.insert(0, Entry { key, what, came: SystemTime::now(), new });
        self.0.truncate(MOST);
        changed
    }

    fn remove(&mut self, wrong: impl Fn(&Entry) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(|entry| !wrong(entry));
        before != self.0.len()
    }

    /// The user knows about these.
    fn see(&mut self, known: impl Fn(&Entry) -> bool) -> bool {
        let new = self.0.iter_mut().filter(|entry| entry.new > 0 && known(entry));
        new.map(|entry| entry.new = 0).count() > 0
    }

    fn count_new(&self) -> u32 {
        self.0.iter().map(|entry| entry.new).sum()
    }

    /// The application with the newest one that nobody has seen.
    fn sender(&self) -> Option<&Message> {
        let new = self.0.iter().filter(|entry| entry.new > 0);
        new.into_iter().find_map(|entry| match &entry.what {
            What::Message(message) => Some(&**message),
            What::Own { .. } => None,
        })
    }

    /// Those that belong into one row: a conversation, or a whole application if its name is all
    /// that may be seen.
    fn rows(&self, choices: &Choices) -> Vec<Vec<&Entry>> {
        let mut rows: Vec<Vec<&Entry>> = Vec::new();
        for entry in &self.0 {
            let app = entry.what.app().filter(|app| choices.words_of(app) == Words::Nothing);
            let same = |row: &&mut Vec<&Entry>| app.is_some() && row[0].what.app() == app;
            match rows.iter_mut().find(same) {
                Some(row) => row.push(entry),
                None => rows.push(vec![entry]),
            }
        }
        rows
    }
}

type OnApp = Box<dyn Fn(&str, Option<&Path>)>;
type OnPage = Box<dyn Fn(PageKind)>;
type OnChange = Box<dyn Fn(u32)>;
/// Whether we have reminded of the event with this title.
type OnReminder = Box<dyn Fn(&str) -> bool>;

pub struct Messages {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    catches: bool,
    /// Nothing of an earlier run is left beside the displays.
    mended: Cell<bool>,
    notices: RefCell<Weak<Notices>>,
    choices: RefCell<Choices>,
    /// The user wants to see the list below the island.
    listed: Cell<bool>,
    watch: RefCell<Option<MessageWatch>>,
    /// Tells when the user goes to one of the applications.
    front: RefCell<Option<FrontWatch>>,
    /// Handed over by the thread that catches them.
    caught: Arc<Mutex<Vec<Caught>>>,
    list: RefCell<List>,
    /// The keys of the entries in each row that is on the screen.
    rows: RefCell<Vec<Vec<String>>>,
    lines: Rc<VecModel<MessageLine>>,
    icons: RefCell<HashMap<PathBuf, Image>>,
    /// Keeps the system from playing its own sounds.
    alerts: Alerts,
    /// The user wants silence for a time.
    pause: Rc<Pause>,
    detailed: Cell<bool>,
    expiry: Timer,
    ages: Timer,
    on_app: RefCell<Option<OnApp>>,
    on_page: RefCell<Option<OnPage>>,
    on_change: RefCell<Option<OnChange>>,
    on_reminder: RefCell<Option<OnReminder>>,
    /// The banners of the calendar of the system: the title, the keys of both kinds and the time.
    reminders: RefCell<Vec<(String, [String; 2], SystemTime)>>,
}

impl Messages {
    /// `folder` is where the settings are. A copy without one changes nothing in the system, and
    /// without `catches` it leaves the notifications there.
    pub fn new(
        panel: &Panel,
        rest: &Rest,
        folder: Option<&Path>,
        catches: bool,
        pause: Rc<Pause>,
    ) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            rest: rest.as_weak(),
            catches: catches && nimb_shell::CATCHES_MESSAGES,
            mended: Cell::default(),
            notices: RefCell::default(),
            choices: RefCell::default(),
            listed: Cell::default(),
            watch: RefCell::default(),
            front: RefCell::default(),
            caught: Arc::default(),
            list: RefCell::default(),
            rows: RefCell::default(),
            lines: Rc::default(),
            icons: RefCell::default(),
            alerts: Alerts::new(folder.map(|folder| folder.join(VOLUME)).as_deref()),
            pause,
            detailed: Cell::default(),
            expiry: Timer::default(),
            ages: Timer::default(),
            on_app: RefCell::default(),
            on_page: RefCell::default(),
            on_change: RefCell::default(),
            on_reminder: RefCell::default(),
            reminders: RefCell::default(),
        });
        let weak = Rc::downgrade(&this);
        panel.global::<NoticeEvents>().on_caught(move || {
            if let Some(this) = weak.upgrade() {
                this.take();
            }
        });
        let weak = Rc::downgrade(&this);
        this.pause.on_change(move || {
            if let Some(this) = weak.upgrade() {
                this.follow_sound();
            }
        });
        let page = rest.global::<Page>();
        page.set_messages(this.lines.clone().into());
        let on_row = |action: fn(&Rc<Self>, &[String])| {
            let weak = Rc::downgrade(&this);
            move |index: i32| {
                let Some(this) = weak.upgrade() else { return };
                let index = usize::try_from(index).ok();
                let keys = index.and_then(|index| this.rows.borrow().get(index).cloned());
                let Some(keys) = keys else { return };
                let weak = Rc::downgrade(&this);
                // Later, because the row is still handling the press.
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(this) = weak.upgrade() {
                        action(&this, &keys);
                    }
                });
            }
        };
        page.on_open_message(on_row(|this, keys| {
            // The newest one of the row.
            if let Some(key) = keys.first() {
                this.open(key);
            }
            this.forget(keys);
        }));
        page.on_remove_message(on_row(|this, keys| this.forget(keys)));
        let weak = Rc::downgrade(&this);
        page.on_clear_messages(move || {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(this) = weak.upgrade() {
                    this.list.take();
                    this.changed();
                }
            });
        });
        this
    }

    pub fn connect(self: &Rc<Self>, notices: &Rc<Notices>) {
        self.notices.replace(Rc::downgrade(notices));
        let weak = Rc::downgrade(self);
        notices.on_told(move |told| {
            let Some(this) = weak.upgrade().filter(|this| this.choices.borrow().on) else { return };
            match told {
                Told::Came { notice, seen } => this.add_own(notice, seen),
                Told::Gone(source) => this.remove(
                    |entry| matches!(entry.what, What::Own { source: own, .. } if own == source),
                ),
            }
        });
    }

    /// Calls back with an application that has sent something for the first time, or that has
    /// moved.
    pub fn on_app(&self, listener: impl Fn(&str, Option<&Path>) + 'static) {
        self.on_app.replace(Some(Box::new(listener)));
    }

    /// Calls back when a page of the panel says more about a line of the list.
    pub fn on_page(&self, listener: impl Fn(PageKind) + 'static) {
        self.on_page.replace(Some(Box::new(listener)));
    }

    /// Calls back with the number of new ones for the island.
    pub fn on_change(&self, listener: impl Fn(u32) + 'static) {
        self.on_change.replace(Some(Box::new(listener)));
    }

    /// Asks whether we have already reminded of the event with this title.
    pub fn on_reminder(&self, listener: impl Fn(&str) -> bool + 'static) {
        self.on_reminder.replace(Some(Box::new(listener)));
    }

    /// Whether the calendar of the system has just reminded of this event with a banner here.
    pub fn has_reminded(&self, title: &str) -> bool {
        let mut reminders = self.reminders.borrow_mut();
        reminders.retain(|(_, _, came)| came.elapsed().is_ok_and(|age| age < SAME_TIME));
        reminders.iter().any(|(other, _, _)| other == title.trim())
    }

    /// Takes that banner away, because a better one says the same.
    pub fn take_reminder_back(self: &Rc<Self>, title: &str) {
        let Some(notices) = self.notices.borrow().upgrade() else { return };
        let (same, others) = std::mem::take(&mut *self.reminders.borrow_mut())
            .into_iter()
            .partition(|(other, _, _)| other == title.trim());
        self.reminders.replace(others);
        for (_, [message, alert], _) in same {
            notices.withdraw_one(Source::Message, &message);
            notices.withdraw_one(Source::Alert, &alert);
            self.forget(&[message]);
        }
    }

    pub fn apply(self: &Rc<Self>, settings: &Settings) {
        self.choices.replace(settings.messages.clone());
        self.choices.borrow_mut().on &= self.catches;
        self.listed.set(are_listed(settings));
        if let Some(rest) = self.rest.upgrade() {
            let page = rest.global::<Page>();
            page.set_message_lines(settings.messages.lines.clamp(1, 4) as i32);
            page.set_message_rows(settings.messages.rows.clamp(1, 12) as i32);
        }
        if !self.choices.borrow().on {
            self.list.take();
            if let Some(notices) = self.notices.borrow().upgrade() {
                notices.withdraw(Source::Message);
                notices.withdraw(Source::Alert);
            }
        }
        self.follow();
        self.changed();
    }

    /// Call it again when the permission may have been given or taken away.
    pub fn follow(self: &Rc<Self>) {
        let on = self.choices.borrow().on;
        if !on || (self.watch.borrow().is_some() && !nimb_shell::keys_allowed()) {
            self.watch.take();
            self.front.take();
        }
        if on && self.watch.borrow().is_none() {
            let (caught, panel) = (self.caught.clone(), self.panel.clone());
            self.watch.replace(MessageWatch::new(move |new| {
                caught.lock().unwrap_or_else(PoisonError::into_inner).push(new);
                // Fails only when the event loop has ended.
                let _ = panel.upgrade_in_event_loop(|panel| {
                    panel.global::<NoticeEvents>().invoke_caught();
                });
            }));
            let weak = Rc::downgrade(self);
            let follow = move || {
                if let Some(this) = weak.upgrade() {
                    this.follow_front();
                }
            };
            let watch = self.watch.borrow().is_some().then(|| FrontWatch::new(follow));
            self.front.replace(watch);
        }
        // The watch does it as well.
        if self.catches && !self.mended.replace(true) && !self.works() {
            nimb_shell::mend_messages();
        }
        self.follow_sound();
        // Until then nothing would come into the list.
        let listed = self.listed.get() && self.works();
        if let Some(rest) = self.rest.upgrade() {
            rest.global::<Page>().set_listing(listed);
        }
        if let Some(notices) = self.notices.borrow().upgrade() {
            notices.set_listed(listed);
        }
    }

    /// The system is silent when NimbTray plays the sounds, or when nothing may be heard for a
    /// time. Without the watch it shows them itself, and then it may also be heard.
    fn follow_sound(&self) {
        let silent = self.choices.borrow().mutes_system() || self.pause.is_quiet();
        self.alerts.set_muted(self.works() && silent);
    }

    /// Before the program ends.
    pub fn leave(&self) {
        // First, or a notification of this moment would be lost.
        self.watch.take();
        self.alerts.restore();
    }

    /// Whether they are caught now.
    fn works(&self) -> bool {
        self.watch.borrow().is_some()
    }

    /// Rings for a timer while the sounds of the system are off. Nobody who wants quiet
    /// notifications wants to miss that. False if the system can do it.
    pub fn ring(&self) -> bool {
        let Some(before) = self.alerts.volume_before() else { return false };
        let choices = self.choices.borrow();
        let play = |tune: &str, volume| nimb_shell::play_tune(tune, volume as f32 / 100.0);
        let own = choices.sound == Sound::Own;
        // A file of the user may be gone.
        (own && play(&choices.tune, choices.volume)) || play(BELL, before)
    }

    /// The user wants them, and only the permission is missing.
    pub fn waits_for_permission(&self) -> bool {
        self.choices.borrow().on && !self.works()
    }

    /// There is a new reading.
    pub fn limits_changed(&self) {
        if self.detailed.get() {
            self.show();
        }
    }

    /// The details of the island are about to be seen, or gone.
    pub fn set_detailed(self: &Rc<Self>, detailed: bool) {
        if self.detailed.replace(detailed) == detailed {
            return;
        }
        if let Some(notices) = self.notices.borrow().upgrade() {
            notices.set_hanging(detailed);
        }
        if detailed {
            // The computer may have slept, and then some of them are too old by now.
            self.changed();
            let weak = Rc::downgrade(self);
            self.ages.start(TimerMode::Repeated, MINUTE, move || {
                if let Some(this) = weak.upgrade() {
                    this.show();
                }
            });
        } else {
            self.ages.stop();
            self.see_all();
        }
    }

    /// The user has looked at the island, or at the panel in its place.
    pub fn see_all(self: &Rc<Self>) {
        if self.list.borrow_mut().see(|_| true) {
            self.changed();
        }
    }

    pub fn icon(&self, program: &Path) -> Image {
        if let Some(icon) = self.icons.borrow().get(program) {
            return icon.clone();
        }
        let icon = nimb_shell::file_icon(program, ICON_SIDE).map(Image::from_rgba8);
        let icon = icon.unwrap_or_default();
        self.icons.borrow_mut().insert(program.to_owned(), icon.clone());
        icon
    }

    /// Whoever goes to an application sees there what it had to tell.
    fn follow_front(self: &Rc<Self>) {
        let Some(front) = nimb_shell::front_app() else { return };
        let there = |entry: &Entry| match &entry.what {
            What::Message(message) => message.program.as_deref() == Some(&*front),
            What::Own { .. } => false,
        };
        if self.list.borrow_mut().see(there) {
            self.changed();
        }
    }

    fn take(self: &Rc<Self>) {
        let caught =
            std::mem::take(&mut *self.caught.lock().unwrap_or_else(PoisonError::into_inner));
        if !self.choices.borrow().on {
            return;
        }
        for new in caught {
            match new {
                Caught::Came(message) => self.came(message),
                Caught::Gone(id) => {
                    if let Some(notices) = self.notices.borrow().upgrade() {
                        notices.withdraw_one(Source::Alert, &id);
                    }
                }
            }
        }
        self.changed();
    }

    fn came(self: &Rc<Self>, message: Message) {
        let program = message.program.as_deref();
        if !self.choices.borrow().knows(&message.app, program)
            && let Some(listener) = &*self.on_app.borrow()
        {
            listener(&message.app, program);
        }
        let (rule, tune, volume) = {
            let choices = self.choices.borrow();
            let volume = choices.volume as f32 / 100.0;
            (
                choices.rule(&message.app),
                choices.tune_of(&message.app, self.pause.is_quiet()),
                volume,
            )
        };
        if rule.show == Show::Nothing {
            return;
        }
        let reminder = is_reminder(&message);
        if reminder && self.on_reminder.borrow().as_ref().is_some_and(|told| told(&message.title)) {
            return;
        }
        let Some(notices) = self.notices.borrow().upgrade() else { return };
        let message = Rc::new(message);
        let key = key(&message);
        // Whoever is there already does not have to look at the island for it.
        let there = message.program.is_some() && nimb_shell::front_app() == message.program;
        let what = What::Message(message.clone());
        let changed = self.list.borrow_mut().add(key.clone(), what, u32::from(!there));
        let quiet = notices.quiet();
        if !changed
            && (quiet == Quiet::No || rule.urgent)
            && let Some(tune) = tune
        {
            nimb_shell::play_tune(&tune, volume);
        }
        let alert = message.stays && !message.locked;
        // An ordinary one that has to wait is no news later. It is in the list.
        let waits = quiet != Quiet::No && !rule.urgent && !alert && !notices.is_held();
        if rule.show == Show::List || message.locked || waits {
            return;
        }
        if reminder {
            let keys = [key.clone(), message.id.clone()];
            let title = message.title.trim().to_owned();
            self.reminders.borrow_mut().push((title, keys, SystemTime::now()));
        }
        let picture = message.program.as_deref().map(|program| self.icon(program));
        let content = self.content(&message);
        let on = |action: fn(&Rc<Self>, &str, &Message)| -> Action {
            let (weak, key, message) = (Rc::downgrade(self), key.clone(), message.clone());
            Rc::new(move || {
                if let Some(this) = weak.upgrade() {
                    action(&this, &key, &message);
                }
            })
        };
        let button = |label: &String| Button {
            label: label.clone(),
            minutes: 0,
            run: {
                let (weak, key) = (Rc::downgrade(self), key.clone());
                let (message, label) = (message.clone(), label.clone());
                Rc::new(move || {
                    let Some(this) = weak.upgrade() else { return };
                    if let Some(watch) = &*this.watch.borrow() {
                        watch.act(&message, &label);
                    }
                    this.forget(std::slice::from_ref(&key));
                })
            },
        };
        notices.show(Notice {
            key: if alert { message.id.clone() } else { key.clone() },
            title: content.title.into(),
            text: content.text.into(),
            picture,
            action: Some(on(|this, key, _| {
                this.open(key);
                this.forget(&[key.to_owned()]);
            })),
            dismissed: Some(if alert {
                on(|this, key, message| {
                    if let Some(watch) = &*this.watch.borrow() {
                        watch.dismiss(message);
                    }
                    this.see(key);
                })
            } else {
                on(|this, key, _| this.see(key))
            }),
            buttons: if alert { message.buttons.iter().map(button).collect() } else { Vec::new() },
            // It leaves when the user has answered or the application takes it back.
            stay: if alert { Some(0) } else { rule.stay },
            urgent: rule.urgent,
            ..Notice::new(if alert { Source::Alert } else { Source::Message })
        });
    }

    /// `seen` if a banner says the same.
    fn add_own(self: &Rc<Self>, notice: &Notice, seen: bool) {
        let content = NoticeContent { buttons: ModelRc::default(), ..notice.content() };
        let action = notice.action.clone();
        let source = notice.source;
        let key = format!("{source:?} {:?}", notice.service);
        let what = What::Own { source, content, action };
        self.list.borrow_mut().add(key, what, u32::from(!seen));
        self.changed();
    }

    /// What may be seen of it.
    fn content(&self, message: &Message) -> NoticeContent {
        let (title, text) = words(message, self.choices.borrow().words_of(&message.app));
        let picture = message.program.as_deref().map(|program| self.icon(program));
        Notice { title, text, picture, ..Notice::new(Source::Message) }.content()
    }

    /// What a row says, with the newest one of it.
    fn line(&self, row: &[&Entry]) -> MessageLine {
        let notice = match &row[0].what {
            What::Message(message) => self.content(message),
            What::Own { content, .. } => content.clone(),
        };
        let new: u32 = row.iter().map(|entry| entry.new).sum();
        MessageLine {
            notice,
            count: new.try_into().unwrap_or(i32::MAX),
            age: (row[0].age().as_secs() / 60).try_into().unwrap_or(i32::MAX),
        }
    }

    fn show(&self) {
        let (Some(rest), Some(panel)) = (self.rest.upgrade(), self.panel.upgrade()) else { return };
        let list = self.list.borrow();
        let choices = self.choices.borrow();
        let rows = list.rows(&choices);
        let keys = |row: &Vec<&Entry>| row.iter().map(|entry| entry.key.clone()).collect();
        self.rows.replace(rows.iter().map(keys).collect());
        update(&self.lines, rows.iter().map(|row| self.line(row)).collect());
        let briefs = panel.global::<LimitsPage>().get_briefs();
        rest.global::<Page>().set_strips(if choices.limits { briefs } else { ModelRc::default() });
    }

    fn open(&self, key: &str) {
        let list = self.list.borrow();
        let Some(entry) = list.0.iter().find(|entry| entry.key == key) else { return };
        match &entry.what {
            What::Message(message) => match &*self.watch.borrow() {
                Some(watch) => watch.open(message),
                None => {
                    if let Some(program) = &message.program {
                        nimb_shell::open_file(program);
                    }
                }
            },
            What::Own { source, action, .. } => {
                let (source, action) = (*source, action.clone());
                drop(list);
                // The same as a press on its banner, and otherwise the page about it.
                if let Some(action) = action {
                    action();
                } else if let Some(listener) = &*self.on_page.borrow() {
                    listener(page_of(source));
                }
            }
        }
    }

    fn see(self: &Rc<Self>, key: &str) {
        if self.list.borrow_mut().see(|entry| entry.key == key) {
            self.changed();
        }
    }

    fn forget(self: &Rc<Self>, keys: &[String]) {
        self.remove(|entry| keys.contains(&entry.key));
    }

    fn remove(self: &Rc<Self>, wrong: impl Fn(&Entry) -> bool) {
        if self.list.borrow_mut().remove(wrong) {
            self.changed();
        }
    }

    /// The list is another one, or it is shown in another way.
    fn changed(self: &Rc<Self>) {
        self.expire();
        let (new, sender) = {
            let list = self.list.borrow();
            let sender = list.sender().and_then(|message| message.program.clone());
            (list.count_new(), sender)
        };
        if let Some(rest) = self.rest.upgrade() {
            let icon = sender.map(|program| self.icon(&program)).unwrap_or_default();
            let page = rest.global::<Page>();
            if page.get_sender() != icon {
                page.set_sender(icon);
            }
        }
        if let Some(listener) = &*self.on_change.borrow() {
            let seen = self.choices.borrow().count;
            listener(if seen { new } else { 0 });
        }
        if self.detailed.get() {
            self.show();
        }
    }

    /// Drops what is too old, and looks again when the next one is.
    fn expire(self: &Rc<Self>) {
        let keep = HOUR * self.choices.borrow().keep;
        if keep.is_zero() {
            self.expiry.stop();
            return;
        }
        let mut list = self.list.borrow_mut();
        list.remove(|entry| entry.age() >= keep);
        let oldest = list.0.iter().map(Entry::age).max();
        let Some(oldest) = oldest else {
            self.expiry.stop();
            return;
        };
        let weak = Rc::downgrade(self);
        self.expiry.start(TimerMode::SingleShot, keep.saturating_sub(oldest), move || {
            if let Some(this) = weak.upgrade() {
                this.changed();
            }
        });
    }
}

/// Whether they are in a list below the island, for whoever brings the pointer to it.
pub fn are_listed(settings: &Settings) -> bool {
    nimb_shell::CATCHES_MESSAGES && settings.lists_messages()
}

/// What an application sends about one thing belongs together, such as all that one person writes.
fn key(message: &Message) -> String {
    format!("{}\n{}", message.app, message.title)
}

/// The title and the text that may be seen.
fn words(message: &Message, words: Words) -> (String, String) {
    let clean = |text: &str| {
        let mut clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some((end, _)) = clean.char_indices().nth(MOST_WORDS) {
            clean.truncate(end);
            clean.push('…');
        }
        clean
    };
    let title = Some(clean(&message.title)).filter(|title| !title.is_empty());
    let title = title.unwrap_or_else(|| message.app.clone());
    match words {
        Words::Nothing => (message.app.clone(), String::new()),
        Words::Name => (title, String::new()),
        Words::All => {
            let parts = [clean(&message.subtitle), clean(&message.body)];
            let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
            (title, parts.join(": "))
        }
    }
}

/// Whether it comes from the calendar of the system.
fn is_reminder(message: &Message) -> bool {
    message.program.as_deref().and_then(Path::file_name).is_some_and(|name| name == CALENDAR)
}

/// Where the panel says more about it.
fn page_of(source: Source) -> PageKind {
    match source {
        Source::AiFinished | Source::LimitAlmostUsed | Source::LimitReset => PageKind::Limits,
        Source::Timer | Source::TimerSwitched => PageKind::Timer,
        Source::Event => PageKind::Calendar,
        Source::BatteryLow
        | Source::BatteryFull
        | Source::ProcessorHot
        | Source::DiskLow
        | Source::MemoryLow
        | Source::Relief => PageKind::System,
        _ => PageKind::Home,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn message(id: &str, app: &str, title: &str, body: &str) -> Message {
        Message {
            id: id.into(),
            app: app.into(),
            program: Some(format!("/Applications/{app}.app").into()),
            title: title.into(),
            subtitle: String::new(),
            body: body.into(),
            stays: false,
            buttons: Vec::new(),
            locked: false,
        }
    }

    fn add(list: &mut List, id: &str, app: &str, title: &str) -> bool {
        let message = message(id, app, title, id);
        list.add(key(&message), What::Message(Rc::new(message)), 1)
    }

    fn told(list: &List, choices: &Choices) -> Vec<(usize, u32)> {
        let new = |row: &Vec<&Entry>| (row.len(), row.iter().map(|entry| entry.new).sum());
        list.rows(choices).iter().map(new).collect()
    }

    #[test]
    fn a_conversation_has_one_row_with_its_newest_words() {
        let mut list = List::default();
        assert!(!add(&mut list, "1", "Chat", "Anna"));
        assert!(!add(&mut list, "2", "Chat", "Ben"));
        assert!(!add(&mut list, "3", "Chat", "Anna"));
        assert!(add(&mut list, "3", "Chat", "Anna"), "only its words are others");
        assert!(!add(&mut list, "4", "Mail", "Anna"));
        assert_eq!(list.count_new(), 4);
        let mut choices = Choices::default();
        assert_eq!(told(&list, &choices), [(1, 1), (1, 2), (1, 1)]);
        assert_eq!(list.sender().unwrap().app, "Mail");
        // Without names, nobody sees how many people have written.
        choices.change("Chat", |rule| rule.words = Some(Words::Nothing));
        assert_eq!(told(&list, &choices), [(1, 1), (2, 3)]);
        assert!(list.see(|entry| entry.what.app() == Some("Mail")));
        assert_eq!((list.count_new(), &*list.sender().unwrap().app), (3, "Chat"));
        assert!(list.see(|_| true) && !list.see(|_| true));
        assert!(list.sender().is_none());
        assert!(list.remove(|entry| entry.key == "Chat\nBen") && list.0.len() == 2);
    }

    #[test]
    fn the_list_ends_somewhere() {
        let mut list = List::default();
        for index in 0..MOST + 5 {
            add(&mut list, &index.to_string(), "Chat", &index.to_string());
        }
        assert_eq!(list.0.len(), MOST);
        assert_eq!(list.0[0].key, format!("Chat\n{}", MOST + 4));
    }

    #[test]
    fn only_the_wanted_words_are_seen() {
        let written = Message {
            subtitle: "Garden".into(),
            ..message("1", "Chat", "Anna", "The tomatoes\n\n are  ripe.")
        };
        let of = |wanted| words(&written, wanted);
        assert_eq!(of(Words::All), ("Anna".into(), "Garden: The tomatoes are ripe.".into()));
        assert_eq!(of(Words::Name), ("Anna".into(), String::new()));
        assert_eq!(of(Words::Nothing), ("Chat".into(), String::new()));
        let nameless = message("2", "Chat", " ", "Hello");
        assert_eq!(words(&nameless, Words::Name).0, "Chat");
        let long = words(&message("3", "Chat", "Anna", &"я".repeat(5000)), Words::All).1;
        assert_eq!(long.chars().count(), MOST_WORDS + 1);
    }
}
