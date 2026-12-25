//! Compiled Slint interface.

slint::include_modules!();

/// Adds and removes conditional elements now.
///
/// Slint does this just before drawing or handling an event. Without it, a size read right
/// after a property change still describes the old layout.
pub fn settle(window: &slint::Window) {
    // An exit event has no other effect, because the next movement restores hover.
    let _ = window.dispatch_event_with_result(slint::platform::WindowEvent::PointerExited);
}
