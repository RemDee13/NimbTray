//! Top-edge windows: placement, hover and system glass.
//!
//! macOS uses its own window host, because the panel must be transparent and must never
//! take focus. Other systems use the window backend that comes with Slint.

#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the tests use it here"))]
mod desktop_entry;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the tests use it here"))]
mod icon_theme;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod imp;
#[cfg(not(target_os = "macos"))]
#[path = "generic.rs"]
mod imp;
mod installed;
mod login;
mod places;

use std::{path::PathBuf, rc::Rc, time::Duration};

use nimb_core::{
    cleaning::Press,
    layout::Rect,
    presenting::{Button, Held, HoldKey, Mark, Stroke},
    quick::Shot,
    shortcut::Shortcut,
};

pub use imp::{
    FADES_WINDOWS, QuietWatch, is_covered, is_quiet, play_sound, prepare_banner, set_drops,
    set_in_front, set_opacity, set_over_full_screen, watch_quiet,
};
pub use imp::{SEES_FULL_SCREEN, is_dark, set_above_panels, set_zoom};
pub use imp::{
    SEES_PRESSES, TAKES_KEYS, TITLE_BAR, accept_drags, app_name, backdrop_kind, bundle_name,
    create_quiet_window, create_standard_window, feel_pointer, file_icon, install, keys_allowed,
    on_display_change, on_event, on_terminate, open_file, open_permission, place, pointer_inside,
    preferred_language, reduce_motion, request_keys, return_keyboard, run_as_administrator,
    set_backdrop, start_drag, take_keyboard, target_display, thumbnail, watch_presses,
};

pub use imp::{BarItem, HOLDS_READINGS, is_unseen, pointer_in_bar};

pub use imp::{
    AppWatch, FOLLOWS_APPS, FOLLOWS_POINTER, FrontWatch, PointerWatch, aim, bundle_id, front_app,
    monitors, once_there, open_among, pin, pointer_monitor, programs, running_programs, unpin,
};

pub use imp::{
    CATCHES_MESSAGES, DRAGS_OUT, FEELS_FINGERS, FingerWatch, HAS_SHORTCUTS, KEEPS_KEYS,
    KeyRecorder, choose_file, choose_folder, choose_pictures, choose_program, holds_keys,
    main_screen, move_bubble, place_on, play_tune, pointer, press_keys, save_file, set_bubbles,
    tunes, type_text,
};

pub use imp::{
    DRAWS_EMOJI, EmojiFont, FocusWatch, READS_PICTURES, SEES_FOCUS, animate, cover, escape_pressed,
    press_state, show_file, throw_away,
};
pub use imp::{Document, PLAYS_VIDEOS, Player, SHOWS_DOCUMENTS, app_for, video_frame};
pub use imp::{EJECTS, come_back, eject, keep_inactive, take_keys_on_press};
pub use imp::{FrontWindow, MOVES_WINDOWS, has_strip, tiling_screens};
pub use imp::{READS_TEXT, prepare_text, read_languages, read_text};
pub use imp::{SEES_INPUT, front_monitor, screen_with, set_above_all};
pub use imp::{SHIELDS, set_above_shield};
pub use imp::{app_path, open_sound_settings};
pub use imp::{ask_to_quit, bring_forward, front_process, input_filters, processes_with_windows};
pub use imp::{display_off, is_hot, step_back, untouched, watch_dark};
pub use imp::{log_surroundings, system_version};

pub use imp::{LOCKS, focus_is_on, lock_screen, open_system_keys, press_system_keys, system_keys};

pub use places::{GUARDS_FOLDERS, folder_name, is_guarded, path_of, sees_whole_disk};

#[cfg(windows)]
pub use installed::correct_installed_version;
pub use installed::installed_in;
#[cfg(target_os = "linux")]
pub use login::mend_login;
pub use login::{AtLogin, at_login, can_start_at_login, open_login_items, start_at_login};

/// Opens a web page in the browser. Refuses other addresses, see [`nimb_core::link::is_web`].
pub fn open_link(link: &str) -> bool {
    nimb_core::link::is_web(link) && imp::open_address(link)
}

/// Whether the system has a window for choosing files. On Linux that is up to the desktop.
pub fn chooses_files() -> bool {
    #[cfg(target_os = "linux")]
    return imp::chooses_files();
    #[cfg(not(target_os = "linux"))]
    imp::CHOOSES_FILES
}

