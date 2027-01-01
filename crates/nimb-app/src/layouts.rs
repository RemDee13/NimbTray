//! Moves the window in front to a place: for the page of the panel, for keys and for buttons.
//! Where a place is and what a second press does is decided in `nimb_core::tiling`.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use nimb_core::{
    layout::Rect,
    log_event,
    settings::Settings,
    tiling::{
        Corner, Extent, Goal, Layouts as Choices, MOST_OWN, Memory, Own, Place, Refusal, Screen,
        Stood, home,
    },
};
use nimb_shell::{FrontWindow, MOVES_WINDOWS, Stuck};
use nimb_ui::{
    PageKind, Panel, PlaceDraft, PlaceKind, Settings as SettingsWindow, SettingsPage, WindowNote,
    WindowPlace, Windows,
};
use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode, VecModel};

use crate::{
    choices::number,
    controller::{Controller, later},
    notices::{Notice, Source},
    quick::follow,
    wheel::file_name,
};

const ICON_SIDE: u32 = 48;
/// How often a window on its way out of full screen is asked whether it has arrived.
const LEAVING: Duration = Duration::from_millis(120);
/// After so many questions it stays where it is.
const PATIENCE: u32 = 25;
/// What no saved place is called, see [`Draft`].
const TRIED: u32 = 0;
const ROOM: Rect = Rect { x: 0.0, y: 0.0, width: 1600.0, height: 1000.0 };
/// For the small pictures on buttons, which look the same on every display.
pub const USUAL: Screen = Screen { frame: ROOM, room: ROOM, scale: 1.0 };

#[derive(Default)]
pub struct Layouts {
    memory: RefCell<Memory<FrontWindow>>,
    /// What came of the last press, as long as the page shows it.
    note: Cell<WindowNote>,
    /// The program on the page, so that its icon is read once.
    program: RefCell<Option<(PathBuf, Image)>>,
    draft: Slot,
    leaving: Timer,
}

/// The tiles of the page, in its order.
fn tiles(choices: &Choices) -> Vec<Place> {
    let own = choices.own.iter().map(|own| Place::Own(own.id));
    Place::TILES.into_iter().chain(own).collect()
}

/// Everything that can have keys and a button, in the order of the settings.
pub fn all(choices: &Choices) -> Vec<Place> {
    let own = choices.own.iter().map(|own| Place::Own(own.id));
    Place::ready().chain(own).collect()
}

fn kind(place: Place) -> PlaceKind {
    match place {
        Place::LeftHalf => PlaceKind::LeftHalf,
        Place::RightHalf => PlaceKind::RightHalf,
        Place::TopHalf => PlaceKind::TopHalf,
        Place::BottomHalf => PlaceKind::BottomHalf,
        Place::Full => PlaceKind::Full,
        Place::Middle => PlaceKind::Middle,
        Place::LeftThird => PlaceKind::LeftThird,
        Place::MiddleThird => PlaceKind::MiddleThird,
        Place::RightThird => PlaceKind::RightThird,
        Place::LeftTwoThirds => PlaceKind::LeftTwoThirds,
        Place::MiddleTwoThirds => PlaceKind::MiddleTwoThirds,
        Place::RightTwoThirds => PlaceKind::RightTwoThirds,
        Place::TopLeft => PlaceKind::TopLeft,
        Place::TopRight => PlaceKind::TopRight,
        Place::BottomLeft => PlaceKind::BottomLeft,
        Place::BottomRight => PlaceKind::BottomRight,
        Place::NextDisplay => PlaceKind::NextDisplay,
        Place::Before => PlaceKind::Before,
        Place::Own(_) => PlaceKind::Own,
    }
}

/// A place as the interface names and draws it.
pub fn drawn(place: Place, choices: &Choices, screen: &Screen) -> WindowPlace {
    let mut drawn = WindowPlace { kind: kind(place), ..WindowPlace::default() };
    if let Some(Rect { x, y, width, height }) = choices.picture(place, screen) {
        (drawn.x, drawn.y) = (x as f32, y as f32);
        (drawn.width, drawn.height) = (width as f32, height as f32);
    }
    if let Place::Own(id) = place
        && let Some(own) = choices.own(id)
    {
        drawn.name = (&own.name).into();
        (drawn.wide, drawn.wide_in_points) = told(own.width);
        (drawn.high, drawn.high_in_points) = told(own.height);
        let corner = Corner::ALL.iter().position(|corner| *corner == own.corner);
        drawn.corner = corner.and_then(|at| at.try_into().ok()).unwrap_or_default();
    }
    drawn
}

