//! What a player says about itself, see <https://specifications.freedesktop.org/mpris/latest/>.
//! Players take the types of the specification lightly, so a number may come in any of them.

use std::{
    collections::HashMap, ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf, time::Duration,
};

use zbus::zvariant::{self, OwnedValue, Value};

pub const ROOT: &str = "org.mpris.MediaPlayer2";
pub const PREFIX: &str = "org.mpris.MediaPlayer2.";
pub const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// The path of a track that is none.
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

pub type Values = HashMap<String, OwnedValue>;

pub fn get<'a, T>(values: &'a Values, name: &str) -> Option<T>
where
    T: TryFrom<&'a Value<'a>>,
    T::Error: Into<zvariant::Error>,
{
    values.get(name)?.downcast_ref().ok()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub playing: bool,
    /// It has neither begun nor paused.
    pub stopped: bool,
    pub rate: f64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub picture: Option<String>,
    pub track: Option<String>,
    pub position: Option<Duration>,
    pub duration: Option<Duration>,
}

impl Default for Info {
    fn default() -> Self {
        Self {
            playing: false,
            stopped: true,
            rate: 1.0,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            picture: None,
            track: None,
            position: None,
            duration: None,
        }
    }
}

impl Info {
    pub fn read(values: &Values) -> Self {
        let status = get::<&str>(values, "PlaybackStatus").unwrap_or_default();
        let about = values.get("Metadata").and_then(|about| about.try_clone().ok());
        let about: Values = about.and_then(|about| about.try_into().ok()).unwrap_or_default();
        let text = |name: &str| about.get(name).map(|value| text_of(value)).unwrap_or_default();
        let some = |text: String| Some(text).filter(|text| !text.is_empty());
        let time = |value: &OwnedValue| u64::try_from(number(value)?).ok();
        Self {
            playing: status == "Playing",
            stopped: !matches!(status, "Playing" | "Paused"),
            rate: get(values, "Rate").filter(|rate: &f64| *rate > 0.0).unwrap_or(1.0),
            title: text("xesam:title"),
            artist: text("xesam:artist"),
            album: text("xesam:album"),
            picture: some(text("mpris:artUrl")),
            track: some(text("mpris:trackid")).filter(|track| track != NO_TRACK),
            position: values.get("Position").and_then(time).map(Duration::from_micros),
            duration: about
                .get("mpris:length")
                .and_then(time)
                .filter(|length| *length > 0)
                .map(Duration::from_micros),
        }
    }

    /// A browser has a name on the bus also when nothing plays in it.
    pub fn is_something(&self) -> bool {
        self.playing || !self.stopped && !self.title.is_empty()
    }
}

fn text_of(value: &Value<'_>) -> String {
    match value {
        Value::Str(text) => text.as_str().to_owned(),
        Value::ObjectPath(path) => path.as_str().to_owned(),
        Value::Value(inner) => text_of(inner),
        // Several artists.
        Value::Array(all) => {
            let all: Vec<_> = all.iter().map(text_of).filter(|text| !text.is_empty()).collect();
            all.join(", ")
        }
        _ => String::new(),
    }
}

fn number(value: &Value<'_>) -> Option<i64> {
    match value {
        Value::I64(number) => Some(*number),
        Value::U64(number) => i64::try_from(*number).ok(),
        Value::I32(number) => Some((*number).into()),
        Value::U32(number) => Some((*number).into()),
        Value::F64(number) => Some(*number as i64),
        Value::Str(text) => text.as_str().parse().ok(),
        Value::Value(inner) => number(inner),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    File(PathBuf),
}

/// `None` if it is somewhere else than on this computer.
pub fn file_of(address: &str) -> Option<Picture> {
    let path = match address.strip_prefix("file://") {
        // Between the slashes there may be the name of this computer.
        Some(rest) => &rest[rest.find('/')?..],
        None if address.starts_with('/') => return Some(Picture::File(address.into())),
        None => return None,
    };
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, after @ ..] = rest {
        let code = after.get(..2).filter(|_| *first == b'%');
        let code = code.and_then(|code| std::str::from_utf8(code).ok());
        match code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            None => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    Some(Picture::File(OsString::from_vec(bytes).into()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use zbus::zvariant::ObjectPath;

    use super::*;

    fn owned<'a>(value: impl Into<Value<'a>>) -> OwnedValue {
        value.into().try_to_owned().unwrap()
    }

    fn player(status: &str, about: HashMap<&str, Value<'_>>) -> Values {
        HashMap::from([
            ("PlaybackStatus".to_owned(), owned(status)),
            ("Position".to_owned(), owned(12_500_000_i64)),
            ("Metadata".to_owned(), owned(about)),
        ])
    }

    #[test]
    fn a_track_is_read() {
        let about = HashMap::from([
            ("xesam:title", Value::from("Title")),
            ("xesam:artist", Value::from(vec!["One", "Two"])),
            ("xesam:album", Value::from("Album")),
            ("mpris:length", Value::from(60_000_000_i64)),
            ("mpris:trackid", Value::from(ObjectPath::try_from("/track/1").unwrap())),
            ("mpris:artUrl", Value::from("file:///tmp/cover.png")),
        ]);
        let info = Info::read(&player("Playing", about));
        assert_eq!((&*info.title, &*info.artist, &*info.album), ("Title", "One, Two", "Album"));
        assert_eq!(info.position, Some(Duration::from_millis(12_500)));
        assert_eq!(info.duration, Some(Duration::from_secs(60)));
        assert_eq!(info.track.as_deref(), Some("/track/1"));
        assert_eq!(info.picture.as_deref(), Some("file:///tmp/cover.png"));
        assert!(info.playing && info.is_something() && info.rate == 1.0);
    }

    #[test]
    fn types_that_are_not_right_are_read_too() {
        let about = HashMap::from([
            ("xesam:title", Value::from("Title")),
            ("xesam:artist", Value::from("One")),
            ("mpris:length", Value::from(60_000_000_u64)),
            ("mpris:trackid", Value::from(NO_TRACK)),
        ]);
        let info = Info::read(&player("Paused", about));
        assert_eq!((&*info.artist, info.duration), ("One", Some(Duration::from_secs(60))));
        assert_eq!(info.track, None);
        assert!(!info.playing && info.is_something());
    }

    #[test]
    fn a_silent_browser_is_not_a_player() {
        assert!(!Info::read(&player("Stopped", HashMap::new())).is_something());
        assert!(!Info::read(&player("Paused", HashMap::new())).is_something());
        assert!(!Info::read(&Values::new()).is_something());
    }

    #[test]
    fn a_picture_is_a_file_or_nothing() {
        let file = |path: &str| Some(Picture::File(path.into()));
        assert_eq!(file_of("file:///tmp/a%20b%D0%B9.png"), file("/tmp/a b\u{439}.png"));
        assert_eq!(file_of("file://localhost/tmp/100%.png"), file("/tmp/100%.png"));
        assert_eq!(file_of("/tmp/cover.png"), file("/tmp/cover.png"));
        assert_eq!(file_of("https://example.com/cover.png"), None);
        assert_eq!(file_of("file://"), None);
    }
}
