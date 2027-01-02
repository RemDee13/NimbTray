//! The sound of single programs and the microphone, on the page about the sound.
//!
//! The system tells which programs play, `nimb_core::mixer` decides what each of them should sound
//! like, and `nimb_controls` does it. Nothing is asked regularly. The lines of the page exist only
//! while it is in front, and so does the subscription for the microphone, unless its level is held.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    mem,
    path::Path,
    rc::{Rc, Weak},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nimb_controls::audio::{
    self, Access, AudioControl, Change as Sounded, DeviceId, Level, OutputDevice, Program,
    ProgramChange, ProgramMixer, ProgramPowers, Wish,
};
use nimb_core::mixer::{
    self, Answer, Change, Decision, Hold, Lost, MOST, Mixer as Choices, Now, Place, Programs,
    Remember, State, USUAL,
};
use nimb_shell::{Permission, SoundSettings};
use nimb_ui::{
    ChangedProgram, Controls, MixAccess, MixPart, MixState, MixTrouble, Mixer as Page,
    MixerOptions, NoticeWords, PageKind, Panel, ProgramLine, QuickPanel, Rest, Settings,
    SettingsPage, SoundOutput,
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, VecModel};

use crate::{
    choices::{edit, number},
    controller::{Controller, later},
    modules::{belongs, is_worn, lock, report, tell},
    notices::{Action, Button, Notice, Notices, Source},
    quick::follow,
};

/// Icons are shown at 24 points, on displays with up to 2 pixels per point.
const ICON_SIDE: u32 = 48;
/// More programs than anybody looks through.
const MANY: usize = 8;
/// As far as the mixers of Linux desktops go. There the system itself makes a program louder.
const SYSTEM_MOST: u32 = 150;
/// A program that turns the microphone on and off all the time is told about once.
const TOLD: Duration = Duration::from_secs(600);

/// The order in the interface.
const REMEMBER: [Remember; 3] = [Remember::Always, Remember::WhileOpen, Remember::Never];

/// What other threads have found out.
#[derive(Default)]
struct News {
    programs: Option<Vec<Program>>,
    access: Option<Access>,
    microphone: bool,
    /// Another microphone is in use now.
    another: bool,
}

#[derive(Clone)]
struct Face {
    name: String,
    icon: Image,
}

type Edit = Box<dyn FnOnce(&mut Choices)>;
/// Stores a choice that was made on the page.
type OnEdit = Box<dyn Fn(Edit)>;

pub struct Mix {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    news: Arc<Mutex<News>>,
    powers: ProgramPowers,
    available: bool,
    /// Not for sample data.
    applied: Cell<bool>,
    enabled: Cell<bool>,
    /// The page is in front.
    shown: Cell<bool>,
    choices: RefCell<Choices>,
    /// The hand still holds a level, so the settings do not know about it yet.
    ahead: Cell<bool>,
    service: RefCell<Option<ProgramMixer>>,
    access: Cell<Access>,
    /// The latest one last. Nothing before the system has answered for the first time.
    programs: RefCell<Option<Vec<Program>>>,
    order: RefCell<Programs>,
    faces: RefCell<HashMap<String, Face>>,
    /// All devices and the one that plays, as they were the last time.
    devices: RefCell<(Vec<SharedString>, SharedString)>,
    /// Those for single programs.
    outputs: RefCell<Vec<SoundOutput>>,
    /// The sound of programs can be changed on the one that plays.
    carried: Cell<bool>,
    /// Their headphones have gone while they played.
    lost: RefCell<Vec<String>>,
    /// They are left alone because of a call.
    calling: RefCell<Vec<String>>,
    /// When the user was told about that.
    told: RefCell<HashMap<String, Instant>>,
    /// Before everything was put back.
    before: RefCell<Vec<Change>>,
    search: RefCell<String>,
    /// The program on the page of a single one.
    opened: RefCell<String>,
    /// The application whose music is shown, and which program that is.
    music: RefCell<Option<String>>,
    player: RefCell<Option<String>>,
    /// What the system was asked for the last time.
    sent: RefCell<Option<Vec<Wish>>>,
    microphone: RefCell<Option<AudioControl>>,
    holds: Cell<bool>,
    hold: RefCell<Hold>,
    began: Instant,
    on_edit: RefCell<Option<OnEdit>>,
    on_tell: RefCell<Option<Action>>,
    notices: RefCell<Weak<Notices>>,
}

