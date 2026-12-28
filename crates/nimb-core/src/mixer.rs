//! The sound of single programs: how loud each one is, where it plays, and when it is left alone.
//! The system plays, this only decides.

use serde::{Deserialize, Serialize};

/// Percent of a program that nobody has changed.
pub const USUAL: u32 = 100;
/// More only makes the quiet parts loud as well.
pub const MOST: u32 = 400;
/// So many silent programs stay in the list.
const PLAYED: usize = 8;

/// How long a change is kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Remember {
    #[default]
    Always,
    /// Until the program ends.
    WhileOpen,
    /// Until it falls silent.
    Never,
}

/// What happens to a program whose headphones are gone while it plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lost {
    /// Nobody else hears what was meant for one pair of ears.
    #[default]
    Silent,
    Everywhere,
}

/// A device that the user has chosen for a program. The name is for the time when it is away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
}

/// What the user has changed about one program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Change {
    /// The bundle identifier on macOS, the path of the executable file on Windows.
    pub id: String,
    pub name: String,
    pub percent: u32,
    pub muted: bool,
    /// Without one it plays wherever it would.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Place>,
    /// Also while it uses the microphone.
    pub in_calls: bool,
}

impl Default for Change {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            percent: USUAL,
            muted: false,
            output: None,
            in_calls: false,
        }
    }
}

impl Change {
    pub fn new(id: &str, name: &str) -> Self {
        Self { id: id.into(), name: name.into(), ..Self::default() }
    }

    /// Whether it sounds different from what the program does by itself.
    pub fn is_heard(&self) -> bool {
        self.percent != USUAL || self.muted || self.output.is_some()
    }

    fn is_empty(&self) -> bool {
        !self.is_heard() && !self.in_calls
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Mixer {
    /// Programs are in the list, and their sound can be changed.
    pub programs: bool,
    /// Percent at the end of the slider.
    pub limit: u32,
    pub remember: Remember,
    /// Also while a program uses the microphone.
    pub in_calls: bool,
    pub lost: Lost,
    /// The line of the microphone below the programs.
    pub microphone: bool,
    /// Its level goes back when a program turns it down.
    pub hold_microphone: bool,
    pub changed: Vec<Change>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            programs: true,
            limit: 200,
            remember: Remember::default(),
            in_calls: false,
            lost: Lost::default(),
            microphone: true,
            hold_microphone: false,
            changed: Vec::new(),
        }
    }
}

impl Mixer {
    /// A file can say anything.
    pub fn limit(&self) -> u32 {
        self.limit.clamp(USUAL, MOST)
    }

    pub fn change(&self, id: &str) -> Option<&Change> {
        self.changed.iter().find(|change| change.id == id)
    }

    /// Whether there is anything to go back from.
    pub fn is_changed(&self) -> bool {
        self.changed.iter().any(Change::is_heard)
    }

    /// Changes one program, and forgets it when nothing is left of the change.
    pub fn edit(&mut self, id: &str, name: &str, edit: impl FnOnce(&mut Change)) {
        let place = self.changed.iter().position(|change| change.id == id).unwrap_or_else(|| {
            self.changed.push(Change::new(id, name));
            self.changed.len() - 1
        });
        if let Some(change) = self.changed.get_mut(place) {
            if !name.is_empty() {
                change.name = name.into();
            }
            edit(change);
            change.percent = change.percent.min(MOST);
            if change.is_empty() {
                self.changed.remove(place);
            }
        }
    }

    /// A level that the user has chosen is also meant to be heard.
    pub fn set_percent(&mut self, id: &str, name: &str, percent: u32) {
        self.edit(id, name, |change| {
            change.percent = percent;
            change.muted = false;
        });
    }

    /// Everything sounds as before. Returns what brings it back.
    pub fn reset(&mut self) -> Vec<Change> {
        let before = self.changed.clone();
        for change in &mut self.changed {
            *change = Change { in_calls: change.in_calls, ..Change::new(&change.id, &change.name) };
        }
        self.changed.retain(|change| !change.is_empty());
        before
    }

