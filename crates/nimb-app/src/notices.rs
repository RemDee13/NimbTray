//! Shows notifications, one banner at a time.
//!
//! The window exists only while there is something to show and a short time after. A movement is a
//! pure function of time in `nimb_core::notice`. The clock of the interface drives it, and the
//! clock stands still together with the banner. Otherwise there are only single-shot timers.

mod battery;
mod queue;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, SystemTime},
};

use nimb_controls::{
    alarm::Alarm,
    battery::{self as power, PowerMonitor},
};
use nimb_core::{
    layout::Rect,
    look::{Look, Motion as Speed},
    messages::{Messages, Sound},
    notice::{Animation, Frame, Motion, NECK, Notices as Choices, Size, Spot, Stage},
    settings::Settings,
    theme::Theme as ThemeChoice,
};
use nimb_limits::usage::local_offset;
use nimb_shell::{BackdropKind, Drops, QuietWatch};
use nimb_ui::{
    Banner, NoticeButton, NoticeContent, NoticeEvents, NoticeWords, Panel, ServiceKind, Theme,
};
use slint::{ComponentHandle, Image, ModelRc, PlatformError, Timer, TimerMode};

pub use nimb_ui::NoticeSource as Source;

use crate::{awake::minute_of_day, controller::paint, modules::report};
use queue::{Added, Queue};

pub use queue::Quiet;

/// The banner goes soon after the pointer has left it.
const AFTER_POINTER: Duration = Duration::from_secs(2);
/// Enough to draw a banner for the first time.
const FIRST_PICTURE: Duration = Duration::from_millis(20);
/// A window that was just needed is often needed again soon.
const RELEASE: Duration = Duration::from_secs(20);
/// A wheel has no end that could be seen, so a pause is the end.
const SCROLL_PAUSE: Duration = Duration::from_millis(160);
/// The system reports a change a moment before it is complete.
const QUIET_PAUSE: Duration = Duration::from_millis(600);
/// Pulled this far, the banner goes away by itself. Less, and it comes back.
const PULLED_AWAY: f64 = 24.0;
/// How far a hand would have to move for the whole way back.
const PULL_LENGTH: f64 = 140.0;
/// A banner has room for this many buttons.
const BUTTONS: usize = 2;

pub type Action = Rc<dyn Fn()>;

pub struct Button {
    pub label: String,
    /// Without a label it is a button for so many minutes more, or with 0 for a permission.
    pub minutes: u32,
    pub run: Action,
}

/// Everything but the source can be left out: `Notice { text, ..Notice::new(source) }`.
pub struct Notice {
    pub source: Source,
    /// Of one source there is one notice at a time, unless they are about different things, such
    /// as two conversations.
    pub key: String,
    /// Which service an AI notice is about.
    pub service: ServiceKind,
    /// Empty for the usual words of the source, which are translated.
    pub title: String,
    pub text: String,
    /// What is left of a battery or used of a limit, from 0 to 1.
    pub share: Option<f32>,
    /// How long it took, or how long is left.
    pub minutes: Option<u32>,
    /// Shown instead of the sign.
    pub picture: Option<Image>,
    /// What a press on the banner does, besides closing it.
    pub action: Option<Action>,
    /// What sending it away by hand does.
    pub dismissed: Option<Action>,
    /// At most two. The last one is the more likely choice.
    pub buttons: Vec<Button>,
    /// It still goes on, such as a timer that rings. The banner stays until it is answered or
    /// withdrawn, whatever the user has chosen, and others wait for it.
    pub lasting: bool,
    /// Seconds, if not as long as the others. 0 means until it is pressed.
    pub stay: Option<u32>,
    /// Comes also when the others have to wait.
    pub urgent: bool,
}

/// What the list below the island has to know.
pub enum Told<'a> {
    /// `seen` if a banner says the same.
    Came { notice: &'a Notice, seen: bool },
    /// It is not true any more.
    Gone(Source),
}

impl Notice {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            key: String::new(),
            service: ServiceKind::default(),
            title: String::new(),
            text: String::new(),
            share: None,
            minutes: None,
            picture: None,
            action: None,
            dismissed: None,
            buttons: Vec::new(),
            lasting: false,
            stay: None,
            urgent: false,
        }
    }

    fn is_about(&self, other: &Self) -> bool {
        self.source == other.source && self.key == other.key
    }

    /// The list is no place for it: it was asked for by hand, or it waits for an answer.
    fn needs_banner(&self) -> bool {
        self.lasting
            || !self.buttons.is_empty()
            || !(self.source.tells_news() || self.source == Source::Message)
    }

    pub fn content(&self) -> NoticeContent {
        let button = |button: &Button| NoticeButton {
            label: (&button.label).into(),
            minutes: button.minutes.try_into().unwrap_or(i32::MAX),
        };
        let buttons: Vec<_> = self.buttons.iter().take(BUTTONS).map(button).collect();
        NoticeContent {
            source: self.source,
            service: self.service,
            title: (&self.title).into(),
            text: (&self.text).into(),
            share: self.share.unwrap_or(-1.0),
            minutes: self.minutes.and_then(|minutes| minutes.try_into().ok()).unwrap_or(-1),
            picture: self.picture.clone().unwrap_or_default(),
            buttons: ModelRc::from(&*buttons),
        }
    }
}

trait Rules {
    /// It was asked for by hand, so it comes even over a film.
    fn breaks_quiet(self) -> bool;
    /// The timer has a sound of its own, and a switch for it. A question is no event.
    fn has_sound(self) -> bool;
    /// Somebody has just pressed keys and wants to see what they did, before anything else.
    fn answers_keys(self) -> bool;
    /// Something runs out. Sending other banners away does not send this one away.
    fn needs_attention(self) -> bool;
    /// NimbTray tells about something that has happened.
    fn tells_news(self) -> bool;
    fn wanted_by(self, choices: &Choices) -> bool;
}

impl Rules for Source {
    fn breaks_quiet(self) -> bool {
        self.answers_keys() || matches!(self, Self::Timer | Self::App)
    }

    fn has_sound(self) -> bool {
        // The sound of the others belongs to the moment when they come, also without a banner.
        !self.answers_keys()
            && !matches!(self, Self::Timer | Self::Keys | Self::Message | Self::Alert | Self::Sound)
    }

    fn answers_keys(self) -> bool {
        matches!(
            self,
            Self::AwakeSwitched
                | Self::TimerSwitched
                | Self::Microphone
                | Self::PictureText
                | Self::Window
        )
    }

    fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::LimitAlmostUsed
                | Self::BatteryLow
                | Self::ProcessorHot
                | Self::DiskLow
                | Self::MemoryLow
                | Self::Alert
        )
    }

    fn tells_news(self) -> bool {
        !self.answers_keys()
            // A mode or a sound is how it is now, and nothing to read about later.
            && !matches!(
                self,
                Self::Keys | Self::App | Self::Message | Self::Alert | Self::Focus | Self::Sound
            )
    }

    fn wanted_by(self, choices: &Choices) -> bool {
        // An example is shown by hand, and the others have choices of their own.
        matches!(self, Self::App | Self::Message | Self::Alert)
            || choices.size != Size::Off
                && match self {
                Self::AiFinished => choices.ai_finished,
                Self::LimitAlmostUsed => choices.limit_almost_used,
                Self::LimitReset => choices.limit_reset,
                Self::Timer => choices.timer,
                Self::Event => choices.event,
                Self::KeepAwakeEnded => choices.keep_awake_ended,
                Self::BatteryLow => choices.battery_low,
                Self::BatteryFull => choices.battery_full,
                Self::Focus => choices.focus,
                Self::Language => choices.language,
                Self::Keys
                | Self::App
                | Self::Message
                | Self::Alert
                // These have their switches beside the readings.
                | Self::ProcessorHot
                | Self::DiskLow
                | Self::MemoryLow
                | Self::Relief
                | Self::AwakeSwitched
                | Self::TimerSwitched
                | Self::Microphone
                | Self::PictureText
                | Self::Sound
                | Self::Window => true,
            }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Away,
    Arriving,
    Resting,
    /// The words go, so that others can take their place.
    Changing,
    Leaving,
}

type Listener = Box<dyn Fn(Told)>;

/// What is heard with a banner of NimbTray.
#[derive(Default)]
enum Chime {
    #[default]
    System,
    /// The name of a sound or the path of a file, and how loud it is.
    Own(String, f32),
    None,
}

/// A movement, and the part of the clock that belongs to it.
#[derive(Clone, Copy)]
struct Run {
    motion: Motion,
    start: f32,
    goal: f32,
}

pub struct Notices {
    panel: slint::Weak<Panel>,
    /// What is on the display now, and how far this copy is moved sideways.
    stage: Box<dyn Fn() -> Option<Stage>>,
    shift: f64,
    choices: RefCell<Choices>,
    chime: RefCell<Chime>,
    /// The most lines of text, for what comes from others.
    lines: Cell<u32>,
    /// Those of other applications come here as well.
    all: Cell<bool>,
    /// The list below the island can be seen.
    listed: Cell<bool>,
    /// The displays are dark, so everything waits.
    held: Cell<bool>,
    /// The list is out now, in the place of a banner.
    hanging: Cell<bool>,
    listener: RefCell<Option<Listener>>,
    coming: RefCell<Option<Box<dyn Fn()>>>,
    theme: Cell<ThemeChoice>,
    look: Cell<Look>,
    queue: RefCell<Queue>,
    banner: RefCell<Option<Banner>>,
    state: Cell<State>,
    /// Where the banner belongs, and how it looks at this moment.
    place: Cell<Option<(Stage, Spot)>>,
    frame: Cell<Option<Frame>>,
    window: Cell<Option<Rect>>,
    run: Cell<Option<Run>>,
    hovered: Cell<bool>,
    scrolled: Cell<f64>,
    pulled: Cell<f64>,
    stay: Timer,
    scroll_end: Timer,
    release: Timer,
    quiet: RefCell<Option<QuietWatch>>,
    /// Rings at the end of the quiet hours while something waits for it.
    morning: RefCell<Option<Alarm>>,
    battery: Cell<battery::Watch>,
    power: RefCell<Option<PowerMonitor>>,
}

