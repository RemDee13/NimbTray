//! What the user can choose, in the settings window and in the menu under the icon.
//!
//! Both have the same globals, so every choice is connected and shown in the same way there.

use std::{
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_clipboard::watcher::{self, Access};
use nimb_core::{
    language::Language,
    layout::ShellStyle,
    notice::{Animation, Clock, Place, Size},
    panel::{FirstPage, HomePart, Monitor, OnDisplay, Page},
    settings::{Gauge, KeyAction, Quick, Settings as Stored, Side, Spot, Trigger, Work},
    theme::Theme as ThemeChoice,
};
use nimb_shell::Permission;
use nimb_ui::{
    AwakeOptions, BarMenu, CountdownOptions, DisplayLine, GaugeKind, HomeLine,
    HomePart as HomeKind, MessageOptions, NoticeOptions, NoticeSource, Options, OrderLine,
    PageKind, Pages, PanelOptions, PlaceWords, Settings, ShortcutKeys, Shortcuts, SlotKind,
    StyleKind, ThemeKind, Updates, WheelOptions,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, VecModel};

use crate::{awake, controller::Controller, message_options, quick::follow, wheel, wheel_options};

pub const APPLICATIONS: &str =
    if cfg!(target_os = "linux") { "/usr/share/applications" } else { "/Applications" };
/// The order in the interface.
const WORK: [Work; 3] = [Work::Nothing, Work::Time, Work::Tokens];

/// A window with these globals.
pub trait Choices: ComponentHandle + 'static {
    fn options(&self) -> Options<'_>;
    fn awake_options(&self) -> AwakeOptions<'_>;
    fn countdown_options(&self) -> CountdownOptions<'_>;
    fn notice_options(&self) -> NoticeOptions<'_>;
    fn message_options(&self) -> MessageOptions<'_>;
    fn wheel_options(&self) -> WheelOptions<'_>;
    fn shortcuts(&self) -> Shortcuts<'_>;
    fn updates(&self) -> Updates<'_>;
    fn place_words(&self) -> PlaceWords<'_>;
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
            fn message_options(&self) -> MessageOptions<'_> {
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
            fn place_words(&self) -> PlaceWords<'_> {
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
    message_options::connect(controller, window);
    wheel_options::connect(controller, window);
    let weak = Rc::downgrade(controller);
    let awake_options = window.awake_options();
    let change = |apply: fn(&mut Stored, i32)| {
        let weak = weak.clone();
        move |value| edit(&weak, |settings| apply(settings, value))
    };
    options.on_pick_language(change(|settings, index| {
        // The first line is the choice of the system.
        let language = usize::try_from(index - 1).ok().and_then(|index| Language::ALL.get(index));
        settings.language = language.copied().unwrap_or_default();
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
    awake_options.on_pick_turn_on_for(change_number(|settings| &mut settings.awake.turn_on_for));
    awake_options.on_pick_stop_below(change_number(|settings| &mut settings.awake.stop_below));
    let notices = window.notice_options();
    notices.on_pick_stay(change_number(|settings| &mut settings.notices.stay));
    notices.on_pick_ai_after(change_number(|settings| &mut settings.notices.ai_after));
    notices.on_pick_low(change_number(|settings| &mut settings.notices.low_battery));
    notices.on_pick_full(change_number(|settings| &mut settings.notices.full_battery));
    countdown.on_pick_focus(change_number(|settings| &mut settings.timer.focus));
    countdown.on_pick_short_break(change_number(|settings| &mut settings.timer.short_break));
    countdown.on_pick_long_break(change_number(|settings| &mut settings.timer.long_break));
    countdown.on_pick_sessions(change_number(|settings| &mut settings.timer.sessions));
    let change = |apply: fn(&mut Stored, bool)| {
        let weak = weak.clone();
        move |value| edit(&weak, |settings| apply(settings, value))
    };
    options.on_pick_open_on_click(change(|settings, click| {
        let trigger = if click { Trigger::Click } else { Trigger::Hover };
        if settings.trigger != trigger {
            settings.trigger = trigger;
            // Each of the two has a habit of its own.
            settings.panel.close_on_leave = None;
        }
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
    options.on_set_world(change(|settings, on| settings.modules.world = on));
    options.on_set_calendar(change(|settings, on| settings.modules.calendar = on));
    options.on_set_timer(change(|settings, on| settings.modules.timer = on));
    awake_options.on_set_on_home(change(|settings, on| settings.panel.show(HomePart::Awake, on)));
    awake_options.on_set_on_island(change(|settings, on| settings.awake.on_island = on));
    awake_options.on_set_while_ai_works(change(|settings, on| settings.awake.while_ai_works = on));
    awake_options.on_set_with_second_display(change(|settings, on| {
        settings.awake.with_second_display = on;
    }));
    awake_options.on_set_display_off(change(|settings, on| settings.awake.display_off = on));
    awake_options.on_set_lid_closed(change(|settings, on| settings.awake.lid_closed = on));
    notices.on_set_quiet_full_screen(change(|settings, on| {
        settings.notices.quiet_full_screen = on;
    }));
    notices.on_set_quiet_focus(change(|settings, on| settings.notices.quiet_focus = on));
    notices.on_set_quiet_hours(change(|settings, on| settings.notices.quiet_hours = on));
    let change_time = |field: fn(&mut Stored) -> &mut Clock| {
        let weak = weak.clone();
        move |text: SharedString| {
            let minute = awake::parse_time(&text).and_then(|minute| minute.try_into().ok());
            let Some(time) = minute.and_then(Clock::new) else { return false };
            edit(&weak, |settings| *field(settings) = time);
            true
        }
    };
    notices.on_type_quiet_from(change_time(|settings| &mut settings.notices.quiet_from));
    notices.on_type_quiet_to(change_time(|settings| &mut settings.notices.quiet_to));
    countdown.on_set_enabled(change(|settings, on| settings.modules.timer = on));
    countdown.on_set_sound(change(|settings, on| settings.timer.sound = on));
    countdown.on_set_goes_on(change(|settings, on| settings.timer.goes_on = on));
    countdown.on_set_holds(change(|settings, on| settings.timer.holds = on));
    countdown.on_set_on_island(change(|settings, on| settings.timer.on_island = on));
    let change = |apply: fn(&mut Quick, u32)| {
        let weak = weak.clone();
        move |minutes: i32| {
            let Ok(minutes) = minutes.try_into() else { return };
            let weak = weak.clone();
            // Later, because the row is still handling the press.
            Timer::single_shot(Duration::ZERO, move || {
                edit(&weak, |settings| apply(&mut settings.timer.quick, minutes));
            });
        }
    };
    countdown.on_add_quick(change(Quick::add));
    countdown.on_remove_quick(change(Quick::remove));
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
            edit(&weak, |settings| {
                settings.island.spot = spot(index, settings.island.spot);
                // The choice is for every display.
                settings.panel.spots.clear();
            });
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
                settings.pick_theme(match kind {
                    ThemeKind::NightGlass => ThemeChoice::NightGlass,
                    ThemeKind::DayGlass => ThemeChoice::DayGlass,
                    ThemeKind::Ink => ThemeChoice::Ink,
                    ThemeKind::Paper => ThemeChoice::Paper,
                });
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
    options.set_follows_displays(nimb_controls::display::support().is_available());
    options.set_follows_apps(nimb_shell::FOLLOWS_APPS && nimb_shell::chooses_files());
    let weak = Rc::downgrade(controller);
    options.on_choose_app({
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            nimb_shell::choose_file(Path::new(APPLICATIONS), move |path| {
                let Some(id) = nimb_shell::bundle_id(&path) else { return };
                edit(&weak, |settings| {
                    if !settings.awake.with_apps.contains(&id) {
                        settings.awake.with_apps.push(id);
                    }
                });
            });
        }
    });
    options.on_remove_app({
        let weak = weak.clone();
        move |index| {
            let weak = weak.clone();
            // Later, because the row is still handling the press.
            Timer::single_shot(Duration::ZERO, move || {
                edit(&weak, |settings| {
                    let apps = &mut settings.awake.with_apps;
                    if let Some(index) = usize::try_from(index).ok().filter(|at| *at < apps.len()) {
                        apps.remove(index);
                    }
                });
            });
        }
    });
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
    options.set_sees_full_screen(nimb_shell::SEES_FULL_SCREEN);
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
        settings.notices.reshape(match index {
            1 => Size::Minimal,
            2 => Size::Sign,
            3 => Size::List,
            _ => Size::Full,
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
    options.set_sees_focus(nimb_shell::SEES_FOCUS);
    options.set_gets_languages(nimb_translate::is_available());
    options.on_pick_focus_stay({
        let weak = weak.clone();
        move |seconds| {
            if let Ok(seconds) = seconds.try_into() {
                edit(&weak, |settings| settings.notices.focus_stay = seconds);
            }
        }
    });
    options.on_set_focus_sound({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.notices.focus_sound = on)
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
                    NoticeSource::Event => notices.event = on,
                    NoticeSource::KeepAwakeEnded => notices.keep_awake_ended = on,
                    NoticeSource::BatteryLow => notices.battery_low = on,
                    NoticeSource::BatteryFull => notices.battery_full = on,
                    NoticeSource::Focus => notices.focus = on,
                    NoticeSource::Language => notices.language = on,
                    NoticeSource::Keys
                    | NoticeSource::App
                    | NoticeSource::Message
                    | NoticeSource::Alert
                    | NoticeSource::AwakeSwitched
                    | NoticeSource::TimerSwitched
                    | NoticeSource::Microphone
                    | NoticeSource::PictureText
                    | NoticeSource::Sound
                    | NoticeSource::ProcessorHot
                    | NoticeSource::DiskLow
                    | NoticeSource::MemoryLow
                    | NoticeSource::Relief
                    | NoticeSource::Window => {}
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
            nimb_core::log_error!("cannot open the system settings");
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
    message_options::show_access(&window.message_options(), allowed);
}

/// Shows what changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &impl Choices) {
    let options = window.options();
    options.set_history_length(controller.history_length().try_into().unwrap_or(i32::MAX));
    options.set_island_movable(controller.rest().get_movable());
    let awake = &controller.modules().awake;
    window.awake_options().set_on(awake.is_wanted());
    window.awake_options().set_lid_blocked(awake.is_lid_blocked());
}

/// Shows the current choices.
pub fn show(controller: &Controller, window: &impl Choices, settings: &Stored) {
    show_access(window);
    let options = window.options();
    let language = Language::ALL.iter().position(|language| *language == settings.language);
    options.set_language(language.and_then(|at| i32::try_from(at + 1).ok()).unwrap_or_default());
    if options.get_languages().row_count() != Language::ALL.len() {
        let names: VecModel<SharedString> =
            Language::ALL.iter().map(|language| language.name().into()).collect();
        options.set_languages(ModelRc::new(names));
    }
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
        // On one of several displays it has a place of its own.
        _ if !settings.panel.spots.is_empty() => 3,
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
    options.set_world(settings.modules.world);
    options.set_calendar(settings.modules.calendar);
    options.set_keep_for(number(settings.clipboard.keep_days));
    let awake = window.awake_options();
    awake.set_on_home(settings.panel.shows(HomePart::Awake));
    awake.set_on_island(settings.awake.on_island);
    awake.set_turn_on_for(number(settings.awake.turn_on_for));
    awake.set_while_ai_works(settings.awake.while_ai_works);
    awake.set_with_second_display(settings.awake.with_second_display);
    let apps = settings.awake.with_apps.iter().map(|id| awake::app_name(id).into());
    awake.set_apps(ModelRc::from(&*apps.collect::<Vec<SharedString>>()));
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
    countdown.set_goes_on(settings.timer.goes_on);
    countdown.set_holds(settings.timer.holds);
    countdown.set_on_island(settings.timer.on_island);
    let quick: Vec<_> = settings.timer.quick.minutes().map(number).collect();
    if !countdown.get_quick().iter().eq(quick.iter().copied()) {
        countdown.set_quick(ModelRc::from(&*quick));
    }
    countdown.set_quick_full(settings.timer.quick.is_full());
    show_notices(window, settings);
    message_options::show(controller, window, settings);
    wheel_options::show(window, settings, controller.signs());
}

/// `is_taken`: whether another application has the keys.
pub fn show_shortcuts(
    window: &impl Choices,
    settings: &Stored,
    is_taken: impl Fn(KeyAction) -> bool,
) {
    let shortcuts = window.shortcuts();
    for action in KeyAction::ALL {
        let keys = settings.keys(action).map(|keys| wheel::written(&keys));
        let row = ShortcutKeys { keys: keys.unwrap_or_default().into(), taken: is_taken(action) };
        match action {
            KeyAction::Panel => shortcuts.set_panel(row),
            KeyAction::Search => shortcuts.set_search(row),
            KeyAction::Wheel => shortcuts.set_wheel(row),
            KeyAction::Picker => shortcuts.set_picker(row),
            KeyAction::Awake => shortcuts.set_awake(row),
            KeyAction::Timer => shortcuts.set_timer(row),
            KeyAction::Clipboard => shortcuts.set_clipboard(row),
            KeyAction::Note => shortcuts.set_note(row),
            KeyAction::Microphone => shortcuts.set_microphone(row),
            KeyAction::ScreenText => shortcuts.set_screen_text(row),
            KeyAction::Cleaning => shortcuts.set_cleaning(row),
            KeyAction::Relief => shortcuts.set_relief(row),
            KeyAction::Presenting => shortcuts.set_presenting(row),
            KeyAction::Laser => shortcuts.set_laser(row),
            // They are lines of a page of their own.
            KeyAction::Window(_) => {}
        }
    }
}

/// The page about the panel is only in the settings window.
pub fn connect_panel(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<PanelOptions>();
    page.set_follows_pointer(nimb_shell::FOLLOWS_POINTER);
    page.set_lines(ModelRc::new(VecModel::<HomeLine>::default()));
    page.set_tabs(ModelRc::new(VecModel::<OrderLine>::default()));
    let weak = Rc::downgrade(controller);
    page.on_pick_open_after({
        let weak = weak.clone();
        move |tenths| {
            if let Ok(tenths) = tenths.try_into() {
                edit(&weak, |settings| settings.panel.open_after = tenths);
            }
        }
    });
    let change = |apply: fn(&mut Stored, bool)| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| apply(settings, on))
    };
    page.on_set_notices_at_pointer(change(|settings, on| {
        settings.panel.notices_at_pointer = on;
    }));
    page.on_pick_display({
        let weak = weak.clone();
        move |index| {
            let display = usize::try_from(index).ok().and_then(|index| DISPLAYS.get(index));
            edit(&weak, |settings| settings.panel.display = display.copied().unwrap_or_default());
        }
    });
    page.on_allow_display({
        let weak = weak.clone();
        move |index, on| {
            let Some(controller) = weak.upgrade() else { return };
            let monitors = controller.monitors();
            let monitor = usize::try_from(index).ok().and_then(|index| monitors.get(index));
            if let Some(monitor) = monitor {
                controller.edit_settings(|settings| {
                    settings.panel.allow(&monitors, &monitor.id, on);
                });
                // The last one stays on, and its switch has to say so.
                controller.show_displays();
            }
        }
    });
    page.on_set_opens_home(change(|settings, on| {
        settings.panel.first_page = if on { FirstPage::Home } else { FirstPage::Last };
    }));
    page.on_set_close_on_leave(change(|settings, on| {
        settings.panel.close_on_leave = Some(on);
    }));
    page.on_move_line({
        let weak = weak.clone();
        move |from, to| {
            if let (Ok(from), Ok(to)) = (from.try_into(), to.try_into()) {
                edit(&weak, |settings| settings.panel.move_part(from, to));
            }
        }
    });
    page.on_move_tab({
        let weak = weak.clone();
        move |from, to| {
            if let (Ok(from), Ok(to)) = (from.try_into(), to.try_into()) {
                edit(&weak, |settings| settings.panel.move_page(from, to));
            }
        }
    });
    page.on_show_tab({
        let weak = weak.clone();
        move |index, on| {
            edit(&weak, |settings| {
                let page = usize::try_from(index).ok();
                let page = page.and_then(|index| settings.panel.page_order().get(index).copied());
                if let Some(function) = page.and_then(|page| page_function(settings, page)) {
                    *function = on;
                }
            });
        }
    });
    page.on_show_line(move |line, on| {
        edit(&weak, |settings| {
            let part = HomePart::ALL.into_iter().find(|part| home_kind(*part) == line);
            let Some(part) = part else { return };
            settings.panel.show(part, on);
            if on {
                // Without its function the line would be empty.
                switch_on(settings, part);
            }
        });
    });
}

/// In the order of the choices.
const DISPLAYS: [OnDisplay; 4] =
    [OnDisplay::All, OnDisplay::Pointer, OnDisplay::Main, OnDisplay::Chosen];

pub fn show_displays(window: &Settings, settings: &Stored, monitors: &[Monitor]) {
    let (page, panel) = (window.global::<PanelOptions>(), &settings.panel);
    let at = DISPLAYS.iter().position(|display| *display == panel.display);
    page.set_display(at.and_then(|at| i32::try_from(at).ok()).unwrap_or_default());
    let lines = monitors.iter().map(|monitor| DisplayLine {
        name: monitor.name.as_str().into(),
        size: format!("{} × {}", monitor.size.0, monitor.size.1).into(),
        on: !panel.left_out.contains(&monitor.id),
    });
    page.set_displays(ModelRc::from(&*lines.collect::<Vec<_>>()));
}

pub fn show_panel(window: &Settings, settings: &Stored) {
    let (page, panel) = (window.global::<PanelOptions>(), &settings.panel);
    page.set_open_after(number(panel.open_after));
    page.set_notices_at_pointer(panel.notices_at_pointer);
    page.set_opens_home(panel.first_page == FirstPage::Home);
    page.set_close_on_leave(settings.closes_on_leave());
    let lines = panel.order().into_iter().map(|part| HomeLine {
        part: home_kind(part),
        shown: panel.shows(part) && is_on(settings, part),
    });
    follow(&page.get_lines(), lines.collect());
    let pages = window.global::<Pages>();
    let mut known = settings.clone();
    let tabs = panel.page_order().into_iter().map(|tab| {
        let function = page_function(&mut known, tab);
        OrderLine {
            icon: pages.invoke_icon(page_kind(tab)),
            title: pages.invoke_name(page_kind(tab)),
            // Without the home page there would be no way back from the others.
            fixed: function.is_none(),
            checked: function.is_none_or(|on| *on),
            ..OrderLine::default()
        }
    });
    follow(&page.get_tabs(), tabs.collect());
}

/// The tabs below the panel. Those whose function is off are left out there.
pub fn page_kinds(settings: &Stored) -> Vec<PageKind> {
    settings.panel.page_order().into_iter().map(page_kind).collect()
}

/// Where the arrow keys lead from a page. The outputs of the sound belong to the home page.
pub fn page_beside(settings: &Stored, page: PageKind, step: i32) -> PageKind {
    let page = Page::ALL.into_iter().find(|known| page_kind(*known) == page).unwrap_or(Page::Home);
    let is_on = |page| page_function(&mut settings.clone(), page).is_none_or(|on| *on);
    page_kind(settings.panel.page_beside(page, step, is_on))
}

fn page_kind(page: Page) -> PageKind {
    match page {
        Page::Home => PageKind::Home,
        Page::Limits => PageKind::Limits,
        Page::System => PageKind::System,
        Page::Timer => PageKind::Timer,
        Page::Clipboard => PageKind::Clipboard,
        Page::Shelf => PageKind::Shelf,
        Page::Notes => PageKind::Notes,
        Page::Calendar => PageKind::Calendar,
        Page::Calculator => PageKind::Calculator,
        Page::World => PageKind::World,
        Page::Windows => PageKind::Windows,
    }
}

/// What a page belongs to. A page that nobody wants does nothing at all, so it is this that goes.
fn page_function(settings: &mut Stored, page: Page) -> Option<&mut bool> {
    let modules = &mut settings.modules;
    Some(match page {
        Page::Home => return None,
        Page::Limits => &mut modules.limits,
        Page::System => &mut modules.system,
        Page::Timer => &mut modules.timer,
        Page::Clipboard => &mut modules.clipboard,
        Page::Shelf => &mut modules.shelf,
        Page::Notes => &mut modules.notes,
        Page::Calendar => &mut modules.calendar,
        Page::Calculator => &mut modules.calculator,
        Page::World => &mut modules.world,
        Page::Windows => &mut modules.layouts,
    })
}

/// The lines of the home page that the user wants, from top to bottom.
pub fn home_parts(settings: &Stored) -> Vec<HomeKind> {
    let shown = settings.panel.order().into_iter().filter(|part| settings.panel.shows(*part));
    shown.map(home_kind).collect()
}

fn home_kind(part: HomePart) -> HomeKind {
    match part {
        HomePart::Readings => HomeKind::Readings,
        HomePart::Music => HomeKind::Music,
        HomePart::Levels => HomeKind::Levels,
        HomePart::Quick => HomeKind::Quick,
        HomePart::Awake => HomeKind::Awake,
        HomePart::Timer => HomeKind::Timer,
        HomePart::Limits => HomeKind::Limits,
    }
}

/// The function behind a line.
fn is_on(settings: &Stored, part: HomePart) -> bool {
    let modules = settings.modules;
    match part {
        // The battery comes from one of them, the processor and the memory from the other.
        HomePart::Readings => modules.system || modules.controls,
        HomePart::Music => modules.music,
        HomePart::Levels => modules.controls,
        // Each button has its own.
        HomePart::Quick => true,
        HomePart::Awake => modules.awake,
        HomePart::Timer => modules.timer,
        HomePart::Limits => modules.limits,
    }
}

fn switch_on(settings: &mut Stored, part: HomePart) {
    let modules = &mut settings.modules;
    *match part {
        HomePart::Readings => &mut modules.system,
        HomePart::Music => &mut modules.music,
        HomePart::Levels => &mut modules.controls,
        HomePart::Quick => return,
        HomePart::Awake => &mut modules.awake,
        HomePart::Timer => &mut modules.timer,
        HomePart::Limits => &mut modules.limits,
    } = true;
}

fn show_notices(window: &impl Choices, settings: &Stored) {
    let (options, notices) = (window.notice_options(), &settings.notices);
    options.set_on(notices.size != Size::Off);
    options.set_size(match notices.shape() {
        Size::Full | Size::Off => 0,
        Size::Minimal => 1,
        Size::Sign => 2,
        Size::List => 3,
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
    options.set_event(notices.event);
    options.set_keep_awake_ended(notices.keep_awake_ended);
    options.set_battery_low(notices.battery_low);
    options.set_battery_full(notices.battery_full);
    options.set_focus(notices.focus);
    options.set_language(notices.language);
    options.set_focus_stay(number(notices.focus_stay));
    options.set_focus_sound(notices.focus_sound);
    options.set_ai_after(number(notices.ai_after));
    options.set_low(number(notices.low_battery));
    options.set_full(number(notices.full_battery));
    options.set_quiet_full_screen(notices.quiet_full_screen);
    options.set_quiet_focus(notices.quiet_focus);
    options.set_quiet_hours(notices.quiet_hours);
    options.set_quiet_from(String::from(notices.quiet_from).into());
    options.set_quiet_to(String::from(notices.quiet_to).into());
}

/// Another number can come from the settings file, and then no choice is marked.
pub fn number(number: u32) -> i32 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_home_page_brings_its_function() {
        let mut settings = Stored::default();
        settings.modules.limits = false;
        settings.modules.controls = false;
        settings.modules.system = false;
        for part in HomePart::ALL {
            switch_on(&mut settings, part);
            assert!(is_on(&settings, part), "{part:?}");
        }
        assert!(settings.modules.limits && settings.modules.controls && settings.modules.system);
        settings.panel.show(HomePart::Music, false);
        settings.panel.move_part(6, 0);
        let parts = home_parts(&settings);
        assert_eq!(parts[0], HomeKind::Limits);
        assert!(parts.len() == 6 && !parts.contains(&HomeKind::Music));
    }
}
