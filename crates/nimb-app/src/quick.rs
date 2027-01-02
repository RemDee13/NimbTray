//! The quick buttons of the home page: which are there, what they show and what a press does.
//! What the radial menu can do as well is done in the same way there.

use std::{cell::RefCell, rc::Rc, time::Duration};

use nimb_controls::{
    audio::{self, AudioControl},
    display,
    switches::{Function, Switches},
};
use nimb_core::{
    panel::HomePart,
    quick::Shot,
    screen_text::Lines,
    settings::Settings,
    tiling::Layouts,
    wheel::{Button, Item},
};
use nimb_media::Command;
use nimb_ui::{
    Controls, Media, PageKind, Panel, PickerTab, QuickFace, QuickPanel, SettingsPage, WheelItem,
    WheelKind,
};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};

use crate::{
    choices::{edit, number},
    controller::{Controller, later},
    countdown::State,
    layouts,
    load::relieves,
    modules::report,
    reading,
    signs::Signs,
    switches::{Computer, needs_permission},
    typing::{self, Typed},
    wheel,
};

/// Names of the list in the interface, in its order.
const SHOTS: [Shot; 3] = [Shot::Area, Shot::Window, Shot::Screen];
const LINES: [Lines; 3] = [Lines::Paragraphs, Lines::One, Lines::Keep];

/// The panel must not be in the picture.
pub const PANEL_GONE: Duration = Duration::from_millis(450);
/// The system needs a moment before it tells the new state.
const SWITCHED: Duration = Duration::from_millis(400);

/// Whether this computer can do it at all.
pub fn can_do(item: &Item) -> bool {
    match item {
        Item::Microphone => audio::microphone_support().is_available(),
        Item::SoundOutput => audio::switch_support().is_available(),
        Item::ScreenOff => display::can_turn_off(),
        // Elsewhere the system has its own window, and only for emoji.
        Item::Gifs | Item::Photos | Item::Stickers => nimb_shell::DRAWS_EMOJI,
        Item::ScreenText => nimb_shell::READS_TEXT,
        Item::Cleaning => nimb_shell::SHIELDS,
        Item::Relief => relieves(),
        Item::Presenting => nimb_shell::SEES_INPUT,
        Item::Window(_) => nimb_shell::MOVES_WINDOWS,
        _ => function(item).is_none_or(|function| Computer::default().has(function)),
    }
}

/// Whether its function is on as well. Everything else has no button.
pub fn works(item: &Item, settings: &Settings) -> bool {
    let modules = settings.modules;
    can_do(item)
        && match item {
            Item::Microphone | Item::SoundOutput => modules.controls,
            Item::Limits => modules.limits,
            Item::Timer => modules.timer,
            Item::Clipboard => modules.clipboard,
            Item::Shelf => modules.shelf,
            Item::Notes => modules.notes,
            Item::Awake => modules.awake,
            Item::ScreenText => modules.screen_text,
            Item::Relief => modules.system,
            Item::PlayPause | Item::PreviousTrack | Item::NextTrack => modules.music,
            // The list of them belongs to the radial menu.
            Item::Phrases => modules.wheel && wheel::AVAILABLE,
            Item::Window(place) => modules.layouts && settings.layouts.has(*place),
            _ => true,
        }
}

/// What is switched through the trait.
fn function(item: &Item) -> Option<Function> {
    Some(match item {
        Item::KeysLight => Function::KeysLight,
        Item::Focus => Function::Focus,
        Item::Dark => Function::Dark,
        Item::Screenshot => Function::Screenshot,
        Item::Lock => Function::Lock,
        Item::NightShift => Function::NightShift,
        _ => return None,
    })
}

/// What is in the row now. The icon of a program is read once and not at every change of a state.
#[derive(Default)]
pub struct Row {
    shown: RefCell<Vec<(Button, WheelItem)>>,
    /// Asked when the panel opens and after a press, because nobody tells about a change.
    on: RefCell<Vec<Function>>,
    /// Looks again after a press.
    look: Timer,
    /// Tells about the microphones while the panel is open.
    microphones: RefCell<Option<AudioControl>>,
}

