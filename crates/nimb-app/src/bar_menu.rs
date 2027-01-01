//! The menu under the icon in the menu bar of macOS. It exists only while it is open.
//!
//! What the modules know is in the globals of the panel. The menu gets a copy whenever something
//! there changes, and hands every press back to the panel.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use nimb_core::layout::Rect;
use nimb_shell::{Backdrop, Event, Screen};
use nimb_ui::{
    Awake, BarMenu, Clips, Controls, Countdown, Limits, Options, Panel, Pauses, Shelf, Updates,
    WheelOptions,
};
use slint::{ComponentHandle, Model, ModelRc, PlatformError, Timer, TimerMode};

use crate::{
    bar_options,
    choices::{self, allow_clipboard},
    controller::{Controller, later},
    limits,
    modules::{COPIED_DELAY, MenuView, report},
    presenting_options,
};

/// Matches the width in the tests of the interface.
const WIDTH: f64 = 340.0;
/// To the bar, and at least to the sides of the display.
const GAP: f64 = 6.0;
/// Slightly longer than the closing animation in menu.slint.
const HIDE_DELAY: Duration = Duration::from_millis(140);
/// A press on the icon closes what is open, and is reported as a press when the button comes up.
pub const SAME_PRESS: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Menu {
    window: RefCell<Option<BarMenu>>,
    /// The display and the icon on it.
    place: Cell<Option<(Screen, Rect)>>,
    /// When a press outside has closed it.
    closed: Cell<Option<Instant>>,
    hide: Timer,
    copied: Timer,
}

impl Menu {
    pub fn is_open(&self) -> bool {
        self.window.borrow().is_some()
    }

    /// The icon was pressed. It is at `icon` on this display.
    pub fn press(&self, controller: &Rc<Controller>, icon: Option<(Screen, Rect)>) {
        let same = self.closed.take().is_some_and(|closed| closed.elapsed() < SAME_PRESS);
        if self.is_open() {
            self.close(controller);
        } else if let Some(icon) = icon.filter(|_| !same) {
            self.place.set(Some(icon));
            report("open the menu", self.open(controller));
        }
    }

    fn open(&self, controller: &Rc<Controller>) -> Result<(), PlatformError> {
        let menu = BarMenu::new()?;
        choices::connect(controller, &menu);
        presenting_options::connect(controller, &menu.global());
        connect(controller, &menu);
        controller.follow_menu(MenuView::List);
        fill(controller, &menu);
        copy(controller.panel(), &menu);
        self.put(controller, &menu);
        // Reading the closed size first gives the animation its starting point.
        menu.get_shape_height();
        // Over an application in full screen as well, because there it was asked for by hand.
        nimb_shell::set_over_full_screen(menu.window(), true);
        menu.show()?;
        if !controller.shows_samples() {
            nimb_shell::once_there(&menu, |menu| {
                nimb_shell::watch_presses(menu.window(), true);
                // For Escape and Tab.
                nimb_shell::take_keyboard(menu.window());
            });
        }
        menu.set_open(true);
        nimb_core::log_event!("the menu opens");
        self.window.replace(Some(menu));
        Ok(())
    }

    /// Puts it under the icon, as high as its content and no higher than the display.
    fn put(&self, controller: &Controller, menu: &BarMenu) {
        let Some((screen, icon)) = self.place.get() else { return };
        let y = icon.y + icon.height + GAP;
        let place = |height: f64| {
            let width = WIDTH.max(menu.get_content_min_width().into());
            let middle = icon.x + icon.width / 2.0;
            let x = (middle - width / 2.0).clamp(GAP, (screen.width - width - GAP).max(GAP));
            let height = height.clamp(1.0, (screen.height - y - GAP).max(1.0));
            // Beside the screen, where it is in nobody's way. One point of it has to be visible.
            let x = if controller.shows_samples() { screen.width - 1.0 } else { x };
            nimb_shell::place_on(menu.window(), &screen, Rect { x, y, width, height });
        };
        // The width decides the height.
        place(menu.window().size().to_logical(menu.window().scale_factor()).height.into());
        nimb_ui::settle(menu.window());
        place(menu.get_content_height().into());
    }

