//! Changes whether a window may be over an application in full screen, and asks the system each
//! time whether it is there. Start it, and put an application in full screen in front within five
//! seconds. It shows a point of two by two pixels, takes no keyboard and ends by itself.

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

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("only for macOS");
}
