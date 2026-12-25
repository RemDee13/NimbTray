//! Connects the capability crates to the panel.
//!
//! A module exists only while it is switched on. System readings, the playback clock and AI
//! limits also need the panel to be open, so a closed panel has no running timer.

use std::{
    cell::{Cell, RefCell},
    fmt::Display,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use nimb_clipboard::Board;
use nimb_controls::{
    audio::{AudioControl, Change, Level},
    battery::{self, PowerMonitor, Status},
    brightness::Brightness,
};
use nimb_core::settings::Settings;
use nimb_media::{Command, MediaService, MediaState};
use nimb_system::Sampler;
use nimb_ui::{Clips as ClipsPage, Controls, Media, PageKind, Panel, Readouts};
use slint::{ComponentHandle, Image, Timer, TimerMode};

use crate::{clips::Clips, limits::Limits, notes::Notes, shelf::Shelf, usage::Usage};

/// Processor use needs two samples, so the second one comes soon after opening.
const FIRST_LOOK: Duration = Duration::from_millis(400);
const REFRESH: Duration = Duration::from_secs(1);
/// Readings change slowly enough to be taken on every second refresh.
const SAMPLE_EVERY: u32 = 2;
/// Artwork is shown at 64 points, on displays with up to 2 pixels per point.
const ARTWORK_SIDE: u32 = 128;
const UNKNOWN: &str = "–";

type Playback = Arc<Mutex<Option<MediaState>>>;

pub struct Modules {
    panel: slint::Weak<Panel>,
    media: RefCell<Option<MediaService>>,
    playback: Playback,
    audio: RefCell<Option<AudioControl>>,
    brightness: RefCell<Option<Brightness>>,
    power: RefCell<Option<PowerMonitor>>,
    system: Cell<bool>,
    sampler: RefCell<Option<Sampler>>,
    open: Cell<bool>,
    ticks: Cell<u32>,
    refresh: Timer,
    limits: Rc<Limits>,
    usage: Rc<Usage>,
    pub clips: Rc<Clips>,
    pub shelf: Rc<Shelf>,
    notes: Rc<Notes>,
}

impl Modules {
    /// `folder` is where the history, the shelf and the notes live.
    pub fn new(panel: &Panel, folder: Option<PathBuf>, board: Board) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            media: RefCell::default(),
            playback: Playback::default(),
            audio: RefCell::default(),
            brightness: RefCell::default(),
            power: RefCell::default(),
            system: Cell::new(false),
            sampler: RefCell::default(),
            open: Cell::new(false),
            ticks: Cell::new(0),
            refresh: Timer::default(),
            limits: Limits::new(panel, board.clone()),
            usage: Usage::new(panel, folder.clone()),
            clips: Clips::new(panel, folder.clone(), board.clone()),
            shelf: Shelf::new(panel, folder.clone(), board),
            notes: Notes::new(panel, folder),
        });
        this.connect(panel);
        this
    }

    fn connect(self: &Rc<Self>, panel: &Panel) {
        let media = panel.global::<Media>();
        let send = |command| {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(this) = weak.upgrade()
                    && let Some(service) = &*this.media.borrow()
                {
                    report("control playback", service.send(command));
                }
            }
        };
        media.on_previous(send(Command::Previous));
        media.on_toggle(send(Command::PlayPause));
        media.on_next(send(Command::Next));

        let weak = Rc::downgrade(self);
        panel.global::<ClipsPage>().on_keep(move |index| {
            if let Some(this) = weak.upgrade() {
                this.shelf.add(this.clips.shelf_items(index));
            }
        });

        let controls = panel.global::<Controls>();
        let weak = Rc::downgrade(self);
        controls.on_volume_edited(move |volume| {
            if let Some(this) = weak.upgrade()
                && let Some(audio) = &*this.audio.borrow()
            {
                if audio.level().is_ok_and(|level| level.muted == Some(true)) {
                    report("unmute", audio.set_muted(false));
                }
                report("set the volume", audio.set_volume(volume));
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

    /// Starts what is switched on and drops the rest.
    pub fn apply(self: &Rc<Self>, settings: &Settings) {
        let Some(panel) = self.panel.upgrade() else { return };
        let enabled = settings.modules;
        self.limits.apply(enabled.limits, &settings.limits);
        self.usage.apply(enabled.limits, &settings.limits);
        self.clips.apply(enabled.clipboard, &settings.clipboard);
        self.shelf.apply(enabled.shelf);
        self.notes.apply(enabled.notes);
        let gone = match panel.get_page() {
            PageKind::Home => false,
            PageKind::Limits => !enabled.limits,
            PageKind::Clipboard => !enabled.clipboard,
            PageKind::Shelf => !enabled.shelf,
            PageKind::Notes => !enabled.notes,
        };
        if gone {
            panel.set_page(PageKind::Home);
        }
        panel.global::<Media>().set_enabled(enabled.music);
        if enabled.music != self.media.borrow().is_some() {
            self.media.replace(if enabled.music { self.start_media() } else { None });
            if !enabled.music {
                show_media(&panel, None, None);
            }
        }
        if enabled.controls != self.power.borrow().is_some() {
            if enabled.controls {
                self.start_controls(&panel);
            } else {
                self.stop_controls(&panel);
            }
        }
        self.system.set(enabled.system);
        self.follow_system(&panel);
        self.follow_clock();
    }

    pub fn set_open(self: &Rc<Self>, open: bool) {
        self.open.set(open);
        if let Some(panel) = self.panel.upgrade() {
            self.follow_system(&panel);
        }
        self.follow_clock();
        self.limits.set_open(open);
    }

    /// Fills the page that is in front, or empties all of them while the panel is away.
    pub fn show_page(&self, visible: bool) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.get_page();
        self.usage.set_shown(visible && page == PageKind::Limits);
        self.clips.set_shown(visible && page == PageKind::Clipboard);
        self.shelf.set_shown(visible && page == PageKind::Shelf);
        self.notes.set_shown(visible && page == PageKind::Notes);
    }

    fn start_media(&self) -> Option<MediaService> {
        let panel = self.panel.clone();
        let playback = self.playback.clone();
        let shown = Mutex::new(None);
        let started = MediaService::start(move |state| {
            // Decoding happens here, on the background thread, and only for a new picture.
            let artwork = state.as_ref().and_then(|state| state.artwork.as_ref());
            let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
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
            let picture = shown.as_ref().and_then(|(_, picture)| picture.clone());
            *playback.lock().unwrap_or_else(PoisonError::into_inner) = state.clone();
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(move |panel| {
                let picture = picture.map(Image::from_rgba8_premultiplied);
                show_media(&panel, state.as_ref(), picture);
            });
        });
        report("follow playback", started)
    }

    fn start_controls(&self, panel: &Panel) {
        let controls = panel.global::<Controls>();

        let weak = panel.as_weak();
        let audio = report(
            "control the volume",
            AudioControl::new(move |change| {
                if let Change::Level(level) = change {
                    let _ = weak.upgrade_in_event_loop(move |panel| show_volume(&panel, level));
                }
            }),
        );
        if let Some(level) = audio.as_ref().and_then(|audio| audio.level().ok()) {
            show_volume(panel, level);
        }
        self.audio.replace(audio);

        let weak = panel.as_weak();
        // Many computers have no built-in display, so an error here is not worth a message.
        let brightness = Brightness::new(move |level| {
            let _ = weak.upgrade_in_event_loop(move |panel| {
                let controls = panel.global::<Controls>();
                if !controls.get_brightness_held() {
                    controls.set_brightness(level);
                }
            });
        })
        .ok();
        let level = brightness.as_ref().and_then(|brightness| brightness.level().ok());
        controls.set_brightness_available(level.is_some());
        controls.set_brightness(level.unwrap_or_default());
        self.brightness.replace(brightness);

        let weak = panel.as_weak();
        let power = PowerMonitor::new(move |status| {
            let _ = weak.upgrade_in_event_loop(move |panel| show_battery(&panel, &status));
        });
        self.power.replace(report("follow the battery", power));
        if let Ok(status) = battery::status() {
            show_battery(panel, &status);
        }
    }

    fn stop_controls(&self, panel: &Panel) {
        self.audio.take();
        self.brightness.take();
        self.power.take();
        let controls = panel.global::<Controls>();
        controls.set_volume_available(false);
        controls.set_brightness_available(false);
        panel.global::<Readouts>().set_battery("".into());
    }

    /// Readings exist only while they can be seen.
    fn follow_system(&self, panel: &Panel) {
        let readouts = panel.global::<Readouts>();
        if !self.system.get() {
            self.sampler.take();
            readouts.set_processor("".into());
            readouts.set_memory("".into());
        } else if !self.open.get() {
            self.sampler.take();
            readouts.set_processor(UNKNOWN.into());
        } else if self.sampler.borrow().is_none() {
            self.sampler.replace(Some(Sampler::new()));
            self.sample(panel);
        }
    }

    fn follow_clock(self: &Rc<Self>) {
        let needed = self.open.get() && (self.system.get() || self.media.borrow().is_some());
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

    fn tick(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        if let Some(state) = &*self.playback.lock().unwrap_or_else(PoisonError::into_inner) {
            show_position(&panel, state);
        }
        let ticks = self.ticks.get();
        self.ticks.set(ticks.wrapping_add(1));
        if ticks.is_multiple_of(SAMPLE_EVERY) {
            self.sample(&panel);
        }
    }

    fn sample(&self, panel: &Panel) {
        let mut sampler = self.sampler.borrow_mut();
        let Some(sampler) = sampler.as_mut() else { return };
        let snapshot = sampler.sample();
        let readouts = panel.global::<Readouts>();
        let processor = snapshot.cpu.map(|cpu| percent(cpu.total));
        readouts.set_processor(processor.unwrap_or_else(|| UNKNOWN.into()).into());
        let memory = snapshot
            .memory
            .filter(|memory| memory.total > 0)
            .map(|memory| percent(memory.used as f32 / memory.total as f32));
        readouts.set_memory(memory.unwrap_or_default().into());
    }
}

fn show_media(panel: &Panel, state: Option<&MediaState>, artwork: Option<Image>) {
    let media = panel.global::<Media>();
    media.set_available(state.is_some());
    media.set_artwork(artwork.unwrap_or_default());
    let Some(state) = state else { return };
    // Some players report no title for a moment between two tracks.
    let title = if state.title.is_empty() { &state.source_app } else { &state.title };
    media.set_title(title.into());
    media.set_artist((&state.artist).into());
    media.set_playing(state.playing);
    show_position(panel, state);
}

fn show_position(panel: &Panel, state: &MediaState) {
    let media = panel.global::<Media>();
    let position = state.position_at(Instant::now()).unwrap_or_default();
    match state.duration.filter(|duration| !duration.is_zero()) {
        Some(duration) => {
            media.set_elapsed(clock(position).into());
            media.set_duration(clock(duration).into());
            media.set_progress(position.as_secs_f32() / duration.as_secs_f32());
        }
        None => media.set_duration("".into()),
    }
}

fn show_volume(panel: &Panel, level: Level) {
    let controls = panel.global::<Controls>();
    controls.set_volume_available(level.volume.is_some());
    if !controls.get_volume_held() {
        let muted = level.muted == Some(true);
        controls.set_volume(if muted { 0.0 } else { level.volume.unwrap_or_default() });
    }
}

fn show_battery(panel: &Panel, status: &Status) {
    let charge = status.battery.as_ref().and_then(|battery| battery.charge);
    panel.global::<Readouts>().set_battery(charge.map(percent).unwrap_or_default().into());
}

fn percent(share: f32) -> String {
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

/// One missing capability must not stop the others, so problems go to the log.
pub fn report<T, E: Display>(action: &str, result: Result<T, E>) -> Option<T> {
    result.map_err(|error| eprintln!("cannot {action}: {error}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short_and_padded() {
        assert_eq!(clock(Duration::from_secs(5)), "0:05");
        assert_eq!(clock(Duration::from_secs(234)), "3:54");
        assert_eq!(clock(Duration::from_secs(3758)), "1:02:38");
    }

    #[test]
    fn percent_stays_in_range() {
        assert_eq!(percent(0.824), "82%");
        assert_eq!(percent(1.7), "100%");
        assert_eq!(percent(-0.1), "0%");
    }
}