impl Mix {
    pub fn new(panel: &Panel, rest: &Rest) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            rest: rest.as_weak(),
            news: Arc::default(),
            powers: audio::program_powers(),
            available: audio::programs_support().is_available(),
            applied: Cell::default(),
            enabled: Cell::default(),
            shown: Cell::default(),
            choices: RefCell::default(),
            ahead: Cell::default(),
            service: RefCell::default(),
            access: Cell::default(),
            programs: RefCell::default(),
            order: RefCell::default(),
            faces: RefCell::default(),
            devices: RefCell::default(),
            outputs: RefCell::default(),
            carried: Cell::new(true),
            lost: RefCell::default(),
            calling: RefCell::default(),
            told: RefCell::default(),
            before: RefCell::default(),
            search: RefCell::default(),
            opened: RefCell::default(),
            music: RefCell::default(),
            player: RefCell::default(),
            sent: RefCell::default(),
            microphone: RefCell::default(),
            holds: Cell::default(),
            hold: RefCell::default(),
            began: Instant::now(),
            on_edit: RefCell::default(),
            on_tell: RefCell::default(),
            notices: RefCell::default(),
        });
        this.connect(panel, rest);
        this
    }

    fn connect(self: &Rc<Self>, panel: &Panel, rest: &Rest) {
        let page = panel.global::<Page>();
        page.set_programs(ModelRc::new(VecModel::<ProgramLine>::default()));
        page.set_knows_calls(self.powers.asks);
        page.set_outputs_elsewhere(self.available && !self.powers.outputs);
        for page in [panel.global::<Page>(), rest.global::<Page>()] {
            page.set_most(number(self.most()));
            page.on_set_percent(self.two(|this, id: SharedString, percent: i32| {
                this.set_percent(&id, percent.try_into().unwrap_or_default());
            }));
            page.on_keep(self.plainly(Self::keep));
            page.on_mute(self.one(|this, id: SharedString| this.press_sign(&id)));
        }
        page.on_outdated(self.plainly(Self::look));
        page.on_pick_output(self.two(|this, id: SharedString, output: SharedString| {
            this.pick_output(&id, &output);
        }));
        page.on_set_in_calls(self.two(|this, id: SharedString, on| {
            this.edit(&id, |change| change.in_calls = on);
            this.keep();
        }));
        page.on_reset(self.one(|this, id: SharedString| {
            this.forget(&id);
            this.keep();
        }));
        page.on_reset_all(self.plainly(Self::reset_all));
        page.on_undo(self.plainly(|this| {
            let before = this.before.take();
            this.choices.borrow_mut().changed = before;
            this.changed();
            this.keep();
        }));
        page.on_search(self.one(|this, text: SharedString| {
            this.search.replace(text.trim().to_lowercase());
            this.show_lines();
        }));
        page.on_open_program(self.one(|this, id: SharedString| this.open(&id)));
        page.on_open_outputs(self.plainly(|_| {
            nimb_shell::open_sound_settings(SoundSettings::Programs);
        }));
        page.on_allow(self.plainly(|_| allow()));
        page.on_set_microphone_level(self.one(|this, percent: i32| {
            this.set_microphone_level(percent.clamp(0, 100) as f32 / 100.0);
        }));
        page.on_pick_microphone(self.one(|this, id: SharedString| {
            if let Some(microphone) = &*this.microphone.borrow() {
                // What has changed comes back as an event.
                report("switch the microphone", microphone.set_output(&DeviceId::new(id)));
            }
        }));
        page.on_hold_microphone(self.one(|this, on| {
            this.store(move |_, choices| choices.hold_microphone = on);
        }));
        page.on_check_microphone(self.plainly(|_| {
            nimb_shell::open_sound_settings(SoundSettings::Microphone);
        }));
    }

    /// On Linux the sound comes from another program, which can start later or not at all. With it
    /// there is always an output, if only one that leads nowhere.
    fn is_without_sound(&self) -> bool {
        cfg!(target_os = "linux") && self.devices.borrow().0.is_empty()
    }

    /// Percent that no slider goes beyond.
    fn most(&self) -> u32 {
        match self.powers {
            ProgramPowers { louder: false, .. } => USUAL,
            ProgramPowers { remembers: true, .. } => SYSTEM_MOST,
            _ => MOST,
        }
    }

    /// A callback without arguments. Sample data stays as it is.
    fn plainly(self: &Rc<Self>, action: impl Fn(&Rc<Self>) + 'static) -> impl Fn() + 'static {
        let action = self.one(move |this, ()| action(this));
        move || action(())
    }

    fn one<A>(self: &Rc<Self>, action: impl Fn(&Rc<Self>, A) + 'static) -> impl Fn(A) + 'static {
        let weak = Rc::downgrade(self);
        move |value| {
            if let Some(this) = weak.upgrade().filter(|this| this.applied.get()) {
                action(&this, value);
            }
        }
    }

    fn two<A, B>(
        self: &Rc<Self>,
        action: impl Fn(&Rc<Self>, A, B) + 'static,
    ) -> impl Fn(A, B) + 'static {
        let action = self.one(move |this, (one, two)| action(this, one, two));
        move |one, two| action((one, two))
    }

    pub fn on_edit(&self, edit: impl Fn(Edit) + 'static) {
        self.on_edit.replace(Some(Box::new(edit)));
    }

    /// What a press on a notice opens.
    pub fn on_tell(&self, open: impl Fn() + 'static) {
        self.on_tell.replace(Some(Rc::new(open)));
    }

    pub fn connect_notices(&self, notices: &Rc<Notices>) {
        self.notices.replace(Rc::downgrade(notices));
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, settings: &Choices) {
        {
            let mut choices = self.choices.borrow_mut();
            let own = mem::take(&mut choices.changed);
            *choices = settings.clone();
            // Where the system remembers it, the file is only there for the start.
            if self.ahead.get() || (self.powers.remembers && self.applied.get()) {
                choices.changed = own;
            }
        }
        self.applied.set(true);
        self.enabled.set(enabled);
        self.follow_outputs();
        let programs = enabled && self.available && settings.programs;
        if programs && self.service.borrow().is_none() {
            self.start();
        } else if !programs && self.service.take().is_some() {
            // Everything sounds as before now.
            self.programs.take();
            self.order.take();
            self.lost.borrow_mut().clear();
            self.calling.borrow_mut().clear();
            self.sent.take();
        }
        self.follow_microphone();
        self.changed();
        self.show_microphone();
    }

    /// The page has come to the front, or it has gone.
    pub fn set_shown(self: &Rc<Self>, shown: bool) {
        if self.shown.replace(shown) == shown {
            return;
        }
        if shown {
            self.ask_again();
        } else {
            self.order.borrow_mut().close();
            self.search.take();
            self.before.take();
            self.opened.take();
            let player = self.player.borrow();
            self.faces.borrow_mut().retain(|id, _| player.as_ref() == Some(id));
            drop(player);
            // The hand was still there when the panel went.
            if self.ahead.get() {
                self.keep();
            }
        }
        self.follow_microphone();
        self.show();
        self.show_microphone();
    }

    /// The user may have allowed it in the meantime.
    pub fn ask_again(&self) {
        if self.access.get() == Access::Refused
            && let Some(service) = &*self.service.borrow()
        {
            service.ask_again();
        }
    }

    /// The application whose music is shown.
    pub fn set_player(&self, player: Option<String>) {
        if *self.music.borrow() != player {
            self.music.replace(player);
            self.find_player();
            self.show_player();
        }
    }

    fn find_player(&self) {
        let music = self.music.borrow();
        let programs = self.programs.borrow();
        let is_it =
            |program: &&Program| music.as_ref().is_some_and(|music| is_player(&program.id, music));
        let program = programs.iter().flatten().rfind(is_it);
        self.player.replace(program.map(|program| program.id.clone()));
    }

    // What the system tells.

    fn start(self: &Rc<Self>) {
        let (news, outdated) = (self.news.clone(), self.outdated());
        let service = ProgramMixer::new(move |change| {
            {
                let mut news = lock(&news);
                match change {
                    ProgramChange::Programs(programs) => news.programs = Some(programs),
                    ProgramChange::Access(access) => news.access = Some(access),
                }
            }
            outdated();
        });
        self.service.replace(report("follow the sound of programs", service));
        self.send();
    }

    /// Asks the interface thread to look again. Runs on any thread.
    fn outdated(&self) -> impl Fn() + Send + Sync + 'static {
        let panel = self.panel.clone();
        move || {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| panel.global::<Page>().invoke_outdated());
        }
    }

    /// Something has changed, here or in the list of devices.
    fn look(self: &Rc<Self>) {
        let news = mem::take(&mut *lock(&self.news));
        if let Some(access) = news.access {
            self.access.set(access);
        }
        self.follow_outputs();
        if let Some(programs) = news.programs
            && self.service.borrow().is_some()
        {
            self.follow_programs(programs);
        }
        if news.another {
            // It has a level of its own.
            self.hold.borrow_mut().keep(self.microphone_level().filter(|_| self.holds.get()));
        } else if news.microphone {
            self.hold_microphone();
        }
        self.changed();
        if news.microphone || news.another {
            self.show_microphone();
        }
        if let Some(panel) = self.panel.upgrade() {
            tell(&panel);
        }
    }

    fn follow_outputs(self: &Rc<Self>) {
        let Some(panel) = self.panel.upgrade() else { return };
        let controls = panel.global::<Controls>();
        let mut now: Vec<_> = controls.get_outputs().iter().collect();
        let devices = (now.iter().map(|one| one.id.clone()).collect(), controls.get_output());
        if *self.devices.borrow() == devices {
            return;
        }
        let device = |id: &str| DeviceId::new(id);
        let plays = &devices.1;
        self.carried.set(plays.is_empty() || audio::carries_programs(&device(plays)));
        self.devices.replace(devices);
        now.retain(|output| self.powers.outputs && audio::carries_programs(&device(&output.id)));
        let before = self.outputs.replace(now.clone());
        panel.global::<Page>().set_outputs(ModelRc::from(&*now));
        let is_here = |outputs: &[SoundOutput], id: &str| outputs.iter().any(|one| one.id == id);
        let changed = self.choices.borrow().changed.clone();
        let place = |id: &str| changed.iter().find(|one| one.id == id)?.output.as_ref();
        self.lost
            .borrow_mut()
            .retain(|id| place(id).is_some_and(|place| !is_here(&now, &place.id)));
        if self.lost.borrow().is_empty() {
            self.withdraw();
        }
        // Elsewhere the system decides by itself where such a program goes.
        if self.powers.remembers {
            return;
        }
        for change in &changed {
            let went = change.output.as_ref().is_some_and(|place| {
                is_worn(&place.name) && is_here(&before, &place.id) && !is_here(&now, &place.id)
            });
            if went && self.plays(&change.id) {
                self.lost.borrow_mut().push(change.id.clone());
                let is_silent = self.choices.borrow().lost == Lost::Silent;
                if is_silent && self.trouble() == MixTrouble::None {
                    self.tell_lost(change);
                }
            }
        }
    }

    fn plays(&self, id: &str) -> bool {
        self.order.borrow().plays(id)
    }

    fn follow_programs(self: &Rc<Self>, now: Vec<Program>) {
        let ids = |plays: bool| {
            let ids = now.iter().filter(move |program| program.plays || !plays);
            ids.map(|program| program.id.as_str()).collect::<Vec<_>>()
        };
        let (open, playing) = (ids(false), ids(true));
        self.order.borrow_mut().follow(&playing);
        if self.powers.remembers {
            self.take_over(&now);
        }
        let forgets = !self.powers.remembers && {
            let before = self.programs.borrow();
            let mut choices = self.choices.borrow_mut();
            // What was chosen for a program that does not even play yet is not over.
            let known: Vec<_> = choices.changed.iter().map(|change| change.id.clone()).collect();
            let stay = |now: &[&str], was: fn(&Program) -> bool| {
                let stays = |id: &&String| match &*before {
                    Some(before) => {
                        now.contains(&id.as_str())
                            || !before.iter().any(|one| one.id == **id && was(one))
                    }
                    None => now.contains(&id.as_str()),
                };
                known.iter().filter(stays).map(String::as_str).collect::<Vec<_>>()
            };
            choices.forget(&stay(&open, |_| true), &stay(&playing, |one| one.plays))
        };
        // Whoever has ended begins anew.
        self.lost.borrow_mut().retain(|id| open.contains(&id.as_str()));
        self.programs.replace(Some(now));
        self.find_player();
        if forgets {
            self.keep();
        }
    }

    /// The user can change the same in the settings of the system, and the system remembers it.
    fn take_over(&self, now: &[Program]) {
        let mut choices = self.choices.borrow_mut();
        for program in now {
            let Some(Level { volume: Some(volume), muted }) = program.level else { continue };
            let known = choices.change(&program.id).cloned();
            let known = known.unwrap_or_else(|| Change::new(&program.id, ""));
            let output = program.output.as_ref().map(|id| {
                let outputs = self.outputs.borrow();
                let output = outputs.iter().find(|output| output.id == id.as_str());
                let name = output.map(|output| output.name.to_string());
                let old = known.output.as_ref().filter(|place| place.id == id.as_str());
                let name = name.or_else(|| old.map(|place| place.name.clone()));
                Place { id: id.as_str().into(), name: name.unwrap_or_default() }
            });
            let wanted = Change {
                percent: (volume * 100.0).round() as u32,
                muted: muted == Some(true),
                output,
                ..known.clone()
            };
            if wanted != known {
                choices.edit(&program.id, &title(&program.app), |change| *change = wanted);
            }
        }
    }

    // What the user does.

    fn edit(self: &Rc<Self>, id: &str, change: impl FnOnce(&mut Change)) {
        let name = self.name(id);
        self.choices.borrow_mut().edit(id, &name, change);
        self.edited();
    }

    /// There is nothing to put back any more, because this was meant as it is.
    fn edited(self: &Rc<Self>) {
        self.ahead.set(true);
        self.before.take();
        self.changed();
    }

    fn set_percent(self: &Rc<Self>, id: &str, percent: u32) {
        let name = self.name(id);
        self.choices.borrow_mut().set_percent(id, &name, percent);
        self.edited();
    }

    /// Turns the sound off or on. One that waits for its headphones plays everywhere then.
    fn press_sign(self: &Rc<Self>, id: &str) {
        if self.lost.borrow().iter().any(|lost| lost == id) {
            self.turn_on(id);
        } else {
            self.edit(id, |change| change.muted = !change.muted);
            self.keep();
        }
    }

    fn turn_on(self: &Rc<Self>, id: &str) {
        self.lost.borrow_mut().retain(|lost| lost != id);
        self.changed();
    }

    fn pick_output(self: &Rc<Self>, id: &str, output: &str) {
        let place = self
            .outputs
            .borrow()
            .iter()
            .find(|known| known.id == output)
            .map(|known| Place { id: known.id.to_string(), name: known.name.to_string() });
        self.lost.borrow_mut().retain(|lost| lost != id);
        self.edit(id, |change| change.output = place);
        self.keep();
    }

    fn forget(self: &Rc<Self>, id: &str) {
        self.lost.borrow_mut().retain(|lost| lost != id);
        self.edit(id, |change| *change = Change::new(&change.id, &change.name));
    }

    fn reset_all(self: &Rc<Self>) {
        let before = self.choices.borrow_mut().reset();
        self.lost.borrow_mut().clear();
        self.before.replace(before);
        self.changed();
        self.keep();
    }

    /// The hand has let go, so the choice is worth storing.
    fn keep(self: &Rc<Self>) {
        self.ahead.set(true);
        self.store(|this, choices| {
            this.ahead.set(false);
            choices.changed.clone_from(&this.choices.borrow().changed);
        });
    }

    /// Later, because the whole application follows the settings, and a row may still handle the
    /// press.
    fn store(self: &Rc<Self>, edit: impl FnOnce(&Self, &mut Choices) + 'static) {
        let weak = Rc::downgrade(self);
        Timer::single_shot(Duration::ZERO, move || {
            let Some(this) = weak.upgrade() else { return };
            let on_edit = this.on_edit.borrow();
            if let Some(on_edit) = &*on_edit {
                let this = this.clone();
                on_edit(Box::new(move |choices| edit(&this, choices)));
            }
        });
    }

    /// Shows the page of one program.
    pub fn open(self: &Rc<Self>, id: &str) {
        self.opened.replace(id.into());
        self.show_opened();
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().set_part(MixPart::Program);
        }
    }

    // What follows from it.

    fn changed(self: &Rc<Self>) {
        self.send();
        self.show();
    }

    fn decide(&self, change: &Change) -> Decision {
        let programs = self.programs.borrow();
        let program = programs.iter().flatten().find(|program| program.id == change.id);
        let outputs = self.outputs.borrow();
        let place = change.output.as_ref();
        self.choices.borrow().decide(
            change,
            Now {
                listens: self.powers.asks && program.is_some_and(|program| program.listens),
                output_here: place
                    .is_some_and(|place| outputs.iter().any(|output| output.id == place.id)),
                output_lost: self.lost.borrow().contains(&change.id),
            },
        )
    }

    /// Tells the system what every program should sound like.
    fn send(self: &Rc<Self>) {
        let service = self.service.borrow();
        let Some(service) = &*service else { return };
        // There the system has the last word, and it has not said anything yet.
        if self.powers.remembers && self.programs.borrow().is_none() {
            return;
        }
        let changed = self.choices.borrow().changed.clone();
        let (mut wishes, mut calling) = (Vec::new(), Vec::new());
        for change in &changed {
            let Decision { sound, state } = self.decide(change);
            if state == State::Call {
                calling.push(change);
            }
            let Some(sound) = sound else { continue };
            // Such a system knows the way back to a device that is away.
            let output = if self.powers.remembers {
                change.output.as_ref().map(|place| place.id.clone())
            } else {
                sound.output
            };
            wishes.push(Wish {
                id: change.id.clone(),
                // The user sees the same number in the mixer of the system.
                gain: if self.powers.remembers {
                    sound.percent as f32 / 100.0
                } else {
                    mixer::gain(sound.percent)
                },
                muted: sound.muted,
                output: output.map(DeviceId::new),
            });
        }
        if self.sent.borrow().as_ref() != Some(&wishes) {
            self.sent.replace(Some(wishes.clone()));
            service.set(wishes);
            // What was told before this is not true any more, and it is told once more.
            if self.powers.remembers {
                lock(&self.news).programs = None;
            }
        }
        // With a trouble nobody was quiet before the call.
        if self.trouble() != MixTrouble::None {
            calling.clear();
        }
        self.tell_calls(&calling);
    }

    /// Whoever was quiet is loud all of a sudden, so the user has to know why.
    fn tell_calls(&self, now: &[&Change]) {
        let ids = now.iter().map(|change| change.id.clone()).collect();
        let before = self.calling.replace(ids);
        for change in now.iter().filter(|change| !before.contains(&change.id)) {
            let mut told = self.told.borrow_mut();
            told.retain(|_, at| at.elapsed() < TOLD);
            if told.insert(change.id.clone(), Instant::now()).is_none() {
                self.notify(&change.id, |words| words.get_in_call(), Vec::new());
            }
        }
    }

    fn tell_lost(self: &Rc<Self>, change: &Change) {
        let Some(panel) = self.panel.upgrade() else { return };
        let (weak, id) = (Rc::downgrade(self), change.id.clone());
        let run = Rc::new(move || {
            if let Some(this) = weak.upgrade() {
                this.turn_on(&id);
            }
        });
        let label = panel.global::<NoticeWords>().get_turn_on().into();
        let button = Button { label, minutes: 0, run };
        self.notify(&change.id, |words| words.get_without_headphones(), vec![button]);
    }

    /// `id` is a program, or nothing for the microphone.
    fn notify(&self, id: &str, text: fn(&NoticeWords) -> SharedString, buttons: Vec<Button>) {
        let (Some(panel), Some(notices)) = (self.panel.upgrade(), self.notices.borrow().upgrade())
        else {
            return;
        };
        let face = (!id.is_empty()).then(|| self.face(id));
        let (title, picture) = face.map(|face| (face.name, face.icon)).unwrap_or_default();
        let picture = Some(picture).filter(|picture| picture.size().width > 0);
        let text = text(&panel.global()).into();
        let action = self.on_tell.borrow().clone();
        let key = id.into();
        notices.show(Notice {
            key,
            title,
            text,
            picture,
            action,
            buttons,
            ..Notice::new(Source::Sound)
        });
    }

    fn withdraw(&self) {
        if let Some(notices) = self.notices.borrow().upgrade() {
            notices.withdraw(Source::Sound);
        }
    }

    // What the windows show.

    fn trouble(&self) -> MixTrouble {
        if self.service.borrow().is_none() {
            MixTrouble::None
        } else if self.powers.asks && self.access.get() == Access::Refused {
            MixTrouble::Refused
        } else if self.carried.get() {
            MixTrouble::None
        } else {
            MixTrouble::Device
        }
    }

    fn show(self: &Rc<Self>) {
        let (Some(panel), Some(rest)) = (self.panel.upgrade(), self.rest.upgrade()) else { return };
        let (trouble, page) = (self.trouble(), panel.global::<Page>());
        {
            let choices = self.choices.borrow();
            let limit = if self.powers.remembers { self.most() } else { choices.limit() };
            for page in [panel.global::<Page>(), rest.global::<Page>()] {
                page.set_limit(number(limit));
                page.set_trouble(trouble);
            }
            page.set_programs_shown(self.service.borrow().is_some() && !self.is_without_sound());
            // It is as usual as long as nothing can be changed.
            let changes = self.service.borrow().is_some() && trouble == MixTrouble::None;
            page.set_changed(changes && choices.is_changed());
            page.set_can_undo(!self.before.borrow().is_empty());
            let shows_microphone = self.enabled.get() && choices.microphone;
            page.set_microphone_shown(shows_microphone && !self.is_without_sound());
            page.set_holds_microphone(choices.hold_microphone);
        }
        self.show_lines();
        self.show_opened();
        self.show_player();
    }

    fn show_lines(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let ids = if self.shown.get() { self.listed() } else { Vec::new() };
        let page = panel.global::<Page>();
        page.set_searches(ids.len() > MANY);
        let search = self.search.borrow().clone();
        let lines = ids.iter().map(|id| self.line(id));
        let lines = lines.filter(|line| line.name.to_lowercase().contains(&search));
        follow(&page.get_programs(), lines.collect());
    }

    fn listed(&self) -> Vec<String> {
        let mut order = self.order.borrow_mut();
        if !self.powers.remembers {
            return order.list(&self.choices.borrow().changed);
        }
        // Such a system changes only what is open.
        let mut ids = order.list(&[]);
        let programs = self.programs.borrow();
        ids.retain(|id| programs.iter().flatten().any(|program| program.id == *id));
        ids
    }

    fn line(&self, id: &str) -> ProgramLine {
        let face = self.face(id);
        let line = ProgramLine {
            id: id.into(),
            name: face.name.into(),
            icon: face.icon,
            percent: number(USUAL),
            plays: self.plays(id),
            ..ProgramLine::default()
        };
        let choices = self.choices.borrow();
        // With a trouble it says how the program sounds, and not how it should.
        let Some(change) = choices.change(id).filter(|_| self.trouble() == MixTrouble::None) else {
            return line;
        };
        let output = change.output.as_ref().map(|place| SoundOutput {
            id: (&place.id).into(),
            name: (&place.name).into(),
            worn: is_worn(&place.name),
        });
        let state = match self.decide(change).state {
            State::Usual => MixState::Usual,
            State::Call => MixState::Call,
            State::Lost => MixState::Lost,
            State::Away => MixState::Away,
        };
        let calls = state == MixState::Call;
        ProgramLine {
            percent: if calls { line.percent } else { number(change.percent) },
            muted: change.muted && !calls,
            state,
            output: output.unwrap_or_default(),
            in_calls: change.in_calls,
            changed: true,
            ..line
        }
    }

    fn show_opened(&self) {
        let opened = self.opened.borrow().clone();
        if let Some(panel) = self.panel.upgrade()
            && !opened.is_empty()
        {
            panel.global::<Page>().set_program(self.line(&opened));
        }
    }

    fn show_player(&self) {
        let (Some(panel), Some(rest)) = (self.panel.upgrade(), self.rest.upgrade()) else { return };
        let player = self.player.borrow().clone();
        let line = player.map(|id| self.line(&id)).unwrap_or_default();
        panel.global::<Page>().set_player(line.clone());
        rest.global::<Page>().set_player(line);
    }

    fn name(&self, id: &str) -> String {
        let programs = self.programs.borrow();
        let program = programs.iter().flatten().find(|program| program.id == id);
        program.map(|program| title(&program.app)).unwrap_or_default()
    }

    /// The name and the picture of a program, also of one that is not open.
    fn face(&self, id: &str) -> Face {
        if let Some(face) = self.faces.borrow().get(id) {
            return face.clone();
        }
        let programs = self.programs.borrow();
        let program = programs.iter().flatten().find(|program| program.id == id);
        let app = program.map(|program| program.app.clone()).or_else(|| nimb_shell::app_path(id));
        drop(programs);
        let known = || self.choices.borrow().change(id).map(|change| change.name.clone());
        let name = app.as_deref().map(title).or_else(known).filter(|name| !name.is_empty());
        let icon = app.and_then(|app| nimb_shell::file_icon(&app, ICON_SIDE));
        let face = Face {
            name: name.unwrap_or_else(|| id.to_owned()),
            icon: icon.map(Image::from_rgba8_premultiplied).unwrap_or_default(),
        };
        self.faces.borrow_mut().insert(id.to_owned(), face.clone());
        face
    }

    // The microphone.

    /// Follows it while somebody looks at it, or while its level is held.
    fn follow_microphone(&self) {
        let (holds, shown) = {
            let choices = self.choices.borrow();
            (choices.hold_microphone, choices.microphone && self.shown.get())
        };
        if !self.enabled.get() || !(holds || shown) {
            self.microphone.take();
            self.hold.take();
            self.holds.set(false);
            return;
        }
        if self.microphone.borrow().is_none() {
            let (news, outdated) = (self.news.clone(), self.outdated());
            let microphone = AudioControl::for_inputs(move |change| {
                {
                    let mut news = lock(&news);
                    news.microphone = true;
                    news.another |= matches!(change, Sounded::Output(_));
                }
                outdated();
            });
            self.microphone.replace(report("follow the microphone", microphone));
        }
        if self.holds.replace(holds) != holds {
            self.hold.borrow_mut().keep(self.microphone_level().filter(|_| holds));
        }
    }

    fn microphone_level(&self) -> Option<f32> {
        self.microphone.borrow().as_ref()?.level().ok()?.volume
    }

    /// The user has turned it off here, and then its level means nothing.
    fn is_microphone_off(&self) -> bool {
        self.panel.upgrade().is_some_and(|panel| panel.global::<Controls>().get_microphone_off())
    }

    fn set_microphone_level(self: &Rc<Self>, level: f32) {
        if self.holds.get() {
            self.hold.borrow_mut().keep(Some(level));
        }
        if let Some(microphone) = &*self.microphone.borrow() {
            report("change the microphone", microphone.set_volume(level));
        }
    }

    /// Looks at the level that it has now. An event can be older than the hand on the slider.
    fn hold_microphone(self: &Rc<Self>) {
        if !self.holds.get() || self.is_microphone_off() {
            return;
        }
        let now = self.began.elapsed().as_secs();
        let level = self.microphone_level();
        let answer = self.hold.borrow_mut().changed(level, now);
        match answer {
            Answer::Nothing => {}
            Answer::PutBack(level) => {
                if let Some(microphone) = &*self.microphone.borrow() {
                    report("hold the microphone", microphone.set_volume(level));
                }
            }
            Answer::GiveUp => {
                self.store(|_, choices| choices.hold_microphone = false);
                self.notify("", |words| words.get_level_changes(), Vec::new());
            }
        }
    }

    pub fn show_microphone(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let microphone = self.microphone.borrow();
        let Some(microphone) = microphone.as_ref().filter(|_| self.shown.get()) else { return };
        let page = panel.global::<Page>();
        let now = report("look at the microphone", microphone.output()).flatten();
        let name = now.map(|now| now.name).unwrap_or_default();
        page.set_microphone_worn(is_worn(&name));
        page.set_microphone(name.into());
        let all = report("list the microphones", microphone.outputs()).unwrap_or_default();
        page.set_microphones(ModelRc::from(&*all.iter().map(sound_output).collect::<Vec<_>>()));
        let level = microphone.level().unwrap_or_default();
        page.set_microphone_levels(level.volume.is_some());
        page.set_microphone_level((level.volume.unwrap_or_default() * 100.0).round() as i32);
        page.set_microphone_off(self.is_microphone_off() || level.muted == Some(true));
    }

    // The settings.

    pub fn access(&self) -> MixAccess {
        match self.access.get() {
            Access::Unknown => MixAccess::Unasked,
            Access::Granted => MixAccess::Given,
            Access::Refused => MixAccess::Refused,
        }
    }

    /// What is different, for the list in the settings.
    pub fn list_changed(&self) -> Vec<ChangedProgram> {
        let choices = self.choices.borrow().clone();
        let lines = choices.changed.iter().map(|change| {
            let face = self.face(&change.id);
            let percent = if change.muted { 0 } else { change.percent };
            let output = change.output.as_ref().map(|place| format!(", {}", place.name));
            ChangedProgram {
                id: (&change.id).into(),
                name: face.name.into(),
                icon: face.icon,
                note: format!("{percent}%{}", output.unwrap_or_default()).into(),
            }
        });
        lines.collect()
    }

    /// From the settings, where nothing stays to be undone.
    pub fn forget_changed(self: &Rc<Self>, id: Option<&str>) {
        match id {
            Some(id) => self.forget(id),
            None => {
                self.choices.borrow_mut().changed.clear();
                self.lost.borrow_mut().clear();
                self.changed();
            }
        }
        self.keep();
    }
}