/// Whether the system tells which program is in front. On Linux that is up to the desktop.
pub fn knows_front() -> bool {
    #[cfg(target_os = "linux")]
    return imp::knows_front();
    #[cfg(not(target_os = "linux"))]
    true
}

/// The application behind a sound, and whether it shows web pages. Other systems say it themselves.
#[cfg(target_os = "linux")]
pub use imp::app_of_sound;

/// Whether the system tells if it is light or dark. On Linux that is up to the desktop.
pub fn follows_appearance() -> bool {
    #[cfg(target_os = "linux")]
    return imp::follows_appearance();
    #[cfg(not(target_os = "linux"))]
    imp::FOLLOWS_APPEARANCE
}

/// Whether the system shows icons of programs. On Linux this can change at any time, see
/// [`on_icons`].
pub fn shows_icons() -> bool {
    #[cfg(target_os = "linux")]
    return imp::shows_icons();
    #[cfg(not(target_os = "linux"))]
    true
}

/// Calls back when [`shows_icons`] has changed.
pub fn on_icons(callback: impl Fn() + 'static) {
    #[cfg(target_os = "linux")]
    imp::on_icons(callback);
    #[cfg(not(target_os = "linux"))]
    drop(callback);
}

/// Whether the bar with the icons is dark also while everything else is light.
pub fn has_dark_bar() -> bool {
    #[cfg(target_os = "linux")]
    return imp::has_dark_bar();
    #[cfg(not(target_os = "linux"))]
    false
}

/// The application that a program belongs to, by the name of its file. Only Linux needs this: on
/// other systems the path of a program says it.
pub fn app_of(program: &str) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    return imp::app_of(program);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = program;
        None
    }
}

/// Opens the page of the system with its languages: Windows gets there what it needs to read one,
/// and macOS what it needs to translate one. False on other systems.
pub fn open_languages() -> bool {
    if cfg!(target_os = "macos") {
        imp::open_address("x-apple.systempreferences:com.apple.Localization-Settings.extension")
    } else {
        cfg!(windows) && imp::open_address("ms-settings:regionlanguage")
    }
}

/// Opens the page of the system that shows what takes the room on the disk. False on other systems.
pub fn open_storage() -> bool {
    if cfg!(target_os = "macos") {
        imp::open_address("x-apple.systempreferences:com.apple.settings.Storage")
    } else {
        cfg!(windows) && imp::open_address("ms-settings:storagesense")
    }
}

/// What became of a disk that should go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ejected {
    Done,
    /// A program still has a file of it open.
    Busy,
    Failed,
}

/// What happens to a window beyond the events that the interface handles itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The pointer is over the window or has left it.
    Hover(bool),
    /// The window started or stopped receiving keys.
    Keyboard(bool),
    /// The system has changed between light and dark, see [`is_dark`].
    Appearance,
    /// Somebody can see the window, or nobody can: something else is over it, or the display is
    /// dark. Only some systems tell.
    Seen(bool),
    /// The user pressed somewhere else. Comes only while [`watch_presses`] is on.
    PressedOutside,
    /// Something is being dragged over the window, or no longer is.
    DragOver(bool),
    Dropped(Vec<DragItem>),
    /// What was dragged out of the window has found a place, or it has not.
    DraggedOut(bool),
}

/// What the user can allow in the system settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// Reading what other applications copy.
    Clipboard,
    /// Taking keys before the system gets them, see [`LevelKeys`].
    Keys,
    /// The events in the calendars of the system.
    Calendars,
    /// Hearing what other programs play, which is the way to change how loud they are.
    SystemSound,
    /// Folders such as Documents, one by one.
    Folders,
    /// Everything on the disk at once.
    WholeDisk,
}

/// A page of the system about the sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundSettings {
    /// Shows whether the microphone hears something.
    Microphone,
    /// Where each program plays. Only Windows has it.
    Programs,
}

/// What the system does when its own keys are pressed. The user can change them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemAction {
    /// Without `to_file` the picture goes into the clipboard.
    Picture {
        shot: Shot,
        to_file: bool,
    },
    DoNotDisturb,
}

/// A key for the volume or the brightness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelKey {
    VolumeUp,
    VolumeDown,
    Mute,
    BrightnessUp,
    BrightnessDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    pub key: LevelKey,
    /// Option and Shift are held for a quarter of a step.
    pub fine: bool,
}