impl Row {
    fn show(
        &self,
        buttons: Vec<Button>,
        signs: &Signs,
        layouts: &Layouts,
    ) -> Vec<(Button, WheelItem)> {
        let mut shown = self.shown.borrow_mut();
        let mut known = std::mem::take(&mut *shown);
        // A place of the user can have changed behind the same button.
        known.retain(|(button, _)| !matches!(button.item, Item::Window(_)));
        let face = |button: Button| match known.iter().position(|(before, _)| *before == button) {
            Some(place) => known.swap_remove(place),
            None => {
                let item = wheel::look(&button, signs, layouts);
                (button, item)
            }
        };
        *shown = buttons.into_iter().map(face).collect();
        shown.clone()
    }
}

fn row(settings: &Settings) -> Vec<Button> {
    settings.quick.row(|item| works(item, settings))
}

pub fn connect(controller: &Rc<Controller>, panel: &Panel) {
    let quick = panel.global::<QuickPanel>();
    quick.set_faces(ModelRc::new(VecModel::<QuickFace>::default()));
    let weak = Rc::downgrade(controller);
    quick.on_press({
        let weak = weak.clone();
        // Later, because the button that is pressed may go with the panel.
        move |index| {
            later(&weak, move |controller| {
                let row = row(&controller.settings());
                if let Some(button) = usize::try_from(index).ok().and_then(|at| row.get(at)) {
                    press(controller, &button.item);
                }
            });
        }
    });
    quick.on_open_settings({
        let weak = weak.clone();
        move || later(&weak, |controller| controller.open_settings(Some(SettingsPage::Quick)))
    });
    quick.on_asked({
        let weak = weak.clone();
        // At once, so the slider does not begin with an old level.
        move || weak.upgrade().iter().for_each(|controller| look_at_details(controller))
    });
    quick.on_edit_sensitivity({
        let weak = weak.clone();
        move |level| {
            if weak.upgrade().is_some_and(|controller| !controller.is_sample()) {
                report("change the microphone", audio::set_input_level(level));
            }
        }
    });
    quick.on_pick_minutes({
        let weak = weak.clone();
        move |minutes| {
            if let Ok(minutes) = minutes.try_into() {
                edit(&weak, |settings| settings.quick.minutes = minutes);
            }
        }
    });
    quick.on_pick_shot({
        let weak = weak.clone();
        move |index| edit(&weak, |settings| settings.quick.shot = shot(index))
    });
    quick.on_pick_lines({
        let weak = weak.clone();
        move |index| edit(&weak, |settings| settings.screen_text.lines = lines(index))
    });
    quick.on_set_shot_to_file({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.quick.shot_to_file = on)
    });
    let slide = |function| {
        let weak = weak.clone();
        move |level| {
            if weak.upgrade().is_some_and(|controller| !controller.is_sample()) {
                Computer::default().set_level(function, level);
            }
        }
    };
    quick.on_edit_keys_light(slide(Function::KeysLight));
    quick.on_edit_warmth(slide(Function::NightShift));
    quick.on_set_keys_light_automatic(move |on| {
        if let Some(controller) = weak.upgrade().filter(|controller| !controller.is_sample()) {
            Computer::default().set_automatic(Function::KeysLight, on);
            look_at_details(&controller);
        }
    });
}

pub fn shot(index: i32) -> Shot {
    usize::try_from(index).ok().and_then(|index| SHOTS.get(index)).copied().unwrap_or_default()
}

pub fn shot_index(shot: Shot) -> i32 {
    SHOTS.iter().position(|known| *known == shot).and_then(|at| at.try_into().ok()).unwrap_or(0)
}

pub fn lines(index: i32) -> Lines {
    usize::try_from(index).ok().and_then(|index| LINES.get(index)).copied().unwrap_or_default()
}

pub fn lines_index(lines: Lines) -> i32 {
    LINES.iter().position(|known| *known == lines).and_then(|at| at.try_into().ok()).unwrap_or(0)
}