    /// Shows the current choices.
    pub fn refresh(&self, controller: &Controller) {
        if let Some(menu) = &*self.window.borrow() {
            fill(controller, menu);
        }
    }

    /// Shows what the modules know now.
    pub fn follow(&self, controller: &Controller) {
        if let Some(menu) = &*self.window.borrow() {
            copy(controller.panel(), menu);
            choices::show_state(controller, menu);
        }
    }

    pub fn close(&self, controller: &Rc<Controller>) {
        let Some(menu) = &*self.window.borrow() else { return };
        nimb_core::log_event!("the menu closes");
        nimb_shell::watch_presses(menu.window(), false);
        // Takes over what was typed.
        menu.invoke_finish_typing();
        menu.set_open(false);
        let weak = Rc::downgrade(controller);
        self.hide.start(TimerMode::SingleShot, controller.takes(HIDE_DELAY), move || {
            if let Some(controller) = weak.upgrade() {
                controller.menu().hide();
                controller.follow_menu(MenuView::Closed);
            }
        });
    }

    pub fn hide(&self) {
        // Hiding a window that is already hidden is harmless.
        let _ = self.window.take().map(|menu| menu.hide());
    }
}

fn fill(controller: &Controller, menu: &BarMenu) {
    let settings = controller.settings();
    controller.dress(&menu.global());
    let rows = bar_options::menu_rows(&settings);
    // A new list would take the keyboard away from the row that has it.
    if !menu.get_rows().iter().eq(rows.iter().copied()) {
        menu.set_rows(ModelRc::from(&*rows));
    }
    choices::show(controller, menu, &settings);
    choices::show_state(controller, menu);
    presenting_options::show(controller, &menu.global(), &settings.presenting);
    choices::show_shortcuts(menu, &settings, |action| controller.is_taken(action));
    controller.updates().show(&menu.global());
}

macro_rules! copy {
    ($from:ident, $to:ident: $($get:ident $set:ident),+ $(,)?) => {
        $($to.$set($from.$get());)+
    };
}

/// Properties that stay the same cost nothing, because nothing is drawn again for them.
fn copy(panel: &Panel, menu: &BarMenu) {
    let (from, to) = (panel.global::<Awake>(), menu.global::<Awake>());
    copy!(from, to:
        get_enabled set_enabled,
        get_choice set_choice,
        get_left set_left,
        get_length set_length,
        get_until set_until,
        get_lid set_lid,
        get_lid_blocked set_lid_blocked,
        get_low set_low,
    );
    let (from, to) = (panel.global::<Countdown>(), menu.global::<Countdown>());
    copy!(from, to:
        get_enabled set_enabled,
        get_mode set_mode,
        get_phase set_phase,
        get_part set_part,
        get_session set_session,
        get_sessions set_sessions,
        get_short_break set_short_break,
        get_long_break set_long_break,
        get_sound set_sound,
        get_seconds set_seconds,
        get_share set_share,
        get_length set_length,
        get_longest set_longest,
    );
    let (from, to) = (panel.global::<Clips>(), menu.global::<Clips>());
    copy!(from, to:
        get_enabled set_enabled,
        get_items set_items,
        get_copied set_copied,
        get_access_needed set_access_needed,
    );
    let (from, to) = (panel.global::<Pauses>(), menu.global::<Pauses>());
    copy!(from, to:
        get_notices set_notices,
        get_clipboard set_clipboard,
    );
    // Its page of the clipboard can put an entry there.
    menu.global::<Shelf>().set_enabled(panel.global::<Shelf>().get_enabled());
    copy_limits(panel, menu);
    copy_controls(panel, menu);
}

fn copy_limits(panel: &Panel, menu: &BarMenu) {
    let (from, to) = (panel.global::<Limits>(), menu.global::<Limits>());
    copy!(from, to:
        get_enabled set_enabled,
        get_show_used set_show_used,
        get_gauge set_gauge,
        get_cards set_cards,
        get_briefs set_briefs,
        get_copied set_copied,
    );
    let (cards, briefs): (Vec<_>, Vec<_>) =
        (from.get_cards().iter().collect(), from.get_briefs().iter().collect());
    menu.set_limits(limits::line(&cards, &briefs, from.get_almost_used(), |used| {
        from.invoke_percent(used)
    }));
}

