use std::sync::Arc;
use std::time::{Duration, Instant};

/// What is playing now.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Often arrives a moment after the title, as a separate change.
    pub artwork: Option<Artwork>,
    pub playing: bool,
    /// Playback position at `updated_at`. Use [`MediaState::position_at`] to draw progress.
    pub position: Option<Duration>,
    /// `None` for live streams.
    pub duration: Option<Duration>,
    /// Bundle identifier on macOS, application user model ID on Windows.
    pub source_app: String,
    pub updated_at: Instant,
    /// Playback speed, where 1.0 is normal. Zero while paused.
    pub rate: f64,
}

impl MediaState {
    /// Position at a given moment, so the interface can move a progress bar without new events.
    pub fn position_at(&self, now: Instant) -> Option<Duration> {
        self.position.map(|position| {
            advance(
                position,
                now.saturating_duration_since(self.updated_at),
                self.rate,
                self.duration,
            )
        })
    }
}

/// An encoded image as the player supplied it.
#[derive(Clone, PartialEq, Eq)]
pub struct Artwork {
    /// Shared, so copies of the state do not copy the image.
    pub data: Arc<[u8]>,
    pub mime: String,
}

impl Artwork {
    /// Trusts the image signature first, because players often report a wrong or empty type.
    pub(crate) fn new(data: Arc<[u8]>, reported_mime: Option<&str>) -> Option<Self> {
        if data.is_empty() {
            return None;
        }
        let mime = sniff(&data)
            .or(reported_mime.filter(|mime| !mime.is_empty()))
            .unwrap_or("application/octet-stream")
            .to_owned();
        Some(Self { data, mime })
    }
}

impl std::fmt::Debug for Artwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Artwork({}, {} bytes)", self.mime, self.data.len())
    }
}

fn sniff(data: &[u8]) -> Option<&'static str> {
    match data {
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        [b'B', b'M', ..] => Some("image/bmp"),
        _ => None,
    }
}

/// Moves a position forward by `elapsed` of real time and keeps it inside the track.
pub(crate) fn advance(
    position: Duration,
    elapsed: Duration,
    rate: f64,
    duration: Option<Duration>,
) -> Duration {
    let seconds = position.as_secs_f64() + elapsed.as_secs_f64() * rate;
    let moved = Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or(position);
    duration.map_or(moved, |duration| moved.min(duration))
}

/// Knows the position between two reports of the player.
#[derive(Default)]
pub(crate) struct Progress {
    anchor: Option<(Duration, Instant)>,
}

impl Progress {
    pub fn report(&mut self, position: Option<Duration>, now: Instant) {
        self.anchor = position.map(|position| (position, now));
    }

    /// Call when the rate changes without a new report, for example on a pause. The position
    /// reached at the old rate becomes the new starting point.
    #[cfg_attr(target_os = "linux", allow(dead_code, reason = "the players there are asked again"))]
    pub fn change_rate(&mut self, old_rate: f64, duration: Option<Duration>, now: Instant) {
        self.report(self.position(old_rate, duration, now), now);
    }

    pub fn position(
        &self,
        rate: f64,
        duration: Option<Duration>,
        now: Instant,
    ) -> Option<Duration> {
        self.anchor.map(|(position, at)| {
            advance(position, now.saturating_duration_since(at), rate, duration)
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample(now: Instant) -> MediaState {
        MediaState {
            title: "Title".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            artwork: None,
            playing: true,
            position: Some(Duration::from_secs(10)),
            duration: Some(Duration::from_secs(60)),
            source_app: "app".into(),
            updated_at: now,
            rate: 1.0,
        }
    }

    #[test]
    fn position_moves_with_the_playback_rate() {
        let now = Instant::now();
        let later = now + Duration::from_secs(4);
        let mut state = sample(now);
        assert_eq!(state.position_at(later), Some(Duration::from_secs(14)));
        state.rate = 1.5;
        assert_eq!(state.position_at(later), Some(Duration::from_secs(16)));
        state.rate = 0.0;
        assert_eq!(state.position_at(later), Some(Duration::from_secs(10)));
    }

    #[test]
    fn position_stays_inside_the_track() {
        let now = Instant::now();
        let mut state = sample(now);
        assert_eq!(state.position_at(now + Duration::from_secs(500)), state.duration);
        state.rate = -1.0;
        assert_eq!(state.position_at(now + Duration::from_secs(500)), Some(Duration::ZERO));
        state.position = None;
        assert_eq!(state.position_at(now), None);
    }

    #[test]
    fn a_pause_keeps_the_position_reached() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut progress = Progress::default();
        progress.report(Some(Duration::from_secs(10)), start);
        progress.change_rate(1.0, None, after(5));
        assert_eq!(progress.position(0.0, None, after(60)), Some(Duration::from_secs(15)));
        progress.change_rate(0.0, None, after(60));
        assert_eq!(progress.position(1.0, None, after(62)), Some(Duration::from_secs(17)));
    }

    #[test]
    fn artwork_type_comes_from_the_data() {
        let png: Arc<[u8]> = Arc::from(&[0x89, b'P', b'N', b'G', 13, 10][..]);
        let unknown: Arc<[u8]> = Arc::from(&[1, 2, 3][..]);
        let mime = |data: &Arc<[u8]>, reported| {
            Artwork::new(data.clone(), reported).map(|artwork| artwork.mime)
        };
        assert_eq!(mime(&png, Some("image/jpeg")).as_deref(), Some("image/png"));
        assert_eq!(mime(&unknown, Some("image/avif")).as_deref(), Some("image/avif"));
        assert_eq!(mime(&unknown, Some("")).as_deref(), Some("application/octet-stream"));
        assert_eq!(mime(&Arc::from(&[][..]), Some("image/png")), None);
    }
}
