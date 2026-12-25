//! Checks against the real system. They start the helper but send no commands, so nothing that is
//! playing is disturbed. Run them after a macOS update:
//! `cargo test -p nimb-media --test live -- --ignored`

#![cfg(target_os = "macos")]

use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use nimb_core::support::Support;
use nimb_media::MediaService;

const PATIENCE: Duration = Duration::from_secs(10);

#[test]
#[ignore = "starts the real helper"]
fn the_first_state_arrives_and_stopping_is_quick() {
    let (sender, receiver) = mpsc::channel();
    let service = MediaService::start(move |state| {
        let _ = sender.send(state.is_some());
    })
    .expect("the helper starts");
    receiver.recv_timeout(PATIENCE).expect("the first state");
    assert!(!matches!(service.support(), Support::Unavailable(_)));

    let stopping = Instant::now();
    drop(service);
    assert!(stopping.elapsed() < Duration::from_millis(500));
    // The callback was released, so nothing can call it any more.
    assert_eq!(receiver.recv_timeout(PATIENCE), Err(mpsc::RecvTimeoutError::Disconnected));
}

#[test]
#[ignore = "starts the real helper"]
fn the_callback_may_drop_the_service() {
    let slot = Arc::new(Mutex::new(None::<MediaService>));
    let (sender, receiver) = mpsc::channel();
    let mut guard = slot.lock().expect("a free lock");
    let service = MediaService::start({
        let slot = slot.clone();
        move |_| {
            // Waits until the test has stored the service.
            drop(slot.lock().expect("a free lock").take());
            let _ = sender.send(());
        }
    });
    *guard = Some(service.expect("the helper starts"));
    drop(guard);
    receiver.recv_timeout(PATIENCE).expect("no deadlock");
    assert_eq!(receiver.recv_timeout(PATIENCE), Err(mpsc::RecvTimeoutError::Disconnected));
}
