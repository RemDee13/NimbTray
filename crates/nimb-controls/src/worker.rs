//! A thread that owns state other threads must not touch.
//!
//! Windows needs it twice: audio and WMI objects belong to one COM apartment and
//! must not be released from their own notifications, and an execution state
//! belongs to the thread that set it. The thread sleeps on its channel, so it
//! uses no CPU between messages.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle},
};

use crate::{Error, Result};

type Job<S> = Box<dyn FnOnce(&mut S) + Send>;

enum Message<S> {
    Run(Job<S>),
    Stop,
}

pub(crate) struct Worker<S: 'static> {
    sender: Sender<Message<S>>,
    closed: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Queues work from a system notification. Never blocks.
pub(crate) struct Poster<S: 'static>(Sender<Message<S>>);

impl<S> Clone for Poster<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<S> Poster<S> {
    pub(crate) fn post(&self, job: impl FnOnce(&mut S) + Send + 'static) {
        // An error means the worker has already stopped, so nobody needs the job.
        let _ = self.0.send(Message::Run(Box::new(job)));
    }
}

impl<S> Worker<S> {
    /// Builds the state on the new thread and waits for the result. The state is
    /// also dropped on that thread.
    pub(crate) fn spawn(
        name: &str,
        init: impl FnOnce(Poster<S>) -> Result<S> + Send + 'static,
    ) -> Result<Self> {
        let (sender, receiver) = mpsc::channel::<Message<S>>();
        let (ready, started) = mpsc::channel();
        let closed = Arc::new(AtomicBool::new(false));
        let poster = Poster(sender.clone());
        let thread_closed = Arc::clone(&closed);
        let thread = thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let mut state = match init(poster) {
                    Ok(state) => state,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let _ = ready.send(Ok(()));
                while let Ok(Message::Run(job)) = receiver.recv() {
                    if thread_closed.load(Ordering::Acquire) {
                        break;
                    }
                    job(&mut state);
                }
            })
            .map_err(|error| Error::Os {
                call: "thread::spawn",
                code: error.raw_os_error().unwrap_or_default(),
            })?;
        started.recv().unwrap_or_else(|_| Err(stopped()))?;
        Ok(Self { sender, closed, thread: Some(thread) })
    }

    /// Runs `job` on the worker and waits for its result.
    pub(crate) fn call<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut S) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        if self.is_current_thread() {
            // Waiting for ourselves would never end.
            return Err(Error::Reentrant);
        }
        let (sender, receiver) = mpsc::channel();
        let run = Box::new(move |state: &mut S| {
            let _ = sender.send(job(state));
        });
        self.sender.send(Message::Run(run)).map_err(|_| stopped())?;
        receiver.recv().unwrap_or_else(|_| Err(stopped()))
    }

    fn is_current_thread(&self) -> bool {
        self.thread.as_ref().is_some_and(|worker| worker.thread().id() == thread::current().id())
    }
}

impl<S> Drop for Worker<S> {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.sender.send(Message::Stop);
        // A callback may drop its own handle. The thread then ends by itself.
        if !self.is_current_thread()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

fn stopped() -> Error {
    Error::unavailable("the background thread has stopped")
}

#[cfg(test)]
mod tests {
    use std::{sync::Mutex, time::Duration};

    use super::*;

    /// Reports the thread that dropped it.
    struct State {
        value: u32,
        dropped: Sender<thread::ThreadId>,
    }

    impl Drop for State {
        fn drop(&mut self) {
            let _ = self.dropped.send(thread::current().id());
        }
    }

    #[test]
    fn state_lives_and_dies_on_one_thread() {
        let (dropped, drops) = mpsc::channel();
        let worker = Worker::spawn("test", move |_| Ok(State { value: 1, dropped })).unwrap();
        let id = worker
            .call(|state| {
                state.value += 1;
                Ok(thread::current().id())
            })
            .unwrap();
        assert_ne!(id, thread::current().id());
        assert_eq!(worker.call(|state| Ok(state.value)), Ok(2));
        drop(worker);
        assert_eq!(drops.try_recv(), Ok(id));
    }

    #[test]
    fn a_failed_start_is_reported() {
        let result = Worker::<()>::spawn("test", |_| Err(Error::InvalidValue));
        assert_eq!(result.err(), Some(Error::InvalidValue));
    }

    #[test]
    fn a_kept_poster_does_not_keep_the_thread_alive() {
        let mut kept = None;
        let (sender, receiver) = mpsc::channel();
        let worker = Worker::spawn("test", move |poster: Poster<()>| {
            let _ = sender.send(poster);
            Ok(())
        })
        .unwrap();
        kept.replace(receiver.recv().unwrap());
        // Joins the thread, so a leak would hang the test.
        drop(worker);
        kept.unwrap().post(|()| panic!("ran after the worker stopped"));
    }

    #[test]
    fn a_job_can_use_and_drop_its_own_worker() {
        let slot = Arc::new(Mutex::new(None::<Worker<State>>));
        let (dropped, drops) = mpsc::channel();
        let (results, received) = mpsc::channel();
        let worker = Worker::spawn("test", move |_| Ok(State { value: 0, dropped })).unwrap();
        let poster = Poster(worker.sender.clone());
        slot.lock().unwrap().replace(worker);
        let job_slot = Arc::clone(&slot);
        poster.post(move |_| {
            let worker = job_slot.lock().unwrap().take().unwrap();
            let _ = results.send(worker.call(|state| Ok(state.value)));
        });
        let wait = Duration::from_secs(5);
        assert_eq!(received.recv_timeout(wait), Ok(Err(Error::Reentrant)));
        assert!(drops.recv_timeout(wait).is_ok());
    }
}
