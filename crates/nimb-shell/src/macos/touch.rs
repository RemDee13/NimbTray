//! Four fingers on the trackpad, whatever application is in front.

use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
    time::Duration,
};

use nimb_core::wheel::{Finger, FourFingers};
use objc2::msg_send;
use objc2_app_kit::{NSEvent, NSTouch, NSTouchPhase};
use slint::{Timer, TimerMode};

use super::tap::{Tap, one};

/// `NSEventTypeGesture`: comes while fingers are on the trackpad, and says where they are.
const GESTURE: u32 = 29;
/// The system reports every movement of a finger, 60 times a second. This is how long nobody
/// listens once the fingers cannot become a tap. Nobody lifts them and taps in less time.
const PAUSE: Duration = Duration::from_millis(100);

pub const FEELS_FINGERS: bool = true;

pub struct FingerWatch(Rc<Watch>);

#[derive(Default)]
struct Watch {
    tap: OnceCell<Tap>,
    pause: Timer,
}

impl FingerWatch {
    /// `on_tap` runs on the main thread. The system sends nothing while nobody touches the
    /// trackpad. `None` without [`crate::Permission::Keys`].
    pub fn new(on_tap: impl Fn() + 'static) -> Option<Self> {
        let watch = Rc::new(Watch::default());
        let weak = Rc::downgrade(&watch);
        let fingers = RefCell::new(FourFingers::default());
        let tap = Tap::new(one(GESTURE), true, move |kind, event| {
            let event = (kind.0 == GESTURE).then(|| NSEvent::eventWithCGEvent(event)).flatten();
            if let Some(event) = event
                && let Some(down) = down(&event)
            {
                let now = Duration::from_secs_f64(event.timestamp().max(0.0));
                let mut fingers = fingers.borrow_mut();
                if fingers.follow(now, &down) {
                    on_tap();
                } else if fingers.is_hopeless(now)
                    && let Some(watch) = weak.upgrade()
                {
                    watch.rest();
                }
            }
            false
        })?;
        // It was empty until now.
        let _ = watch.tap.set(tap);
        Some(Self(watch))
    }

    pub fn works(&self) -> bool {
        // During a pause it is switched off on purpose.
        self.0.pause.running() || self.0.tap.get().is_some_and(Tap::works)
    }
}

impl Watch {
    fn rest(self: &Rc<Self>) {
        self.listen(false);
        let weak = Rc::downgrade(self);
        self.pause.start(TimerMode::SingleShot, PAUSE, move || {
            if let Some(watch) = weak.upgrade() {
                watch.listen(true);
            }
        });
    }

    fn listen(&self, on: bool) {
        if let Some(tap) = self.tap.get() {
            tap.listen(on);
        }
    }
}

/// Every finger that touches the trackpad now. `None` if the event says nothing about fingers. Such
/// events come in the middle of a touch as well, while the last finger that goes is reported.
fn down(event: &NSEvent) -> Option<Vec<Finger>> {
    let touches = event.touchesMatchingPhase_inView(NSTouchPhase::Any, None);
    let is_down =
        |touch: &NSTouch| NSTouchPhase::Touching.contains(touch.phase()) && !touch.isResting();
    let finger = |touch: &NSTouch| {
        let (place, identity) = (touch.normalizedPosition(), touch.identity());
        // SAFETY: every object has this method. The same finger has equal identities.
        let id: usize = unsafe { msg_send![&*identity, hash] };
        Finger { id, came: touch.phase() == NSTouchPhase::Began, x: place.x, y: place.y }
    };
    let down = || touches.iter().filter(|touch| is_down(touch)).map(|touch| finger(&touch));
    (touches.count() > 0).then(|| down().collect())
}