/// Gets the keys for the volume and the brightness while it lives.
pub struct LevelKeys(imp::LevelKeys);

impl LevelKeys {
    /// `on_press` runs on the main thread, also while a key is held down. If it returns true,
    /// the system does not get the key. `None` without [`Permission::Keys`].
    pub fn new(on_press: impl Fn(KeyPress) -> bool + 'static) -> Option<Self> {
        imp::LevelKeys::new(Box::new(on_press)).map(Self)
    }

    /// False once the permission was taken away. Then only a new one works again.
    pub fn works(&self) -> bool {
        self.0.works()
    }
}

/// A notification of another application, as the system shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    /// The name of the application, in the language of the user.
    pub app: String,
    /// Where the application is, if it is on this computer.
    pub program: Option<PathBuf>,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    /// It waits for the user instead of leaving by itself.
    pub stays: bool,
    /// Of one that waits: what the application lets the user answer.
    pub buttons: Vec<String>,
    /// The screen was locked, so the system has shown it there.
    pub locked: bool,
}

/// Without the texts, because they are private.
impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Message").field("app", &self.app).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caught {
    /// It is new, or its text has changed.
    Came(Message),
    /// The system does not show the one with this id any longer. It may still be in its list.
    Gone(String),
}

/// Takes the notifications of other applications off the screen and tells about them, while it
/// lives. The system keeps its own list of them.
pub struct MessageWatch(imp::MessageWatch);

impl MessageWatch {
    /// `on_caught` runs on another thread. `None` without [`Permission::Keys`].
    pub fn new(on_caught: impl Fn(Caught) + Send + 'static) -> Option<Self> {
        imp::MessageWatch::new(Box::new(on_caught)).map(Self)
    }

    /// Does what a press on it would do, also later. If the system has it no longer, the
    /// application opens.
    pub fn open(&self, message: &Message) {
        self.0.open(message);
    }

    /// Presses one of [`Message::buttons`] while the system still shows it.
    pub fn act(&self, message: &Message, button: &str) {
        self.0.act(message, button);
    }

    /// Ends one that stays.
    pub fn dismiss(&self, message: &Message) {
        self.0.dismiss(message);
    }
}

/// Call it at the start if there is no [`MessageWatch`]. A sudden end of an earlier one may have
/// left the notifications of the system beside the displays, and this brings them back.
pub fn mend_messages() {
    imp::mend_messages();
}

/// Takes everything that is pressed before any program gets it, and covers all displays with black,
/// while it lives. Nothing on this computer changes for good, so a sudden end leaves nothing
/// behind.
pub struct Shield(imp::Shield);

impl Shield {
    /// `on_press` runs on the main thread. It must not drop the shield. `None` without
    /// [`Permission::Keys`], or if the system refuses.
    pub fn new(on_press: impl Fn(Press) + 'static) -> Option<Self> {
        imp::Shield::new(Box::new(on_press)).map(Self)
    }

    /// How black the displays are, from 0 to 1.
    pub fn darken(&self, black: f64, takes: Duration) {
        self.0.darken(black, takes);
    }

    /// Call it when a display was added or changed.
    pub fn cover_displays(&self) {
        self.0.cover_displays();
    }

    /// Whether something is held down that no program has seen go down.
    pub fn is_touched(&self) -> bool {
        self.0.is_touched()
    }

    /// Whether the keys are still taken and somebody can see the displays. Otherwise drop it.
    pub fn holds(&self) -> bool {
        self.0.holds()
    }
}

/// Why a window stays where it is, see [`FrontWindow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stuck {
    /// It cannot be moved, or its program does not answer.
    Refused,
    /// Its program runs as administrator, and we do not. Only Windows has that.
    Administrator,
    /// It covers its display, and there is no common way out of that. Only on Windows.
    FullScreen,
}

/// What is done with the keyboard and the pointer in any application.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// A key went down, also when it repeats itself.
    Stroke(Stroke),
    /// The keys that change what the others do, after one of them went down or up.
    Held(Held),
    /// The key that [`InputWatch::new`] was asked about is down or up.
    Hold(bool),
    Down(Button),
    Up(Button),
    /// The pointer, see [`InputWatch::follow`].
    Moved,
    /// Whether a password is being typed. None of its keys arrive here.
    Secret(bool),
}