pub fn press(controller: &Rc<Controller>, item: &Item) {
    let modules = controller.modules();
    match item {
        // A sample must not change anything on the computer.
        Item::Microphone
        | Item::ScreenOff
        | Item::ScreenText
        | Item::Cleaning
        | Item::Relief
        | Item::Presenting
            if controller.is_sample() =>
        {
            tell_of_sample()
        }
        _ if function(item).is_some() && controller.is_sample() => tell_of_sample(),
        Item::Microphone => {
            controller.switch_microphone();
            look_at_microphone(controller);
        }
        Item::ScreenOff => {
            controller.dismiss();
            report("turn the display off", display::turn_off());
        }
        Item::ScreenText => {
            controller.dismiss();
            reading::take_from_screen(controller, PANEL_GONE);
        }
        // Later, because the button that was pressed still has the pointer.
        Item::Cleaning => later(&Rc::downgrade(controller), |controller| {
            controller.cleaner().start(controller);
        }),
        Item::Window(place) => layouts::go(controller, *place, false),
        // Nothing here tells which programs are held back, so a notification does.
        Item::Relief => modules.load.toggle_calm(true),
        // Later, because the settings of the system may come to the front.
        Item::Presenting => later(&Rc::downgrade(controller), |controller| {
            controller.presenter().toggle(controller);
        }),
        Item::SoundOutput => controller.open_page(PageKind::Sound),
        Item::Timer => match modules.countdown.state() {
            State::Idle => {
                // Starting stores the length, so nobody may still be reading the settings.
                let minutes = controller.settings().quick.timer_minutes();
                modules.countdown.start(minutes);
            }
            State::Finished { .. } => modules.countdown.stop(),
            _ => modules.countdown.toggle(),
        },
        Item::Awake => modules.awake.toggle(),
        Item::PlayPause => modules.control_playback(Command::PlayPause),
        Item::PreviousTrack => modules.control_playback(Command::Previous),
        Item::NextTrack => modules.control_playback(Command::Next),
        Item::Quieter => modules.step_volume(false),
        Item::Louder => modules.step_volume(true),
        // They type into the application in front, so the panel gives the keyboard back.
        Item::Emoji if !nimb_shell::DRAWS_EMOJI => {
            controller.dismiss();
            if let Ok(keys) = wheel::EMOJI.parse() {
                typing::soon(&Rc::downgrade(controller), Typed::Keys(keys));
            }
        }
        Item::Emoji | Item::Gifs | Item::Photos | Item::Stickers => {
            controller.dismiss();
            controller.picker().toggle(controller, tab(item));
        }
        Item::Phrases => {
            controller.dismiss();
            controller.wheel().show_phrases(controller);
        }
        Item::Keys(keys) => {
            controller.dismiss();
            typing::soon(&Rc::downgrade(controller), Typed::Keys(*keys));
        }
        Item::Open(_) | Item::Link(_) => {
            controller.dismiss();
            wheel::open(item);
        }
        _ => match (function(item), wheel::page(item)) {
            (Some(function), _) => switch(controller, function),
            (None, Some(page)) => controller.open_page(page),
            (None, None) => controller.open_settings(None),
        },
    }
    refresh(controller);
}

fn tell_of_sample() {
    println!("a sample changes nothing on this computer");
}

/// Something of the system, see [`Computer`].
fn switch(controller: &Rc<Controller>, function: Function) {
    if needs_permission(function) && !nimb_shell::keys_allowed() {
        // Otherwise nothing would happen, and nobody would know why.
        return controller.open_settings(Some(SettingsPage::Permissions));
    }
    let computer = Computer::from(&controller.settings().quick);
    if computer.keys_for(function).is_some_and(|keys| nimb_shell::system_keys(keys).is_none()) {
        // The user has turned these keys off, and this is the place to turn them on.
        nimb_shell::open_system_keys();
        return;
    }
    let press = move || {
        if !computer.press(function) {
            nimb_core::log_error!("the system has refused: {function:?}");
        }
    };
    match function {
        Function::Screenshot => {
            controller.dismiss();
            Timer::single_shot(PANEL_GONE, press);
        }
        Function::Lock => {
            controller.dismiss();
            press();
        }
        _ => press(),
    }
    look_at_switches(controller);
    let weak = Rc::downgrade(controller);
    controller.quick_row().look.start(TimerMode::SingleShot, SWITCHED, move || {
        if let Some(controller) = weak.upgrade() {
            look_at_switches(&controller);
            refresh(&controller);
        }
    });
}

fn tab(item: &Item) -> PickerTab {
    match item {
        Item::Gifs => PickerTab::Gifs,
        Item::Photos => PickerTab::Photos,
        Item::Stickers => PickerTab::Stickers,
        _ => PickerTab::Emoji,
    }
}

/// The first question to the system takes longer than an opening panel may. So it is asked once
/// after the start, when nobody waits.
pub fn prepare(controller: &Controller) {
    look_at_switches(controller);
    show(controller);
}

