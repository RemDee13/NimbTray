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
        let Backdrop { height, radius, .. } = backdrop;
        self.view().setHidden(height < 1.0);
        // The glass reaches above the window, so its upper corners are cut off and the
        // panel looks attached to the edge it hangs from.
        self.view().setFrame(NSRect::new(
            NSPoint::new(0.0, bounds.size.height - height),
            NSSize::new(bounds.size.width, height + radius),
        ));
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
