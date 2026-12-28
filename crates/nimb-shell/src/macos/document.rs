//! Shows what is in a file, as the system does it when the user presses the space bar on it.

use std::path::Path;

use nimb_core::layout::Rect;
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{NSColor, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quick_look_ui::{QLPreviewView, QLPreviewViewStyle};

use super::{drag, window};

/// Whether [`Document`] works.
pub const SHOWS_DOCUMENTS: bool = true;

/// Stands above the interface of a window, so that the user can turn its pages. It ends when this
/// is dropped.
pub struct Document {
    /// Cuts the corners round.
    frame: Retained<NSView>,
    view: Retained<QLPreviewView>,
    container: Retained<NSView>,
}

impl Document {
    pub fn new(window: &slint::Window, path: &Path) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let host = window::find(window)?;
        let frame = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        frame.setWantsLayer(true);
        if let Some(layer) = frame.layer() {
            layer.setMasksToBounds(true);
            layer.setBackgroundColor(Some(&NSColor::windowBackgroundColor().CGColor()));
        }
        // SAFETY: this is the main thread, and the file is only read.
        let view = unsafe {
            let view = QLPreviewView::alloc(mtm);
            let view = QLPreviewView::initWithFrame_style(
                view,
                NSRect::ZERO,
                QLPreviewViewStyle::Compact,
            )?;
            view.setAutostarts(false);
            view.setPreviewItem(Some(ProtocolObject::from_ref(&*drag::file_url(path))));
            view
        };
        frame.addSubview(&view);
        let container = host.lay_above(&frame);
        Some(Self { frame, view, container })
    }

    /// `rect` is measured from the upper left corner of the window.
    pub fn place(&self, rect: Rect, radius: f64) {
        let bounds = self.container.bounds();
        let origin = NSPoint::new(rect.x, bounds.size.height - rect.y - rect.height);
        let size = NSSize::new(rect.width, rect.height);
        self.frame.setFrame(NSRect::new(origin, size));
        self.view.setFrame(NSRect::new(NSPoint::ZERO, size));
        if let Some(layer) = self.frame.layer() {
            layer.setCornerRadius(radius);
        }
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        // SAFETY: this is the main thread, and the view is not used after it.
        unsafe { self.view.close() };
        self.frame.removeFromSuperview();
    }
}
