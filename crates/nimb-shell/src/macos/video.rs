//! Frames of the videos of the user, and a player below the interface of a window.

use std::path::Path;

use nimb_core::layout::Rect;
use objc2::{
    MainThreadMarker, MainThreadOnly,
    rc::{Retained, autoreleasepool},
};
use objc2_app_kit::{NSColor, NSView};
use objc2_av_foundation::{
    AVAssetImageGenerator, AVLayerVideoGravityResizeAspect, AVPlayer, AVPlayerLayer, AVURLAsset,
};
use objc2_core_foundation::CGSize;
use objc2_core_media::CMTime;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSURL};
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::{picture, window};

/// The times of a video, in parts of a second.
const SCALE: i32 = 600;

/// Whether [`video_frame`] and [`Player`] work.
pub const PLAYS_VIDEOS: bool = true;

/// What a video shows at this second, cut to `size` as `cover` does it. Safe to call on any
/// thread.
pub fn video_frame(
    path: &Path,
    second: f64,
    size: (u32, u32),
    radius: f64,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    autoreleasepool(|_| {
        let address = NSURL::from_file_path(path)?;
        // A frame that is a little larger than needed looks better than one that is too small.
        let side = f64::from(size.0.max(size.1)) * 1.8;
        // SAFETY: the address is that of a file, nobody else has the generator, and the place for
        // the time of the frame may be missing.
        let frame = unsafe {
            let asset = AVURLAsset::assetWithURL(&address);
            let frames = AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset);
            frames.setMaximumSize(CGSize::new(side, side));
            frames.setAppliesPreferredTrackTransform(true);
            let near = CMTime::with_seconds(0.5, SCALE);
            frames.setRequestedTimeToleranceBefore(near);
            frames.setRequestedTimeToleranceAfter(near);
            let time = CMTime::with_seconds(second, SCALE);
            #[expect(deprecated, reason = "the other one answers on a thread of the system")]
            frames.copyCGImageAtTime_actualTime_error(time, std::ptr::null_mut())
        };
        picture::fill(&*frame.ok()?, size, radius)
    })
}

/// Plays a video below the interface of a window, which has a hole there. It ends when this is
/// dropped.
pub struct Player {
    player: Retained<AVPlayer>,
    view: Retained<NSView>,
    container: Retained<NSView>,
}

impl Player {
    /// It stands still until [`Player::play`].
    pub fn new(window: &slint::Window, path: &Path) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let host = window::find(window)?;
        let address = NSURL::from_file_path(path)?;
        let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        // SAFETY: the address is that of a file, and the constant is set by the system before any
        // code runs.
        let (player, layer) = unsafe {
            let player = AVPlayer::playerWithURL(&address, mtm);
            let layer = AVPlayerLayer::playerLayerWithPlayer(Some(&player));
            if let Some(gravity) = AVLayerVideoGravityResizeAspect {
                layer.setVideoGravity(gravity);
            }
            (player, layer)
        };
        layer.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
        layer.setMasksToBounds(true);
        // In this order the view leaves the layer to us.
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        let container = host.lay_below(&view);
        Some(Self { player, view, container })
    }

    /// `rect` is measured from the upper left corner of the window.
    pub fn place(&self, rect: Rect, radius: f64) {
        let bounds = self.container.bounds();
        let origin = NSPoint::new(rect.x, bounds.size.height - rect.y - rect.height);
        self.view.setFrame(NSRect::new(origin, NSSize::new(rect.width, rect.height)));
        if let Some(layer) = self.view.layer() {
            layer.setCornerRadius(radius);
        }
    }

    pub fn play(&self, on: bool) {
        // SAFETY: the player lives, and this is the main thread, where it was made.
        unsafe { if on { self.player.play() } else { self.player.pause() } }
    }

    pub fn set_muted(&self, muted: bool) {
        // SAFETY: as in `play`.
        unsafe { self.player.setMuted(muted) };
    }

    /// False at the end too.
    pub fn is_playing(&self) -> bool {
        // SAFETY: as in `play`.
        unsafe { self.player.rate() != 0.0 }
    }

    pub fn seek(&self, second: f64) {
        // SAFETY: as in `play`, and the times are plain numbers.
        unsafe {
            let exactly = CMTime::with_seconds(0.0, SCALE);
            let time = CMTime::with_seconds(second.max(0.0), SCALE);
            self.player.seekToTime_toleranceBefore_toleranceAfter(time, exactly, exactly);
        }
    }

    /// In seconds. `None` until the system has opened it, and for one without an end.
    pub fn length(&self) -> Option<f64> {
        // SAFETY: as in `play`.
        let seconds = unsafe { self.player.currentItem()?.duration().seconds() };
        (seconds.is_finite() && seconds > 0.0).then_some(seconds)
    }

    /// Seconds from the beginning.
    pub fn time(&self) -> f64 {
        // SAFETY: as in `play`.
        let seconds = unsafe { self.player.currentTime().seconds() };
        if seconds.is_finite() { seconds.max(0.0) } else { 0.0 }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.play(false);
        self.view.removeFromSuperview();
    }
}