    /// Forgets what is not to be kept. `open` are the programs that run, `playing` those that are
    /// heard. Returns whether anything has gone.
    pub fn forget(&mut self, open: &[&str], playing: &[&str]) -> bool {
        let before = self.changed.len();
        let kept = match self.remember {
            Remember::Always => return false,
            Remember::WhileOpen => open,
            Remember::Never => playing,
        };
        self.changed.retain(|change| kept.contains(&change.id.as_str()));
        self.changed.len() != before
    }

    /// What to do with a program now.
    pub fn decide(&self, change: &Change, now: Now) -> Decision {
        let here = change.output.as_ref().filter(|_| now.output_here);
        let away = change.output.is_some() && !now.output_here;
        let output = here.map(|place| place.id.clone());
        if !change.is_heard() {
            Decision { sound: None, state: State::Usual }
        } else if now.listens && !(change.in_calls || self.in_calls) {
            Decision { sound: None, state: State::Call }
        } else if away && now.output_lost && self.lost == Lost::Silent {
            let sound = Sound { percent: change.percent, muted: true, output: None };
            Decision { sound: Some(sound), state: State::Lost }
        } else {
            let (percent, muted) = (change.percent, change.muted);
            let state = if away { State::Away } else { State::Usual };
            let own = output.is_some() || muted || percent != USUAL;
            Decision { sound: own.then_some(Sound { percent, muted, output }), state }
        }
    }
}

/// What a program does, and what has become of its device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Now {
    /// It uses the microphone.
    pub listens: bool,
    /// The device that was chosen for it is connected.
    pub output_here: bool,
    /// It was a pair of headphones, and it has gone while the program played on it.
    pub output_lost: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// Nothing leaves the program alone.
    pub sound: Option<Sound>,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sound {
    pub percent: u32,
    pub muted: bool,
    /// Without one it plays wherever it would.
    pub output: Option<String>,
}

/// What the line of a program says beside its level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Usual,
    /// It is left alone while it uses the microphone.
    Call,
    /// Its headphones have gone, and it waits without a sound.
    Lost,
    /// Its device is not connected, so it plays wherever it would.
    Away,
}

/// The ear hears steps, not amounts. Below the mark a square is close enough to it, and above it
/// the number says what happens: 200 is twice as strong.
pub fn gain(percent: u32) -> f32 {
    let share = percent.min(MOST) as f32 / USUAL as f32;
    if percent < USUAL { share * share } else { share }
}

/// Who plays and who has played, by identifier. Nothing of it is stored.
#[derive(Debug, Default)]
pub struct Programs {
    /// The latest one last, both of them.
    playing: Vec<String>,
    played: Vec<String>,
    /// While somebody looks at the list, its lines stay where they are.
    shown: Option<Vec<String>>,
}

impl Programs {
    /// Returns the ones that have just begun.
    pub fn follow(&mut self, playing: &[&str]) -> Vec<String> {
        self.playing.retain(|id| playing.contains(&id.as_str()));
        let new: Vec<String> = playing
            .iter()
            .filter(|id| !self.playing.iter().any(|known| known == *id))
            .map(|id| (*id).to_owned())
            .collect();
        for id in &new {
            self.playing.push(id.clone());
            self.played.retain(|known| known != id);
            self.played.push(id.clone());
        }
        // Those that play do not count, or a silent one would go although there is room.
        let mut silent = self.played.iter().filter(|id| !self.playing.contains(id)).count();
        let playing = &self.playing;
        self.played.retain(|id| {
            let goes = silent > PLAYED && !playing.contains(id);
            silent -= usize::from(goes);
            !goes
        });
        new
    }

    pub fn plays(&self, id: &str) -> bool {
        self.playing.iter().any(|known| known == id)
    }

    pub fn close(&mut self) {
        self.shown = None;
    }

    /// The lines of the list: what plays, what has played, and what was changed at some time.
    /// The first call after [`Self::close`] sets the order, and later ones only add to the end.
    pub fn list(&mut self, changed: &[Change]) -> Vec<String> {
        let latest = self.playing.iter().rev().chain(self.played.iter().rev());
        let now = latest.chain(changed.iter().map(|change| &change.id));
        let mut lines = self.shown.take().unwrap_or_default();
        for id in now {
            if !lines.contains(id) {
                lines.push(id.clone());
            }
        }
        self.shown = Some(lines.clone());
        lines
    }
}