fn copy_controls(panel: &Panel, menu: &BarMenu) {
    let (from, to) = (panel.global::<Controls>(), menu.global::<Controls>());
    copy!(from, to:
        get_volume_available set_volume_available,
        get_brightness_available set_brightness_available,
        get_outputs set_outputs,
        get_output set_output,
        get_mutes set_mutes,
        get_muted set_muted,
        get_headphones set_headphones,
    );
    // Not under the hand that moves it.
    if !to.get_volume_held() {
        to.set_volume(from.get_volume());
    }
    if !to.get_brightness_held() {
        to.set_brightness(from.get_brightness());
    }
    let output = from.get_outputs().iter().find(|output| output.id == from.get_output());
    menu.set_output(output.map(|output| output.name).unwrap_or_default());
}

fn connect(controller: &Rc<Controller>, menu: &BarMenu) {
    let weak = Rc::downgrade(controller);
    let on = |action: fn(&Rc<Controller>)| {
        let weak = weak.clone();
        move || later(&weak, action)
    };
    // Something else comes to the front.
    let leave = |action: fn(&Rc<Controller>)| {
        let weak = weak.clone();
        move || {
            later(&weak, move |controller| {
                controller.menu().close(controller);
                action(controller);
            });
        }
    };
    menu.on_shape_changed({
        let (weak, menu) = (weak.clone(), menu.as_weak());
        move || {
            if let (Some(controller), Some(menu)) = (weak.upgrade(), menu.upgrade()) {
                fit_backdrop(&controller, &menu);
            }
        }
    });
    // Later, because this can arrive in the middle of drawing.
    menu.on_resized(on(|controller| {
        if let Some(menu) = &*controller.menu().window.borrow() {
            controller.menu().put(controller, menu);
        }
    }));
    menu.on_page_changed({
        let (weak, menu) = (weak.clone(), menu.as_weak());
        move || {
            if let (Some(controller), Some(menu)) = (weak.upgrade(), menu.upgrade()) {
                let view = if menu.get_listing() {
                    MenuView::List
                } else {
                    MenuView::Page(menu.get_page())
                };
                menu.global::<Clips>().set_query("".into());
                controller.panel().global::<Clips>().set_query("".into());
                controller.follow_menu(view);
            }
        }
    });
    menu.on_dismissed(leave(|_| {}));
    menu.on_open_settings(leave(|controller| controller.open_settings(None)));
    menu.on_open_page_settings({
        let weak = weak.clone();
        move |page| {
            later(&weak, move |controller| {
                controller.menu().close(controller);
                controller.open_settings(Some(page));
            });
        }
    });
    menu.on_quit(|| {
        // Fails only when no event loop is running, and then there is nothing to stop.
        let _ = slint::quit_event_loop();
    });
    menu.on_sign_in({
        let (weak, menu) = (weak.clone(), menu.as_weak());
        move |card| {
            if let (Some(controller), Some(menu)) = (weak.upgrade(), menu.upgrade()) {
                controller.panel().global::<Limits>().invoke_copy_command(card);
                menu.set_command_copied(true);
            }
        }
    });
    let options = menu.global::<Options>();
    options.on_allow_keys(leave(|controller| controller.allow_keys()));
    options.on_allow_clipboard(leave(|_| allow_clipboard()));
    menu.global::<Clips>().on_allow(leave(|_| allow_clipboard()));
    menu.global::<WheelOptions>().on_allow(leave(|controller| controller.allow_keys()));
    menu.global::<Updates>().on_open_page(leave(|_| {
        nimb_shell::open_link(nimb_update::RELEASES);
    }));
    hand_over(controller, menu);
    nimb_shell::on_event(menu.window(), move |event| {
        if event == Event::PressedOutside {
            // Later, because closing ends the watch that is reporting this.
            later(&weak, |controller| {
                // Another press closes it too, and then the icon has to open it at once.
                let on_icon = nimb_shell::pointer_in_bar();
                controller.menu().closed.set(on_icon.then(Instant::now));
                controller.menu().close(controller);
            });
        }
    });
}