pub fn allow() {
    nimb_shell::open_permission(Permission::SystemSound);
}

pub fn sound_output(output: &OutputDevice) -> SoundOutput {
    SoundOutput {
        id: output.id.as_str().into(),
        name: output.name.as_str().into(),
        worn: is_worn(&output.name),
    }
}

/// What a program is called, without the ending of its file.
fn title(app: &Path) -> String {
    // macOS has a name even for no path at all.
    let Some(file) = app.file_stem() else { return String::new() };
    nimb_shell::bundle_name(app).unwrap_or_else(|| file.to_string_lossy().into_owned())
}

/// Whether the music comes from this program. Windows names a player in its own way, which contains
/// the name of the file in most cases.
fn is_player(program: &str, player: &str) -> bool {
    let (program, player) = (program.to_lowercase(), player.to_lowercase());
    let file = program.rsplit(['\\', '/']).next().unwrap_or(&program);
    let file = file.strip_suffix(".exe").filter(|name| !name.is_empty());
    belongs(&player, Some(&program)) || file.is_some_and(|name| player.contains(name))
}

/// What needs more than the sound.
pub fn connect(controller: &Rc<Controller>, panel: &Panel) {
    let (mix, page) = (&controller.modules().mix, panel.global::<Page>());
    let weak = Rc::downgrade(controller);
    mix.on_edit({
        let weak = weak.clone();
        move |edit| {
            if let Some(controller) = weak.upgrade() {
                controller.edit_settings(|settings| edit(&mut settings.mixer));
            }
        }
    });
    mix.on_tell({
        let weak = weak.clone();
        move || later(&weak, |controller| controller.open_page(PageKind::Sound))
    });
    page.on_open_settings({
        let weak = weak.clone();
        move || later(&weak, |controller| controller.open_settings(Some(SettingsPage::Sound)))
    });
    page.on_mute_microphone({
        let weak = weak.clone();
        move || {
            later(&weak, |controller| {
                if !controller.is_sample() {
                    controller.switch_microphone();
                }
            });
        }
    });
    panel.global::<QuickPanel>().on_choose_microphone(move || {
        later(&weak, |controller| {
            controller.open_page(PageKind::Sound);
            controller.panel().global::<Page>().set_part(MixPart::Microphone);
        });
    });
}

