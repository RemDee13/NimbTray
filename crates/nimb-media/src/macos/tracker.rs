//! Rebuilds the full state from the adapter's stream of JSON lines.
//!
//! A line holds either everything (`"diff": false`) or only what changed, where `null` removes a
//! field. Times are in microseconds and `elapsedTimeMicros` was true at `timestampEpochMicros`.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value};

use crate::state::{Progress, advance};
use crate::{Artwork, MediaState};

/// The same moment on both clocks: players use wall time, the interface needs a steady one.
#[derive(Clone, Copy)]
pub struct Now {
    pub wall: SystemTime,
    pub steady: Instant,
}

impl Now {
    pub fn read() -> Self {
        Self { wall: SystemTime::now(), steady: Instant::now() }
    }
}

#[derive(Default)]
pub struct Tracker {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    artwork: Option<Arc<[u8]>>,
    artwork_mime: Option<String>,
    bundle: Option<String>,
    parent_bundle: Option<String>,
    playing: bool,
    reported_rate: Option<f64>,
    duration: Option<Duration>,
    elapsed: Option<Duration>,
    timestamp: Option<Duration>,
    progress: Progress,
}

impl Tracker {
    /// Returns the new state, or `None` if the line is not a data message.
    pub fn apply(&mut self, line: &[u8], now: Now) -> Option<Option<MediaState>> {
        let mut message: Value = serde_json::from_slice(line).ok()?;
        if message.get("type")?.as_str()? != "data" {
            return None;
        }
        let diff = message.get("diff")?.as_bool()?;
        let Value::Object(payload) = message.get_mut("payload")?.take() else { return None };

        if !diff {
            *self = Self::default();
        }
        let old_rate = self.rate();
        let moved = !diff
            || payload.contains_key("elapsedTimeMicros")
            || payload.contains_key("timestampEpochMicros");
        let resumed = payload.get("playing") == Some(&Value::Bool(true));
        if resumed && !payload.contains_key("playbackRate") && self.reported_rate == Some(0.0) {
            // The zero belongs to the pause. The real rate follows in the next message.
            self.reported_rate = None;
        }
        self.merge(payload);
        if moved {
            let position = self.elapsed.map(|elapsed| self.reported_position(elapsed, now));
            self.progress.report(position, now.steady);
        } else if self.rate() != old_rate {
            self.progress.change_rate(old_rate, self.duration, now.steady);
        }
        Some(self.state(now))
    }

    fn merge(&mut self, payload: Map<String, Value>) {
        for (key, value) in payload {
            match key.as_str() {
                "title" => self.title = text(value),
                "artist" => self.artist = text(value),
                "album" => self.album = text(value),
                "bundleIdentifier" => self.bundle = text(value),
                "parentApplicationBundleIdentifier" => self.parent_bundle = text(value),
                "artworkMimeType" => self.artwork_mime = text(value),
                "artworkData" => {
                    self.artwork = value
                        .as_str()
                        .and_then(|encoded| STANDARD.decode(encoded).ok())
                        .map(Arc::from);
                }
                "playing" => self.playing = value.as_bool().unwrap_or(false),
                "playbackRate" => self.reported_rate = value.as_f64(),
                "durationMicros" => self.duration = micros(&value).filter(|time| !time.is_zero()),
                "elapsedTimeMicros" => self.elapsed = micros(&value),
                "timestampEpochMicros" => self.timestamp = micros(&value),
                _ => {}
            }
        }
    }

    fn rate(&self) -> f64 {
        if self.playing { self.reported_rate.unwrap_or(1.0) } else { 0.0 }
    }

    fn reported_position(&self, elapsed: Duration, now: Now) -> Duration {
        let age = self
            .timestamp
            .and_then(|timestamp| now.wall.duration_since(UNIX_EPOCH + timestamp).ok())
            .unwrap_or_default();
        advance(elapsed, age, self.rate(), self.duration)
    }

    fn state(&self, now: Now) -> Option<MediaState> {
        let title = self.title.clone().filter(|title| !title.is_empty())?;
        let rate = self.rate();
        Some(MediaState {
            title,
            artist: self.artist.clone().unwrap_or_default(),
            album: self.album.clone().unwrap_or_default(),
            artwork: self
                .artwork
                .clone()
                .and_then(|data| Artwork::new(data, self.artwork_mime.as_deref())),
            playing: self.playing,
            position: self.progress.position(rate, self.duration, now.steady),
            duration: self.duration,
            // Safari, for example, plays through a helper process of its own.
            source_app: self
                .parent_bundle
                .clone()
                .or_else(|| self.bundle.clone())
                .unwrap_or_default(),
            updated_at: now.steady,
            rate,
        })
    }
}

fn text(value: Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text),
        _ => None,
    }
}