/// The panel knows what to do with these.
fn hand_over(controller: &Rc<Controller>, menu: &BarMenu) {
    let weak = Rc::downgrade(controller);
    macro_rules! hand {
        ($global:ident: $($on:ident $invoke:ident($($value:ident),*)),+ $(,)?) => {
            let global = menu.global::<$global>();
            $(global.$on({
                let panel = controller.panel().as_weak();
                move |$($value),*| {
                    panel.upgrade().map(|panel| panel.global::<$global>().$invoke($($value),*))
                        .unwrap_or_default()
                }
            });)+
        };
    }
    hand!(Awake: on_stop invoke_stop());
    hand!(Pauses:
        on_pick invoke_pick(kind, index),
        on_pick_length invoke_pick_length(kind, minutes),
        on_pick_until invoke_pick_until(kind, time),
        on_stop invoke_stop(kind),
    );
    hand!(Countdown:
        on_pick_mode invoke_pick_mode(mode),
        on_pick_length invoke_pick_length(minutes),
        on_set_sound invoke_set_sound(sound),
        on_add_minute invoke_add_minute(),
        on_stop invoke_stop(),
    );
    hand!(Limits:
        on_refresh invoke_refresh(),
        on_pick_used invoke_pick_used(used),
        on_copy_command invoke_copy_command(card),
    );
    hand!(Controls:
        on_pick_output invoke_pick_output(id),
        on_mute invoke_mute(muted),
        on_volume_edited invoke_volume_edited(volume),
        on_brightness_edited invoke_brightness_edited(level),
    );
    hand!(Clips:
        on_pin invoke_pin(index, pinned),
        on_remove invoke_remove(index),
        on_keep invoke_keep(index),
    );
    // Whoever starts something wants its function too.
    let awake = menu.global::<Awake>();
    awake.on_pick_length({
        let weak = weak.clone();
        move |minutes| {
            if let Some(controller) = weak.upgrade() {
                controller.panel().global::<Awake>().invoke_pick_length(minutes);
            }
        }
    });
    awake.on_pick_until({
        let weak = weak.clone();
        move |time| {
            weak.upgrade().is_some_and(|controller| {
                controller.panel().global::<Awake>().invoke_pick_until(time)
            })
        }
    });
    menu.global::<Countdown>().on_toggle({
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.switch_on(|modules| modules.timer = true);
                controller.panel().global::<Countdown>().invoke_toggle();
            }
        }
    });
    let clips = menu.global::<Clips>();
    clips.on_search({
        let panel = controller.panel().as_weak();
        move |text| {
            if let Some(panel) = panel.upgrade() {
                let clips = panel.global::<Clips>();
                clips.set_query(text.clone());
                clips.invoke_search(text);
            }
        }
    });
    clips.on_copy(move |index| {
        let Some(controller) = weak.upgrade() else { return };
        if !controller.modules().clips.copy(index) {
            return;
        }
        // The user is about to paste, and needs the keyboard in the other window.
        let (weak, pastes) = (weak.clone(), controller.pastes());
        controller.menu().copied.start(TimerMode::SingleShot, COPIED_DELAY, move || {
            if let Some(controller) = weak.upgrade() {
                controller.menu().close(&controller);
                if pastes {
                    controller.paste_after(controller.takes(HIDE_DELAY));
                }
            }
        });
    });
}

/// Keeps the system glass the same size as the visible part.
fn fit_backdrop(controller: &Controller, menu: &BarMenu) {
    let theme = controller.theme();
    let size = menu.window().size().to_logical(menu.window().scale_factor());
    let backdrop = theme.is_glass().then(|| Backdrop {
        width: size.width.into(),
        height: menu.get_shape_height().into(),
        radius: menu.get_radius().into(),
        dark: theme.is_dark(),
    });
    nimb_shell::set_backdrop(menu.window(), backdrop);
}