/// Sees everything that is pressed while it lives, and changes nothing about it.
pub struct InputWatch(imp::InputWatch);

impl InputWatch {
    /// `on_input` runs on the main thread. It must not drop the watch. `None` without
    /// [`Permission::Keys`], or if the system refuses.
    pub fn new(hold: HoldKey, on_input: impl Fn(Input) + 'static) -> Option<Self> {
        imp::InputWatch::new(hold, Rc::new(on_input)).map(Self)
    }

    /// Whether [`Input::Moved`] comes. At first it does not.
    pub fn follow(&self, on: bool) {
        self.0.follow(on);
    }

    /// Without the permission nothing arrives any more.
    pub fn works(&self) -> bool {
        self.0.works()
    }
}

/// Draws around the pointer in front of every application. Nothing can be pressed there.
pub struct Overlay(imp::Overlay);

impl Overlay {
    pub fn new() -> Option<Self> {
        imp::Overlay::new().map(Self)
    }

    /// Instead of everything that was there. Without marks there is no window.
    pub fn draw(&self, screen: &Screen, marks: &[Mark]) {
        self.0.draw(screen, marks);
    }
}

/// A display, for windows that belong to a place on it and not to the island.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    /// Height of the menu bar, or 0.
    pub top_inset: f64,
    /// The upper left corner, in the units of the system.
    origin: (f64, f64),
    scale: f64,
}

impl Screen {
    /// The same so many units further to the right, where a copy for tests is in nobody's way.
    pub fn beside(self, right: f64) -> Self {
        // One unit of the system is a point on macOS, and a pixel everywhere else.
        let units = if cfg!(target_os = "macos") { 1.0 } else { self.scale };
        Self { origin: (self.origin.0 + right * units, self.origin.1), ..self }
    }
}

/// Our place in the menu bar was pressed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarPress {
    /// `None` for the icon.
    pub reading: Option<nimb_core::bar::Reading>,
    /// With the button that opens a menu everywhere.
    pub menu: bool,
    pub screen: Screen,
    /// What was pressed, on that display.
    pub place: nimb_core::layout::Rect,
}

/// Does something whenever the user presses these keys, in every application, while it lives.
pub struct HotKey(#[allow(dead_code, reason = "stops when it is dropped")] imp::HotKey);

/// What keys are for. Some desktops show it to the user or ask about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Purpose {
    /// Stays the same in every language.
    pub id: &'static str,
    pub text: String,
}

/// What the system says about keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAnswer {
    /// Nothing yet.
    Waits,
    /// They belong to this program.
    Held,
    /// Another application has them.
    Taken,
    /// The user does not want that.
    Refused,
}

impl HotKey {
    /// `None` when another application has the keys, or when the system offers no such keys.
    pub fn new(shortcut: &Shortcut, action: impl Fn() + 'static) -> Option<Self> {
        #[cfg(target_os = "linux")]
        return imp::HotKey::new(shortcut, None, Rc::new(action)).map(Self);
        #[cfg(not(target_os = "linux"))]
        imp::HotKey::new(shortcut, false, Rc::new(action)).map(Self)
    }

    /// The same for keys that the user has chosen for something. With `alone` no other application
    /// hears about them while this lives. The answer can change later, see [`on_key_answer`].
    pub fn chosen(
        shortcut: &Shortcut,
        purpose: Purpose,
        alone: bool,
        action: impl Fn() + 'static,
    ) -> Option<Self> {
        #[cfg(target_os = "linux")]
        let (_, held) = (alone, imp::HotKey::new(shortcut, Some(purpose), Rc::new(action)));
        #[cfg(not(target_os = "linux"))]
        let (_, held) = (purpose, imp::HotKey::new(shortcut, alone, Rc::new(action)));
        held.map(Self)
    }

    pub fn answer(&self) -> KeyAnswer {
        #[cfg(target_os = "linux")]
        return self.0.answer();
        #[cfg(not(target_os = "linux"))]
        KeyAnswer::Held
    }
}

/// Calls back when a desktop has decided about keys, see [`HotKey::answer`].
pub fn on_key_answer(callback: impl Fn() + 'static) {
    #[cfg(target_os = "linux")]
    imp::on_answer(callback);
    #[cfg(not(target_os = "linux"))]
    drop(callback);
}

