//! What the user can choose, in the settings window and in the menu under the icon.
//!
//! Both have the same globals, so every choice is connected and shown in the same way there.

use std::{
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_clipboard::watcher::{self, Access};
use nimb_core::{
    layout::ShellStyle,
    notice::{Animation, Place, Size},
    settings::{Gauge, Language, Settings as Stored, Side, Spot, Trigger, Work},
    shortcut::Shortcut,
    theme::Theme as ThemeChoice,
};
use nimb_shell::Permission;
use nimb_ui::{
    AwakeOptions, BarMenu, CountdownOptions, GaugeKind, NoticeOptions, NoticeSource, Options,
    Settings, Shortcuts, SlotKind, StyleKind, ThemeKind, Updates, WheelOptions,
};
use slint::{ComponentHandle, SharedString, Timer};

use crate::{awake, controller::Controller, wheel, wheel_options};

/// The order in the interface.
const WORK: [Work; 3] = [Work::Nothing, Work::Time, Work::Tokens];

/// A window with these globals.
pub trait Choices: ComponentHandle + 'static {
    fn options(&self) -> Options<'_>;
    fn awake_options(&self) -> AwakeOptions<'_>;
    fn countdown_options(&self) -> CountdownOptions<'_>;
    fn notice_options(&self) -> NoticeOptions<'_>;
    fn wheel_options(&self) -> WheelOptions<'_>;
    fn shortcuts(&self) -> Shortcuts<'_>;
    fn updates(&self) -> Updates<'_>;
}

macro_rules! with_choices {
    ($($window:ty),+) => {$(
        impl Choices for $window {
            fn options(&self) -> Options<'_> {
                self.global()
            }
            fn awake_options(&self) -> AwakeOptions<'_> {
                self.global()
            }
            fn countdown_options(&self) -> CountdownOptions<'_> {
                self.global()
            }
            fn notice_options(&self) -> NoticeOptions<'_> {
                self.global()
            }
            fn wheel_options(&self) -> WheelOptions<'_> {
                self.global()
            }
            fn shortcuts(&self) -> Shortcuts<'_> {
                self.global()
            }
            fn updates(&self) -> Updates<'_> {
                self.global()
            }
        }
    )+};
}

with_choices!(Settings, BarMenu);

