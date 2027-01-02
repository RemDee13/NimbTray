//! Connects the capability crates to the panel.
//!
//! A module exists only while it is switched on. System readings, the playback clock and AI
//! limits also need the panel to be open, so a closed panel has no running timer.

use std::{
    cell::{Cell, RefCell},
    fmt::Display,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use nimb_calendar::System;
use nimb_clipboard::Board;
use nimb_controls::{
    audio::{
        self, AudioControl, Change, DeviceId, Level, Microphone, Microphones, OutputDevice,
        Source as SoundSource, SourceMonitor,
    },
    battery::{self, PowerMonitor, Status},
    brightness::Brightness,
};
use nimb_core::{
    language::Language,
    layout::ShellStyle,
    notice::Size,
    settings::{self, Music, Settings},
};
use nimb_limits::usage::local_offset;
use nimb_media::{Command, MediaService, MediaState};
use nimb_shell::{KeyPress, LevelKey, LevelKeys};
use nimb_ui::{
    Calendar as CalendarPage, Clips as ClipsPage, Controls, Countdown as CountdownPage,
    Island as IslandPage, Lacks, LevelKind, Limits as LimitsPage, Live, Media, Mixer, PageKind,
    Panel, Readouts, Rest, SettingsPage,
};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};

use crate::{
    alerts::Alerts,
    ask_keys::AskKeys,
    awake::{Awake, time_of_day},
    bar::Bar,
    calculator::Sums,
    calendar::Calendar,
    clips::Clips,
    controller,
    controller::speaks_russian,
    countdown::{Countdown, Part, State},
    focus::Focus,
    guard::Guard,
    island::Island,
    kept::Kept,
    layouts,
    limits::Limits,
    load::Load,
    messages::Messages,
    mixer::{Mix, sound_output},
    notes::Notes,
    notices::{Action, Button, Notice, Notices, Source},
    pause::Pauses,
    readings::Readings,
    shelf::Shelf,
    speed::Speed,
    usage::Usage,
    world::World,
};

/// Processor use needs two samples, so the second one comes soon after opening.
const FIRST_LOOK: Duration = Duration::from_millis(400);
const REFRESH: Duration = Duration::from_secs(1);
/// A player that has not gone to the wanted place by then does not do it.
const SEEK_PATIENCE: Duration = Duration::from_millis(2500);
/// Artwork is shown at 64 points, on displays with up to 2 pixels per point.
const ARTWORK_SIDE: u32 = 128;
/// The sound of a message or an alert is shorter than this and is not worth a place.
const LASTING: Duration = Duration::from_millis(1500);
/// Another output brings its own volume, which nobody has just set.
const NEW_OUTPUT: Duration = Duration::from_millis(500);
/// A key moves the brightness by a sixteenth at once. The light sensor needs longer for less.
const JUMP: f32 = 0.03;
const JUMP_TIME: Duration = Duration::from_millis(300);
/// Lets the user see the check mark before the window gives the keyboard back.
pub const COPIED_DELAY: Duration = Duration::from_millis(300);
/// Offered when the time of a timer is up.
const MORE_MINUTES: u32 = 5;
/// Where the microphones that were turned off are remembered.
const MICROPHONE: &str = "microphone";

type Picture = SharedPixelBuffer<Rgba8Pixel>;

/// What the system knows about the current track.
#[derive(Default)]
struct Playback {
    track: Option<MediaState>,
    artwork: Option<Picture>,
}

/// An application that plays without a word about what it is.
struct Sound {
    app: PathBuf,
    name: String,
    icon: Image,
}

/// What the menu under the icon shows.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum MenuView {
    #[default]
    Closed,
    List,
    Page(SettingsPage),
}

pub struct Modules {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    /// The two modules that consist of several parts, as they were applied last.
    music: Cell<bool>,
    controls: Cell<bool>,
    media: RefCell<Option<MediaService>>,
    playback: Arc<Mutex<Playback>>,
    sources: RefCell<Option<SourceMonitor>>,
    playing: Arc<Mutex<Vec<SoundSource>>>,
    sound: RefCell<Option<Sound>>,
    /// Runs while an application has yet to prove that its sound lasts.
    lasting: Timer,
    candidate: RefCell<Option<PathBuf>>,
    audio: RefCell<Option<AudioControl>>,
    keys: RefCell<Option<LevelKeys>>,
    /// The island shows the levels, and nobody else should.
    wants_keys: Cell<bool>,
    /// Nobody sees the island over an application in full screen.
    hides_in_full_screen: Cell<bool>,
    pub ask_keys: Rc<AskKeys>,
    brightness: RefCell<Option<Brightness>>,
    power: RefCell<Option<PowerMonitor>>,
    readings: Readings,
    open: Cell<bool>,
    /// The details hang below the island.
    detailed: Cell<bool>,
    /// Where the user has gone in the track, and when. The player takes a moment to say so.
    sought: Cell<Option<(Duration, Instant)>>,
    /// The page with the clipboard history is in front in the panel.
    shows_clips: Cell<bool>,
    menu: Cell<MenuView>,
    ticks: Cell<u32>,
    refresh: Timer,
    alerts: Rc<Alerts>,
    pub limits: Rc<Limits>,
    usage: Rc<Usage>,
    pub clips: Rc<Clips>,
    pub shelf: Rc<Shelf>,
    pub notes: Rc<Notes>,
    pub world: Rc<World>,
    pub calendar: Rc<Calendar>,
    pub calculator: Rc<Sums>,
    pub awake: Rc<Awake>,
    /// Only while the microphones are off.
    microphone: RefCell<Option<Microphone>>,
    /// They stay off after an update or a crash, and the next run has to know why.
    microphone_kept: Kept,
    /// Percent for a press of a volume key, or 0 for the usual sixteenth.
    step: Cell<u32>,
    rules: RefCell<Music>,
    /// Nothing has played for so long that the line is not worth its place.
    idle: Timer,
    pub guard: Rc<Guard>,
    /// The sound of single programs, and the microphone.
    pub mix: Rc<Mix>,
    pub load: Rc<Load>,
    pub speed: Rc<Speed>,
    focus: Rc<Focus>,
    pub countdown: Rc<Countdown>,
    pub island: Rc<Island>,
    /// The readings beside the icon in the menu bar.
    pub bar: Rc<Bar>,
    /// The notifications of other applications.
    pub messages: Rc<Messages>,
    pub pauses: Pauses,
}