fn told(extent: Extent) -> (i32, bool) {
    (number(extent.number()), matches!(extent, Extent::Points(_)))
}

fn screens(controller: &Controller, choices: &Choices) -> Vec<Screen> {
    nimb_shell::tiling_screens(controller.rest().window(), choices.keep_strip)
}

/// The display that the user looks at, for a place that belongs to no window yet.
fn usual_screen(controller: &Controller, choices: &Choices) -> Screen {
    if controller.is_sample() {
        return USUAL;
    }
    screens(controller, choices).first().copied().unwrap_or(USUAL)
}

/// Moves the window in front. With `keys` a second press can mean something else than the first.
pub fn go(controller: &Rc<Controller>, place: Place, keys: bool) {
    let choices = controller.settings().layouts.clone();
    send(controller, place, keys, choices);
}

fn send(controller: &Rc<Controller>, place: Place, keys: bool, choices: Choices) {
    if controller.is_sample() {
        println!("a sample moves no windows");
        return;
    }
    if !nimb_shell::keys_allowed() {
        // Otherwise nothing would happen, and nobody would know why.
        return controller.open_settings(Some(SettingsPage::Permissions));
    }
    // The last press counts, also while a window is on its way out of full screen.
    controller.layouts().leaving.stop();
    let Some(window) = FrontWindow::find() else {
        return tell(controller, WindowNote::NoWindow);
    };
    log_event!("the window in front goes to {place}");
    if !window.is_full_screen() {
        return put(controller, &window, place, keys, &choices);
    }
    if place == Place::NextDisplay && screens(controller, &choices).len() < 2 {
        return tell(controller, WindowNote::OneDisplay);
    }
    if !window.leave_full_screen() {
        return tell(controller, WindowNote::Refused);
    }
    let (weak, looks, last) = (Rc::downgrade(controller), Cell::new(0), Cell::new(None));
    controller.layouts().leaving.start(TimerMode::Repeated, LEAVING, move || {
        let Some(controller) = weak.upgrade() else { return };
        looks.set(looks.get() + 1);
        // The system moves it for a moment after it has told that the window is out.
        let now = (!window.is_full_screen()).then(|| window.stood()).flatten();
        let rests = last.replace(now) == now && now.is_some();
        if !rests && looks.get() < PATIENCE {
            return;
        }
        controller.layouts().leaving.stop();
        if rests {
            put(&controller, &window, place, keys, &choices);
        } else {
            tell(&controller, WindowNote::Refused);
        }
    });
}

fn put(
    controller: &Rc<Controller>,
    window: &FrontWindow,
    place: Place,
    keys: bool,
    choices: &Choices,
) {
    let memory = &controller.layouts().memory;
    let Some(before) = window.stood() else { return tell(controller, WindowNote::Refused) };
    let screens = screens(controller, choices);
    let plan = memory.borrow().plan(window, before, place, keys, &screens, choices);
    let plan = match plan {
        Ok(plan) => plan,
        Err(Refusal::OneDisplay) => return tell(controller, WindowNote::OneDisplay),
        Err(Refusal::NoPlace) => return tell(controller, WindowNote::Refused),
    };
    let real = match plan.goal {
        Goal::Put(target) => window.put(&target),
        Goal::Back(stood) => window.put_back(&stood),
        Goal::Stay => return tell(controller, WindowNote::Nothing),
    };
    let note = match real {
        Ok(real) => {
            memory.borrow_mut().keep(window.clone(), before, &plan, real);
            match plan.goal {
                Goal::Put(target) if target.keeps_size(real) => WindowNote::KeepsSize,
                _ => WindowNote::Nothing,
            }
        }
        Err(Stuck::Refused) => WindowNote::Refused,
        Err(Stuck::Administrator) => WindowNote::Administrator,
        Err(Stuck::FullScreen) => WindowNote::FullScreen,
    };
    tell(controller, note);
}