pub fn connect_options(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<MixerOptions>();
    page.set_available(audio::programs_support().is_available());
    page.set_plays_itself(!audio::program_powers().remembers);
    let weak = Rc::downgrade(controller);
    let switch = |field: fn(&mut Choices) -> &mut bool| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| *field(&mut settings.mixer) = on)
    };
    page.on_set_programs(switch(|mixer| &mut mixer.programs));
    page.on_set_in_calls(switch(|mixer| &mut mixer.in_calls));
    page.on_set_microphone(switch(|mixer| &mut mixer.microphone));
    page.on_set_holds_microphone(switch(|mixer| &mut mixer.hold_microphone));
    page.on_pick_limit({
        let weak = weak.clone();
        move |percent| {
            if let Ok(percent) = percent.try_into() {
                edit(&weak, |settings| settings.mixer.limit = percent);
            }
        }
    });
    page.on_pick_remember({
        let weak = weak.clone();
        move |index| {
            let chosen = usize::try_from(index).ok().and_then(|index| REMEMBER.get(index));
            if let Some(remember) = chosen {
                edit(&weak, |settings| settings.mixer.remember = *remember);
            }
        }
    });
    page.on_set_everywhere_without({
        let weak = weak.clone();
        move |on| {
            let lost = if on { Lost::Everywhere } else { Lost::Silent };
            edit(&weak, |settings| settings.mixer.lost = lost);
        }
    });
    page.on_allow(allow);
    // Later, because the row that goes is still handling the press.
    page.on_forget({
        let weak = weak.clone();
        move |id| later(&weak, move |this| this.modules().mix.forget_changed(Some(&id)))
    });
    page.on_forget_all(move || later(&weak, |this| this.modules().mix.forget_changed(None)));
}

