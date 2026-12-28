//! Shows a video or a document in the search window, instead of the rows.

use std::{path::PathBuf, time::Duration};

use nimb_core::{layout::Rect, search::looking::clock};
use nimb_shell::{Document, Player};
use nimb_ui::{SearchRow, SearchView, SearchWindow as Window};
use slint::{ComponentHandle, Model, Timer};

/// The time of a video that plays is shown so often. Otherwise nothing runs.
pub const TICK: Duration = Duration::from_millis(200);

pub struct Preview {
    pub path: PathBuf,
    /// The seconds when a video shows what was typed.
    times: Vec<u32>,
    what: What,
    pub tick: Timer,
}

enum What {
    Video(Player),
    Document(Document),
}

impl Preview {
    /// `None` if this computer cannot show it. `times` are those of a video, and `tile` is the one
    /// to begin with.
    pub fn open(
        window: &Window,
        path: PathBuf,
        is_video: bool,
        row: SearchRow,
        (times, tile): (Vec<u32>, usize),
    ) -> Option<Self> {
        let native = window.window();
        let what = if is_video {
            Player::new(native, &path).map(What::Video)
        } else {
            Document::new(native, &path).map(What::Document)
        }?;
        window.set_view(if is_video { SearchView::Video } else { SearchView::Document });
        window.set_preview(row);
        window.set_playing(false);
        let preview = Self { path, times, what, tick: Timer::default() };
        preview.place(window);
        preview.go_to(window, tile);
        Some(preview)
    }

    /// Puts it where the window has room for it.
    pub fn place(&self, window: &Window) {
        let (x, y) = (window.get_stage_x().into(), window.get_stage_y().into());
        let (width, height) = (window.get_stage_wide().into(), window.get_stage_high().into());
        let (rect, radius) = (Rect { x, y, width, height }, window.get_stage_radius().into());
        match &self.what {
            What::Video(player) => player.place(rect, radius),
            What::Document(document) => document.place(rect, radius),
        }
    }

    pub fn mute(&self) {
        if let What::Video(player) = &self.what {
            player.set_muted(true);
        }
    }

    /// To one of the times.
    pub fn go_to(&self, window: &Window, tile: usize) {
        let second = self.times.get(tile).copied().unwrap_or(0);
        if tile < self.times.len() {
            window.set_tile(tile.try_into().unwrap_or(0));
        }
        self.seek(window, second.into());
    }

    /// To a place from 0 to 1.
    pub fn seek_to(&self, window: &Window, place: f32) {
        if let Some(length) = self.length(window) {
            self.seek(window, length * f64::from(place));
        }
    }

    fn seek(&self, window: &Window, second: f64) {
        if let What::Video(player) = &self.what {
            player.seek(second);
            self.tell(window, second);
        }
    }

    /// The number of the time after or before the one that is chosen.
    pub fn next(&self, window: &Window, step: i32) -> Option<usize> {
        let next = usize::try_from(window.get_tile() + step).ok()?;
        (next < self.times.len()).then_some(next)
    }

    /// Whether it plays now.
    pub fn toggle(&self, window: &Window) -> bool {
        let What::Video(player) = &self.what else { return false };
        let plays = !player.is_playing();
        if plays && self.length(window).is_some_and(|length| player.time() >= length - 0.3) {
            player.seek(0.0);
        }
        player.play(plays);
        window.set_playing(plays);
        plays
    }

    /// Shows the time, and says whether it still plays.
    pub fn follow(&self, window: &Window) -> bool {
        let What::Video(player) = &self.what else { return false };
        self.tell(window, player.time());
        let plays = player.is_playing();
        window.set_playing(plays);
        plays
    }

    /// The second that is shown now.
    pub fn second(&self) -> u32 {
        match &self.what {
            What::Video(player) => player.time() as u32,
            What::Document(_) => 0,
        }
    }

    fn length(&self, window: &Window) -> Option<f64> {
        let What::Video(player) = &self.what else { return None };
        // The system needs a moment for it, and the base knows it already if there are times.
        player.length().or_else(|| {
            let tile = window.get_preview().tiles.row_data(self.times.len().checked_sub(1)?)?;
            let last = f64::from(*self.times.last()?);
            (tile.place > 0.0).then(|| last / f64::from(tile.place))
        })
    }

    fn tell(&self, window: &Window, second: f64) {
        window.set_time(clock(second as u32).into());
        if let Some(length) = self.length(window) {
            window.set_length(clock(length as u32).into());
            window.set_place((second / length) as f32);
        } else {
            window.set_length("".into());
            window.set_place(0.0);
        }
    }
}