pub fn connect(controller: &Rc<Controller>, window: &impl Choices) {
    let options = window.options();
    options.set_music_unavailable(!nimb_media::support().is_available());
    options.set_clipboard_unavailable(!watcher::support().is_available());
    options.set_keys_available(nimb_shell::TAKES_KEYS);
    options.on_allow_clipboard(allow_clipboard);
    let on = |action: fn(&Rc<Controller>)| {
        let weak = Rc::downgrade(controller);
        move || {
            if let Some(controller) = weak.upgrade() {
                action(&controller);
            }
        }
    };
    options.on_allow_keys(on(|controller| controller.allow_keys()));
    connect_awake(controller, window);
    connect_notices(controller, window);
    connect_updates(controller, window);
    wheel_options::connect(controller, window);
    let weak = Rc::downgrade(controller);
    let awake_options = window.awake_options();
    let change = |apply: fn(&mut Stored, i32)| {
        let weak = weak.clone();
        move |value| edit(&weak, |settings| apply(settings, value))
    };
    options.on_pick_language(change(|settings, index| {
        settings.language = match index {
            1 => Language::English,
            2 => Language::Russian,
            _ => Language::System,
        };
    }));
    let countdown = window.countdown_options();
    let change_number = |field: fn(&mut Stored) -> &mut u32| {
        let weak = weak.clone();
        move |number: i32| {
            if let Ok(number) = number.try_into() {
                edit(&weak, |settings| *field(settings) = number);
            }
        }
    };
    options.on_pick_keep_for(change_number(|settings| &mut settings.clipboard.keep_days));
    awake_options.on_pick_stop_below(change_number(|settings| &mut settings.awake.stop_below));
    window.notice_options().on_pick_stay(change_number(|settings| &mut settings.notices.stay));
    countdown.on_pick_focus(change_number(|settings| &mut settings.timer.focus));
    countdown.on_pick_short_break(change_number(|settings| &mut settings.timer.short_break));
    countdown.on_pick_long_break(change_number(|settings| &mut settings.timer.long_break));
    countdown.on_pick_sessions(change_number(|settings| &mut settings.timer.sessions));
    let change = |apply: fn(&mut Stored, bool)| {
        let weak = weak.clone();
        move |value| edit(&weak, |settings| apply(settings, value))
    };
    options.on_pick_open_on_click(change(|settings, click| {
        settings.trigger = if click { Trigger::Click } else { Trigger::Hover };
    }));
    options.on_set_island_music(change(|settings, on| settings.island.music = on));
    options.on_set_island_levels(change(|settings, on| settings.island.levels = on));
    options.on_set_hide_system_levels(change(|settings, on| {
        settings.island.hide_system_levels = on;
    }));
    options.on_set_music(change(|settings, on| settings.modules.music = on));
    options.on_set_controls(change(|settings, on| settings.modules.controls = on));
    options.on_set_system(change(|settings, on| settings.modules.system = on));
    options.on_set_limits(change(|settings, on| settings.modules.limits = on));
    options.on_set_limits_used(change(|settings, on| settings.limits.show_used = on));
    options.on_set_usage(change(|settings, on| settings.limits.usage = on));
    options.on_set_claude(change(|settings, on| settings.limits.claude = on));
    options.on_set_chat_gpt(change(|settings, on| settings.limits.chatgpt = on));
    options.on_set_gemini(change(|settings, on| settings.limits.gemini = on));
    options.on_set_clipboard(change(|settings, on| settings.modules.clipboard = on));
    options.on_set_shelf(change(|settings, on| settings.modules.shelf = on));
    options.on_set_notes(change(|settings, on| settings.modules.notes = on));
    options.on_set_timer(change(|settings, on| settings.modules.timer = on));
    awake_options.on_set_enabled(change(|settings, on| settings.modules.awake = on));
    awake_options.on_set_display_off(change(|settings, on| settings.awake.display_off = on));
    awake_options.on_set_lid_closed(change(|settings, on| settings.awake.lid_closed = on));
    countdown.on_set_enabled(change(|settings, on| settings.modules.timer = on));
    countdown.on_set_sound(change(|settings, on| settings.timer.sound = on));
    let change = |field: fn(&mut Stored) -> &mut String| {
        let weak = weak.clone();
        move |value: SharedString| edit(&weak, |settings| *field(settings) = value.trim().into())
    };
    options.on_set_claude_program(change(|settings| &mut settings.limits.claude_program));
    options.on_set_codex_program(change(|settings| &mut settings.limits.codex_program));
    options.on_set_antigravity_program(change(|settings| &mut settings.limits.antigravity_program));
    let change = |field: fn(&mut Stored) -> &mut Side| {
        let weak = weak.clone();
        move |kind| edit(&weak, |settings| *field(settings) = side(kind))
    };
    options.on_pick_island_left(change(|settings| &mut settings.island.left));
    options.on_pick_island_right(change(|settings| &mut settings.island.right));
    options.on_pick_island_spot({
        let weak = weak.clone();
        move |index| {
            edit(&weak, |settings| settings.island.spot = spot(index, settings.island.spot));
        }
    });
    options.on_pick_island_work({
        let weak = weak.clone();
        move |index| {
            let work = usize::try_from(index).ok().and_then(|index| WORK.get(index));
            edit(&weak, |settings| settings.island.work = work.copied().unwrap_or_default());
        }
    });
    options.on_pick_style({
        let weak = weak.clone();
        move |style| {
            edit(&weak, |settings| {
                settings.style = match style {
                    StyleKind::Island => ShellStyle::Island,
                    StyleKind::Hidden => ShellStyle::Hidden,
                    StyleKind::Wide => ShellStyle::Wide,
                };
            });
        }
    });
    options.on_pick_gauge({
        let weak = weak.clone();
        move |kind| {
            edit(&weak, |settings| {
                settings.limits.gauge = match kind {
                    GaugeKind::Divisions => Gauge::Divisions,
                    GaugeKind::Line => Gauge::Line,
                    GaugeKind::Rings => Gauge::Rings,
                };
            });
        }
    });
    options.on_pick_theme({
        let weak = weak.clone();
        move |kind| {
            edit(&weak, |settings| {
                settings.theme = match kind {
                    ThemeKind::NightGlass => ThemeChoice::NightGlass,
                    ThemeKind::DayGlass => ThemeChoice::DayGlass,
                    ThemeKind::Ink => ThemeChoice::Ink,
                    ThemeKind::Paper => ThemeChoice::Paper,
                };
            });
        }
    });
    options.on_show_function(move |page| {
        if let Some(controller) = weak.upgrade() {
            controller.show_function(page);
        }
    });
}