pub fn show_options(window: &Settings, settings: &Choices) {
    let page = window.global::<MixerOptions>();
    page.set_programs(settings.programs);
    page.set_limit(number(settings.limit()));
    let remember = REMEMBER.iter().position(|remember| *remember == settings.remember);
    page.set_remember(remember.and_then(|index| index.try_into().ok()).unwrap_or_default());
    page.set_in_calls(settings.in_calls);
    page.set_everywhere_without(settings.lost == Lost::Everywhere);
    page.set_microphone(settings.microphone);
    page.set_holds_microphone(settings.hold_microphone);
}

pub fn show_options_state(controller: &Controller, window: &Settings) {
    let (mix, page) = (&controller.modules().mix, window.global::<MixerOptions>());
    page.set_access(mix.access());
    let changed = mix.list_changed();
    if !page.get_changed().iter().eq(changed.iter().cloned()) {
        page.set_changed(ModelRc::from(&*changed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_music_belongs_to_a_program() {
        assert!(is_player("com.spotify.client", "com.spotify.client"));
        assert!(is_player("com.google.Chrome", "com.google.Chrome.helper"));
        assert!(!is_player("com.google.Chrome", "com.google.Chromecast"));
        assert!(is_player("C:\\Program Files\\Player\\Player.exe", "Player.exe"));
        assert!(is_player("C:\\Apps\\Spotify.exe", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(!is_player("C:\\Apps\\Browser.exe", "Spotify.exe"));
        assert!(!is_player(".exe", "Spotify.exe"));
    }

    #[test]
    fn a_program_is_called_like_its_file() {
        assert_eq!(title(Path::new("/nowhere/Player.app")), "Player");
        assert_eq!(title(Path::new("")), "");
    }
}
