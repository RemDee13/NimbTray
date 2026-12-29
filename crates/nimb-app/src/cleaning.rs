//! The cleaning mode: the shield, the card in front of it, and the clock of one cleaning.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant, SystemTime},
};

use nimb_controls::awake::{KeepAwake, Scope};
use nimb_core::{
    cleaning::{Cleaning, Press, Session, Stage},
    settings::Settings as Stored,
    wheel::centred,
};
use nimb_shell::Shield;
use nimb_ui::{Cleaning as Window, CleaningOptions, Settings, SettingsPage};
use slint::{ComponentHandle, PlatformError, Timer, TimerMode};

use crate::{
    choices::{edit, number},
    controller::{Controller, later},
    modules::report,
};

/// How black the desktop is behind the card, at first and after a press.
const HINT: f64 = 0.55;
const AWAKE: f64 = 0.35;

const DARKENS: Duration = Duration::from_millis(600);
/// Whoever presses something wants to see at once.
const WAKES: Duration = Duration::from_millis(120);
const ENDS: Duration = Duration::from_millis(200);

/// How often to look whether the shield still holds. Only while there is one.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The clock on the wall goes on while the computer sleeps, and the other one does not.
const SLEPT: Duration = Duration::from_secs(5);
/// The last press of the space bar is let go within this time, or the key is stuck.
const LET_GO: Duration = Duration::from_millis(1500);
const LET_GO_LOOK: Duration = Duration::from_millis(40);

#[derive(Default)]
pub struct Cleaner {
    running: RefCell<Option<Rc<Running>>>,
}

struct Running {
    // Before the shield, so that it goes first.
    window: Window,
    shield: Shield,
    session: RefCell<Session>,
    shown: Cell<Option<Stage>>,
    dark: bool,
    began: Instant,
    began_at: SystemTime,
    next: Timer,
    watch: Timer,
    /// Otherwise the display goes off after a while, and that ends the mode.
    _awake: Option<KeepAwake>,
}

impl Running {
    fn slept(&self) -> bool {
        let wall = self.began_at.elapsed().unwrap_or_default();
        wall > self.began.elapsed() + SLEPT
    }

    /// In the middle of the display with the pointer.
    fn place(&self, controller: &Controller) {
        let Some((screen, ..)) = nimb_shell::pointer(controller.rest().window()) else { return };
        let size = (self.window.get_wide().into(), self.window.get_high().into());
        let display = (screen.width, screen.height);
        let middle = (screen.width / 2.0, screen.height / 2.0);
        let place = centred(middle, size, display, screen.top_inset);
        nimb_shell::place_on(self.window.window(), &screen, place);
    }
}

impl Cleaner {
    pub fn start(&self, controller: &Rc<Controller>) {
        if !nimb_shell::SHIELDS || self.running.borrow().is_some() {
            return;
        }
        controller.dismiss();
        let began = nimb_shell::keys_allowed()
            && report("begin the cleaning mode", self.begin(controller)).unwrap_or_default();
        if !began {
            controller.open_settings(Some(SettingsPage::Permissions));
        }
    }

    /// Returns whether the system lets us take the keys.
    fn begin(&self, controller: &Rc<Controller>) -> Result<bool, PlatformError> {
        let on_press = {
            let weak = Rc::downgrade(controller);
            move |press| {
                if let Some(controller) = weak.upgrade() {
                    controller.cleaner().press(&controller, press);
                }
            }
        };
        let rules = controller.settings().cleaning;
        let window = Window::new()?;
        controller.dress(&window.global());
        window.on_pressed({
            let on_press = on_press.clone();
            move |space, held| {
                on_press(match (space, held) {
                    (_, true) => Press::Held,
                    (true, _) => Press::Space,
                    (false, _) => Press::Other,
                });
            }
        });
        let Some(shield) = Shield::new(on_press) else { return Ok(false) };
        let running = Rc::new(Running {
            window,
            shield,
            session: RefCell::new(Session::new(rules)),
            shown: Cell::default(),
            dark: rules.dark,
            began: Instant::now(),
            began_at: SystemTime::now(),
            next: Timer::default(),
            watch: Timer::default(),
            _awake: report("keep the display on", KeepAwake::new(Scope::Display)),
        });
        running.place(controller);
        nimb_ui::settle(running.window.window());
        nimb_shell::prepare_banner(running.window.window());
        nimb_shell::set_above_shield(running.window.window());
        running.window.show()?;
        nimb_shell::once_there(&running.window, |window| {
            nimb_shell::set_above_shield(window.window());
            nimb_shell::take_keyboard(window.window());
            window.invoke_take_keys();
        });
        let weak = Rc::downgrade(controller);
        running.watch.start(TimerMode::Repeated, LOOK_EVERY, move || {
            if let Some(controller) = weak.upgrade() {
                controller.cleaner().check(&controller);
            }
        });
        self.running.replace(Some(running.clone()));
        controller.notices().hold(true);
        controller.modules().countdown.hold(true);
        self.follow(controller, &running);
        Ok(true)
    }