fn micros(value: &Value) -> Option<Duration> {
    Duration::try_from_secs_f64(value.as_f64()? / 1e6).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Output of the real helper on macOS 27.2.1 with a silent test player: start, artwork,
    /// pause, resume, next track, seek to 42 s, player quits.
    const SESSION: &str = include_str!("testdata/session.jsonl");

    struct Clock {
        start: Instant,
    }

    impl Clock {
        fn new() -> Self {
            Self { start: Instant::now() }
        }

        /// A moment given as wall time in microseconds, relative to the start of the recording.
        fn at(&self, epoch_micros: u64) -> Now {
            let wall = Duration::from_micros(epoch_micros);
            let since_start = wall.saturating_sub(Duration::from_micros(1_798_224_443_000_000));
            Now { wall: UNIX_EPOCH + wall, steady: self.start + since_start }
        }
    }

    fn apply(tracker: &mut Tracker, line: &str, now: Now) -> Option<MediaState> {
        tracker.apply(line.as_bytes(), now).expect("a data message")
    }

    fn playing(tracker: &mut Tracker, line: &str, now: Now) -> MediaState {
        apply(tracker, line, now).expect("a track")
    }

    fn millis(state: &MediaState) -> u128 {
        state.position.expect("a position").as_millis()
    }

    #[test]
    fn a_recorded_session_is_followed_to_the_end() {
        let clock = Clock::new();
        let mut tracker = Tracker::default();
        let lines: Vec<_> = SESSION.lines().collect();
        let [first, tracks @ .., last] = lines.as_slice() else { panic!("an empty recording") };
        assert_eq!(apply(&mut tracker, first, clock.at(1_798_224_443_000_000)), None);

        let mut tracks = tracks.iter();
        let mut next =
            |epoch| playing(&mut tracker, tracks.next().expect("one more line"), clock.at(epoch));

        let started = next(1_798_224_443_320_893);
        assert_eq!(started.title, "Track 0 «Тест» \"q\" 🎵");
        assert_eq!((started.artist.as_str(), started.album.as_str()), ("Artist 0", "Album"));
        assert_eq!(started.source_app, "local.nimb.testplayer");
        assert_eq!(started.duration, Some(Duration::from_millis(200_500)));
        assert_eq!((started.playing, started.rate, started.artwork.is_none()), (true, 1.0, true));
        assert_eq!(millis(&started), 112);

        let with_artwork = next(1_798_224_443_420_893);
        let artwork = with_artwork.artwork.expect("artwork");
        assert_eq!(artwork.mime, "image/jpeg");
        assert_eq!(artwork.data[..3], [0xFF, 0xD8, 0xFF]);

        // The pause arrives without a position, so the calculated one is kept.
        let paused = next(1_798_224_444_220_893);
        assert_eq!((paused.playing, paused.rate), (false, 0.0));
        assert_eq!(millis(&paused), 1_012);
        // Then the player corrects it.
        assert_eq!(millis(&next(1_798_224_444_320_893)), 885);

        let resumed = next(1_798_224_444_668_549);
        assert_eq!((resumed.playing, resumed.rate), (true, 1.0));
        assert_eq!(millis(&resumed), 885);
        assert_eq!(millis(&next(1_798_224_444_768_549)), 985);

        let second = next(1_798_224_445_675_119);
        assert_eq!((second.artist.as_str(), second.artwork), ("Artist 1", None));
        assert!(next(1_798_224_445_775_119).artwork.is_some());
        assert_eq!(millis(&next(1_798_224_446_863_351)), 42_100);
        assert_eq!(tracks.next(), None);
        assert_eq!(apply(&mut tracker, last, clock.at(1_798_224_448_000_000)), None);
    }

    #[test]
    fn null_removes_a_field() {
        let now = Now::read();
        let mut tracker = Tracker::default();
        let full = r#"{"type":"data","diff":false,"payload":{"title":"T","artist":"A","durationMicros":5e6}}"#;
        let diff = r#"{"type":"data","diff":true,"payload":{"artist":null,"durationMicros":null}}"#;
        assert_eq!(playing(&mut tracker, full, now).artist, "A");
        let state = playing(&mut tracker, diff, now);
        assert_eq!((state.title.as_str(), state.artist.as_str(), state.duration), ("T", "", None));
        assert_eq!(state.position, None);
    }

    #[test]
    fn the_parent_application_is_the_source() {
        let line = r#"{"type":"data","diff":false,"payload":{"title":"T","playing":true,"bundleIdentifier":"com.apple.WebKit.GPU","parentApplicationBundleIdentifier":"com.apple.Safari"}}"#;
        let state = playing(&mut Tracker::default(), line, Now::read());
        assert_eq!(state.source_app, "com.apple.Safari");
    }

    #[test]
    fn odd_values_do_not_break_the_stream() {
        let now = Now::read();
        let mut tracker = Tracker::default();
        for line in ["", "null", "not json", "{\"type\":\"other\"}", "{\"type\":\"data\"}"] {
            assert_eq!(tracker.apply(line.as_bytes(), now), None, "{line}");
        }
        let odd = r#"{"type":"data","diff":false,"payload":{"title":"T","artist":7,"playing":true,"durationMicros":0,"elapsedTimeMicros":-5,"timestampEpochMicros":9e18,"artworkData":"***"}}"#;
        let state = playing(&mut tracker, odd, now);
        assert_eq!((state.artist.as_str(), state.duration, state.position), ("", None, None));
        assert_eq!(state.artwork, None);
        let untitled = r#"{"type":"data","diff":false,"payload":{"title":"","playing":true}}"#;
        assert_eq!(apply(&mut tracker, untitled, now), None);
    }
}