/// Starting something also switches its function on.
fn connect_awake(controller: &Rc<Controller>, window: &impl Choices) {
    let options = window.awake_options();
    options.set_battery(awake::has_battery());
    options.set_unavailable(!nimb_controls::awake::support().is_available());
    options.set_has_lid(controller.modules().awake.has_lid());
    let weak = Rc::downgrade(controller);
    options.on_allow_lid({
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.panel().global::<nimb_ui::Awake>().invoke_allow_lid();
            }
        }
    });
    options.on_turn({
        let weak = weak.clone();
        move |on| {
            if let Some(controller) = weak.upgrade() {
                controller.keep_awake(on);
            }
        }
    });
    options.on_start(move |choice| {
        if let Some(controller) = weak.upgrade() {
            controller.start_awake(choice);
        }
    });
}

/// A choice about the look is shown at once.
fn connect_notices(controller: &Rc<Controller>, window: &impl Choices) {
    let options = window.notice_options();
    options.set_battery(awake::has_battery());
    let weak = Rc::downgrade(controller);
    let change = |apply: fn(&mut Stored, i32)| {
        let weak = weak.clone();
        move |index| {
            edit(&weak, |settings| apply(settings, index));
            if let Some(controller) = weak.upgrade() {
                controller.preview_notice();
            }
        }
    };
    options.on_pick_size(change(|settings, index| {
        settings.notices.resize(match index {
            0 => Size::Full,
            1 => Size::Minimal,
            _ => Size::Off,
        });
    }));
    options.on_pick_place(change(|settings, index| {
        settings.notices.place = if index == 1 { Place::Middle } else { Place::UnderIsland };
    }));
    options.on_pick_animation(change(|settings, index| {
        settings.notices.animation = match index {
            0 => Animation::FromIsland,
            1 => Animation::Drop,
            2 => Animation::Fade,
            _ => Animation::None,
        };
    }));
    options.on_turn({
        let weak = weak.clone();
        move |on| {
            if let Some(controller) = weak.upgrade() {
                controller.turn_notices(on);
            }
        }
    });
    options.on_set_sound({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.notices.sound = on)
    });
    options.on_set_source({
        let weak = weak.clone();
        move |source, on| {
            edit(&weak, |settings| {
                let notices = &mut settings.notices;
                match source {
                    NoticeSource::AiFinished => notices.ai_finished = on,
                    NoticeSource::LimitAlmostUsed => notices.limit_almost_used = on,
                    NoticeSource::LimitReset => notices.limit_reset = on,
                    NoticeSource::Timer => notices.timer = on,
                    NoticeSource::KeepAwakeEnded => notices.keep_awake_ended = on,
                    NoticeSource::BatteryLow => notices.battery_low = on,
                    NoticeSource::BatteryFull => notices.battery_full = on,
                    NoticeSource::Keys | NoticeSource::App => {}
                }
            });
        }
    });
    options.on_preview(move || {
        if let Some(controller) = weak.upgrade() {
            controller.preview_notice();
        }
    });
}