impl Modules {
    /// `folder` is where the history, the shelf and the notes live. Without `catches`, the
    /// notifications of other applications stay with the system. `calendars` are those of the
    /// user, or invented ones.
    pub fn new(
        panel: &Panel,
        rest: &Rest,
        folder: Option<PathBuf>,
        board: Board,
        catches: bool,
        calendars: Arc<dyn System>,
    ) -> Rc<Self> {
        // Before anything asks about the sound.
        #[cfg(target_os = "linux")]
        audio::name_apps(app_of_sound);
        let limits = Limits::new(panel, board.clone());
        let countdown = Countdown::new(panel, folder.clone());
        let pauses = Pauses::new(panel, rest, folder.clone());
        let quiet = pauses.notices.clone();
        let messages = Messages::new(panel, rest, folder.as_deref(), catches, quiet);
        // Copies for tests have folders of their own, but there is only one lid.
        let lid = settings::default_content_folder();
        let awake = Awake::new(panel, rest, folder.clone(), lid);
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            rest: rest.as_weak(),
            bar: Bar::new(panel, limits.clone(), countdown.clone(), awake.clone()),
            island: Island::new(panel, rest, limits.clone(), countdown.clone()),
            music: Cell::default(),
            controls: Cell::default(),
            media: RefCell::default(),
            playback: Arc::default(),
            sources: RefCell::default(),
            playing: Arc::default(),
            sound: RefCell::default(),
            lasting: Timer::default(),
            candidate: RefCell::default(),
            audio: RefCell::default(),
            keys: RefCell::default(),
            wants_keys: Cell::default(),
            hides_in_full_screen: Cell::default(),
            ask_keys: AskKeys::new(folder.clone()),
            brightness: RefCell::default(),
            power: RefCell::default(),
            readings: Readings::new(panel),
            open: Cell::new(false),
            detailed: Cell::new(false),
            sought: Cell::default(),
            shows_clips: Cell::new(false),
            menu: Cell::default(),
            ticks: Cell::new(0),
            refresh: Timer::default(),
            alerts: Alerts::new(panel, limits.clone()),
            limits,
            usage: Usage::new(panel, folder.clone()),
            clips: Clips::new(panel, folder.clone(), board.clone(), pauses.clipboard.clone()),
            shelf: Shelf::new(panel, folder.clone(), board.clone()),
            world: World::new(panel, board.clone()),
            notes: Notes::new(panel, folder.clone()),
            calendar: Calendar::new(panel, folder.clone(), calendars),
            calculator: Sums::new(panel, folder.clone(), board),
            awake,
            microphone: RefCell::default(),
            microphone_kept: Kept::new(folder.clone(), MICROPHONE),
            step: Cell::default(),
            rules: RefCell::default(),
            idle: Timer::default(),
            guard: Rc::default(),
            mix: Mix::new(panel, rest),
            load: Load::new(panel, rest, folder.clone()),
            speed: Speed::new(panel, folder.clone()),
            focus: Rc::default(),
            countdown,
            messages,
            pauses,
        });
        this.connect(panel);
        this
    }

    fn connect(self: &Rc<Self>, panel: &Panel) {
        let alerts = Rc::downgrade(&self.alerts);
        self.island.on_finished(move |answers| {
            if let Some(alerts) = alerts.upgrade() {
                alerts.finished(answers);
            }
        });
        let bar = Rc::downgrade(&self.bar);
        self.island.on_answers(move |services| {
            if let Some(bar) = bar.upgrade() {
                bar.answered(services);
            }
        });
        let awake = Rc::downgrade(&self.awake);
        self.island.on_work(move |working| {
            if let Some(awake) = awake.upgrade() {
                awake.set_working(working);
            }
        });
        let (awake, island) = (Rc::downgrade(&self.awake), Rc::downgrade(&self.island));
        self.awake.on_change(move |on| {
            if let (Some(awake), Some(island)) = (awake.upgrade(), island.upgrade()) {
                island.set_awake(on.then(|| awake.end()));
            }
        });
        let weak = Rc::downgrade(self);
        self.island.on_level(move || {
            if let Some(this) = weak.upgrade() {
                this.level_shown();
            }
        });
        let weak = Rc::downgrade(self);
        panel.global::<LimitsPage>().on_updated(move || {
            if let Some(this) = weak.upgrade() {
                this.island.limits_changed();
                this.messages.limits_changed();
                this.alerts.limits_changed();
                this.bar.look();
            }
        });
        let island = Rc::downgrade(&self.island);
        self.messages.on_change(move |new| {
            if let Some(island) = island.upgrade() {
                island.set_messages(new);
            }
        });
        let media = panel.global::<Media>();
        self.connect_playback(&media);
        if let Some(rest) = self.rest.upgrade() {
            self.connect_playback(&rest.global::<Media>());
        }
        let weak = Rc::downgrade(self);
        media.on_outdated(move || {
            if let Some(this) = weak.upgrade() {
                this.follow_sound();
                this.show_playback();
            }
        });

        let weak = Rc::downgrade(self);
        panel.global::<ClipsPage>().on_keep(move |index| {
            if let Some(this) = weak.upgrade()
                && !this.shelf.add(this.clips.shelf_items(index))
                && let Some(panel) = this.panel.upgrade()
            {
                // The reason is there.
                panel.set_page(PageKind::Shelf);
            }
        });

        let controls = panel.global::<Controls>();
        let weak = Rc::downgrade(self);
        controls.on_pick_output(move |id| {
            if let Some(this) = weak.upgrade()
                && let Some(audio) = &*this.audio.borrow()
            {
                // What has changed comes back as an event.
                report("switch the sound output", audio.set_output(&DeviceId::new(id)));
            }
        });
        let weak = Rc::downgrade(self);
        controls.on_mute(move |muted| {
            if let Some(this) = weak.upgrade()
                && let Some(audio) = &*this.audio.borrow()
            {
                report("mute", audio.set_muted(muted));
            }
        });
        let weak = Rc::downgrade(self);
        controls.on_volume_edited(move |volume| {
            if let Some(this) = weak.upgrade()
                && let Some(audio) = &*this.audio.borrow()
            {
                // In this order, or the old volume is heard for a moment.
                report("set the volume", audio.set_volume(volume));
                if audio.level().is_ok_and(|level| level.muted == Some(true)) {
                    report("unmute", audio.set_muted(false));
                }
            }
        });
        let weak = Rc::downgrade(self);
        controls.on_brightness_edited(move |level| {
            if let Some(this) = weak.upgrade()
                && let Some(brightness) = &*this.brightness.borrow()
            {
                report("set the brightness", brightness.set_level(level));
            }
        });
    }

    /// Tells the user what happens in the modules while the panel is closed.
    pub fn connect_notices(&self, notices: &Rc<Notices>) {
        self.alerts.connect(notices);
        self.ask_keys.connect(notices);
        self.messages.connect(notices);
        self.load.connect_notices(notices);
        self.connect_timer(notices);
        self.mix.connect_notices(notices);
        if let Some(panel) = self.panel.upgrade() {
            self.focus.connect(&panel, notices);
        }
        let weak = Rc::downgrade(notices);
        self.awake.on_change(move |on| {
            // It is on again, so its end is no news any more.
            if let Some(notices) = weak.upgrade().filter(|_| on) {
                notices.withdraw(Source::KeepAwakeEnded);
            }
        });
        let (awake, notices) = (Rc::downgrade(&self.awake), Rc::downgrade(notices));
        self.awake.on_end(move |low| {
            let Some(notices) = notices.upgrade() else { return };
            let awake = awake.clone();
            let more = move || {
                if let Some(awake) = awake.upgrade() {
                    awake.one_more_hour();
                }
            };
            let more = Button { label: String::new(), minutes: 60, run: Rc::new(more) };
            notices.show(Notice {
                share: (low > 0).then_some(low as f32 / 100.0),
                // The battery would end it again at once.
                buttons: if low > 0 { Vec::new() } else { vec![more] },
                ..Notice::new(Source::KeepAwakeEnded)
            });
        });
    }

    fn connect_timer(&self, notices: &Rc<Notices>) {
        let weak = Rc::downgrade(notices);
        self.countdown.on_change(move |state| {
            // It was seen, or something else runs by now.
            if let Some(notices) = weak.upgrade()
                && !matches!(state, State::Finished { .. })
            {
                notices.withdraw(Source::Timer);
            }
        });
        let (panel, weak) = (self.panel.clone(), Rc::downgrade(notices));
        let messages = Rc::downgrade(&self.messages);
        self.countdown.set_bell(move || messages.upgrade().is_some_and(|this| this.ring()));
        let countdown = Rc::downgrade(&self.countdown);
        self.countdown.on_end(move |part| {
            let (Some(notices), Some(panel)) = (weak.upgrade(), panel.upgrade()) else { return };
            let run = |action: fn(&Rc<Countdown>)| -> Action {
                let countdown = countdown.clone();
                Rc::new(move || {
                    if let Some(countdown) = countdown.upgrade() {
                        action(&countdown);
                    }
                })
            };
            let Some(now) = countdown.upgrade() else { return };
            let (state, holds, page) = (now.state(), now.choices().holds, panel.global());
            let page: CountdownPage = page;
            let next = |left: Duration| Notice {
                title: page.invoke_title().into(),
                minutes: left.as_secs().div_ceil(60).try_into().ok(),
                ..Notice::new(Source::Timer)
            };
            // The next part of a pomodoro is the news.
            notices.show(if let State::Running { end, .. } = state {
                next(end.duration_since(SystemTime::now()).unwrap_or_default())
            } else if let State::Paused { left, .. } = state {
                let label = page.get_start_name().into();
                let start = Button { label, minutes: 0, run: run(Countdown::toggle) };
                Notice { lasting: holds, buttons: vec![start], ..next(left) }
            } else {
                let more = Button {
                    label: String::new(),
                    minutes: MORE_MINUTES,
                    run: run(|countdown| countdown.again(MORE_MINUTES)),
                };
                Notice {
                    text: match state {
                        State::Finished { end, .. } => time_of_day(end, local_offset),
                        _ => String::new(),
                    },
                    action: Some(run(Countdown::stop)),
                    dismissed: Some(run(Countdown::stop)),
                    // It rings until somebody looks, and this is where it can be silenced.
                    lasting: holds,
                    buttons: if part == Part::Timer { vec![more] } else { Vec::new() },
                    ..Notice::new(Source::Timer)
                }
            });
        });
    }

    /// A reminder before an event, with a button for its call. `open` shows the calendar.
    pub fn connect_calendar(&self, notices: &Rc<Notices>, open: Action) {
        let (weak, panel) = (Rc::downgrade(notices), self.panel.clone());
        let messages = Rc::downgrade(&self.messages);
        self.calendar.on_remind(move |event, minutes| {
            let (Some(notices), Some(panel)) = (weak.upgrade(), panel.upgrade()) else {
                return false;
            };
            let page: CalendarPage = panel.global();
            let call = event.call();
            // The system reminds of its events as well. Of two banners that say the same, the one
            // with the button stays.
            if let Some(messages) = messages.upgrade()
                && messages.has_reminded(&event.title)
            {
                if call.is_none() {
                    return false;
                }
                messages.take_reminder_back(&event.title);
            }
            let place = match &call {
                Some(call) => call.service,
                None => event.place.lines().next().unwrap_or_default().trim(),
            };
            let start = event.start.clock();
            let button = call.as_ref().map(|call| Button {
                label: page.get_join_name().into(),
                minutes: 0,
                run: {
                    let address = call.address.clone();
                    Rc::new(move || {
                        nimb_shell::open_link(&address);
                    })
                },
            });
            notices.show(Notice {
                key: event.key.clone(),
                title: event.title.clone(),
                text: if place.is_empty() { start } else { format!("{start}, {place}") },
                minutes: Some(minutes).filter(|minutes| *minutes > 0),
                action: Some(open.clone()),
                buttons: button.into_iter().collect(),
                ..Notice::new(Source::Event)
            });
            true
        });
        // And the other way round, when ours was first.
        let calendar = Rc::downgrade(&self.calendar);
        self.messages.on_reminder(move |title| {
            calendar.upgrade().is_some_and(|calendar| calendar.has_reminded(title))
        });
    }

    /// Starts what is switched on and drops the rest.
    pub fn apply(self: &Rc<Self>, settings: &Settings) {
        let Some(panel) = self.panel.upgrade() else { return };
        let enabled = settings.modules;
        self.limits.apply(enabled.limits, &settings.limits);
        self.usage.apply(enabled.limits, &settings.limits);
        self.clips.apply(enabled.clipboard, &settings.clipboard);
        let reads = enabled.screen_text && nimb_shell::READS_TEXT;
        panel.global::<ClipsPage>().set_reads(reads);
        self.shelf.set_reads(reads);
        self.shelf.apply(enabled.shelf, &settings.shelf);
        self.notes.apply(enabled.notes, &settings.notes);
        self.world.apply(enabled.world, &settings.world, speaks_russian(settings.language));
        let notices = &settings.notices;
        let reminds = notices.event && notices.size != Size::Off;
        let (russian, region) = spoken(settings.language);
        self.calendar.apply(enabled.calendar, reminds, &settings.calendar, russian, &region);
        let russian = speaks_russian(settings.language);
        self.calculator.apply(enabled.calculator, &settings.calculator, russian);
        self.awake.apply(&settings.awake);
        self.countdown.apply(enabled.timer, &settings.timer);
        self.island.apply(settings);
        self.bar.apply(settings);
        let gone = match panel.get_page() {
            PageKind::Home => false,
            PageKind::Limits => !enabled.limits,
            PageKind::System => !enabled.system,
            PageKind::Load => !enabled.system || !nimb_system::programs::LISTS,
            PageKind::Speed => !enabled.system || !nimb_system::speed::TESTS,
            PageKind::Timer => !enabled.timer,
            PageKind::Clipboard => !enabled.clipboard,
            PageKind::Shelf => !enabled.shelf,
            PageKind::Notes => !enabled.notes,
            PageKind::World => !enabled.world,
            PageKind::Calendar => !enabled.calendar,
            PageKind::Calculator => !enabled.calculator,
            PageKind::Sound => !enabled.controls,
            PageKind::Windows => !layouts::are_on(settings),
        };
        if gone {
            panel.set_page(PageKind::Home);
        }
        // Not measured by what runs, because a part of it may have failed to start.
        if self.music.replace(enabled.music) != enabled.music {
            self.media.replace(if enabled.music { self.start_media() } else { None });
            self.sources.replace(if enabled.music { self.start_sources() } else { None });
            if !enabled.music {
                *lock(&self.playback) = Playback::default();
                lock(&self.playing).clear();
                self.follow_sound();
                self.show_playback();
            }
        }
        if self.controls.replace(enabled.controls) != enabled.controls {
            if enabled.controls {
                self.start_controls(&panel);
            } else {
                self.stop_controls(&panel);
            }
        }
        self.mix.apply(enabled.controls, &settings.mixer);
        self.show_choices(&panel, settings);
        self.readings.apply(enabled.system, settings.system, &settings.disks);
        self.guard.apply(enabled.system, settings.system, &settings.disks);
        self.load.apply(enabled.system, &settings.load, settings.system.refresh);
        self.speed.apply(enabled.system, &settings.speed);
        self.focus.apply(&panel, &settings.notices);
        self.follow_clock();
        let island = &settings.island;
        let shown = settings.style == ShellStyle::Island && island.levels && enabled.controls;
        self.wants_keys.set(shown && island.hide_system_levels);
        self.hides_in_full_screen.set(island.hide_full_screen);
        self.messages.apply(settings);
        self.follow_keys();
    }

    /// What the user wants to see of the sound and the music.
    fn show_choices(self: &Rc<Self>, panel: &Panel, settings: &Settings) {
        let (sound, controls) = (&settings.sound, panel.global::<Controls>());
        self.step.set(sound.step);
        controls.set_shows_volume(sound.volume);
        controls.set_shows_brightness(sound.brightness);
        controls.set_shows_page(sound.outputs);
        self.each_media(|media| {
            media.set_enabled(settings.modules.music);
            media.set_shows_progress(settings.music.progress);
            media.set_shows_cover(settings.music.cover);
            media.set_under_island(settings.music.player);
            media.set_step(settings.music.skip.try_into().unwrap_or_default());
        });
        if *self.rules.borrow() != settings.music {
            self.rules.replace(settings.music.clone());
            self.follow_sound();
        }
        if settings.modules.music {
            self.show_playback();
        }
    }

    /// Call it again when the permission may have been given.
    pub fn follow_keys(self: &Rc<Self>) {
        let works = self.keys.borrow().as_ref().is_some_and(LevelKeys::works);
        if !self.wants_keys.get() || !works {
            self.keys.take();
        }
        if self.wants_keys.get() && self.keys.borrow().is_none() {
            let weak = Rc::downgrade(self);
            let keys = LevelKeys::new(move |press| {
                weak.upgrade().is_some_and(|this| this.change_level(press))
            });
            self.keys.replace(keys);
        }
        self.messages.follow();
        if let Some(panel) = self.panel.upgrade() {
            self.focus.follow(&panel);
        }
        self.ask_keys.set_reads(self.messages.waits_for_permission());
        if !self.waits_for_permission() {
            self.ask_keys.withdraw();
        }
    }

    /// The island shows a level. If the key was not ours, so does the system.
    fn level_shown(self: &Rc<Self>) {
        if !nimb_shell::TAKES_KEYS || !self.wants_keys.get() || self.keys.borrow().is_some() {
            return;
        }
        self.follow_keys();
        if self.keys.borrow().is_none() {
            self.ask_keys.remind();
        }
    }

    /// Asks for what is switched on but not permitted yet. Call it once, after `apply`.
    pub fn ask_at_start(&self) {
        if nimb_shell::TAKES_KEYS && self.waits_for_permission() {
            self.ask_keys.set_reads(self.messages.waits_for_permission());
            self.ask_keys.ask();
        }
    }

    /// The keys and the notifications of other applications need the same one.
    fn waits_for_permission(&self) -> bool {
        (self.wants_keys.get() && self.keys.borrow().is_none())
            || self.messages.waits_for_permission()
    }

    /// Does what the system would do. False leaves the key to the system: there is nothing to
    /// change, or nobody would see the island.
    fn change_level(&self, press: KeyPress) -> bool {
        // An open panel shows them itself.
        let seen = self.open.get() || self.island.has_room_for_level();
        if !seen || nimb_shell::is_quiet(self.hides_in_full_screen.get()) {
            return false;
        }
        let changed = match press.key {
            LevelKey::BrightnessUp | LevelKey::BrightnessDown => self.change_brightness(press),
            LevelKey::VolumeUp | LevelKey::VolumeDown | LevelKey::Mute => self.change_volume(press),
        };
        let (Some((kind, share)), Some(rest)) = (changed, self.rest.upgrade()) else {
            return false;
        };
        // Also at the end of the scale, where nothing changes and nobody would tell.
        rest.global::<IslandPage>().invoke_level_changed(kind, share);
        true
    }

    fn change_brightness(&self, press: KeyPress) -> Option<(LevelKind, f32)> {
        let brightness = self.brightness.borrow();
        let brightness = brightness.as_ref()?;
        let level =
            next_step(brightness.level().ok()?, press.key == LevelKey::BrightnessUp, press.fine, 0);
        brightness.set_level(level).ok()?;
        Some((LevelKind::Brightness, level))
    }

    /// The panel and the island have the same buttons.
    fn connect_playback(self: &Rc<Self>, media: &Media) {
        let send = |command| {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(this) = weak.upgrade() {
                    this.control_playback(command);
                }
            }
        };
        media.on_previous(send(Command::Previous));
        media.on_toggle(send(Command::PlayPause));
        media.on_next(send(Command::Next));
        let weak = Rc::downgrade(self);
        media.on_seek(move |share| {
            if let Some(this) = weak.upgrade()
                && let Some(length) = this.playback().track.and_then(|track| track.duration)
            {
                this.seek(length.mul_f32(share.clamp(0.0, 1.0)));
            }
        });
        let weak = Rc::downgrade(self);
        media.on_skip(move |seconds| {
            if let Some(this) = weak.upgrade()
                && let Some(track) = this.playback().track
                && let Some(position) = this.position(&track)
            {
                this.seek(skipped(position, seconds, track.duration));
            }
        });
    }

    fn seek(&self, to: Duration) {
        self.control_playback(Command::Seek(to));
        self.sought.set(Some((to, Instant::now())));
        self.show_track();
    }

    /// Where the track is now, or where it is about to be.
    fn position(&self, track: &MediaState) -> Option<Duration> {
        let sought = self.sought.get().filter(|(_, at)| {
            // A player that cannot do it says nothing.
            track.updated_at <= *at && at.elapsed() < SEEK_PATIENCE
        });
        let Some((to, at)) = sought else { return track.position_at(Instant::now()) };
        let position = if track.playing { to + at.elapsed() } else { to };
        Some(track.duration.map_or(position, |duration| position.min(duration)))
    }

    pub fn control_playback(&self, command: Command) {
        if let Some(service) = &*self.media.borrow() {
            report("control playback", service.send(command));
        }
    }

    /// One step, as the key on the keyboard does it, also while the page for the sound is off.
    pub fn step_volume(&self, up: bool) {
        let own = if self.audio.borrow().is_none() {
            report("control the volume", AudioControl::new(|_| {}))
        } else {
            None
        };
        let audio = self.audio.borrow();
        let key = if up { LevelKey::VolumeUp } else { LevelKey::VolumeDown };
        let changed = audio.as_ref().or(own.as_ref());
        if changed.and_then(|audio| self.change(audio, KeyPress { key, fine: false })).is_none() {
            nimb_core::log_error!("cannot change the volume");
        }
    }

    fn change_volume(&self, press: KeyPress) -> Option<(LevelKind, f32)> {
        self.change(self.audio.borrow().as_ref()?, press)
    }

    fn change(&self, audio: &AudioControl, press: KeyPress) -> Option<(LevelKind, f32)> {
        let level = audio.level().ok()?;
        let volume = level.volume?;
        if press.key == LevelKey::Mute {
            let muted = !level.muted?;
            audio.set_muted(muted).ok()?;
            return Some((LevelKind::Volume, if muted { 0.0 } else { volume }));
        }
        let up = press.key == LevelKey::VolumeUp;
        let volume = next_step(volume, up, press.fine, self.step.get());
        audio.set_volume(volume).ok()?;
        if level.muted == Some(true) {
            audio.set_muted(false).ok()?;
        }
        Some((LevelKind::Volume, volume))
    }

    pub fn set_open(self: &Rc<Self>, open: bool) {
        self.open.set(open);
        self.follow_keys();
        self.island.set_open(open);
        self.readings.set_open(open);
        self.follow_clock();
        self.follow_windows();
    }

    /// The menu under the icon has opened, closed or changed its page.
    pub fn set_menu(self: &Rc<Self>, menu: MenuView) {
        let before = self.menu.replace(menu);
        if before == menu {
            return;
        }
        self.follow_windows();
        self.countdown.set_watched(menu != MenuView::Closed);
        if before == MenuView::Closed {
            self.clips.check_access();
        }
        if menu == MenuView::Page(SettingsPage::Timer) {
            self.countdown.hush();
        }
        self.show_clips();
    }

    /// The panel and the menu show the same, so one of them is enough.
    fn follow_windows(&self) {
        let menu = self.menu.get() != MenuView::Closed;
        let open = self.open.get() || menu;
        self.pauses.set_watched(menu);
        self.limits.set_open(open);
        self.awake.set_open(open);
    }

    fn show_clips(&self) {
        let in_menu = self.menu.get() == MenuView::Page(SettingsPage::Clipboard);
        self.clips.set_shown(in_menu || self.shows_clips.get());
    }

    /// Fills the page that is in front, or empties all of them while the panel is away.
    pub fn show_page(self: &Rc<Self>, visible: bool) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.get_page();
        self.countdown.set_shown(visible && matches!(page, PageKind::Home | PageKind::Timer));
        self.usage.set_shown(visible && page == PageKind::Limits);
        self.shows_clips.set(visible && page == PageKind::Clipboard);
        self.show_clips();
        self.shelf.set_shown(visible && page == PageKind::Shelf);
        self.notes.set_shown(visible && page == PageKind::Notes);
        self.world.set_shown(visible && page == PageKind::World);
        self.calendar.set_shown(visible && page == PageKind::Calendar);
        self.calculator.set_shown(visible && page == PageKind::Calculator);
        self.mix.set_shown(visible && page == PageKind::Sound);
        self.load.set_shown(visible && page == PageKind::Load);
        self.load.set_button_shown(visible && page == PageKind::System);
        self.speed.set_shown(visible && page == PageKind::Speed);
        if self.readings.set_shown(visible && page == PageKind::System) {
            // Starts again, so the second sample comes as soon as after opening.
            self.refresh.stop();
            self.follow_clock();
        }
    }

    fn start_media(&self) -> Option<MediaService> {
        let (playback, outdated) = (self.playback.clone(), self.outdated());
        let shown = Mutex::new(None);
        let started = MediaService::start(move |track| {
            // Decoding happens here, on the background thread, and only for a new picture.
            let artwork = track.as_ref().and_then(|track| track.artwork.as_ref());
            let mut shown = lock(&shown);
            let data = artwork.map(|artwork| artwork.data.clone());
            let same = match (&*shown, &data) {
                (Some((old, _)), Some(new)) => Arc::ptr_eq(old, new) || old == new,
                _ => false,
            };
            if !same {
                *shown = data.map(|data| {
                    let picture = nimb_shell::thumbnail(&data, ARTWORK_SIDE);
                    (data, picture)
                });
            }
            let artwork = shown.as_ref().and_then(|(_, picture)| picture.clone());
            *lock(&playback) = Playback { track, artwork };
            outdated();
        });
        report("follow playback", started)
    }

    /// Applications that play sound but tell the system nothing about it.
    fn start_sources(&self) -> Option<SourceMonitor> {
        if !audio::sources_support().is_available() {
            return None;
        }
        let (playing, outdated) = (self.playing.clone(), self.outdated());
        let started = SourceMonitor::new(move |sources| {
            *lock(&playing) = sources;
            outdated();
        });
        report("follow the sound of applications", started)
    }

    /// Asks the interface thread to look again. Runs on any thread.
    fn outdated(&self) -> impl Fn() + Send + Sync + 'static {
        let panel = self.panel.clone();
        move || {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| panel.global::<Media>().invoke_outdated());
        }
    }

    /// The application whose sound has no track, the latest if there are several.
    fn source(&self) -> Option<SoundSource> {
        let playback = lock(&self.playback);
        let known = playback.track.as_ref().map(|track| track.source_app.as_str());
        let is_unknown =
            |source: &&SoundSource| !belongs(&source.id, known) && !self.is_hidden(&source.id);
        lock(&self.playing).iter().rfind(is_unknown).cloned()
    }

    /// The user does not want to see this player.
    fn is_hidden(&self, id: &str) -> bool {
        self.rules.borrow().hidden_apps.iter().any(|app| hides(app, id))
    }

    /// The application that is shown as the player, by its identifier.
    pub fn player(&self) -> Option<String> {
        let playback = self.playback();
        let sound = self.source().filter(|_| !playback.plays()).map(|source| source.id);
        sound.or(playback.track.map(|track| track.source_app)).filter(|id| !id.is_empty())
    }

    fn plays(&self, app: &Path) -> bool {
        lock(&self.playing).iter().any(|source| source.app == app)
    }

    /// Takes a new sound once it has lasted, and forgets it as soon as it ends. Until then the one
    /// before stays, if it still plays: a short sound must not push it away.
    fn follow_sound(self: &Rc<Self>) {
        let app = self.source().map(|source| source.app);
        let shown = self.sound.borrow().as_ref().map(|sound| sound.app.clone());
        if shown == app {
            self.lasting.stop();
            return;
        }
        if shown.is_some_and(|shown| app.is_none() || !self.plays(&shown)) {
            self.sound.take();
        }
        let is_new = self.candidate.replace(app.clone()) != app;
        if app.is_none() {
            self.lasting.stop();
        } else if is_new || !self.lasting.running() {
            let weak = Rc::downgrade(self);
            self.lasting.start(TimerMode::SingleShot, LASTING, move || {
                if let Some(this) = weak.upgrade() {
                    this.sound.replace(this.source().map(|source| Sound::new(source.app)));
                    this.show_playback();
                }
            });
        }
    }

    /// A track that plays comes first, then an application that only plays sound, then a track
    /// that was paused. The island shows the same.
    fn show_playback(self: &Rc<Self>) {
        let (Some(panel), Some(rest)) = (self.panel.upgrade(), self.rest.upgrade()) else { return };
        let media = panel.global::<Media>();
        let playback = self.playback();
        let sound = self.sound.borrow();
        let sound = sound.as_ref().filter(|_| !playback.plays());
        let cover = self.rules.borrow().cover;
        media.set_available(sound.is_some() || playback.track.is_some());
        media.set_controllable(sound.is_none());
        if let Some(sound) = sound {
            media.set_artwork(if cover { sound.icon.clone() } else { Image::default() });
            media.set_title((&sound.name).into());
            media.set_artist("".into());
            media.set_playing(true);
            media.set_duration("".into());
        } else {
            let artwork = playback.artwork.clone().filter(|_| cover);
            let artwork = artwork.map(Image::from_rgba8_premultiplied);
            media.set_artwork(artwork.unwrap_or_default());
            media.set_playing(false);
        }
        if let Some(track) = playback.track.as_ref().filter(|_| sound.is_none()) {
            // Some players report no title for a moment between two tracks.
            let title = if track.title.is_empty() { &track.source_app } else { &track.title };
            media.set_title(title.into());
            media.set_artist((&track.artist).into());
            media.set_playing(track.playing);
        }
        self.mix.set_player(self.player());
        self.follow_silence(&media);
        // The island has windows and values of its own.
        let below = rest.global::<Media>();
        below.set_available(media.get_available());
        below.set_controllable(media.get_controllable());
        below.set_artwork(media.get_artwork());
        below.set_title(media.get_title());
        below.set_artist(media.get_artist());
        below.set_playing(media.get_playing());
        below.set_duration(media.get_duration());
        below.set_hidden(media.get_hidden());
        self.show_track();
        let island = rest.global::<IslandPage>();
        island.set_artwork(media.get_artwork());
        island.set_playing(media.get_playing());
        island.invoke_outdated();
        tell(&panel);
    }

    /// Without the players that the user has hidden.
    fn playback(&self) -> Playback {
        let playback = lock(&self.playback);
        let track = playback.track.clone().filter(|track| !self.is_hidden(&track.source_app));
        let artwork = playback.artwork.clone().filter(|_| track.is_some());
        Playback { track, artwork }
    }

    /// Takes the line away when nothing has played for a while, and brings it back with the music.
    fn follow_silence(self: &Rc<Self>, media: &Media) {
        let after = Duration::from_secs(u64::from(self.rules.borrow().hide_after) * 60);
        if media.get_playing() || after.is_zero() {
            self.idle.stop();
            media.set_hidden(false);
        } else if !media.get_hidden() && !(self.idle.running() && self.idle.interval() == after) {
            let weak = Rc::downgrade(self);
            self.idle.start(TimerMode::SingleShot, after, move || {
                if let Some(this) = weak.upgrade() {
                    this.each_media(|media| media.set_hidden(true));
                }
            });
        }
    }

    fn start_controls(&self, panel: &Panel) {
        let island = self.rest.upgrade();
        let island = island.as_ref().map(|rest| rest.global::<IslandPage>());

        let (weak, rest) = (panel.as_weak(), self.rest.clone());
        let new_output = Mutex::new(None);
        let audio = report(
            "control the volume",
            AudioControl::new(move |change| match change {
                Change::Level(level) => {
                    let _ = weak.upgrade_in_event_loop(move |panel| show_volume(&panel, level));
                    let changed = *lock(&new_output);
                    if changed.is_none_or(|changed: Instant| changed.elapsed() > NEW_OUTPUT) {
                        tell_level(&rest, LevelKind::Volume, loudness(level));
                    }
                }
                Change::Output(output) => {
                    *lock(&new_output) = Some(Instant::now());
                    let _ = weak.upgrade_in_event_loop(move |panel| show_output(&panel, output));
                }
                Change::Outputs(outputs) => {
                    let _ = weak.upgrade_in_event_loop(move |panel| show_outputs(&panel, &outputs));
                }
            }),
        );
        if let Some(level) = audio.as_ref().and_then(|audio| audio.level().ok()) {
            show_volume(panel, level);
            if let Some(island) = &island {
                island.set_volume(loudness(level));
            }
        }
        if let Some(audio) = &audio {
            show_output(panel, audio.output().ok().flatten());
            show_outputs(panel, &audio.outputs().unwrap_or_default());
        }
        self.audio.replace(audio);
        self.start_brightness(panel);

        let weak = panel.as_weak();
        let power = PowerMonitor::new(move |status| {
            let _ = weak.upgrade_in_event_loop(move |panel| show_battery(&panel, &status));
        });
        self.power.replace(report("follow the battery", power));
        if let Ok(status) = battery::status() {
            show_battery(panel, &status);
        }
    }

    pub fn is_microphone_off(&self) -> bool {
        self.microphone.borrow().is_some()
    }

    /// Turns all microphones off, or on again. Returns what is true afterwards.
    pub fn toggle_microphone(&self) -> Option<Microphones> {
        let ours = self.microphone.take();
        let was_off = ours.is_some();
        let microphone = ours.unwrap_or_else(|| Microphone::new(self.on_microphone()));
        // Somebody else may have turned them off, and then this turns them on.
        let before = report("look at the microphone", microphone.state());
        let on = was_off || before == Some(Microphones::Off);
        let now = report("switch the microphone", microphone.turn(on));
        // Half of it may have worked.
        let mut now = now.or_else(|| report("look at the microphone", microphone.state()));
        if !on && now == Some(Microphones::On) {
            // One of them hears, so nobody may believe that the others matter.
            now = report("turn the microphones on", microphone.turn(true)).or(now);
        }
        self.show_microphone(microphone, now.as_ref());
        now
    }

    /// Runs on any thread.
    fn on_microphone(&self) -> impl Fn(Microphones) + Send + Sync + 'static {
        let panel = self.panel.clone();
        move |_| {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| {
                panel.global::<Controls>().invoke_microphone_changed();
            });
        }
    }

    /// The last run has turned them off and has not turned them on again.
    pub fn resume_microphone(&self) {
        let Some(line) = self.microphone_kept.read() else { return };
        let microphone = Microphone::resume(&line, self.on_microphone());
        let mut now = report("look at the microphone", microphone.state());
        if now == Some(Microphones::Missing) {
            // They can come back, and a later start still has to know about them.
            return;
        }
        if !matches!(now, Some(Microphones::Off | Microphones::OnlyLeft(_))) {
            // Somebody has turned one on since then.
            now = report("turn the microphones on", microphone.turn(true));
        }
        self.show_microphone(microphone, now.as_ref());
    }

    fn show_microphone(&self, microphone: Microphone, now: Option<&Microphones>) {
        if let Some(rest) = self.rest.upgrade() {
            rest.set_microphone_off(now == Some(&Microphones::Off));
        }
        if let Some(panel) = self.panel.upgrade() {
            let controls = panel.global::<Controls>();
            controls.set_microphone_off(now == Some(&Microphones::Off));
            controls.set_microphone_heard(matches!(now, Some(Microphones::OnlyLeft(_))));
            controls.set_microphone_missing(now == Some(&Microphones::Missing));
            self.mix.show_microphone();
        }
        // Without it nothing is watched, and a new microphone stays on. Where one has no switch, the
        // others still have to come back.
        let off = matches!(now, Some(Microphones::Off | Microphones::OnlyLeft(_)));
        self.microphone_kept.write(off.then(|| microphone.kept()));
        self.microphone.replace(off.then_some(microphone));
    }

    /// Something has changed while they were off. Returns what the user has to know about it: one
    /// of them hears again.
    pub fn microphone_changed(&self) -> Option<Microphones> {
        let microphone = self.microphone.take()?;
        let mut now = report("look at the microphone", microphone.state());
        if now == Some(Microphones::On) {
            // One is on, so nobody expects the others to be off.
            now = report("switch the microphone", microphone.turn(true));
        }
        let controls = |panel: &Panel| panel.global::<Controls>().get_microphone_heard();
        let known = self.panel.upgrade().is_some_and(|panel| controls(&panel));
        self.show_microphone(microphone, now.as_ref());
        now.filter(|now| match now {
            Microphones::On => true,
            Microphones::OnlyLeft(_) => !known,
            Microphones::Off | Microphones::Missing => false,
        })
    }

    /// Whoever ends the application would not find out why nobody hears them.
    pub fn free_microphone(&self) {
        if let Some(microphone) = self.microphone.take() {
            report("turn the microphone on", microphone.turn(true));
            self.microphone_kept.write(None);
        }
    }

    /// Stores what is still being typed, because the application ends.
    pub fn save(&self) {
        self.notes.finish();
        self.calculator.set_shown(false);
    }

    /// The built-in display has come or gone, for example with the lid.
    pub fn display_changed(&self) {
        self.awake.look();
        let works = self.brightness.borrow().as_ref().is_some_and(|built_in| {
            // Asking the display is the only way to find out.
            built_in.level().is_ok()
        });
        if self.controls.get()
            && !works
            && let Some(panel) = self.panel.upgrade()
        {
            self.start_brightness(&panel);
        }
    }

    fn start_brightness(&self, panel: &Panel) {
        // There must not be two at a time.
        self.brightness.take();
        let controls = panel.global::<Controls>();
        let island = self.rest.upgrade();
        let island = island.as_ref().map(|rest| rest.global::<IslandPage>());
        let (weak, rest) = (panel.as_weak(), self.rest.clone());
        let steps = Arc::new(Mutex::new(Steps::default()));
        let seen = steps.clone();
        // Many computers have no built-in display, so an error here is not worth a message.
        let brightness = Brightness::new(move |level| {
            if lock(&seen).jumped(level, Instant::now()) {
                tell_level(&rest, LevelKind::Brightness, level);
            }
            let _ = weak.upgrade_in_event_loop(move |panel| {
                let controls = panel.global::<Controls>();
                if !controls.get_brightness_held() {
                    controls.set_brightness(level);
                }
                tell(&panel);
            });
        })
        .ok();
        let level = brightness.as_ref().and_then(|brightness| brightness.level().ok());
        lock(&steps).last = level;
        controls.set_brightness_available(level.is_some());
        controls.set_brightness(level.unwrap_or_default());
        if let Some(island) = &island {
            island.set_brightness(level.unwrap_or_default());
        }
        self.brightness.replace(brightness);
        tell(panel);
    }

    fn stop_controls(&self, panel: &Panel) {
        self.audio.take();
        self.brightness.take();
        self.power.take();
        let controls = panel.global::<Controls>();
        controls.set_volume_available(false);
        controls.set_mutes(false);
        controls.set_muted(false);
        controls.set_brightness_available(false);
        controls.set_outputs(ModelRc::default());
        tell(panel);
        panel.global::<Readouts>().set_battery("".into());
    }

    fn follow_clock(self: &Rc<Self>) {
        let music = self.media.borrow().is_some();
        let below = self.detailed.get() && music && self.rules.borrow().player;
        let needed = below || self.open.get() && (self.readings.enabled() || music);
        if !needed {
            self.refresh.stop();
            return;
        }
        if self.refresh.running() {
            return;
        }
        self.ticks.set(0);
        let weak = Rc::downgrade(self);
        self.refresh.start(TimerMode::SingleShot, FIRST_LOOK, move || {
            let Some(this) = weak.upgrade() else { return };
            this.tick();
            let weak = Weak::clone(&weak);
            this.refresh.start(TimerMode::Repeated, REFRESH, move || {
                if let Some(this) = weak.upgrade() {
                    this.tick();
                }
            });
        });
    }

    /// The time of the track runs below the island too, as long as somebody looks at it.
    pub fn set_detailed(self: &Rc<Self>, detailed: bool) {
        if self.detailed.replace(detailed) != detailed {
            self.show_track();
            self.follow_clock();
        }
    }

    fn each_media(&self, change: impl Fn(&Media)) {
        if let Some(panel) = self.panel.upgrade() {
            change(&panel.global::<Media>());
        }
        if let Some(rest) = self.rest.upgrade() {
            change(&rest.global::<Media>());
        }
    }

    /// How far the track is.
    fn show_track(&self) {
        let playback = self.playback();
        let hidden = self.sound.borrow().is_some() && !playback.plays();
        if let Some(track) = playback.track.as_ref().filter(|_| !hidden) {
            let position = self.position(track).unwrap_or_default();
            self.each_media(|media| show_position(media, position, track.duration));
        }
    }

    fn tick(&self) {
        self.show_track();
        // Nobody sees the readings below the island.
        if !self.open.get() {
            return;
        }
        let ticks = self.ticks.get();
        self.ticks.set(ticks.wrapping_add(1));
        if ticks.is_multiple_of(self.readings.every()) {
            self.readings.tick();
        }
    }
}

