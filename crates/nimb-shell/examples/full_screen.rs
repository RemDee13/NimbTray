//! Changes whether a window may be over an application in full screen, and asks the system each
//! time whether it is there. Start it, and put an application in full screen in front within five
//! seconds. It shows a point of two by two pixels, takes no keyboard and ends by itself.
//!
//! With `leave` it needs nobody: it hides the point, brings a grey window of its own into full
//! screen and out of it again, shows the point and asks whether it is there. At that moment the
//! system takes hidden windows from the spaces of other applications in full screen, and only its
//! log says whether the point has come back to them. The command for it is printed at the end.

#[cfg(target_os = "macos")]
slint::slint! {
    #[edition = "1.19"]

    export component Point inherits Window {
        width: 2px;
        height: 2px;
        background: #80808010;
    }
}

#[cfg(target_os = "macos")]
fn main() -> Result<(), slint::PlatformError> {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use nimb_core::layout::Rect;
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use slint::{ComponentHandle, Timer, TimerMode};

    /// What is done to the window, and whether it has to be there afterwards.
    const STEPS: [(&str, bool); 12] = [
        ("forbid", false),
        ("show", false),
        ("allow while shown", true),
        ("forbid while shown", false),
        ("hide", false),
        ("allow while hidden", false),
        ("show", true),
        ("hide", false),
        ("forbid while hidden", false),
        ("show", false),
        ("allow, forbid and allow at once", true),
        ("forbid, allow and forbid at once", false),
    ];

    nimb_shell::install(None)?;
    let point = Point::new()?;
    nimb_shell::place(point.window(), Rect { x: 2.0, y: 300.0, width: 2.0, height: 2.0 });
    if std::env::args().nth(1).as_deref() == Some("leave") {
        return leave::run(point);
    }
    let (step, failed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0_u32)));
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(500), {
        let (point, failed) = (point.clone_strong(), failed.clone());
        move || {
            let now: usize = step.replace(step.get() + 1);
            // Time for somebody to bring an application in full screen to the front.
            let Some(now) = now.checked_sub(10) else { return };
            let over = |over| nimb_shell::set_over_full_screen(point.window(), over);
            if now % 2 == 0 {
                match STEPS.get(now / 2).map(|(what, _)| *what) {
                    Some("show") => point.show().unwrap_or_default(),
                    Some("hide") => point.hide().unwrap_or_default(),
                    Some("allow, forbid and allow at once") => {
                        [true, false, true].into_iter().for_each(over)
                    }
                    Some("forbid, allow and forbid at once") => {
                        [false, true, false].into_iter().for_each(over)
                    }
                    Some(what) => over(what.starts_with("allow")),
                    None => slint::quit_event_loop().unwrap_or_default(),
                }
            } else if let Some((what, wanted)) = STEPS.get(now / 2) {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let windows = NSApplication::sharedApplication(mtm).windows();
                let is_there = windows.iter().any(|it| it.isVisible() && it.isOnActiveSpace());
                println!(
                    "{} {what}: {is_there}",
                    if is_there == *wanted { "ok    " } else { "FAILED" }
                );
                failed.set(failed.get() + u32::from(is_there != *wanted));
            }
        }
    });
    slint::run_event_loop_until_quit()?;
    if failed.get() > 0 {
        eprintln!("{} went wrong. Was an application in full screen in front?", failed.get());
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod leave {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
    use objc2_app_kit::{
        NSApplication, NSBackingStoreType, NSColor, NSWindow, NSWindowCollectionBehavior,
        NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use slint::{ComponentHandle, Timer, TimerMode};

    use super::Point;

    fn grey(mtm: MainThreadMarker) -> Retained<NSWindow> {
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable;
        let frame = NSRect::new(NSPoint::new(300.0, 300.0), NSSize::new(300.0, 200.0));
        // SAFETY: this is the designated initializer of NSWindow.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the window is owned by `Retained`, so closing must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setBackgroundColor(Some(&NSColor::darkGrayColor()));
        window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
        window
    }

    fn point_window(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
        let windows = NSApplication::sharedApplication(mtm).windows();
        windows.iter().find(|it| it.frame().size.width < 3.0)
    }

    /// Whether the system shows the point in front of the user.
    fn is_there(mtm: MainThreadMarker) -> bool {
        point_window(mtm).is_some_and(|it| it.isVisible() && it.isOnActiveSpace())
    }

    pub fn run(point: Point) -> Result<(), slint::PlatformError> {
        let Some(mtm) = MainThreadMarker::new() else { return Ok(()) };
        let grey = grey(mtm);
        nimb_shell::set_over_full_screen(point.window(), true);
        let (step, seen) = (Cell::new(0), Rc::new(Cell::new((false, false))));
        let number = Rc::new(Cell::new(0));
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, Duration::from_millis(500), {
            let (seen, number) = (seen.clone(), number.clone());
            move || match step.replace(step.get() + 1) {
                0 => point.show().unwrap_or_default(),
                1 => {
                    seen.set((is_there(mtm), false));
                    number.set(point_window(mtm).map_or(0, |window| window.windowNumber()));
                    point.hide().unwrap_or_default();
                    grey.orderFrontRegardless();
                    grey.toggleFullScreen(None);
                }
                // The animations of the system take about a second each.
                5 => grey.toggleFullScreen(None),
                9 => grey.close(),
                10 => point.show().unwrap_or_default(),
                12 => {
                    seen.set((seen.get().0, is_there(mtm)));
                    slint::quit_event_loop().unwrap_or_default();
                }
                _ => {}
            }
        });
        slint::run_event_loop_until_quit()?;
        let (before, after) = seen.get();
        println!("before the full screen: {before}\nafter it: {after}");
        println!(
            "With another application in full screen, the last lines have to say \"joined\":\n\
             log show --last 1m --info --style compact --predicate 'process == \"WindowServer\" \
             AND eventMessage CONTAINS \"window {:x} \"'",
            number.get()
        );
        if !(before && after) {
            std::process::exit(1);
        }
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("only for macOS");
}