impl Notices {
    pub fn new(panel: &Panel, shift: f64, stage: impl Fn() -> Option<Stage> + 'static) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            stage: Box::new(stage),
            shift,
            choices: RefCell::default(),
            chime: RefCell::default(),
            lines: Cell::new(1),
            all: Cell::default(),
            listed: Cell::default(),
            held: Cell::default(),
            hanging: Cell::default(),
            listener: RefCell::default(),
            coming: RefCell::default(),
            theme: Cell::default(),
            look: Cell::default(),
            queue: RefCell::default(),
            banner: RefCell::default(),
            state: Cell::new(State::Away),
            place: Cell::new(None),
            frame: Cell::new(None),
            window: Cell::new(None),
            run: Cell::new(None),
            hovered: Cell::new(false),
            scrolled: Cell::new(0.0),
            pulled: Cell::new(0.0),
            stay: Timer::default(),
            scroll_end: Timer::default(),
            release: Timer::default(),
            quiet: RefCell::default(),
            morning: RefCell::default(),
            battery: Cell::default(),
            power: RefCell::default(),
        });
        let check = this.later(|this| this.check_battery());
        panel.global::<NoticeEvents>().on_power_changed(check);
        panel.global::<NoticeEvents>().on_quiet_over(this.later(|this| this.come_back()));
        this
    }

    /// Without `events`, only what is shown by hand appears.
    pub fn apply(self: &Rc<Self>, settings: &Settings, theme: ThemeChoice, events: bool) {
        let before = self.choices.replace(settings.notices.clone());
        self.theme.set(theme);
        self.look.set(settings.look);
        self.follow_messages(settings);
        let wanted = |source: Source| source.wanted_by(&settings.notices);
        // One that rings stays until it is silenced.
        let rings = |notice: &Notice| notice.lasting && settings.notices.size != Size::Off;
        let stays = |notice: &Notice| rings(notice) || wanted(notice.source);
        if self.queue.borrow_mut().keep_only(stays) {
            self.finish();
        } else {
            // It may have waited for the end of something that does not count any more.
            self.come_back();
        }
        let battery = events && (wanted(Source::BatteryLow) || wanted(Source::BatteryFull));
        let levels = |choices: &Choices| (choices.low_battery, choices.full_battery);
        // With another level it starts anew, or it would tell about a moment that is long over.
        let same = levels(&before) == levels(&settings.notices);
        if battery != self.power.borrow().is_some() || !same {
            self.power.replace(if battery { self.follow_battery() } else { None });
        }
    }

    fn follow_messages(&self, settings: &Settings) {
        let Messages { on, sound, tune, volume, lines, .. } = &settings.messages;
        let all = *on && nimb_shell::CATCHES_MESSAGES;
        self.all.set(all);
        self.lines.set(if all { *lines } else { 1 });
        self.chime.replace(match sound {
            Sound::System => Chime::System,
            _ if !all => Chime::System,
            Sound::Own => Chime::Own(tune.clone(), *volume as f32 / 100.0),
            Sound::Silent => Chime::None,
        });
    }

    /// Calls back with everything that belongs into a list of what has happened.
    pub fn on_told(&self, listener: impl Fn(Told) + 'static) {
        self.listener.replace(Some(Box::new(listener)));
    }

    fn tell(&self, told: Told) {
        if let Some(listener) = &*self.listener.borrow() {
            listener(told);
        }
    }

    /// Calls back before a banner comes out, when none is there yet.
    pub fn on_coming(&self, listener: impl Fn() + 'static) {
        self.coming.replace(Some(Box::new(listener)));
    }

    /// Whether there is a list below the island for what comes without a banner.
    pub fn set_listed(&self, listed: bool) {
        self.listed.set(listed);
    }

    /// The list below the island comes out or goes. It has the place of the banners, and
    /// everything that could be in one.
    pub fn set_hanging(self: &Rc<Self>, hanging: bool) {
        let hanging = hanging && self.listed.get();
        if self.hanging.replace(hanging) != hanging
            && hanging
            && self.queue.borrow_mut().keep_only(Notice::needs_banner)
        {
            self.finish();
        }
    }

    /// How a banner looks now.
    fn shape(&self) -> Size {
        match self.choices.borrow().shape() {
            // Otherwise nobody would ever see them.
            Size::List if !self.listed.get() => Size::Full,
            shape => shape,
        }
    }

    pub fn wants(&self, source: Source) -> bool {
        source.wanted_by(&self.choices.borrow())
    }

    /// The user still looks at the tool after an answer that took less.
    pub fn worth_telling(&self) -> Duration {
        Duration::from_secs(u64::from(self.choices.borrow().ai_after) * 60)
    }

    pub fn show(self: &Rc<Self>, notice: Notice) {
        if !notice.source.wanted_by(&self.choices.borrow()) {
            return;
        }
        let listed = (self.hanging.get() || self.shape() == Size::List) && !notice.needs_banner();
        if notice.source.tells_news() {
            self.tell(Told::Came { notice: &notice, seen: !listed });
        }
        if listed {
            return;
        }
        let calls = notice.source == Source::Alert
            && !self.queue.borrow().has(&notice)
            && queue::may_come(&notice, self.quiet());
        let added = if notice.source.answers_keys() || calls {
            self.queue.borrow_mut().interrupt(notice)
        } else {
            self.queue.borrow_mut().add(notice)
        };
        match (added, self.state.get()) {
            (Added::Replaced, State::Arriving | State::Resting) => self.change(),
            (Added::Waits, State::Away) => self.go_on(),
            // It is soon the turn of another one.
            (Added::Waits, State::Resting) if !self.hovered.get() => self.wait(None),
            _ => {}
        }
    }

    /// Takes back what is not true any more.
    pub fn withdraw(self: &Rc<Self>, source: Source) {
        self.withdraw_all(|notice| notice.source == source);
        if source.tells_news() {
            self.tell(Told::Gone(source));
        }
    }

    /// Only the one with this key.
    pub fn withdraw_one(self: &Rc<Self>, source: Source, key: &str) {
        self.withdraw_all(|notice| notice.source == source && notice.key == key);
    }

    fn withdraw_all(self: &Rc<Self>, wrong: impl Fn(&Notice) -> bool) {
        if self.queue.borrow_mut().keep_only(|notice| !wrong(notice)) {
            self.finish();
        }
    }

    /// The same, unless the one that is there is about another service.
    pub fn withdraw_about(self: &Rc<Self>, source: Source, service: ServiceKind) {
        if self.queue.borrow().about(source) == Some(service) {
            self.withdraw(source);
        }
    }

    /// Shows an example at once, from the beginning.
    pub fn preview(self: &Rc<Self>) {
        // Without notifications the last one is on its way out, and nothing follows.
        let on = self.all.get() || self.choices.borrow().size != Size::Off;
        if on && self.shape() != Size::List {
            self.put_away();
            self.queue.borrow_mut().force(Notice::new(Source::App));
            self.appear();
        }
    }

    /// The display or the island has changed.
    pub fn refresh(self: &Rc<Self>) {
        match self.state.get() {
            State::Away => {}
            State::Leaving => self.gone(),
            _ => {
                if self.fill() {
                    self.rest();
                }
            }
        }
    }

    /// Runs `action` with this object, if it still exists.
    fn later(self: &Rc<Self>, action: fn(&Rc<Self>)) -> impl Fn() + 'static {
        let weak = Rc::downgrade(self);
        move || {
            if let Some(this) = weak.upgrade() {
                action(&this);
            }
        }
    }

    fn animation(&self) -> Animation {
        match self.choices.borrow().animation {
            Animation::None => Animation::None,
            _ if self.look.get().motion == Speed::None => Animation::None,
            // Nothing moves then, and appearing slowly is easier on the eyes than a flash.
            _ if nimb_shell::reduce_motion() => Animation::Fade,
            chosen => chosen,
        }
    }

    /// Shows the next one that waits, if it is a good moment.
    fn go_on(self: &Rc<Self>) {
        self.quiet.take();
        self.morning.take();
        if self.held.get() || !self.queue.borrow().is_waiting() {
            return;
        }
        let quiet = self.quiet();
        if self.queue.borrow_mut().go_on(quiet) {
            self.appear();
        } else {
            self.wait_for_morning();
            let again = Rc::new(self.later(|this| this.come_back()));
            self.quiet.replace(Some(nimb_shell::watch_quiet(move || {
                let again = again.clone();
                Timer::single_shot(QUIET_PAUSE, move || again());
            })));
        }
    }

    /// It may be a good moment now.
    fn come_back(self: &Rc<Self>) {
        if self.state.get() == State::Away {
            self.go_on();
        }
    }

    /// Nothing comes until this ends, and then it does.
    pub fn hold(self: &Rc<Self>, held: bool) {
        self.held.set(held);
        self.come_back();
    }

    pub fn is_held(&self) -> bool {
        self.held.get()
    }

    /// Who may come now.
    pub fn quiet(&self) -> Quiet {
        let full_screen = self.choices.borrow().quiet_full_screen;
        // The tests have the same result while the display of the computer sleeps.
        let is_quiet = |full_screen| !cfg!(test) && nimb_shell::is_quiet(full_screen);
        if self.held.get() || self.quiet_for().is_some() || is_quiet(false) {
            Quiet::Always
        } else if full_screen && is_quiet(true) {
            Quiet::FullScreen
        } else {
            Quiet::No
        }
    }

    /// What is left of the quiet hours in minutes.
    fn quiet_for(&self) -> Option<u16> {
        let now = minute_of_day(SystemTime::now(), local_offset);
        self.choices.borrow().quiet_for(now.try_into().ok()?)
    }

    fn wait_for_morning(&self) {
        let Some(minutes) = self.quiet_for() else { return };
        let panel = self.panel.clone();
        let end = full_minutes_later(SystemTime::now(), minutes);
        let alarm = Alarm::new(end, move || {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| {
                panel.global::<NoticeEvents>().invoke_quiet_over();
            });
        });
        self.morning.replace(report("wait for the end of the quiet hours", alarm));
    }

    fn appear(self: &Rc<Self>) {
        self.release.stop();
        if let Some(coming) = &*self.coming.borrow() {
            coming();
        }
        let new = self.banner.borrow().is_none();
        if new {
            match self.create() {
                Ok(banner) => {
                    self.banner.replace(Some(banner));
                }
                Err(error) => {
                    nimb_core::log_error!("cannot create a notification: {error}");
                    self.queue.borrow_mut().clear();
                    return;
                }
            }
        }
        if !self.fill() {
            self.queue.borrow_mut().clear();
            return;
        }
        self.hovered.set(false);
        self.pulled.set(0.0);
        self.scrolled.set(0.0);
        self.draw_first();
        if let Some(banner) = &*self.banner.borrow() {
            banner.invoke_forget_pointer();
            // It comes out from behind the island, but an open panel would hide it.
            let open = self.panel.upgrade().is_some_and(|panel| panel.get_open());
            nimb_shell::set_in_front(banner.window(), open);
            if let Err(error) = banner.show() {
                nimb_core::log_error!("cannot show a notification: {error}");
            }
            if new {
                let weak = Rc::downgrade(self);
                nimb_shell::once_there(banner, move |banner| {
                    nimb_shell::prepare_banner(banner.window());
                    nimb_shell::keep_inactive(banner.window());
                    if let Some(this) = weak.upgrade() {
                        this.fit_again();
                    }
                });
            }
        }
        self.state.set(State::Arriving);
        // The first picture takes longer than the others. The movement begins after it.
        let begin = self.later(|this| this.begin());
        Timer::single_shot(FIRST_PICTURE, begin);
        let loud = self.queue.borrow().shown().is_some_and(|notice| {
            let quiet = notice.source == Source::Focus && !self.choices.borrow().focus_sound;
            notice.source.has_sound() && !quiet
        });
        if self.choices.borrow().sound && loud {
            match &*self.chime.borrow() {
                Chime::System => nimb_shell::play_sound(),
                Chime::Own(tune, volume) => {
                    nimb_shell::play_tune(tune, *volume);
                }
                Chime::None => {}
            }
        }
    }

    fn begin(self: &Rc<Self>) {
        if let (State::Arriving, None, Some((stage, spot))) =
            (self.state.get(), self.run.get(), self.place.get())
        {
            self.start(stage.arrive(self.animation(), &spot, None), State::Arriving);
        }
    }

    fn create(self: &Rc<Self>) -> Result<Banner, PlatformError> {
        let banner = nimb_shell::create_quiet_window(Banner::new)?;
        banner.on_tick(self.later(|this| this.tick()));
        banner.on_closed(self.later(|this| this.send_away()));
        banner.on_released(self.later(|this| this.let_go()));
        banner.on_pressed(self.later(|this| {
            let action = this.queue.borrow().shown().and_then(|notice| notice.action.clone());
            this.answer(action);
        }));
        let weak = Rc::downgrade(self);
        banner.on_acted(move |index| {
            let Some(this) = weak.upgrade() else { return };
            let find = |notice: &Notice| {
                let button = notice.buttons.get(usize::try_from(index).ok()?)?;
                Some(button.run.clone())
            };
            let action = this.queue.borrow().shown().and_then(find);
            this.answer(action);
        });
        let weak = Rc::downgrade(self);
        banner.on_pulled(move |distance| {
            if let Some(this) = weak.upgrade() {
                // The banner moves with the hand, and the distance is measured inside it.
                let moved = this.place.get().zip(this.frame.get());
                let moved = moved.map_or(0.0, |((_, spot), frame)| spot.rect.y - frame.shape.y);
                this.pull(f64::from(distance) + moved);
            }
        });
        let weak = Rc::downgrade(self);
        banner.on_scrolled(move |distance| {
            if let Some(this) = weak.upgrade() {
                this.scroll(distance.into());
            }
        });
        let weak = Rc::downgrade(self);
        banner.on_hover_changed(move |hovered| {
            let Some(this) = weak.upgrade() else { return };
            this.hovered.set(hovered);
            if hovered {
                this.stay.stop();
            } else if this.state.get() == State::Resting {
                this.wait(Some(AFTER_POINTER));
            }
        });
        Ok(banner)
    }

    /// The place from which the movement begins.
    fn draw_first(&self) {
        let Some((stage, spot)) = self.place.get() else { return };
        let motion = stage.arrive(self.animation(), &spot, None);
        self.draw(motion.at(0.0), motion.window(&motion.at(0.0)));
    }

    /// Some systems make a window only after it was shown. Before that nobody knew how large a
    /// pixel is, and nothing could be placed.
    fn fit_again(&self) {
        if self.state.get() == State::Arriving {
            self.window.set(None);
            if self.run.get().is_none() && self.fill() {
                self.draw_first();
            }
        }
    }

    /// Puts the current notice into the banner and finds its place. Nothing moves yet.
    fn fill(&self) -> bool {
        let (banner, queue) = (self.banner.borrow(), self.queue.borrow());
        let (Some(banner), Some(notice), Some(stage)) = (&*banner, queue.shown(), (self.stage)())
        else {
            return false;
        };
        let place = self.choices.borrow().place;
        let size = match self.shape() {
            // A sign has no room for an answer, and an answer has to be possible.
            Size::Sign | Size::List if notice.lasting || !notice.buttons.is_empty() => Size::Full,
            _ if notice.source == Source::Alert => Size::Full,
            Size::List => Size::Full,
            shape => shape,
        };
        if self.window.get().is_none() {
            // Tells it how large a pixel is. Words that are measured before that are too narrow.
            let shifted = Rect { x: stage.closed.x + self.shift, ..stage.closed };
            nimb_shell::place(banner.window(), shifted);
        }
        banner.set_look(match size {
            Size::Minimal => 1,
            Size::Sign => 2,
            Size::Full | Size::List | Size::Off => 0,
        });
        let mut content = notice.content();
        let most = match notice.source {
            Source::Message | Source::Alert => self.lines.get(),
            Source::App if self.all.get() => {
                content.text = banner.global::<NoticeWords>().get_example();
                self.lines.get()
            }
            _ => 1,
        };
        banner.set_notice(content);
        nimb_ui::settle(banner.window());
        let mut spot = stage.spot(place, size, banner.get_needed_width().into(), 1);
        banner.set_full_width(spot.rect.width as f32);
        if most > 1 {
            // The width decides how many lines there are.
            nimb_ui::settle(banner.window());
            let needed = banner.get_needed_lines().try_into().unwrap_or(1);
            spot = stage.spot(place, size, spot.rect.width, most.min(needed));
        }
        banner.set_full_height(spot.rect.height as f32);
        paint(&banner.global(), self.theme.get(), &self.look.get());
        banner.global::<Theme>().set_fill_opacity(self.glass().unwrap_or(1.0));
        self.place.set(Some((stage, spot)));
        true
    }

    /// How opaque the banner is over the glass of the system, if it has any.
    fn glass(&self) -> Option<f32> {
        let (theme, transparency) = (self.theme.get(), self.look.get().transparency);
        match nimb_shell::backdrop_kind() {
            BackdropKind::Glass => theme.banner_fill(transparency),
            BackdropKind::Blur => theme.glass_fill(transparency),
            BackdropKind::None => None,
        }
    }

    fn draw(&self, frame: Frame, window: Rect) {
        let banner = self.banner.borrow();
        let (Some(banner), Some((stage, _))) = (&*banner, self.place.get()) else { return };
        let before = self.frame.replace(Some(frame));
        if self.window.replace(Some(window)) != Some(window) {
            let shifted = Rect { x: window.x + self.shift, ..window };
            nimb_shell::place(banner.window(), shifted);
        }
        if before.map(|before| before.opacity) != Some(frame.opacity) {
            nimb_shell::set_opacity(banner.window(), frame.opacity);
        }
        if !nimb_shell::FADES_WINDOWS {
            banner.set_fade(frame.opacity as f32);
        }
        banner.set_shape_top((frame.shape.y - window.y) as f32);
        banner.set_shape_width(frame.shape.width as f32);
        banner.set_shape_height(frame.shape.height as f32);
        banner.set_shape_radius(frame.radius() as f32);
        banner.set_words(frame.words as f32);
        banner.set_tint((1.0 - frame.neck / NECK) as f32);
        let inside = |rect: Rect| Rect { x: rect.x - window.x, y: rect.y - window.y, ..rect };
        let drops = self.glass().map(|_| Drops {
            shape: inside(frame.shape),
            radius: frame.radius(),
            source: inside(stage.closed),
            neck: frame.neck,
            dark: self.theme.get().is_dark(),
        });
        nimb_shell::set_drops(banner.window(), drops);
    }

    fn start(&self, motion: Motion, state: State) {
        self.stay.stop();
        self.state.set(state);
        let banner = self.banner.borrow();
        let Some(banner) = &*banner else { return };
        let start = banner.get_clock();
        let goal = start.floor() + 1.0;
        self.run.set(Some(Run { motion, start, goal }));
        let pace = if self.look.get().motion == Speed::Fast { 2 } else { 1 };
        banner.set_length((motion.duration() / pace).as_millis().try_into().unwrap_or(0));
        banner.set_goal(goal);
    }

    fn tick(self: &Rc<Self>) {
        let clock = self.banner.borrow().as_ref().map(Banner::get_clock);
        let (Some(clock), Some(Run { motion, start, goal })) = (clock, self.run.get()) else {
            return;
        };
        let time = f64::from((clock - start) / (goal - start));
        let frame = motion.at(time);
        self.draw(frame, motion.window(&frame));
        if time < 1.0 {
            return;
        }
        self.run.set(None);
        // Later, because the interface is still handling the clock.
        Timer::single_shot(Duration::ZERO, self.later(|this| this.arrived()));
    }

    fn arrived(self: &Rc<Self>) {
        // Another movement has begun in the meantime.
        let (None, Some(frame)) = (self.run.get(), self.frame.get()) else { return };
        match self.state.get() {
            State::Arriving => self.rest(),
            State::Changing => {
                let now = frame.without_words();
                if self.fill()
                    && let Some((stage, spot)) = self.place.get()
                {
                    self.start(stage.arrive(self.animation(), &spot, Some(now)), State::Arriving);
                } else {
                    self.gone();
                }
            }
            State::Leaving => self.gone(),
            State::Away | State::Resting => {}
        }
    }

    /// The banner stands still, and its window is not larger than it.
    fn rest(self: &Rc<Self>) {
        self.run.set(None);
        self.state.set(State::Resting);
        if let Some((_, spot)) = self.place.get() {
            self.draw(Frame::still(&spot), spot.rect);
        }
        if !self.hovered.get() {
            self.wait(None);
        }
    }

    /// Lets the banner stay as long as the user has chosen, or for `at_most`.
    fn wait(self: &Rc<Self>, at_most: Option<Duration>) {
        let stay = {
            let queue = self.queue.borrow();
            let shown = queue.shown().filter(|notice| !notice.lasting);
            shown.and_then(|notice| {
                let crowded = queue.is_waiting() && queue.has_next(self.quiet());
                let seconds = notice.stay.unwrap_or(self.choices.borrow().stay);
                queue::stay(notice.source, seconds, crowded)
            })
        };
        let Some(stay) = stay else {
            self.stay.stop();
            return;
        };
        let stay = at_most.map_or(stay, |most| stay.min(most));
        let over = self.later(|this| {
            let quiet = this.quiet();
            let next = this.queue.borrow_mut().take_turns(quiet);
            this.follow(next);
        });
        self.stay.start(TimerMode::SingleShot, stay, over);
    }

    /// This one is over. The next one takes its place without the banner going away.
    fn finish(self: &Rc<Self>) {
        let quiet = self.quiet();
        let next = self.queue.borrow_mut().go_on(quiet);
        self.follow(next);
    }

    fn follow(self: &Rc<Self>, next: bool) {
        match self.state.get() {
            State::Away => {}
            _ if next => self.change(),
            _ => self.leave(),
        }
    }

    fn change(&self) {
        // It belongs to the words that go now.
        self.stay.stop();
        if let Some(frame) = self.frame.get() {
            let animation = match self.animation() {
                Animation::None => Animation::None,
                _ => Animation::Fade,
            };
            self.start(Motion::hush(frame, animation), State::Changing);
        }
    }

    fn leave(self: &Rc<Self>) {
        if let (Some(frame), Some((stage, spot))) = (self.frame.get(), self.place.get()) {
            self.start(stage.leave(self.animation(), &spot, frame), State::Leaving);
        } else {
            self.gone();
        }
    }

    fn answer(self: &Rc<Self>, action: Option<Action>) {
        if matches!(self.state.get(), State::Leaving | State::Changing) {
            return;
        }
        self.finish();
        if let Some(action) = action {
            action();
        }
    }

    /// The cross, or a movement of the hand upwards.
    fn send_away(self: &Rc<Self>) {
        // A second press is still meant for the one that is on its way out.
        if matches!(self.state.get(), State::Leaving | State::Changing) {
            return;
        }
        let dismissed = self.queue.borrow().shown().and_then(|notice| notice.dismissed.clone());
        self.queue.borrow_mut().send_away();
        self.finish();
        if let Some(dismissed) = dismissed {
            dismissed();
        }
    }

    /// The hand plays the way back.
    fn pull(&self, distance: f64) {
        let (Some((stage, spot)), State::Resting) = (self.place.get(), self.state.get()) else {
            return;
        };
        let distance = distance.max(0.0);
        self.pulled.set(distance);
        let motion = stage.leave(self.animation(), &spot, Frame::still(&spot));
        let frame = motion.at((distance / PULL_LENGTH).min(0.6));
        self.draw(frame, motion.window(&frame));
    }

    fn let_go(self: &Rc<Self>) {
        self.scroll_end.stop();
        self.scrolled.set(0.0);
        let pulled = self.pulled.replace(0.0);
        if self.state.get() != State::Resting || pulled == 0.0 {
            return;
        }
        if pulled >= PULLED_AWAY {
            self.send_away();
        } else if let (Some(frame), Some((stage, spot))) = (self.frame.get(), self.place.get()) {
            let back = stage.arrive(self.animation(), &spot, Some(frame));
            self.start(back, State::Arriving);
        }
    }

    /// Both directions count. Which one is upwards depends on a setting of the system, and there
    /// is nothing else to scroll here.
    fn scroll(self: &Rc<Self>, distance: f64) {
        if self.state.get() != State::Resting {
            return;
        }
        let scrolled = self.scrolled.get() + distance;
        self.scrolled.set(scrolled);
        self.pull(scrolled.abs());
        if scrolled.abs() >= PULLED_AWAY {
            self.let_go();
        } else {
            let end = self.later(|this| this.let_go());
            self.scroll_end.start(TimerMode::SingleShot, SCROLL_PAUSE, end);
        }
    }

    /// The window is hidden and holds no picture.
    fn put_away(&self) {
        for timer in [&self.stay, &self.scroll_end] {
            timer.stop();
        }
        self.state.set(State::Away);
        self.run.set(None);
        self.frame.set(None);
        self.window.set(None);
        if let Some(banner) = &*self.banner.borrow() {
            nimb_shell::set_drops(banner.window(), None);
            // Hiding a window that is already hidden is harmless.
            let _ = banner.hide();
        }
    }

    fn gone(self: &Rc<Self>) {
        self.put_away();
        let release = self.later(|this| {
            this.banner.take();
        });
        self.release.start(TimerMode::SingleShot, RELEASE, release);
        self.go_on();
    }

    fn follow_battery(self: &Rc<Self>) -> Option<PowerMonitor> {
        let status = power::status().ok().filter(|status| status.battery.is_some())?;
        let mut watch = battery::Watch::default();
        self.step(&mut watch, &status);
        self.battery.set(watch);
        let panel = self.panel.clone();
        let monitor = PowerMonitor::new(move |_| {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| {
                panel.global::<NoticeEvents>().invoke_power_changed();
            });
        });
        report("follow the battery", monitor)
    }

    fn step(&self, watch: &mut battery::Watch, status: &power::Status) -> Option<battery::Event> {
        let choices = self.choices.borrow();
        watch.step(status, choices.low_battery, choices.full_battery)
    }

    fn check_battery(self: &Rc<Self>) {
        let Ok(status) = power::status() else { return };
        let mut watch = self.battery.get();
        let event = self.step(&mut watch, &status);
        self.battery.set(watch);
        match event {
            Some(battery::Event::Low { charge, left }) => self.show(Notice {
                share: Some(charge),
                minutes: left.and_then(|left| u32::try_from(left.as_secs() / 60).ok()),
                ..Notice::new(Source::BatteryLow)
            }),
            Some(battery::Event::Full { charge }) => {
                self.withdraw(Source::BatteryLow);
                self.show(Notice { share: Some(charge), ..Notice::new(Source::BatteryFull) });
            }
            Some(battery::Event::Connected) => self.withdraw(Source::BatteryLow),
            None => {}
        }
    }
}