fn connect_updates(controller: &Rc<Controller>, window: &impl Choices) {
    let page = window.updates();
    let weak = Rc::downgrade(controller);
    let change = |apply: fn(&mut Stored, bool)| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| apply(settings, on))
    };
    page.on_set_enabled(change(|settings, on| settings.updates.check = on));
    page.on_set_automatic(change(|settings, on| settings.updates.install = on));
    let on = |action: fn(&crate::updates::Updates)| {
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                action(controller.updates());
                controller.follow_updates();
            }
        }
    };
    page.on_check(on(|updates| updates.check()));
    page.on_install(on(|updates| updates.install()));
    page.on_copy_command(on(|updates| updates.copy_command()));
    page.on_open_page(|| {
        nimb_shell::open_link(nimb_update::RELEASES);
    });
}

/// One press is enough: the system asks if it has not done so yet, which also puts the
/// application on its list, and then the right page opens.
pub fn allow_clipboard() {
    // Later, because the question waits for an answer in the middle of a click.
    Timer::single_shot(Duration::ZERO, || {
        watcher::request_access();
        if watcher::access() != Access::Allowed
            && !nimb_shell::open_permission(Permission::Clipboard)
        {
            eprintln!("cannot open the system settings");
        }
    });
}

/// What the system permits.
pub fn show_access(window: &impl Choices) {
    let options = window.options();
    options.set_clipboard_allowed(watcher::access() == Access::Allowed);
    let allowed = nimb_shell::keys_allowed();
    options.set_keys_allowed(allowed);
    window.wheel_options().set_allowed(allowed);
}

/// Shows what changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &impl Choices) {
    let options = window.options();
    options.set_history_length(controller.history_length().try_into().unwrap_or(i32::MAX));
    options.set_island_movable(controller.rest().get_movable());
    let awake = &controller.modules().awake;
    window.awake_options().set_on(awake.is_on());
    window.awake_options().set_lid_blocked(awake.is_lid_blocked());
}

/// Shows the current choices.
pub fn show(window: &impl Choices, settings: &Stored) {
    show_access(window);
    let options = window.options();
    options.set_language(match settings.language {
        Language::System => 0,
        Language::English => 1,
        Language::Russian => 2,
    });
    options.set_open_on_click(settings.trigger == Trigger::Click);
    options.set_style(match settings.style {
        ShellStyle::Island => StyleKind::Island,
        ShellStyle::Hidden => StyleKind::Hidden,
        ShellStyle::Wide => StyleKind::Wide,
    });
    options.set_island_left(slot_kind(settings.island.left));
    options.set_island_right(slot_kind(settings.island.right));
    let work = WORK.iter().position(|work| *work == settings.island.work);
    options.set_island_work(work.and_then(|index| index.try_into().ok()).unwrap_or_default());
    options.set_island_music(settings.island.music);
    options.set_tray(settings.tray);
    options.set_island_levels(settings.island.levels);
    options.set_hide_system_levels(settings.island.hide_system_levels);
    options.set_island_spot(match settings.island.spot {
        Spot::Left => 0,
        Spot::Centre => 1,
        Spot::Right => 2,
        Spot::Free { .. } => 3,
    });
    options.set_music(settings.modules.music);
    options.set_controls(settings.modules.controls);
    options.set_system(settings.modules.system);
    options.set_limits(settings.modules.limits);
    let limits = &settings.limits;
    options.set_limits_used(limits.show_used);
    options.set_gauge(gauge_kind(limits.gauge));
    options.set_usage(limits.usage);
    options.set_claude(limits.claude);
    options.set_chat_gpt(limits.chatgpt);
    options.set_gemini(limits.gemini);
    options.set_claude_program((&limits.claude_program).into());
    options.set_codex_program((&limits.codex_program).into());
    options.set_antigravity_program((&limits.antigravity_program).into());
    options.set_clipboard(settings.modules.clipboard);
    options.set_shelf(settings.modules.shelf);
    options.set_notes(settings.modules.notes);
    options.set_keep_for(number(settings.clipboard.keep_days));
    let awake = window.awake_options();
    awake.set_enabled(settings.modules.awake);
    awake.set_display_off(settings.awake.display_off);
    awake.set_lid_closed(settings.awake.lid_closed);
    awake.set_stop_below(number(settings.awake.stop_below));
    let countdown = window.countdown_options();
    countdown.set_enabled(settings.modules.timer);
    countdown.set_sound(settings.timer.sound);
    countdown.set_focus(number(settings.timer.focus));
    countdown.set_short_break(number(settings.timer.short_break));
    countdown.set_long_break(number(settings.timer.long_break));
    countdown.set_sessions(number(settings.timer.sessions));
    show_notices(window, settings);
    wheel_options::show(window, settings);
}

