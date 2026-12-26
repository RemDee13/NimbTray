//! System glass behind the panel, with a blur for systems before macOS 26.

use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained, runtime::AnyClass};
use objc2_app_kit::{
    NSGlassEffectView, NSGlassEffectViewStyle, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{backdrop_kind, view::SurfaceView};
use crate::{Backdrop, BackdropKind};

pub(super) fn detect() -> BackdropKind {
    if AnyClass::get(c"NSGlassEffectView").is_some() {
        BackdropKind::Glass
    } else {
        BackdropKind::Blur
    }
}

pub(super) enum NativeBackdrop {
    Glass(Retained<NSGlassEffectView>),
    Blur(Retained<NSVisualEffectView>),
}

impl NativeBackdrop {
    pub(super) fn new(
        mtm: MainThreadMarker,
        container: &NSView,
        surface: &SurfaceView,
    ) -> Option<Self> {
        let native = match backdrop_kind() {
            BackdropKind::Glass => {
                let glass = NSGlassEffectView::new(mtm);
                glass.setStyle(NSGlassEffectViewStyle::Regular);
                Self::Glass(glass)
            }
            BackdropKind::Blur => {
                let blur =
                    NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), NSRect::ZERO);
                blur.setMaterial(NSVisualEffectMaterial::HUDWindow);
                blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
                blur.setState(NSVisualEffectState::Active);
                blur.setWantsLayer(true);
                Self::Blur(blur)
            }
            BackdropKind::None => return None,
        };
        container.addSubview_positioned_relativeTo(
            native.view(),
            NSWindowOrderingMode::Below,
            Some(surface),
        );
        Some(native)
    }

    fn view(&self) -> &NSView {
        match self {
            Self::Glass(view) => view,
            Self::Blur(view) => view,
        }
    }

    /// Fits the glass to the visible part of the panel.
    pub(super) fn update(&self, bounds: NSRect, backdrop: Backdrop) {
        let Backdrop { width, height, radius, .. } = backdrop;
        self.view().setHidden(height < 1.0);
        let origin = NSPoint::new((bounds.size.width - width) / 2.0, bounds.size.height - height);
        // The panel starts to open lower than two corners are high.
        self.fit(NSRect::new(origin, NSSize::new(width, height)), radius.min(height / 2.0));
    }

    pub(super) fn fit(&self, frame: NSRect, radius: f64) {
        self.view().setFrame(frame);
        match self {
            Self::Glass(glass) => glass.setCornerRadius(radius),
            Self::Blur(blur) => {
                if let Some(layer) = blur.layer() {
                    layer.setCornerRadius(radius);
                    layer.setMasksToBounds(true);
                }
            }
        }
    }

    pub(super) fn remove(self) {
        self.view().removeFromSuperview();
    }
}
