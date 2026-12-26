//! The menu under the icon in the menu bar of macOS. It exists only while it is open.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use nimb_core::{layout::Rect, notice::Size};
use nimb_shell::{Backdrop, Event, Screen};
use nimb_ui::BarMenu;
use slint::{ComponentHandle, PlatformError, Timer, TimerMode};

use crate::{
    controller::{Controller, dress, later},
    modules::report,
};

const WIDTH: f64 = 292.0;
/// To the bar, and at least to the sides of the display.
const GAP: f64 = 6.0;
/// Slightly longer than the closing animation in menu.slint.
const HIDE_DELAY: Duration = Duration::from_millis(140);
/// A press on the icon closes the menu, and is reported as a press when the button comes up.
const SAME_PRESS: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Menu {
    window: RefCell<Option<BarMenu>>,
    /// When a press outside has closed it.
    closed: Cell<Option<Instant>>,
    /// The size of notifications before they were switched off here.
    notices: Cell<Size>,
    hide: Timer,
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
        } else if let Some((screen, icon)) = icon.filter(|_| !same) {
            report("open the menu", self.open(controller, &screen, icon));
        }
    }

    fn open(
        &self,
        controller: &Rc<Controller>,
        screen: &Screen,
        icon: Rect,
    ) -> Result<(), PlatformError> {
        let menu = BarMenu::new()?;
        connect(controller, &menu);
        self.fill(controller, &menu);
        let width = WIDTH.max(menu.get_content_min_width().into());
        let middle = icon.x + icon.width / 2.0;
        let sample = controller.shows_samples();
        let x = (middle - width / 2.0).clamp(GAP, (screen.width - width - GAP).max(GAP));
        let place = |height| Rect {
            // Beside the screen, where it is in nobody's way. One point of it has to be visible.
            x: if sample { screen.width - 1.0 } else { x },
            y: icon.y + icon.height + GAP,
            width,
            height,
        };
        // The width decides the height.
        nimb_shell::place_on(menu.window(), screen, place(1.0));
        nimb_ui::settle(menu.window());
        nimb_shell::place_on(menu.window(), screen, place(menu.get_content_height().into()));
        // Reading the closed size first gives the animation its starting point.
        menu.get_shape_height();
        menu.show()?;
        if !sample {
            nimb_shell::watch_presses(menu.window(), true);
            // For Escape and Tab.
            nimb_shell::take_keyboard(menu.window());
        }
        menu.set_open(true);
        self.window.replace(Some(menu));
        Ok(())
    }

    /// Shows the current choices.
    pub fn refresh(&self, controller: &Controller) {
        if let Some(menu) = &*self.window.borrow() {
            self.fill(controller, menu);
        }
    }

    fn fill(&self, controller: &Controller, menu: &BarMenu) {
        let settings = controller.settings();
        dress(&menu.global(), settings.theme);
        menu.set_awake_available(controller.modules().awake.is_available());
        menu.set_awake(controller.modules().awake.is_on());
        menu.set_notices(settings.notices.size != Size::Off);
        menu.set_wheel_available(controller.wheel().is_available());
        let shortcut = settings.shortcut.map(|shortcut| shortcut.symbols());
        menu.set_shortcut(shortcut.unwrap_or_default().into());
        menu.set_new_version(controller.updates().version());
    }

    pub fn close(&self, controller: &Rc<Controller>) {
        let Some(menu) = &*self.window.borrow() else { return };
        nimb_shell::watch_presses(menu.window(), false);
        menu.set_open(false);
        let weak = Rc::downgrade(controller);
        self.hide.start(TimerMode::SingleShot, HIDE_DELAY, move || {
            if let Some(controller) = weak.upgrade() {
                controller.menu().hide();
            }
        });
    }

    pub fn hide(&self) {
        // Hiding a window that is already hidden is harmless.
        let _ = self.window.take().map(|menu| menu.hide());
    }

    fn toggle_notices(&self, controller: &Rc<Controller>) {
        let before = controller.settings().notices.size;
        let next = if before == Size::Off { self.notices.get() } else { Size::Off };
        if before != Size::Off {
            self.notices.set(before);
        }
        controller.edit_settings(|settings| settings.notices.size = next);
    }
}

fn connect(controller: &Rc<Controller>, menu: &BarMenu) {
    let weak = Rc::downgrade(controller);
    let on = |action: fn(&Rc<Controller>)| {
        let weak = weak.clone();
        move || later(&weak, action)
    };
    menu.on_shape_changed({
        let (weak, menu) = (weak.clone(), menu.as_weak());
        move || {
            if let (Some(controller), Some(menu)) = (weak.upgrade(), menu.upgrade()) {
                fit_backdrop(&controller, &menu);
            }
        }
    });
    menu.on_dismissed(on(|controller| controller.menu().close(controller)));
    menu.on_toggle_awake(on(|controller| controller.modules().awake.toggle()));
    menu.on_toggle_notices(on(|controller| controller.menu().toggle_notices(controller)));
    menu.on_open_panel(on(|controller| {
        controller.menu().close(controller);
        controller.keep_open();
    }));
    menu.on_open_wheel(on(|controller| {
        controller.menu().close(controller);
        controller.wheel().open(controller, true);
    }));
    menu.on_open_settings(on(|controller| {
        controller.menu().close(controller);
        controller.open_settings(None);
    }));
    menu.on_update(on(|controller| {
        controller.menu().close(controller);
        controller.update_from_menu();
    }));
    menu.on_quit(|| {
        // Fails only when no event loop is running, and then there is nothing to stop.
        let _ = slint::quit_event_loop();
    });
    nimb_shell::on_event(menu.window(), move |event| {
        if event == Event::PressedOutside {
            // Later, because closing ends the watch that is reporting this.
            later(&weak, |controller| {
                controller.menu().closed.set(Some(Instant::now()));
                controller.menu().close(controller);
            });
        }
    });
}

/// Keeps the system glass the same size as the visible part.
fn fit_backdrop(controller: &Controller, menu: &BarMenu) {
    let theme = controller.settings().theme;
    let size = menu.window().size().to_logical(menu.window().scale_factor());
    let backdrop = theme.glass_fill().map(|_| Backdrop {
        width: size.width.into(),
        height: menu.get_shape_height().into(),
        radius: menu.get_radius().into(),
        dark: theme.is_dark(),
    });
    nimb_shell::set_backdrop(menu.window(), backdrop);
}