/// On the page if it is open, otherwise in a notification. What can be seen needs none.
fn tell(controller: &Rc<Controller>, note: WindowNote) {
    controller.layouts().note.set(note);
    if is_shown(controller) {
        return refresh(controller);
    }
    if matches!(note, WindowNote::Nothing | WindowNote::KeepsSize) {
        return;
    }
    let title = controller.panel().global::<Windows>().invoke_text(note).into();
    controller.notices().show(Notice { title, ..Notice::new(Source::Window) });
}

fn is_shown(controller: &Controller) -> bool {
    controller.is_open() && controller.panel().get_page() == PageKind::Windows
}

/// The page comes into sight.
pub fn opened(controller: &Controller) {
    controller.layouts().note.set(WindowNote::Nothing);
    refresh(controller);
}

/// The panel begins anew, so a place that was not finished is forgotten.
pub fn forget_draft(controller: &Controller) {
    if controller.layouts().draft.take().is_some() {
        controller.panel().global::<PlaceDraft>().set_open(false);
    }
}

/// Shows the window in front as it is now. Nothing is asked while nobody sees the page.
pub fn refresh(controller: &Controller) {
    if is_shown(controller) && !controller.is_sample() {
        show(controller);
    }
}

fn show(controller: &Controller) {
    let page = controller.panel().global::<Windows>();
    let choices = controller.settings().layouts.clone();
    let layouts = controller.layouts();
    let allowed = nimb_shell::keys_allowed();
    let screens = screens(controller, &choices);
    let window = if allowed { FrontWindow::find() } else { None };
    let window = window.and_then(|window| Some((window.stood()?, window)));
    page.set_allowed(allowed);
    page.set_found(window.is_some());
    page.set_note(layouts.note.get());
    page.set_other_display(screens.len() > 1);
    let (mut current, mut screen) = (None, screens.first());
    if let Some((now, window)) = &window {
        let memory = layouts.memory.borrow();
        current = memory.place(window, *now, &screens, &choices);
        screen = home(&screens, now.frame).map(|at| &screens[at]);
        page.set_can_go_back(memory.can_go_back(window, *now, &screens));
        page.set_title(window.title().into());
        show_program(&page, &mut layouts.program.borrow_mut(), window.program().as_deref());
    }
    show_tiles(&page, &choices, screen.unwrap_or(&USUAL), current);
}

fn show_tiles(page: &Windows, choices: &Choices, screen: &Screen, current: Option<Place>) {
    let tiles = tiles(choices);
    let at = tiles.iter().position(|place| Some(*place) == current);
    let drawn = tiles.iter().map(|place| drawn(*place, choices, screen));
    follow(&page.get_places(), drawn.collect());
    page.set_current(at.and_then(|at| at.try_into().ok()).unwrap_or(-1));
    page.set_has_room(choices.own.len() < MOST_OWN);
}

fn show_program(page: &Windows, known: &mut Option<(PathBuf, Image)>, program: Option<&Path>) {
    let Some(path) = program else {
        page.set_app("".into());
        page.set_icon(Image::default());
        return;
    };
    page.set_app(file_name(path).into());
    if known.as_ref().is_none_or(|(before, _)| before != path) {
        let icon = nimb_shell::file_icon(path, ICON_SIDE).map(Image::from_rgba8);
        *known = Some((path.to_owned(), icon.unwrap_or_default()));
    }
    page.set_icon(known.as_ref().map(|(_, icon)| icon.clone()).unwrap_or_default());
}

/// A window of a program that is not there, for pictures of the page.
pub fn show_sample(panel: &Panel, settings: &Settings, app: &str, title: &str, icon: Image) {
    let page = panel.global::<Windows>();
    page.set_places(ModelRc::new(VecModel::<WindowPlace>::default()));
    page.set_found(true);
    page.set_app(app.into());
    page.set_title(title.into());
    page.set_icon(icon);
    page.set_other_display(true);
    page.set_can_go_back(true);
    show_tiles(&page, &settings.layouts, &USUAL, Some(Place::LeftHalf));
}

/// Whether the page is there at all.
pub fn are_on(settings: &Settings) -> bool {
    settings.modules.layouts && MOVES_WINDOWS
}