    pub fn is_running(&self) -> bool {
        self.running.borrow().is_some()
    }

    fn running(&self) -> Option<Rc<Running>> {
        self.running.borrow().clone()
    }

    fn press(&self, controller: &Rc<Controller>, press: Press) {
        if let Some(running) = self.running() {
            running.session.borrow_mut().press(press, running.began.elapsed());
            self.follow(controller, &running);
        }
    }

    fn look(&self, controller: &Rc<Controller>) {
        if let Some(running) = self.running() {
            running.session.borrow_mut().look(running.began.elapsed());
            self.follow(controller, &running);
        }
    }

    /// Shows what the session has come to, and waits for what follows.
    fn follow(&self, controller: &Rc<Controller>, running: &Rc<Running>) {
        let session = running.session.borrow().clone();
        let stage = session.stage();
        running.window.set_spaces(session.spaces().into());
        if running.shown.replace(Some(stage)) != Some(stage) {
            let (black, takes) = match stage {
                Stage::Hint => (HINT, ENDS),
                Stage::Dark => (1.0, DARKENS),
                Stage::Awake if running.dark => (AWAKE, WAKES),
                Stage::Awake => (0.0, Duration::ZERO),
                Stage::Over => (0.0, ENDS),
            };
            running.window.set_lit(matches!(stage, Stage::Hint | Stage::Awake));
            running.shield.darken(black, controller.takes(takes));
            if stage == Stage::Over {
                let since = Instant::now();
                end_after(controller, running, controller.takes(ENDS), since);
            }
        }
        let Some(next) = session.next() else { return running.next.stop() };
        let weak = Rc::downgrade(controller);
        let wait = next.saturating_sub(running.began.elapsed());
        running.next.start(TimerMode::SingleShot, wait, move || {
            if let Some(controller) = weak.upgrade() {
                controller.cleaner().look(&controller);
            }
        });
    }

    /// The screen was locked, the lid was closed, or the permission is gone.
    fn check(&self, controller: &Rc<Controller>) {
        if self.running().is_some_and(|running| running.slept() || !running.shield.holds()) {
            // Not here, because this timer goes with the rest.
            later(&Rc::downgrade(controller), |controller| controller.cleaner().end(controller));
        }
    }

    pub fn displays_changed(&self, controller: &Controller) {
        if let Some(running) = self.running() {
            running.shield.cover_displays();
            running.place(controller);
            nimb_shell::set_above_shield(running.window.window());
        }
    }

    /// Gives everything back at once. What has waited comes now.
    pub fn end(&self, controller: &Controller) {
        let Some(running) = self.running.take() else { return };
        report("hide the card", running.window.hide());
        drop(running);
        controller.notices().hold(false);
        controller.modules().countdown.hold(false);
    }
}

/// Waits until nothing is held down, because a program would take the rest of a long press for
/// presses of its own.
fn end_after(controller: &Rc<Controller>, running: &Rc<Running>, wait: Duration, since: Instant) {
    let (controller, running): (Weak<Controller>, Weak<Running>) =
        (Rc::downgrade(controller), Rc::downgrade(running));
    Timer::single_shot(wait, move || {
        let (Some(controller), Some(running)) = (controller.upgrade(), running.upgrade()) else {
            return;
        };
        if running.shield.is_touched() && since.elapsed() < LET_GO {
            return end_after(&controller, &running, LET_GO_LOOK, since);
        }
        drop(running);
        controller.cleaner().end(&controller);
    });
}

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<CleaningOptions>();
    page.set_available(nimb_shell::SHIELDS);
    let weak = Rc::downgrade(controller);
    page.on_start({
        let weak = weak.clone();
        // Later, because the button still has the pointer.
        move || later(&weak, |controller| controller.cleaner().start(controller))
    });
    let change = |change: fn(&mut Cleaning, i32)| {
        let weak = weak.clone();
        move |value| edit(&weak, |settings| change(&mut settings.cleaning, value))
    };
    page.on_set_dark({
        let weak = weak.clone();
        move |dark| edit(&weak, |settings| settings.cleaning.dark = dark)
    });
    page.on_pick_dark_again(change(|cleaning, seconds| {
        cleaning.dark_again = u32::try_from(seconds).unwrap_or_default().max(1);
    }));
    page.on_pick_end_after(change(|cleaning, minutes| {
        cleaning.end_after = u32::try_from(minutes).unwrap_or_default();
    }));
}

pub fn show(window: &Settings, settings: &Stored) {
    let (page, cleaning) = (window.global::<CleaningOptions>(), settings.cleaning);
    page.set_dark(cleaning.dark);
    page.set_dark_again(number(cleaning.dark_again));
    page.set_end_after(number(cleaning.end_after));
}