/// A clock that stands still between the steps of a test.
#[cfg(test)]
pub mod testing {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use slint::{
        PlatformError,
        platform::{
            Platform, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };

    thread_local! {
        static TIME: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    }

    pub struct TestPlatform;

    impl Platform for TestPlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }

        fn duration_since_start(&self) -> Duration {
            TIME.get()
        }
    }

    /// Lets time pass in the steps of a display.
    pub fn wait(milliseconds: u64) {
        // Another test on this thread may have done it already.
        let _ = slint::platform::set_platform(Box::new(TestPlatform));
        for _ in 0..milliseconds.div_ceil(16) {
            TIME.set(TIME.get() + Duration::from_millis(16));
            slint::platform::update_timers_and_animations();
        }
    }
}

/// The clock on the wall changes then for the last time, however far the present minute is.
fn full_minutes_later(now: SystemTime, minutes: u16) -> SystemTime {
    let seconds = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs((seconds / 60 + u64::from(minutes)) * 60)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_core::{layout::Display, notice::Place};
    use slint::{
        LogicalPosition,
        platform::{PointerEventButton, WindowEvent},
    };

    use super::{
        testing::{TestPlatform, wait},
        *,
    };
    use crate::ask_keys::AskKeys;

    /// Longer than any banner needs to come, to go, or to change its words.
    const MOVES: u64 = 1300;

    fn notices(change: impl FnOnce(&mut Choices)) -> (Rc<Notices>, Panel) {
        // Another test on this thread may have done it already.
        let _ = slint::platform::set_platform(Box::new(TestPlatform));
        let panel = Panel::new().unwrap();
        let display = Display { width: 1470.0, height: 956.0, cutout: None, top_inset: 24.0 };
        let closed = Rect { x: 635.0, y: 0.0, width: 200.0, height: 24.0 };
        let notices = Notices::new(&panel, 0.0, move || Some(Stage { display, closed }));
        let mut settings = Settings::default();
        settings.notices.sound = false;
        change(&mut settings.notices);
        notices.apply(&settings, settings.theme, false);
        (notices, panel)
    }

    fn shown(notices: &Notices) -> Option<Source> {
        let queue = notices.queue.borrow();
        queue.shown().map(|notice| notice.source)
    }

    fn state(notices: &Notices) -> State {
        notices.state.get()
    }

    /// Sends one event to a place on the banner, wherever the banner is in its window.
    fn send(notices: &Notices, y: f32, event: impl FnOnce(LogicalPosition) -> WindowEvent) {
        let banner = notices.banner.borrow().as_ref().unwrap().clone_strong();
        let (window, shape) = (notices.window.get().unwrap(), notices.frame.get().unwrap().shape);
        let size = slint::LogicalSize::new(window.width as f32, window.height as f32);
        banner.window().set_size(size);
        let left = (shape.x - window.x) as f32;
        let top = (shape.y - window.y) as f32;
        let position = LogicalPosition::new(left + 100.0, top + y);
        banner.window().dispatch_event_with_result(event(position)).unwrap();
        wait(16);
    }

    fn hover(notices: &Notices) {
        send(notices, 30.0, |position| WindowEvent::PointerMoved { position });
    }

    fn scroll(notices: &Notices) {
        send(notices, 30.0, |position| WindowEvent::PointerScrolled {
            position,
            delta_x: 0.0,
            delta_y: -9.0,
        });
    }

    #[test]
    fn the_quiet_hours_end_with_the_minute_and_not_later() {
        let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        // 18:48:41 with one minute left is 18:49:00.
        assert_eq!(full_minutes_later(at(67_721), 1), at(67_740));
        assert_eq!(full_minutes_later(at(67_680), 1), at(67_740));
        assert_eq!(full_minutes_later(at(67_721), 540), at(67_680 + 540 * 60));
    }

    #[test]
    fn a_banner_comes_stays_and_leaves_nothing_behind() {
        let (notices, _panel) = notices(|_| {});
        assert!(notices.banner.borrow().is_none(), "there is no window before the first one");
        notices.show(Notice::new(Source::AiFinished));
        assert_eq!(state(&notices), State::Arriving);
        wait(MOVES);
        assert_eq!(state(&notices), State::Resting);
        let (_, spot) = notices.place.get().unwrap();
        assert_eq!(notices.window.get(), Some(spot.rect), "nothing beside it is covered");
        assert!(!notices.banner.borrow().as_ref().unwrap().window().has_active_animations());

        wait(3000);
        assert_eq!(state(&notices), State::Resting);
        wait(1500 + MOVES);
        assert_eq!((state(&notices), shown(&notices)), (State::Away, None));
        assert!(notices.banner.borrow().is_some(), "the next one may come soon");
        wait(21_000);
        assert!(notices.banner.borrow().is_none(), "the window is gone");
        for timer in [&notices.stay, &notices.scroll_end, &notices.release] {
            assert!(!timer.running());
        }
        assert!(notices.quiet.borrow().is_none());
    }

    #[test]
    fn several_take_turns_in_one_banner() {
        let (notices, _panel) = notices(|choices| choices.stay = 0);
        for source in [Source::AiFinished, Source::Timer, Source::BatteryFull] {
            notices.show(Notice::new(source));
        }
        wait(MOVES);
        assert_eq!(shown(&notices), Some(Source::AiFinished));
        wait(3000 + MOVES);
        assert_eq!(shown(&notices), Some(Source::Timer), "it does not wait to be pressed");
        assert_eq!(state(&notices), State::Resting);
        // Full batteries are not wanted, so this is the last one, and it stays.
        wait(60_000);
        assert_eq!((state(&notices), shown(&notices)), (State::Resting, Some(Source::Timer)));

        // The same source again: other words in the same banner.
        notices.show(Notice { title: "Tea".into(), ..Notice::new(Source::Timer) });
        assert_eq!(state(&notices), State::Changing);
        wait(MOVES);
        let banner = notices.banner.borrow().as_ref().unwrap().clone_strong();
        assert_eq!(banner.get_notice().title, "Tea");
        assert_eq!(state(&notices), State::Resting);
    }

    #[test]
    fn pressed_keys_are_answered_at_once() {
        let (notices, _panel) = notices(|choices| choices.stay = 5);
        notices.show(Notice::new(Source::AiFinished));
        wait(MOVES + 4000);
        for source in [Source::AwakeSwitched, Source::TimerSwitched, Source::AwakeSwitched] {
            notices.show(Notice::new(source));
            wait(MOVES);
            assert_eq!((state(&notices), shown(&notices)), (State::Resting, Some(source)));
        }
        // Nobody has read the other one to the end, so it comes back.
        wait(5000 + MOVES);
        assert_eq!(shown(&notices), Some(Source::AiFinished));
        wait(5000 + MOVES);
        assert_eq!(state(&notices), State::Away);
    }

    #[test]
    fn the_question_about_the_keys_comes_at_the_start_and_once_more() {
        let (notices, _panel) = notices(|_| {});
        let ask = AskKeys::new(None);
        ask.connect(&notices);
        ask.ask();
        wait(1500);
        assert_eq!(shown(&notices), None, "the island comes first");
        wait(600 + MOVES);
        assert_eq!((state(&notices), shown(&notices)), (State::Resting, Some(Source::Keys)));
        wait(10_000);
        assert_eq!(state(&notices), State::Away);

        // Nobody has answered, and now the system shows a level as well.
        ask.remind();
        wait(2100 + MOVES);
        assert_eq!(shown(&notices), Some(Source::Keys));
        // The permission was given somewhere else.
        ask.withdraw();
        wait(MOVES);
        assert_eq!(state(&notices), State::Away);
        ask.remind();
        wait(10_000);
        assert_eq!(shown(&notices), None, "every level would be too often");

        let ask = AskKeys::new(None);
        ask.connect(&notices);
        ask.ask();
        ask.withdraw();
        wait(10_000);
        assert_eq!(shown(&notices), None, "it was given before the question came");
    }

    #[test]
    fn a_timer_that_rings_stays_until_it_is_answered() {
        let (notices, _panel) = notices(|choices| choices.stay = 3);
        let ring = || Notice { lasting: true, ..Notice::new(Source::Timer) };
        notices.show(ring());
        wait(MOVES);
        notices.show(Notice::new(Source::AiFinished));
        hover(&notices);
        send(&notices, 30.0, |_| WindowEvent::PointerExited);
        wait(60_000);
        assert_eq!((state(&notices), shown(&notices)), (State::Resting, Some(Source::Timer)));
        // It was silenced somewhere else, and the other one has waited for that.
        notices.withdraw(Source::Timer);
        wait(MOVES);
        assert_eq!(shown(&notices), Some(Source::AiFinished));
        wait(3000 + MOVES);
        assert_eq!(state(&notices), State::Away);
        notices.show(ring());
        wait(MOVES);
        let banner = notices.banner.borrow().as_ref().unwrap().clone_strong();
        banner.invoke_pressed();
        wait(MOVES);
        assert_eq!(state(&notices), State::Away);
    }

    #[test]
    fn it_waits_under_the_pointer() {
        let (notices, _panel) = notices(|choices| choices.stay = 3);
        notices.show(Notice::new(Source::AiFinished));
        wait(MOVES);
        hover(&notices);
        wait(30_000);
        assert_eq!(state(&notices), State::Resting);
        // Another one has to wait as well.
        notices.show(Notice::new(Source::Timer));
        wait(30_000);
        assert_eq!(shown(&notices), Some(Source::AiFinished));
        send(&notices, 30.0, |_| WindowEvent::PointerExited);
        wait(2000 + MOVES);
        assert_eq!(shown(&notices), Some(Source::Timer));
    }

    #[test]
    fn a_swipe_sends_it_away_and_half_a_swipe_does_not() {
        for animation in [Animation::FromIsland, Animation::Drop, Animation::Fade, Animation::None]
        {
            let (notices, _panel) = notices(|choices| {
                choices.stay = 0;
                choices.animation = animation;
            });
            notices.show(Notice::new(Source::AiFinished));
            notices.show(Notice::new(Source::LimitReset));
            wait(MOVES);
            hover(&notices);
            scroll(&notices);
            wait(MOVES);
            assert_eq!(state(&notices), State::Resting, "{animation:?}");
            assert_eq!(notices.frame.get().unwrap().shape, notices.window.get().unwrap());
            for _ in 0..3 {
                scroll(&notices);
            }
            wait(MOVES);
            assert_eq!((state(&notices), shown(&notices)), (State::Away, None), "{animation:?}");
        }
    }

    #[test]
    fn a_hand_can_pull_it_up() {
        let (notices, _panel) = notices(|choices| choices.stay = 0);
        notices.show(Notice::new(Source::AiFinished));
        wait(MOVES);
        let button = PointerEventButton::Left;
        // How far the hand moves upwards on the display, and what becomes of the banner.
        for (distance, left) in [(15.0, State::Resting), (30.0, State::Away)] {
            let start = notices.place.get().unwrap().1.rect.y as f32 + 40.0;
            hover(&notices);
            send(&notices, 40.0, |position| WindowEvent::PointerPressed { position, button });
            for step in [0.5, 0.8, 1.0] {
                let top = notices.frame.get().unwrap().shape.y as f32;
                let y = start - distance * step - top;
                send(&notices, y, |position| WindowEvent::PointerMoved { position });
                assert!((notices.pulled.get() as f32 - distance * step).abs() < 0.01);
            }
            assert_eq!(state(&notices), State::Resting, "it is still in the hand");
            send(&notices, 10.0, |position| WindowEvent::PointerReleased { position, button });
            wait(MOVES);
            assert_eq!(state(&notices), left, "{distance}");
        }
    }

    #[test]
    fn a_press_answers_once() {
        let (notices, _panel) = notices(|_| {});
        let count = Rc::new(Cell::new(0));
        let add = |number: i32| -> Action {
            let count = count.clone();
            Rc::new(move || count.set(count.get() + number))
        };
        notices.show(Notice {
            action: Some(add(1)),
            buttons: vec![Button { label: String::new(), minutes: 5, run: add(10) }],
            ..Notice::new(Source::Timer)
        });
        wait(MOVES);
        let banner = notices.banner.borrow().as_ref().unwrap().clone_strong();
        banner.invoke_acted(0);
        assert_eq!((count.get(), state(&notices)), (10, State::Leaving));
        banner.invoke_pressed();
        banner.invoke_acted(0);
        assert_eq!(count.get(), 10, "it is on its way out");
        wait(MOVES);
        notices.show(Notice { action: Some(add(1)), ..Notice::new(Source::Timer) });
        wait(MOVES);
        banner.invoke_acted(7);
        assert_eq!(count.get(), 10, "there is no such button");
        wait(MOVES);
        notices.show(Notice { action: Some(add(1)), ..Notice::new(Source::Timer) });
        wait(MOVES);
        banner.invoke_pressed();
        assert_eq!(count.get(), 11);
    }

    #[test]
    fn what_is_switched_off_does_not_come() {
        let (notices, _panel) = notices(|choices| choices.ai_finished = false);
        notices.show(Notice::new(Source::AiFinished));
        assert_eq!(state(&notices), State::Away);
        notices.show(Notice::new(Source::Timer));
        wait(MOVES);
        let mut settings = Settings::default();
        settings.notices.size = Size::Off;
        settings.messages.on = false;
        notices.apply(&settings, settings.theme, false);
        notices.preview();
        assert_eq!(state(&notices), State::Leaving, "it may finish its way");
        wait(MOVES);
        assert_eq!((state(&notices), shown(&notices)), (State::Away, None));
        notices.show(Notice::new(Source::Timer));
        assert_eq!(state(&notices), State::Away);
        wait(21_000);
        assert!(notices.banner.borrow().is_none(), "nothing keeps the window");
    }

    fn written(key: &str, text: &str) -> Notice {
        let (title, text) = (key.to_owned(), text.to_owned());
        Notice { key: key.into(), title, text, ..Notice::new(Source::Message) }
    }

    fn height(notices: &Notices) -> f64 {
        notices.place.get().unwrap().1.rect.height
    }

    #[test]
    fn those_of_other_applications_have_a_switch_of_their_own() {
        let (notices, _panel) = notices(|choices| choices.resize(Size::Off));
        notices.show(Notice::new(Source::AiFinished));
        assert_eq!(state(&notices), State::Away);
        notices.show(written("Anna", "Hello"));
        wait(MOVES);
        assert_eq!((state(&notices), height(&notices)), (State::Resting, 50.0));
        // Longer words of the same conversation need more room.
        notices.show(written("Anna", &"The tomatoes are ripe. ".repeat(12)));
        wait(MOVES);
        let lines = if nimb_shell::CATCHES_MESSAGES { 65.0 } else { 50.0 };
        assert_eq!((state(&notices), height(&notices)), (State::Resting, lines));
        notices.show(written("Ben", "Hi"));
        notices.withdraw_one(Source::Message, "Anna");
        wait(MOVES);
        assert_eq!(notices.banner.borrow().as_ref().unwrap().get_notice().title, "Ben");
        notices.withdraw(Source::Message);
        wait(MOVES);
        assert_eq!(state(&notices), State::Away);
    }

    #[test]
    fn a_call_comes_at_once_and_stays_until_it_is_answered() {
        let (notices, _panel) = notices(|choices| choices.resize(Size::Sign));
        notices.show(written("Anna", "Hello"));
        wait(MOVES);
        assert_eq!(height(&notices), 38.0);
        let answered = Rc::new(Cell::new(false));
        let (answers, run) = (answered.clone(), answered.clone());
        let button =
            Button { label: "Answer".into(), minutes: 0, run: Rc::new(move || run.set(true)) };
        notices.show(Notice {
            key: "1".into(),
            title: "Ben".into(),
            buttons: vec![button],
            stay: Some(0),
            ..Notice::new(Source::Alert)
        });
        wait(MOVES);
        assert_eq!((shown(&notices), height(&notices)), (Some(Source::Alert), 50.0));
        wait(120_000);
        assert_eq!(shown(&notices), Some(Source::Alert));
        // Somebody writes in the meantime, and the call comes back.
        notices.show(written("Anna", "Are you there?"));
        wait(20_000 + MOVES);
        assert_eq!(shown(&notices), Some(Source::Message));
        wait(3000 + MOVES);
        assert_eq!(shown(&notices), Some(Source::Alert));
        // It was answered on the telephone.
        notices.withdraw_one(Source::Alert, "1");
        wait(MOVES);
        assert_eq!((state(&notices), answers.get()), (State::Away, false));
    }

    #[test]
    fn what_is_in_the_list_has_no_banner() {
        let (notices, _panel) = notices(|choices| choices.resize(Size::List));
        let told = Rc::new(RefCell::new(Vec::new()));
        let list = told.clone();
        notices.on_told(move |what| {
            list.borrow_mut().push(match what {
                Told::Came { notice, seen } => (notice.source, seen),
                Told::Gone(source) => (source, true),
            });
        });
        // Nobody would ever see it, so it comes out.
        notices.show(Notice::new(Source::AiFinished));
        assert_eq!(state(&notices), State::Arriving);
        wait(5000 + 2 * MOVES);
        notices.set_listed(true);
        notices.show(Notice::new(Source::LimitReset));
        notices.show(written("Anna", "Hello"));
        assert_eq!(state(&notices), State::Away);
        // It rings, and this is where it is silenced.
        notices.show(Notice { lasting: true, ..Notice::new(Source::Timer) });
        assert_eq!(state(&notices), State::Arriving);
        notices.withdraw(Source::Timer);
        wait(MOVES);
        let all = [
            (Source::AiFinished, true),
            (Source::LimitReset, false),
            (Source::Timer, true),
            (Source::Timer, true),
        ];
        assert_eq!(*told.borrow(), all, "the others are told by those who have caught them");
    }

    #[test]
    fn the_open_list_takes_the_place_of_the_banner() {
        let (notices, _panel) = notices(|_| {});
        notices.set_listed(true);
        notices.show(written("Anna", "Hello"));
        wait(MOVES);
        notices.set_hanging(true);
        wait(MOVES);
        assert_eq!(state(&notices), State::Away);
        notices.show(written("Anna", "Are you there?"));
        assert_eq!(state(&notices), State::Away);
        notices.set_hanging(false);
        notices.show(written("Anna", "Hello?"));
        assert_eq!(state(&notices), State::Arriving);
    }

    #[test]
    fn a_preview_starts_again_every_time() {
        let (notices, _panel) = notices(|choices| choices.place = Place::Middle);
        for _ in 0..3 {
            notices.preview();
            assert_eq!((state(&notices), shown(&notices)), (State::Arriving, Some(Source::App)));
            wait(300);
        }
        notices.show(Notice::new(Source::Timer));
        wait(MOVES);
        assert_eq!(shown(&notices), Some(Source::App));
        wait(3000 + MOVES);
        assert_eq!(shown(&notices), Some(Source::Timer));
        // Power is back, a display was changed, and it was withdrawn.
        notices.refresh();
        assert_eq!(state(&notices), State::Resting);
        notices.withdraw(Source::Timer);
        wait(MOVES);
        assert_eq!(state(&notices), State::Away);
    }
}