impl Playback {
    fn plays(&self) -> bool {
        self.track.as_ref().is_some_and(|track| track.playing)
    }
}

impl Sound {
    fn new(app: PathBuf) -> Self {
        let file = || app.file_stem().map(|name| name.to_string_lossy().into_owned());
        let name = nimb_shell::bundle_name(&app).or_else(file).unwrap_or_default();
        let icon = nimb_shell::file_icon(&app, ARTWORK_SIDE);
        Self { app, name, icon: icon.map(Image::from_rgba8_premultiplied).unwrap_or_default() }
    }
}

/// The server of the sound knows processes and what they say about themselves.
#[cfg(target_os = "linux")]
fn app_of_sound(process: Option<u32>, names: &[&str]) -> Option<audio::App> {
    let (path, browses) = nimb_shell::app_of_sound(process, names)?;
    Some(audio::App { id: nimb_shell::bundle_id(&path)?, path, browses })
}

/// A player and its helpers are the same application. The one with the track keeps its sound for a
/// few seconds after a pause.
pub fn belongs(process: &str, player: Option<&str>) -> bool {
    player.is_some_and(|player| {
        let rest = process.strip_prefix(player);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}

/// Whether a player is the one that the user has chosen. Windows names it in its own way, which
/// contains the name of the file in most cases.
fn hides(app: &str, id: &str) -> bool {
    let (app, id) = (app.to_lowercase(), id.to_lowercase());
    belongs(&id, Some(&app)) || app.strip_suffix(".exe").is_some_and(|name| id.contains(name))
}

pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// So many seconds on or back, but not out of the track.
fn skipped(position: Duration, seconds: i32, length: Option<Duration>) -> Duration {
    let by = Duration::from_secs(seconds.unsigned_abs().into());
    let to = if seconds < 0 { position.saturating_sub(by) } else { position + by };
    length.map_or(to, |length| to.min(length))
}

fn show_position(media: &Media, position: Duration, length: Option<Duration>) {
    match length.filter(|length| !length.is_zero()) {
        Some(duration) => {
            media.set_elapsed(clock(position).into());
            media.set_duration(clock(duration).into());
            media.set_length(duration.as_secs().try_into().unwrap_or(i32::MAX));
            media.set_progress(position.as_secs_f32() / duration.as_secs_f32());
        }
        None => media.set_duration("".into()),
    }
}

fn show_output(panel: &Panel, output: Option<OutputDevice>) {
    let controls = panel.global::<Controls>();
    controls.set_headphones(output.as_ref().is_some_and(|output| is_worn(&output.name)));
    let (id, name) = output.map(|output| (output.id, output.name)).unzip();
    controls.set_output(id.as_ref().map(DeviceId::as_str).unwrap_or_default().into());
    controls.set_output_name(name.unwrap_or_default().into());
    panel.global::<Mixer>().invoke_outdated();
    tell(panel);
}

/// The system has no word for headphones, only the name of the device. A miss costs nothing but
/// the right picture.
pub fn is_worn(name: &str) -> bool {
    let name = name.to_lowercase();
    ["headphone", "headset", "airpods", "earphone", "buds", "наушник", "гарнитура"]
        .iter()
        .any(|word| name.contains(word))
}

fn show_outputs(panel: &Panel, outputs: &[OutputDevice]) {
    let shown: Vec<_> = if audio::switch_support().is_available() { outputs } else { &[] }
        .iter()
        .map(sound_output)
        .collect();
    panel.global::<Controls>().set_outputs(ModelRc::from(&*shown));
    panel.global::<Mixer>().invoke_outdated();
    tell(panel);
}

fn show_volume(panel: &Panel, level: Level) {
    let controls = panel.global::<Controls>();
    controls.set_volume_available(level.volume.is_some());
    controls.set_mutes(level.muted.is_some());
    controls.set_muted(level.muted == Some(true));
    if !controls.get_volume_held() {
        controls.set_volume(loudness(level));
    }
    tell(panel);
}

fn loudness(level: Level) -> f32 {
    if level.muted == Some(true) { 0.0 } else { level.volume.unwrap_or_default() }
}

/// The next line on a scale of sixteen, or of the user's own step in percent. A fine one is a
/// quarter of it.
fn next_step(level: f32, up: bool, fine: bool, percent: u32) -> f32 {
    let lines = if percent == 0 { 16.0 } else { 100.0 / percent as f32 };
    let lines = if fine { lines * 4.0 } else { lines };
    // A level that is almost on a line counts as being on it.
    let line =
        if up { (level * lines + 0.1).floor() + 1.0 } else { (level * lines - 0.1).ceil() - 1.0 };
    (line / lines).clamp(0.0, 1.0)
}

/// Runs on any thread.
fn tell_level(rest: &slint::Weak<Rest>, kind: LevelKind, share: f32) {
    // Fails only when the event loop has ended.
    let _ = rest.upgrade_in_event_loop(move |rest| {
        rest.global::<IslandPage>().invoke_level_changed(kind, share);
    });
}

/// Tells keys and sliders, which jump, from the light sensor, which creeps.
#[derive(Default)]
struct Steps {
    last: Option<f32>,
    /// Where the current movement began.
    start: Option<(f32, Instant)>,
}

impl Steps {
    fn jumped(&mut self, level: f32, now: Instant) -> bool {
        let last = self.last.replace(level).unwrap_or(level);
        let start = self.start.filter(|(_, began)| now.duration_since(*began) < JUMP_TIME);
        let (from, _) = *self.start.insert(start.unwrap_or((last, now)));
        (level - from).abs() >= JUMP
    }
}

fn show_battery(panel: &Panel, status: &Status) {
    let charge = status.battery.as_ref().and_then(|battery| battery.charge);
    panel.global::<Readouts>().set_battery(charge.map(percent).unwrap_or_default().into());
}

pub fn percent(share: f32) -> String {
    format!("{:.0}%", share.clamp(0.0, 1.0) * 100.0)
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Whether the interface is in Russian, and the language of the user with its region.
fn spoken(language: Language) -> (bool, String) {
    let spoken = controller::spoken(language);
    let code = spoken.code();
    let own = code.split('-').next().unwrap_or_default();
    // The region of a system in another language says nothing about someone who reads Russian.
    let region = nimb_shell::preferred_language().filter(|region| region.starts_with(own));
    let region = region.unwrap_or_else(|| if code.is_empty() { "en" } else { code }.to_owned());
    (spoken == Language::Russian, region)
}

/// Something that the menu under the icon also shows is new in the panel.
pub fn tell(panel: &Panel) {
    panel.global::<Live>().invoke_changed();
}

/// Tells a window what the system does not have. It may have been installed since the last time.
pub fn show_lacks(page: &Lacks<'_>) {
    // By the path under which everything here looks for it.
    page.set_curl(cfg!(target_os = "linux") && !Path::new("/usr/bin/curl").exists());
}

/// One missing capability must not stop the others, so problems go to the log.
pub fn report<T, E: Display>(action: &str, result: Result<T, E>) -> Option<T> {
    result.map_err(|error| nimb_core::log_error!("cannot {action}: {error}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipping_stays_inside_the_track() {
        let seconds = Duration::from_secs;
        let length = Some(seconds(100));
        assert_eq!(skipped(seconds(50), 15, length), seconds(65));
        assert_eq!(skipped(seconds(50), -15, length), seconds(35));
        assert_eq!(skipped(seconds(10), -15, length), Duration::ZERO);
        assert_eq!(skipped(seconds(95), 15, length), seconds(100));
        // A live stream has no end.
        assert_eq!(skipped(seconds(95), 15, None), seconds(110));
    }

    #[test]
    fn keys_go_from_line_to_line() {
        let near = |level: f32, wanted: f32| assert!((level - wanted).abs() < 1e-4, "{level}");
        near(next_step(0.5, true, false, 0), 0.5625);
        near(next_step(0.5, false, false, 0), 0.4375);
        near(next_step(0.499_9, true, false, 0), 0.5625);
        near(next_step(0.3, true, false, 0), 0.3125);
        near(next_step(0.3, false, false, 0), 0.25);
        near(next_step(0.5, true, true, 0), 0.515_625);
        near(next_step(1.0, true, false, 0), 1.0);
        near(next_step(0.02, false, false, 0), 0.0);
        // A step of the user's own.
        near(next_step(0.5, true, false, 2), 0.52);
        near(next_step(0.52, false, false, 2), 0.5);
        near(next_step(0.505, true, false, 10), 0.6);
        near(next_step(0.99, true, false, 7), 1.0);
        near(next_step(0.5, true, true, 2), 0.505);
    }

    #[test]
    fn headphones_are_known_by_their_name() {
        for name in ["Ann's AirPods Pro", "External Headphones", "Внешние наушники", "Galaxy Buds2"]
        {
            assert!(is_worn(name), "{name}");
        }
        assert!(!is_worn("MacBook Air Speakers"));
    }

    #[test]
    fn times_are_short_and_padded() {
        assert_eq!(clock(Duration::from_secs(5)), "0:05");
        assert_eq!(clock(Duration::from_secs(234)), "3:54");
        assert_eq!(clock(Duration::from_secs(3758)), "1:02:38");
    }

    #[test]
    fn keys_jump_and_the_light_sensor_creeps() {
        let (mut steps, start) = (Steps::default(), Instant::now());
        let mut seen = |level, millis| steps.jumped(level, start + Duration::from_millis(millis));
        assert!(!seen(0.5, 0), "nothing to compare the first level with");
        assert!(seen(0.5625, 1000));
        // A slider arrives in many small pieces.
        assert!(!seen(0.58, 2000));
        assert!(seen(0.6, 2050));
        // The sensor takes seconds for the same way.
        for step in 0..100_u16 {
            let level = 0.6 - f32::from(step) * 0.002;
            assert!(!seen(level, 3000 + u64::from(step) * 50), "{level}");
        }
    }

    #[test]
    fn helpers_belong_to_their_player() {
        let player = Some("com.example.Browser");
        assert!(belongs("com.example.Browser", player));
        assert!(belongs("com.example.Browser.helper", player));
        assert!(!belongs("com.example.BrowserTwo", player));
        assert!(!belongs("com.example.Browser", None));
        // Without a name nobody can tell, so its sound is shown.
        assert!(!belongs("", player));
    }

    #[test]
    fn percent_stays_in_range() {
        assert_eq!(percent(0.824), "82%");
        assert_eq!(percent(1.7), "100%");
        assert_eq!(percent(-0.1), "0%");
    }
}