pub fn connect(controller: &Rc<Controller>, panel: &Panel) {
    let page = panel.global::<Windows>();
    page.set_places(ModelRc::new(VecModel::<WindowPlace>::default()));
    let weak = Rc::downgrade(controller);
    page.on_place({
        let weak = weak.clone();
        // Later, because the tile that is pressed may go with the next state of the page.
        move |index| {
            later(&weak, move |controller| {
                let tiles = tiles(&controller.settings().layouts);
                if let Some(place) = usize::try_from(index).ok().and_then(|at| tiles.get(at)) {
                    go(controller, *place, false);
                }
            });
        }
    });
    let to = |place| {
        let weak = weak.clone();
        move || later(&weak, move |controller| go(controller, place, false))
    };
    page.on_go_to_other_display(to(Place::NextDisplay));
    page.on_go_back(to(Place::Before));
    page.on_allow({
        let weak = weak.clone();
        move || weak.upgrade().iter().for_each(|controller| controller.allow_keys())
    });
    page.on_open_settings({
        let weak = weak.clone();
        move || {
            later(&weak, |controller| {
                controller.dismiss();
                controller.open_settings(Some(SettingsPage::Windows));
            });
        }
    });
    page.on_make_own({
        let weak = weak.clone();
        move || later(&weak, make_own)
    });
    let slot = controller.layouts().draft.clone();
    connect_draft(controller, panel, slot, opened);
    panel.global::<PlaceDraft>().set_can_try(true);
}

/// The fields begin with the place that the window has now.
fn make_own(controller: &Rc<Controller>) {
    let choices = controller.settings().layouts.clone();
    let (own, screen) = if controller.is_sample() {
        (usual_own(), USUAL)
    } else {
        let screens = screens(controller, &choices);
        let now = FrontWindow::find().and_then(|window| window.stood());
        let Some((now, at)) = now.and_then(|now| Some((now, home(&screens, now.frame)?))) else {
            return tell(controller, WindowNote::NoWindow);
        };
        let Stood { frame, .. } = now;
        (choices.own_from(frame, &screens[at]), screens[at])
    };
    let draft = Draft { own, known: None, screen };
    begin_draft(controller, controller.panel(), &controller.layouts().draft, draft);
}

/// Without a window to begin with.
fn usual_own() -> Own {
    Own {
        id: TRIED,
        name: String::new(),
        width: Extent::Percent(60),
        height: Extent::Percent(80),
        corner: Corner::Middle,
    }
}

/// A place of the user that is made or changed now.
pub struct Draft {
    own: Own,
    /// The one that it changes.
    known: Option<u32>,
    screen: Screen,
}

impl Draft {
    /// For a place of the settings, or for a new one.
    pub fn new(controller: &Controller, known: Option<&Own>) -> Self {
        let screen = usual_screen(controller, &controller.settings().layouts);
        let own = known.cloned().unwrap_or_else(usual_own);
        Self { own, known: known.map(|own| own.id), screen }
    }

    /// The choices with this place among them, as if it was saved.
    fn tried(&self, choices: &Choices) -> Choices {
        let mut tried = choices.clone();
        tried.own.insert(0, Own { id: TRIED, ..self.own.clone() });
        tried
    }
}

pub type Slot = Rc<RefCell<Option<Draft>>>;

/// A window with the form for a place.
pub trait Drafts: ComponentHandle + 'static {
    fn draft(&self) -> PlaceDraft<'_>;
}

impl Drafts for Panel {
    fn draft(&self) -> PlaceDraft<'_> {
        self.global()
    }
}

impl Drafts for SettingsWindow {
    fn draft(&self) -> PlaceDraft<'_> {
        self.global()
    }
}

pub fn begin_draft(
    controller: &Controller,
    window: &impl Drafts,
    slot: &RefCell<Option<Draft>>,
    draft: Draft,
) {
    let form = window.draft();
    form.set_name((&draft.own.name).into());
    form.set_known(draft.known.is_some());
    form.set_shape((draft.screen.room.width / draft.screen.room.height) as f32);
    show_draft(&form, &draft, &controller.settings().layouts);
    form.set_open(true);
    slot.replace(Some(draft));
}

fn show_draft(form: &PlaceDraft, draft: &Draft, choices: &Choices) {
    form.set_place(drawn(Place::Own(TRIED), &draft.tried(choices), &draft.screen));
}

