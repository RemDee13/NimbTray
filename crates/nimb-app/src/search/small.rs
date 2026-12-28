//! Small pictures for the rows of the search, made on a thread of their own while the window is
//! open.

use std::{
    fs,
    path::PathBuf,
    sync::mpsc::{self, Sender},
    thread,
};

use slint::{Rgba8Pixel, SharedPixelBuffer};

pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// A larger file is nothing for a small picture.
const LARGEST: u64 = 200_000_000;

/// What to draw, and how large in pixels.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Small {
    pub path: PathBuf,
    /// Of a video.
    pub second: Option<u32>,
    pub size: (u32, u32),
    pub radius: u32,
}

/// The thread. It ends with this.
pub struct Painter(Sender<Vec<Small>>);

impl Painter {
    /// `tell` gets `None` for what nobody can draw, and says with `false` that nobody listens.
    pub fn start(tell: impl Fn(Small, Option<Pixels>) -> bool + Send + 'static) -> Option<Self> {
        let (sender, asked) = mpsc::channel::<Vec<Small>>();
        let work = move || {
            while let Ok(first) = asked.recv() {
                let mut list = first.into_iter();
                loop {
                    // What is on the screen now comes before what was there.
                    if let Some(newer) = asked.try_iter().last() {
                        list = newer.into_iter();
                    }
                    let Some(small) = list.next() else { break };
                    let picture = draw(&small);
                    if !tell(small, picture) {
                        return;
                    }
                }
            }
        };
        let thread = thread::Builder::new().name("small".into()).spawn(work);
        crate::modules::report("draw small pictures", thread).map(|_| Self(sender))
    }

    /// Everything that is still missing. What was asked before is forgotten.
    pub fn paint(&self, list: Vec<Small>) {
        // It ends early only with the window.
        let _ = self.0.send(list);
    }
}

fn draw(small: &Small) -> Option<Pixels> {
    if let Some(second) = small.second {
        let (path, radius) = (&small.path, small.radius.into());
        return nimb_shell::video_frame(path, second.into(), small.size, radius);
    }
    if fs::metadata(&small.path).ok()?.len() > LARGEST {
        return None;
    }
    nimb_shell::cover(&fs::read(&small.path).ok()?, small.size, small.radius.into())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn what_cannot_be_drawn_is_told_too() {
        let (sender, told) = mpsc::channel();
        let painter = Painter::start(move |small, picture| {
            sender.send((small.path, picture.is_some())).is_ok()
        });
        let painter = painter.unwrap();
        let small =
            |name: &str| Small { path: name.into(), second: None, size: (20, 10), radius: 4 };
        painter.paint(vec![small("/no/such/picture.png"), small("/no/other/one.png")]);
        let next = || told.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(next(), ("/no/such/picture.png".into(), false));
        assert_eq!(next(), ("/no/other/one.png".into(), false));
        drop(painter);
        assert!(told.recv_timeout(Duration::from_secs(10)).is_err(), "the thread has ended");
    }
}
