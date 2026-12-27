//! Takes the text out of a picture and puts it on the clipboard.
//!
//! The system keeps what it needs for reading in the memory of the process, so a process of its
//! own reads one picture and ends. The picture goes there and nowhere else.

use std::{
    cell::Cell,
    io::{self, Read, Write},
    path::PathBuf,
    process::{self, Command, Stdio},
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use nimb_clipboard::{Content, paste};
use nimb_core::screen_text::{self, Line, ScreenText};
use nimb_ui::Clips as Page;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{
    clips::one_line,
    controller::Controller,
    modules::report,
    notices::{Notice, Source},
};

/// The first argument of that process. The language can follow.
const ARGUMENT: &str = "--read-text";
/// The first time, the system prepares itself for a minute or two.
const LONGEST: Duration = Duration::from_secs(5 * 60);
/// If it takes longer than this, the user is told.
const SOON: Duration = Duration::from_millis(1500);

pub enum Picture {
    Bytes(Vec<u8>),
    File(PathBuf),
}

/// `None` where nothing could be read.
type Answer = Option<Vec<Line>>;

#[derive(Default)]
pub struct Reading {
    /// Counts what was started. Only the answer to the last one is of use.
    started: Cell<u32>,
    answers: Arc<Mutex<Vec<(u32, Answer)>>>,
    slow: Timer,
}

impl Reading {
    /// The user is told about the end, whatever it is.
    pub fn start(&self, controller: &Rc<Controller>, picture: Picture, rules: &ScreenText) {
        let number = self.started.get().wrapping_add(1);
        self.started.set(number);
        let (answers, panel) = (self.answers.clone(), controller.panel().as_weak());
        let language = rules.language();
        thread::spawn(move || {
            let answer = report("read the text of the picture", ask(picture, language));
            answers.lock().unwrap_or_else(PoisonError::into_inner).push((number, answer));
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| {
                panel.global::<Page>().invoke_read_through();
            });
        });
        let weak = Rc::downgrade(controller);
        self.slow.start(TimerMode::SingleShot, SOON, move || {
            if let Some(controller) = weak.upgrade() {
                let waits = Notice { lasting: true, ..Notice::new(Source::PictureText) };
                controller.notices().show(waits);
            }
        });
    }

    /// Something has been read in the background.
    pub fn finish(&self, controller: &Rc<Controller>, rules: &ScreenText) {
        let answers =
            std::mem::take(&mut *self.answers.lock().unwrap_or_else(PoisonError::into_inner));
        let last = answers.into_iter().find(|(number, _)| *number == self.started.get());
        let Some((_, lines)) = last else { return };
        self.slow.stop();
        let text = screen_text::compose(&lines.unwrap_or_default(), rules.breaks);
        let copied = !text.is_empty() && controller.modules().clips.copy_text(&text);
        let empty = Notice::new(Source::PictureText);
        controller.notices().show(if copied {
            let (first, others) = screen_text::summary(&text);
            Notice {
                share: Some(1.0),
                text: one_line(first),
                minutes: others.try_into().ok(),
                buttons: controller.show_copies(),
                ..empty
            }
        } else {
            Notice { share: Some(0.0), ..empty }
        });
    }
}

/// Runs a copy of this program that reads the picture.
fn ask(picture: Picture, language: Option<&str>) -> io::Result<Vec<Line>> {
    let picture = match picture {
        Picture::Bytes(bytes) => bytes,
        Picture::File(path) => std::fs::read(path)?,
    };
    let mut child = Command::new(std::env::current_exe()?)
        .arg(ARGUMENT)
        .args(language)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    // Closed at once, so the other side knows the end.
    let written = child.stdin.take().map_or(Ok(()), |mut input| input.write_all(&picture));
    let output = child.wait_with_output()?;
    written?;
    if !output.status.success() {
        return Err(io::Error::other("it could not be read"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().filter_map(parse).collect())
}

/// Answers if this process was started to read. The picture comes in, and its lines go out.
pub fn helper(mut arguments: impl Iterator<Item = String>) -> Option<bool> {
    if arguments.next()? != ARGUMENT {
        return None;
    }
    // Nobody waits any longer than this.
    thread::spawn(|| {
        thread::sleep(LONGEST);
        process::exit(1);
    });
    let language = ScreenText { language: arguments.next(), ..ScreenText::default() }.language();
    let mut picture = Vec::new();
    report("take the picture", io::stdin().read_to_end(&mut picture))?;
    let Some(lines) = nimb_shell::read_text(&picture, language) else { return Some(false) };
    let lines: String = lines.iter().map(write).collect();
    Some(report("give the lines", io::stdout().write_all(lines.as_bytes())).is_some())
}

fn write(line: &Line) -> String {
    let text = line.text.replace(char::is_control, " ");
    format!("{}\t{}\t{}\t{}\t{text}\n", line.left, line.top, line.width, line.height)
}

fn parse(line: &str) -> Option<Line> {
    let mut parts = line.splitn(5, '\t');
    let mut number = || parts.next()?.parse::<f32>().ok().filter(|number| number.is_finite());
    let (left, top, width, height) = (number()?, number()?, number()?, number()?);
    Some(Line { left, top, width, height, text: parts.next()?.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_come_through() {
        let line = |text: &str| Line {
            left: 0.25,
            top: 0.1,
            width: 1.0 / 3.0,
            height: 0.05,
            text: text.to_owned(),
        };
        assert_eq!(parse(write(&line("Кафе «Маяк»")).trim_end()), Some(line("Кафе «Маяк»")));
        // Nothing in a text can pass for the next line.
        let written = write(&line("a\tb\nc"));
        assert_eq!(written.lines().count(), 1);
        assert_eq!(parse(written.trim_end_matches('\n')), Some(line("a b c")));
        for broken in ["", "1\t2\t3", "0\t0\t0\tx\ttext", "0\tNaN\t0\t0\ttext"] {
            assert_eq!(parse(broken), None, "{broken}");
        }
    }

    #[test]
    fn only_its_own_argument_starts_it() {
        let started = |arguments: &[&str]| helper(arguments.iter().map(|word| (*word).to_owned()));
        assert_eq!(started(&[]), None);
        assert_eq!(started(&["--demo", ARGUMENT]), None);
    }
}