/// Keeps the level of the microphone where the user has put it. Without a clock of its own.
#[derive(Debug, Default)]
pub struct Hold {
    level: Option<f32>,
    /// Seconds of the last times it was put back.
    fights: Vec<u64>,
}

/// More in a minute is a quarrel with another program, and nobody would win it.
const FIGHTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Answer {
    Nothing,
    /// Another program has changed it.
    PutBack(f32),
    /// It keeps on doing so.
    GiveUp,
}

impl Hold {
    /// The user has chosen this one, or it is the one to begin with.
    pub fn keep(&mut self, level: Option<f32>) {
        self.level = level;
        self.fights.clear();
    }

    /// `now` counts seconds from anywhere.
    pub fn changed(&mut self, level: Option<f32>, now: u64) -> Answer {
        let (Some(level), Some(kept)) = (level, self.level) else { return Answer::Nothing };
        // Devices round it to steps of their own.
        if (level - kept).abs() < 0.02 {
            return Answer::Nothing;
        }
        self.fights.retain(|at| now.saturating_sub(*at) < 60);
        if self.fights.len() >= FIGHTS {
            self.level = None;
            return Answer::GiveUp;
        }
        self.fights.push(now);
        Answer::PutBack(kept)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn near(value: f32, wanted: f32) {
        assert!((value - wanted).abs() < 1e-4, "{value} is not {wanted}");
    }

    #[test]
    fn the_level_grows_without_a_jump() {
        near(gain(0), 0.0);
        near(gain(50), 0.25);
        near(gain(100), 1.0);
        near(gain(200), 2.0);
        near(gain(9_000), 4.0);
        assert!((0..MOST).all(|percent| gain(percent) < gain(percent + 1)));
        assert!((0..MOST).all(|percent| gain(percent + 1) - gain(percent) < 0.03));
    }

    fn quiet() -> Change {
        Change { percent: 50, ..Change::new("music", "Music") }
    }

    fn here() -> Now {
        Now { output_here: true, ..Now::default() }
    }

    fn headphones() -> Option<Place> {
        Some(Place { id: "ears".into(), name: "Headphones".into() })
    }

    #[test]
    fn a_program_that_nobody_changed_is_left_alone() {
        let mixer = Mixer::default();
        let nothing = Decision { sound: None, state: State::Usual };
        assert_eq!(mixer.decide(&Change::new("music", "Music"), here()), nothing);
        let in_calls = Change { in_calls: true, ..Change::new("music", "Music") };
        assert_eq!(mixer.decide(&in_calls, here()), nothing);
        let sound = Some(Sound { percent: 50, muted: false, output: None });
        assert_eq!(mixer.decide(&quiet(), here()), Decision { sound, state: State::Usual });
    }

    #[test]
    fn a_call_is_left_alone_until_the_user_says_otherwise() {
        let (mut mixer, mut change) = (Mixer::default(), quiet());
        let call = Now { listens: true, ..here() };
        assert_eq!(mixer.decide(&change, call), Decision { sound: None, state: State::Call });
        change.in_calls = true;
        assert!(mixer.decide(&change, call).sound.is_some());
        change.in_calls = false;
        mixer.in_calls = true;
        assert_eq!(mixer.decide(&change, call), mixer.decide(&change, here()));
    }

    #[test]
    fn headphones_that_go_take_the_sound_along() {
        let (mut mixer, change) = (Mixer::default(), Change { output: headphones(), ..quiet() });
        let sound = |muted, output: Option<&str>| {
            Some(Sound { percent: 50, muted, output: output.map(Into::into) })
        };
        let gone = Now { output_lost: true, ..Now::default() };
        let on_them = Decision { sound: sound(false, Some("ears")), state: State::Usual };
        assert_eq!(mixer.decide(&change, here()), on_them);
        let silent = Decision { sound: sound(true, None), state: State::Lost };
        assert_eq!(mixer.decide(&change, gone), silent);
        let everywhere = Decision { sound: sound(false, None), state: State::Away };
        assert_eq!(mixer.decide(&change, Now::default()), everywhere, "never were there");
        mixer.lost = Lost::Everywhere;
        assert_eq!(mixer.decide(&change, gone), everywhere);
        // At the usual level there is nothing left to do without them.
        let only = Change { output: headphones(), ..Change::new("music", "Music") };
        let away = Decision { sound: None, state: State::Away };
        assert_eq!(mixer.decide(&only, gone), away);
    }

    #[test]
    fn a_change_that_is_taken_back_is_forgotten() {
        let mut mixer = Mixer::default();
        mixer.set_percent("music", "Music", 40);
        mixer.edit("music", "", |change| change.muted = true);
        assert_eq!(mixer.changed.len(), 1);
        assert_eq!(mixer.change("music").unwrap().name, "Music");
        mixer.set_percent("music", "Music", 100);
        assert!(mixer.changed.is_empty(), "a level also brings the sound back");
        mixer.set_percent("music", "Music", 9_000);
        assert_eq!(mixer.change("music").unwrap().percent, MOST);
    }

    #[test]
    fn everything_goes_back_and_returns() {
        let mut mixer = Mixer::default();
        mixer.set_percent("music", "Music", 40);
        mixer.edit("call", "Call", |change| {
            change.output = headphones();
            change.in_calls = true;
        });
        let whole = mixer.changed.clone();
        let before = mixer.reset();
        assert_eq!(before, whole);
        assert!(!mixer.is_changed());
        assert!(mixer.change("call").unwrap().in_calls, "a rule is no sound");
        mixer.changed = before;
        assert!(mixer.is_changed());
    }

    #[test]
    fn changes_live_as_long_as_the_user_wants() {
        let with = |remember| {
            let changed = vec![quiet(), Change { percent: 30, ..Change::new("game", "Game") }];
            Mixer { remember, changed, ..Mixer::default() }
        };
        let after = |remember, open: &[&str], playing: &[&str]| {
            let mut mixer = with(remember);
            let forgot = mixer.forget(open, playing);
            assert_eq!(forgot, mixer.changed.len() < 2);
            mixer.changed.len()
        };
        assert_eq!(after(Remember::Always, &[], &[]), 2);
        assert_eq!(after(Remember::WhileOpen, &["music"], &[]), 1);
        assert_eq!(after(Remember::Never, &["music", "game"], &["game"]), 1);
        assert_eq!(after(Remember::Never, &["music", "game"], &["game", "music"]), 2);
    }

    #[test]
    fn the_list_begins_with_the_latest_and_then_stands_still() {
        let mut programs = Programs::default();
        assert_eq!(programs.follow(&["music"]), ["music"]);
        assert_eq!(programs.follow(&["music", "game"]), ["game"]);
        assert!(programs.follow(&["music"]).is_empty());
        let changed = [Change::new("old", "Old"), Change::new("game", "Game")];
        assert_eq!(programs.list(&changed), ["music", "game", "old"]);
        programs.follow(&["game", "browser"]);
        assert_eq!(programs.list(&changed), ["music", "game", "old", "browser"]);
        assert!(!programs.plays("music") && programs.plays("browser"));
        programs.close();
        assert_eq!(programs.list(&changed), ["browser", "game", "music", "old"]);
    }

    #[test]
    fn only_a_few_silent_programs_stay() {
        let mut programs = Programs::default();
        programs.follow(&["always"]);
        for index in 0..20 {
            programs.follow(&["always", &format!("{index}")]);
        }
        programs.follow(&["always"]);
        let list = programs.list(&[]);
        assert_eq!(list.len(), PLAYED + 1);
        assert_eq!((list[0].as_str(), list[1].as_str()), ("always", "19"));
    }

    #[test]
    fn the_microphone_goes_back_until_it_is_a_quarrel() {
        let mut hold = Hold::default();
        assert_eq!(hold.changed(Some(0.3), 0), Answer::Nothing, "nothing to keep yet");
        hold.keep(Some(0.8));
        assert_eq!(hold.changed(Some(0.81), 0), Answer::Nothing);
        for second in 0..5 {
            assert_eq!(hold.changed(Some(0.3), second), Answer::PutBack(0.8));
        }
        assert_eq!(hold.changed(Some(0.3), 5), Answer::GiveUp);
        assert_eq!(hold.changed(Some(0.3), 6), Answer::Nothing, "said once");
        hold.keep(Some(0.5));
        for minute in 0..20 {
            assert_eq!(hold.changed(Some(0.3), minute * 20), Answer::PutBack(0.5));
        }
    }
}
