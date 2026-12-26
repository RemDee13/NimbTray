//! Round pieces of glass that flow together where they are close to each other.

use nimb_core::layout::Rect;
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSGlassEffectContainerView, NSGlassEffectView, NSGlassEffectViewStyle, NSView,
    NSWindowOrderingMode,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{backdrop::NativeBackdrop, backdrop_kind, view::SurfaceView};
use crate::BackdropKind;

/// Pieces that are closer than this become one.
const REACH: f64 = 14.0;

pub(super) enum NativeBubbles {
    Flowing {
        container: Retained<NSGlassEffectContainerView>,
        pieces: Vec<Retained<NSGlassEffectView>>,
    },
    /// Before macOS 26 every piece is blurred by itself.
    Blur(Vec<NativeBackdrop>),
}

impl NativeBubbles {
    /// `None` where the interface has to be opaque.
    pub(super) fn new(
        mtm: MainThreadMarker,
        parent: &NSView,
        surface: &SurfaceView,
        count: usize,
    ) -> Option<Self> {
        if backdrop_kind() != BackdropKind::Glass {
            let blur = || NativeBackdrop::new(mtm, parent, surface);
            return (0..count).map(|_| blur()).collect::<Option<_>>().map(Self::Blur);
        }
        let container = NSGlassEffectContainerView::new(mtm);
        let content = NSView::initWithFrame(NSView::alloc(mtm), parent.bounds());
        let piece = |_| {
            let glass = NSGlassEffectView::new(mtm);
            glass.setStyle(NSGlassEffectViewStyle::Regular);
            glass.setHidden(true);
            content.addSubview(&glass);
            glass
        };
        let pieces = (0..count).map(piece).collect();
        container.setFrame(parent.bounds());
        container.setSpacing(REACH);
        container.setContentView(Some(&content));
        parent.addSubview_positioned_relativeTo(
            &container,
            NSWindowOrderingMode::Below,
            Some(surface),
        );
        Some(Self::Flowing { container, pieces })
    }

    /// `rect` is measured from the upper left corner of a window with these `bounds`.
    pub(super) fn update(&self, bounds: NSRect, index: usize, rect: Rect, radius: f64) {
        // AppKit measures from the lower edge.
        let origin = NSPoint::new(rect.x, bounds.size.height - rect.y - rect.height);
        let frame = NSRect::new(origin, NSSize::new(rect.width, rect.height));
        match self {
            Self::Flowing { container, pieces } => {
                container.setFrame(bounds);
                if let Some(content) = container.contentView() {
                    content.setFrame(bounds);
                }
                if let Some(piece) = pieces.get(index) {
                    piece.setHidden(rect.width < 1.0);
                    piece.setFrame(frame);
                    piece.setCornerRadius(radius);
                }
            }
            Self::Blur(pieces) => {
                if let Some(piece) = pieces.get(index) {
                    piece.fit(frame, radius);
                }
            }
        }
    }

    pub(super) fn remove(self) {
        match self {
            Self::Flowing { container, .. } => container.removeFromSuperview(),
            Self::Blur(pieces) => pieces.into_iter().for_each(NativeBackdrop::remove),
        }
    }
}