/// Whether the desktop tells no program about keys, so that the user gives them to a command in its
/// settings. Only some desktops of Linux are like that.
pub fn keys_by_command() -> bool {
    #[cfg(target_os = "linux")]
    return imp::by_command();
    #[cfg(not(target_os = "linux"))]
    false
}

/// Calls back when such a command asks for something by its name.
pub fn on_act(callback: impl Fn(&str) + 'static) {
    #[cfg(target_os = "linux")]
    imp::on_act(callback);
    #[cfg(not(target_os = "linux"))]
    drop(callback);
}

/// Whether keys can be pressed for the user in the application in front.
pub fn types() -> bool {
    #[cfg(target_os = "linux")]
    return imp::types();
    #[cfg(not(target_os = "linux"))]
    imp::TYPES
}

/// Whether [`type_text`] works here. Otherwise a text has to go over the clipboard.
pub fn writes_text() -> bool {
    #[cfg(target_os = "linux")]
    return imp::writes();
    #[cfg(not(target_os = "linux"))]
    imp::TYPES
}

/// Presses what pastes the clipboard in the application in front.
pub fn press_paste() -> bool {
    #[cfg(target_os = "linux")]
    return imp::press_paste();
    #[cfg(not(target_os = "linux"))]
    {
        let keys = if cfg!(target_os = "macos") { "cmd+V" } else { "ctrl+V" };
        keys.parse().is_ok_and(|keys| press_keys(&keys))
    }
}

/// Whether the desktop asks the user before the first key, see [`ask_keys`].
pub fn has_to_ask_keys() -> bool {
    #[cfg(target_os = "linux")]
    return imp::has_to_ask_keys();
    #[cfg(not(target_os = "linux"))]
    false
}

/// Some desktops of Linux tell where the pointer is only after this. It takes a moment, so it is for
/// what the user has just asked for.
pub fn look_for_pointer() {
    #[cfg(target_os = "linux")]
    imp::look_for_pointer();
}

/// Lets the desktop ask, and hands on the answer of the user.
pub fn ask_keys(then: impl FnOnce(bool) + 'static) {
    #[cfg(target_os = "linux")]
    imp::ask_keys(then);
    #[cfg(not(target_os = "linux"))]
    then(keys_allowed());
}

/// The answer is kept in this folder, if the desktop does not keep it by itself.
pub fn keep_permission(folder: &std::path::Path) {
    #[cfg(target_os = "linux")]
    imp::keep_permission(folder);
    #[cfg(not(target_os = "linux"))]
    let _ = folder;
}

/// Hands such a name on to the program that runs already. False if there is none.
pub fn ask_running(name: &str) -> bool {
    #[cfg(target_os = "linux")]
    return imp::ask_running(name);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        false
    }
}

/// An application that the user can open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// For [`open_file`] and [`file_icon`].
    pub path: PathBuf,
    /// In the language of the system.
    pub name: String,
}

/// What the user has pressed while a shortcut is being chosen, see [`KeyRecorder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    Keys(Shortcut),
    /// Backspace: no shortcut any more.
    Cleared,
    /// Escape: the one from before.
    Cancelled,
}

/// Something that moves between applications by drag and drop.
#[derive(Clone, PartialEq, Eq)]
pub enum DragItem {
    File(PathBuf),
    /// The address of a web page, with its name if the source tells it. Other addresses are texts.
    Link(String, Option<String>),
    Text(String),
}

/// Shows only the kind, because names and texts are private.
impl std::fmt::Debug for DragItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::File(_) => "File",
            Self::Link(..) => "Link",
            Self::Text(_) => "Text",
        })
    }
}

/// What the system can draw behind a transparent panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropKind {
    /// Refracting glass.
    Glass,
    /// Plain blur.
    Blur,
    /// Nothing, so the interface must be opaque.
    None,
}

/// Glass of a banner and of the island that it comes from, relative to the window of the banner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drops {
    pub shape: Rect,
    pub radius: f64,
    pub source: Rect,
    /// The two flow together when they are as close as this. 0 separates them.
    pub neck: f64,
    pub dark: bool,
}

/// Glass behind the visible part of a panel, in the middle of the upper edge of its window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Backdrop {
    pub width: f64,
    pub height: f64,
    pub radius: f64,
    pub dark: bool,
}