/// Shows the row as it is now. A closed panel is not worth the work: it looks when it opens.
pub fn refresh(controller: &Controller) {
    if controller.is_open() {
        show(controller);
    }
}

fn show(controller: &Controller) {
    let (panel, settings) = (controller.panel(), controller.settings());
    let quick = panel.global::<QuickPanel>();
    let buttons = if settings.panel.shows(HomePart::Quick) { row(&settings) } else { Vec::new() };
    let row = controller.quick_row().show(buttons, controller.signs(), &settings.layouts);
    let faces = row.into_iter().map(|(button, item)| {
        let face = QuickFace { item, ..QuickFace::default() };
        state(&button.item, face, controller)
    });
    follow(&quick.get_faces(), faces.collect());
    quick.set_in_row(number(settings.quick.columns()));
    quick.set_captions(settings.quick.captions);
    quick.set_minutes(number(settings.quick.timer_minutes()));
    quick.set_shot(shot_index(settings.quick.shot));
    quick.set_shot_to_file(settings.quick.shot_to_file);
    quick.set_lines(lines_index(settings.screen_text.lines));
}

/// The row as the panel opens. Only now somebody sees which microphone there is.
pub fn opened(controller: &Controller) {
    controller.panel().global::<QuickPanel>().set_details(-1);
    follow_microphones(controller);
    look_at_microphone(controller);
    look_at_switches(controller);
    show(controller);
}

pub fn closed(controller: &Controller) {
    controller.quick_row().microphones.take();
}

/// On Linux the sound comes from another program. A panel that is open when that one starts would
/// have no microphone until it is opened again.
fn follow_microphones(controller: &Controller) {
    if !cfg!(target_os = "linux") || !shows_microphone(controller) {
        return;
    }
    let panel = controller.panel().as_weak();
    let microphones = AudioControl::for_inputs(move |_| {
        // Fails only when the event loop has ended.
        let _ = panel.upgrade_in_event_loop(|panel| {
            panel.global::<Controls>().invoke_microphone_changed();
        });
    });
    controller.quick_row().microphones.replace(report("follow the microphones", microphones));
}

pub fn microphone_changed(controller: &Controller) {
    if controller.quick_row().microphones.borrow().is_some() {
        look_at_microphone(controller);
    }
    refresh(controller);
}

/// Which of the functions in the row are on.
fn look_at_switches(controller: &Controller) {
    let settings = controller.settings();
    let row = if settings.panel.shows(HomePart::Quick) { row(&settings) } else { Vec::new() };
    let functions = row.iter().filter_map(|button| function(&button.item));
    // The light has a level and no two states. A press shows the slider.
    let on = functions
        .filter(|function| *function != Function::KeysLight)
        .filter(|function| Computer::default().is_on(*function) == Some(true));
    *controller.quick_row().on.borrow_mut() = on.collect();
}

/// What the sliders in the place of the row begin with.
fn look_at_details(controller: &Controller) {
    if controller.is_sample() {
        return;
    }
    let (quick, computer) = (controller.panel().global::<QuickPanel>(), Computer::default());
    match quick.get_kind() {
        WheelKind::KeysLight => {
            let automatic = computer.is_automatic(Function::KeysLight);
            quick.set_keys_light_adapts(automatic.is_some());
            quick.set_keys_light_automatic(automatic == Some(true));
            quick.set_keys_light(computer.level(Function::KeysLight).unwrap_or_default());
        }
        WheelKind::NightShift => {
            quick.set_warmth(computer.level(Function::NightShift).unwrap_or_default());
        }
        _ => look_at_microphone(controller),
    }
}

fn shows_microphone(controller: &Controller) -> bool {
    let is_it = |button: &Button| button.item == Item::Microphone;
    !controller.is_sample() && row(&controller.settings()).iter().any(is_it)
}

fn look_at_microphone(controller: &Controller) {
    if !shows_microphone(controller) {
        return;
    }
    let (panel, input) = (controller.panel(), audio::input());
    let quick = panel.global::<QuickPanel>();
    let controls = panel.global::<Controls>();
    controls.set_microphone_missing(input.is_none());
    // While it is off, its level may be what keeps it silent.
    let level = input.as_ref().and_then(|input| input.level);
    let level = level.filter(|_| !controls.get_microphone_off());
    quick.set_microphone(input.map(|input| input.name).unwrap_or_default().into());
    quick.set_has_sensitivity(level.is_some());
    if !quick.get_sensitivity_held() {
        quick.set_sensitivity(level.unwrap_or_default());
    }
}