/// `taken`: whether another application has the keys for the panel, and for the wheel.
pub fn show_shortcuts(window: &impl Choices, settings: &Stored, taken: (bool, bool)) {
    let shortcuts = window.shortcuts();
    let text = |keys: Option<Shortcut>| keys.map(|keys| wheel::written(&keys)).unwrap_or_default();
    shortcuts.set_panel(text(settings.shortcut).into());
    shortcuts.set_wheel(text(settings.wheel.shortcut).into());
    shortcuts.set_panel_taken(taken.0);
    shortcuts.set_wheel_taken(taken.1);
}

fn show_notices(window: &impl Choices, settings: &Stored) {
    let (options, notices) = (window.notice_options(), &settings.notices);
    options.set_size(match notices.size {
        Size::Full => 0,
        Size::Minimal => 1,
        Size::Off => 2,
    });
    options.set_place((notices.place == Place::Middle).into());
    options.set_animation(match notices.animation {
        Animation::FromIsland => 0,
        Animation::Drop => 1,
        Animation::Fade => 2,
        Animation::None => 3,
    });
    options.set_stay(number(notices.stay));
    options.set_sound(notices.sound);
    options.set_ai_finished(notices.ai_finished);
    options.set_limit_almost_used(notices.limit_almost_used);
    options.set_limit_reset(notices.limit_reset);
    options.set_timer(notices.timer);
    options.set_keep_awake_ended(notices.keep_awake_ended);
    options.set_battery_low(notices.battery_low);
    options.set_battery_full(notices.battery_full);
}

/// Another number can come from the settings file, and then no choice is marked.
fn number(number: u32) -> i32 {
    number.try_into().unwrap_or(i32::MAX)
}

/// The free place begins where the island is now, so nothing jumps.
fn spot(index: i32, now: Spot) -> Spot {
    match (index, now) {
        (0, _) => Spot::Left,
        (2, _) => Spot::Right,
        (3, Spot::Free { .. }) => now,
        (3, Spot::Left) => Spot::Free { x: 0, y: 0 },
        (3, Spot::Right) => Spot::Free { x: Spot::WHOLE, y: 0 },
        (3, Spot::Centre) => Spot::Free { x: Spot::WHOLE / 2, y: 0 },
        _ => Spot::Centre,
    }
}

fn slot_kind(side: Side) -> SlotKind {
    match side {
        Side::Nothing => SlotKind::Nothing,
        Side::Time => SlotKind::Time,
        Side::Battery => SlotKind::Battery,
        Side::Network => SlotKind::Network,
        Side::Processor => SlotKind::Processor,
        Side::Memory => SlotKind::Memory,
    }
}

fn side(kind: SlotKind) -> Side {
    Side::ALL.into_iter().find(|side| slot_kind(*side) == kind).unwrap_or(Side::Nothing)
}

pub fn gauge_kind(gauge: Gauge) -> GaugeKind {
    match gauge {
        Gauge::Divisions => GaugeKind::Divisions,
        Gauge::Line => GaugeKind::Line,
        Gauge::Rings => GaugeKind::Rings,
    }
}

pub fn theme_kind(theme: ThemeChoice) -> ThemeKind {
    match theme {
        ThemeChoice::NightGlass => ThemeKind::NightGlass,
        ThemeChoice::DayGlass => ThemeKind::DayGlass,
        ThemeChoice::Ink => ThemeKind::Ink,
        ThemeChoice::Paper => ThemeKind::Paper,
    }
}

pub fn edit(controller: &Weak<Controller>, change: impl FnOnce(&mut Stored)) {
    if let Some(controller) = controller.upgrade() {
        controller.edit_settings(change);
    }
}