/// `closed` comes when the form is gone, whatever became of the place.
pub fn connect_draft(
    controller: &Rc<Controller>,
    window: &impl Drafts,
    slot: Slot,
    closed: fn(&Controller),
) {
    let form = window.draft();
    let weak = Rc::downgrade(controller);
    let change = {
        let (weak, slot, window) = (weak.clone(), slot.clone(), window.as_weak());
        move |change: &dyn Fn(&mut Draft, &Choices)| {
            let (Some(controller), Some(window)) = (weak.upgrade(), window.upgrade()) else {
                return;
            };
            if let Some(draft) = &mut *slot.borrow_mut() {
                let choices = &controller.settings().layouts;
                change(draft, choices);
                show_draft(&window.draft(), draft, choices);
            }
        }
    };
    form.on_pick_size({
        let change = change.clone();
        move |across, number| {
            let Ok(number) = number.try_into() else { return };
            change(&|draft, _| {
                let side = draft.side(across);
                *side = match *side {
                    Extent::Percent(_) => Extent::Percent(number),
                    Extent::Points(_) => Extent::Points(number),
                }
                .clamped();
            });
        }
    });
    form.on_pick_unit({
        let change = change.clone();
        move |across, in_points| {
            change(&|draft, choices| {
                let screen = draft.screen;
                let side = draft.side(across);
                if matches!(side, Extent::Points(_)) != in_points {
                    *side = choices.convert(*side, across, &screen);
                }
            });
        }
    });
    form.on_pick_corner(move |index| {
        let corner = usize::try_from(index).ok().and_then(|index| Corner::ALL.get(index));
        if let Some(corner) = corner {
            change(&|draft, _| draft.own.corner = *corner);
        }
    });
    form.on_place_it({
        let (weak, slot) = (weak.clone(), slot.clone());
        move || {
            let slot = slot.clone();
            later(&weak, move |controller| {
                let choices = {
                    let (draft, settings) = (slot.borrow(), controller.settings());
                    draft.as_ref().map(|draft| draft.tried(&settings.layouts))
                };
                if let Some(choices) = choices {
                    send(controller, Place::Own(TRIED), false, choices);
                }
            });
        }
    });
    // Later, because the button that is pressed goes with the form.
    let finish = |store: fn(&mut Settings, Draft)| {
        let (weak, slot, window) = (weak.clone(), slot.clone(), window.as_weak());
        move || {
            let (slot, window) = (slot.clone(), window.clone());
            later(&weak, move |controller| {
                let Some(window) = window.upgrade() else { return };
                let Some(mut draft) = slot.take() else { return };
                let form = window.draft();
                draft.own.name = form.get_name().trim().into();
                form.set_open(false);
                controller.edit_settings(|settings| store(settings, draft));
                closed(controller);
            });
        }
    };
    form.on_save(finish(|settings, draft| {
        settings.layouts.save_own(draft.own, draft.known);
    }));
    form.on_remove(finish(|settings, draft| {
        draft.known.into_iter().for_each(|id| settings.remove_own_place(id));
    }));
    form.on_cancel(finish(|_, _| {}));
}

impl Draft {
    fn side(&mut self, across: bool) -> &mut Extent {
        if across { &mut self.own.width } else { &mut self.own.height }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_has_the_places_in_the_same_order() {
        let choices = Choices::default();
        let kinds: Vec<_> = tiles(&choices).into_iter().map(|place| kind(place) as usize).collect();
        assert_eq!(kinds, (0..16).collect::<Vec<_>>());
        assert_eq!(all(&choices).len(), 18, "first-own in layout-options.slint");
    }

    #[test]
    fn a_place_that_is_only_tried_is_drawn_and_not_kept() {
        let mut choices = Choices::default();
        let saved = Own { name: "Mail".into(), corner: Corner::TopLeft, ..usual_own() };
        let id = choices.save_own(saved, None).unwrap();
        assert_ne!(id, TRIED);
        let draft = Draft { own: usual_own(), known: Some(id), screen: USUAL };
        let tried = draft.tried(&choices);
        let place = drawn(Place::Own(TRIED), &tried, &USUAL);
        assert_eq!((place.wide, place.high, place.corner), (60, 80, 4));
        assert!((place.x - 0.2).abs() < 0.001 && (place.height - 0.8).abs() < 0.001);
        assert_eq!(drawn(Place::Own(id), &tried, &USUAL).name, "Mail");
        assert!(!choices.has(Place::Own(TRIED)));
    }
}