fn state(item: &Item, face: QuickFace, controller: &Controller) -> QuickFace {
    let (panel, modules) = (controller.panel(), controller.modules());
    let controls = panel.global::<Controls>();
    match item {
        Item::Microphone => QuickFace {
            off: controls.get_microphone_off(),
            warns: controls.get_microphone_off() || controls.get_microphone_heard(),
            missing: controls.get_microphone_missing(),
            ..face
        },
        Item::Awake => QuickFace { on: modules.awake.is_on(), ..face },
        Item::Relief => QuickFace { on: modules.load.is_calm(), ..face },
        Item::Presenting => QuickFace { on: controller.presenter().is_on(), ..face },
        Item::Timer => {
            let on = matches!(
                modules.countdown.state(),
                State::Running { .. } | State::Counting { .. } | State::Finished { .. }
            );
            QuickFace { on, ..face }
        }
        Item::PlayPause => QuickFace { on: panel.global::<Media>().get_playing(), ..face },
        _ => {
            let known = controller.quick_row().on.borrow();
            let on = function(item).is_some_and(|function| known.contains(&function));
            QuickFace { on, ..face }
        }
    }
}

/// In place, because a new list would drop what is being pressed or moved.
pub fn follow<T: Clone + PartialEq + 'static>(model: &ModelRc<T>, now: Vec<T>) {
    let Some(model) = model.as_any().downcast_ref::<VecModel<T>>() else { return };
    while model.row_count() > now.len() {
        model.remove(model.row_count() - 1);
    }
    for (index, one) in now.into_iter().enumerate() {
        match model.row_data(index) {
            Some(shown) if shown == one => {}
            Some(_) => model.set_row_data(index, one),
            None => model.push(one),
        }
    }
}

/// The button of the microphone had a switch of its own beside the volume. Whoever has turned it
/// off there does not get it back here.
pub fn carry_over(settings: &mut Settings) {
    if settings.sound.microphone {
        return;
    }
    settings.sound.microphone = true;
    let known = settings.clone();
    settings.quick.show(&Item::Microphone, false, |item| works(item, &known));
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_core::quick::QuickButtons;

    use super::*;

    #[test]
    fn a_function_that_the_computer_does_not_have_has_no_button() {
        let settings = Settings::default();
        for item in QuickButtons::READY {
            let there = function(&item).map(|function| Computer::default().has(function));
            assert!(there.is_none_or(|there| there == works(&item, &settings)), "{item}");
        }
        assert!(row(&settings).iter().all(|button| works(&button.item, &settings)));
        assert!(!row(&settings).is_empty());
    }

    #[test]
    fn a_function_that_is_off_takes_its_button_along() {
        let mut settings = Settings::default();
        assert!(works(&Item::Timer, &settings));
        settings.modules.timer = false;
        settings.modules.controls = false;
        for item in [Item::Timer, Item::Microphone, Item::SoundOutput] {
            assert!(!works(&item, &settings), "{item}");
        }
    }

    #[test]
    fn a_microphone_that_was_switched_off_stays_away() {
        let mut settings = Settings::default();
        let before = row(&settings);
        settings.sound.microphone = false;
        carry_over(&mut settings);
        assert!(settings.sound.microphone, "only once");
        let after = row(&settings);
        assert!(after.iter().all(|button| button.item != Item::Microphone));
        assert!(after.iter().all(|button| before.contains(button)), "nothing new appears");
        let once = settings.clone();
        carry_over(&mut settings);
        assert_eq!(settings, once);
    }

    #[test]
    fn every_shot_has_its_number() {
        for (index, known) in SHOTS.into_iter().enumerate() {
            assert_eq!(shot_index(known), i32::try_from(index).unwrap());
            assert_eq!(shot(shot_index(known)), known);
        }
        assert_eq!(shot(9), Shot::Area);
        for (index, known) in LINES.into_iter().enumerate() {
            assert_eq!(lines_index(known), i32::try_from(index).unwrap());
            assert_eq!(lines(lines_index(known)), known);
        }
        assert_eq!(lines(-1), Lines::Paragraphs);
    }
}
