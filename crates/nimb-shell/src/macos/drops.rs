//! Glass that flows: a banner holds on to the glass behind the island, stretches and lets go.

use nimb_core::{layout::Rect, notice::NECK};
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSGlassEffectContainerView, NSGlassEffectView, NSGlassEffectViewStyle, NSView,
    NSWindowOrderingMode,
};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColor;
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CAGradientLayer, CALayer, CATransaction};

use super::{backdrop::NativeBackdrop, backdrop_kind, view::SurfaceView};
use crate::{BackdropKind, Drops};

const SOURCE_RADIUS: f64 = 12.0;
/// Light on the edge: strong at the upper left, weak along the sides, and back again at the
/// lower right, where it leaves the glass.
const SHINE: [(f64, CGFloat); 5] =
    [(0.0, 0.85), (0.28, 0.22), (0.5, 0.1), (0.72, 0.18), (1.0, 0.55)];

pub(super) struct NativeDrops {
    glass: Glass,
    /// A gradient that is cut out by the edge. The system draws both, also while they move.
    shine: Retained<CAGradientLayer>,
    edge: Retained<CALayer>,
}

enum Glass {
    Flowing {
        container: Retained<NSGlassEffectContainerView>,
        banner: Retained<NSGlassEffectView>,
        source: Retained<NSGlassEffectView>,
    },
    /// Before macOS 26 there is only one blurred shape, and nothing flows.
    Blur(NativeBackdrop),
}

impl NativeDrops {
    pub(super) fn new(
        mtm: MainThreadMarker,
        parent: &NSView,
        surface: &SurfaceView,
    ) -> Option<Self> {
        let glass = if backdrop_kind() == BackdropKind::Glass {
            Glass::flowing(mtm, parent, surface)
        } else {
            Glass::Blur(NativeBackdrop::new(mtm, parent, surface)?)
        };
        let (shine, edge) = (CAGradientLayer::new(), CALayer::new());
        let light = |alpha| CGColor::new_srgb(1.0, 1.0, 1.0, alpha);
        let colors: Vec<_> = SHINE.iter().map(|(_, alpha)| light(*alpha)).collect();
        let colors: Vec<&AnyObject> = colors.iter().map(|color| (**color).as_ref()).collect();
        let places: Vec<_> = SHINE.iter().map(|(place, _)| NSNumber::new_f64(*place)).collect();
        // SAFETY: colours of Core Graphics are the documented type for this list.
        unsafe { shine.setColors(Some(&NSArray::from_slice(&colors))) };
        shine.setLocations(Some(&NSArray::from_retained_slice(&places)));
        shine.setStartPoint(CGPoint::new(0.1, 0.0));
        shine.setEndPoint(CGPoint::new(0.9, 1.0));
        edge.setBorderWidth(1.0);
        edge.setBorderColor(Some(&light(1.0)));
        // SAFETY: the edge has no other parent.
        unsafe { shine.setMask(Some(&edge)) };
        if let Some(layer) = surface.layer() {
            layer.addSublayer(&shine);
        }
        Some(Self { glass, shine, edge })
    }

    pub(super) fn update(&self, bounds: NSRect, drops: &Drops) {
        self.glass.update(bounds, drops);
        let shape = drops.shape;
        let size = CGSize::new(shape.width, shape.height);
        CATransaction::begin();
        // Otherwise the edge follows the glass a quarter of a second later.
        CATransaction::setDisableActions(true);
        self.shine.setFrame(CGRect::new(CGPoint::new(shape.x, shape.y), size));
        self.edge.setFrame(CGRect::new(CGPoint::ZERO, size));
        self.edge.setCornerRadius(drops.radius);
        // While the glass flows it has no edge of its own.
        self.shine.setOpacity((1.0 - drops.neck / NECK) as f32);
        CATransaction::commit();
    }

    pub(super) fn remove(self) {
        self.shine.removeFromSuperlayer();
        match self.glass {
            Glass::Flowing { container, .. } => container.removeFromSuperview(),
            Glass::Blur(blur) => blur.remove(),
        }
    }
}

impl Glass {
    fn flowing(mtm: MainThreadMarker, parent: &NSView, surface: &SurfaceView) -> Self {
        let container = NSGlassEffectContainerView::new(mtm);
        let content = NSView::initWithFrame(NSView::alloc(mtm), parent.bounds());
        let [banner, source] = [(); 2].map(|()| {
            let glass = NSGlassEffectView::new(mtm);
            // The other style is calmer, but it hides most of what is behind it.
            glass.setStyle(NSGlassEffectViewStyle::Clear);
            content.addSubview(&glass);
            glass
        });
        container.setContentView(Some(&content));
        parent.addSubview_positioned_relativeTo(
            &container,
            NSWindowOrderingMode::Below,
            Some(surface),
        );
        Self::Flowing { container, banner, source }
    }

    fn update(&self, bounds: NSRect, drops: &Drops) {
        // AppKit measures from the lower edge.
        let place = |rect: Rect| {
            let y = bounds.size.height - rect.y - rect.height;
            NSRect::new(NSPoint::new(rect.x, y), NSSize::new(rect.width, rect.height))
        };
        match self {
            Self::Flowing { container, banner, source } => {
                container.setFrame(bounds);
                if let Some(content) = container.contentView() {
                    content.setFrame(bounds);
                }
                container.setSpacing(drops.neck);
                banner.setFrame(place(drops.shape));
                banner.setCornerRadius(drops.radius);
                source.setHidden(drops.neck <= 0.0);
                source.setFrame(place(drops.source));
                source.setCornerRadius(SOURCE_RADIUS.min(drops.source.height / 2.0));
            }
            Self::Blur(blur) => blur.fit(place(drops.shape), drops.radius),
        }
    }
}
