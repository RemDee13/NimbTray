//! Takes the text out of a picture and puts it on the clipboard.
//!
//! The picture can be a part of the screen. The user takes it with the cross of the system, which
//! needs no permission to see the screen. It comes over the clipboard, and what was there before
//! is brought back at once.
//!
//! The system keeps what it needs for reading in the memory of the process, so a process of its
//! own reads one picture and ends. The picture goes there and nowhere else.
//!
//! Loading takes longer than reading, so that process starts together with the cross and loads
//! while the user draws. After every new version of the system the loading takes most of a
//! minute, and a process soon after the start of the application gets that out of the way.

use std::{
    cell::{Cell, RefCell},
    io::{self, Read, Write},
    path::PathBuf,
    process::{self, Child, ChildStdin, ChildStdout, Command, Stdio},
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use nimb_clipboard::{
    Content,
    paste::{self, Held, Taken},
};
use nimb_core::{
    quick::Shot,
    screen_text::{self, Line, ScreenText, Wait},
};
use nimb_shell::SystemAction;
use nimb_ui::{Clips as Page, SettingsPage};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{
    clips::one_line,
    controller::Controller,
    modules::report,
    notices::{Notice, Source},
};

/// The first argument of that process. The mode follows, and then the language can.
const ARGUMENT: &str = "--read-text";
/// Before the lines, so an answer without any is no silence.
const ANSWER: &str = "read\n";
/// A process ends itself after this. The longest cross and the longest loading fit in.
const LONGEST: Duration = Duration::from_secs(150);
/// How many processes try one picture.
const ATTEMPTS: usize = 4;
/// Another process starts when no answer has come for so long: with everything prepared, and
/// while the system may still be building its models. Two would build them twice.
const SHORT: Duration = Duration::from_secs(3);
const LONG: Duration = Duration::from_secs(60);
/// Nothing is prepared while the computer is busy with starting.
const PREPARE_LATER: Duration = Duration::from_secs(20);
/// If it takes longer than this, the user is told.
const SOON: Duration = Duration::from_millis(1500);

/// The cross of the system. The picture goes into the clipboard.
const CROSS: SystemAction = SystemAction::Picture { shot: Shot::Area, to_file: false };
/// Whoever presses Escape holds it longer than this.
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// The history looks at the clipboard less often than we do.
const HISTORY_LATER: Duration = Duration::from_secs(2);

pub enum Picture {
    Bytes(Vec<u8>),
    File(PathBuf),
}

/// `None` where nothing could be read.
type Answer = Option<Vec<Line>>;
type Lines = io::Result<Vec<Line>>;

/// What a process does before its picture comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Nothing, because the picture is there already.
    Read,
    /// It loads. Without a picture that is all it does.
    Load,
}

impl Mode {
    const ALL: [Self; 2] = [Self::Read, Self::Load];

    fn word(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Load => "load",
        }
    }
}

/// A process that reads one picture.
struct Reader {
    process: Process,
    input: ChildStdin,
    output: ChildStdout,
}

impl Reader {
    fn start(mut command: Command) -> io::Result<Self> {
        let mut process = Process(command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?);
        match (process.0.stdin.take(), process.0.stdout.take()) {
            (Some(input), Some(output)) => Ok(Self { process, input, output }),
            _ => Err(io::Error::other("there is no way to the reader")),
        }
    }
}

/// Ends when nobody wants its answer any more.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        // Fails when it has ended by itself. Without waiting the system would keep its remains.
        let _ = self.0.kill();
        report("wait for the reader", self.0.wait());
    }
}

fn command(mode: Mode, language: Option<&str>) -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args([ARGUMENT, mode.word()]).args(language);
    Ok(command)
}

/// Gets the system ready for reading. Tells whether it is.
fn prepare(language: Option<&str>) -> bool {
    let load = || command(Mode::Load, language)?.stdin(Stdio::null()).status();
    (0..ATTEMPTS).any(|_| report("prepare for reading", load()).is_some_and(|end| end.success()))
}

fn exchange(mut input: ChildStdin, mut output: ChildStdout, picture: &[u8]) -> Lines {
    input.write_all(picture)?;
    // Closed at once, so the other side knows the end.
    drop(input);
    let mut answer = String::new();
    output.read_to_string(&mut answer)?;
    let lines = answer.strip_prefix(ANSWER);
    let lines = lines.ok_or_else(|| io::Error::other("it could not be read"))?;
    Ok(lines.lines().filter_map(parse).collect())
}

#[derive(Default)]
pub struct Reading {
    /// Counts what was started. Only the answer to the last one is of use.
    started: Cell<u32>,
    answers: Arc<Mutex<Vec<(u32, Answer)>>>,
    slow: Timer,
    /// Loads while the user has the cross, and gets the picture.
    reader: RefCell<Option<Reader>>,
    /// The language to prepare for. The inner `None` detects it.
    language: Cell<Option<Option<&'static str>>>,
    prepare: Timer,
    /// Nothing is left to prepare.
    ready: RefCell<Arc<AtomicBool>>,
    /// Runs only while the user has the cross.
    looks: Timer,
    cross: RefCell<Option<Cross>>,
    /// The history takes pictures again.
    after: Timer,
}

struct Cross {
    begun: Instant,
    wait: Wait,
    /// The clipboard before.
    count: i64,
    held: Held,
}

impl Reading {
    /// Follows the settings. The system gets ready once, and again for another language.
    pub fn follow(&self, wanted: bool, rules: &ScreenText) {
        let language = wanted.then(|| rules.language());
        if self.language.replace(language) == language {
            return;
        }
        let ready = Arc::new(AtomicBool::new(false));
        self.ready.replace(ready.clone());
        self.prepare.stop();
        let Some(language) = language else { return };
        self.prepare.start(TimerMode::SingleShot, PREPARE_LATER, move || {
            let ready = ready.clone();
            thread::spawn(move || ready.store(prepare(language), Ordering::Relaxed));
        });
    }

    /// The user is told about the end, whatever it is.
    pub fn start(&self, controller: &Rc<Controller>, picture: Picture, rules: &ScreenText) {
        let number = self.started.get().wrapping_add(1);
        self.started.set(number);
        let (answers, panel) = (self.answers.clone(), controller.panel().as_weak());
        let language = rules.language();
        let reader = self.reader.take();
        let patience = if self.ready.borrow().load(Ordering::Relaxed) { SHORT } else { LONG };
        thread::spawn(move || {
            let another = || Reader::start(command(Mode::Read, language)?);
            let answer = ask(reader, picture, patience, another);
            let answer = report("read the text of the picture", answer);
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

    /// Gives the user the cross of the system, and reads what they take with it.
    pub fn take_from_screen(&self, controller: &Rc<Controller>, rules: &ScreenText) {
        let clips = &controller.modules().clips;
        self.after.stop();
        clips.skip_pictures(true);
        let board = clips.board();
        let cross = Cross {
            begun: Instant::now(),
            wait: Wait::default(),
            held: paste::hold(board),
            count: paste::count(board),
        };
        if !nimb_shell::press_system_keys(CROSS) {
            nimb_core::log_error!("the system has refused the keys for a picture");
            return self.put_away(controller);
        }
        self.cross.replace(Some(cross));
        let reader = command(Mode::Load, rules.language()).and_then(Reader::start);
        self.reader.replace(report("start the reader", reader));
        let weak = Rc::downgrade(controller);
        self.looks.start(TimerMode::Repeated, LOOK_EVERY, move || {
            if let Some(controller) = weak.upgrade() {
                controller.reading().look(&controller);
            }
        });
    }

    /// The user has the cross of the system.
    pub fn is_taking(&self) -> bool {
        self.cross.borrow().is_some()
    }

    fn look(&self, controller: &Rc<Controller>) {
        let board = controller.modules().clips.board();
        let (changed, waits) = {
            let mut cross = self.cross.borrow_mut();
            let Some(cross) = cross.as_mut() else { return self.looks.stop() };
            let (pressed, _) = nimb_shell::press_state();
            let escape = nimb_shell::escape_pressed();
            let waits = cross.wait.goes_on(cross.begun.elapsed(), escape, pressed);
            (paste::count(board) != cross.count, waits)
        };
        let taken = if changed { report("take the picture", paste::take(board)) } else { None };
        // The system empties the clipboard first, so there can be nothing for a moment.
        if waits && (!changed || taken == Some(Taken::Nothing)) {
            return;
        }
        let cross = self.cross.take();
        self.put_away(controller);
        match taken {
            Some(Taken::Content(Content::Image(picture))) => {
                if let Some(cross) = cross {
                    report("bring back what was there before", cross.held.give_back(board));
                }
                return controller.read(Picture::Bytes(picture));
            }
            Some(Taken::Denied) => controller.open_settings(Some(SettingsPage::Permissions)),
            // A text means that the user has copied something else meanwhile, and it stays.
            _ => {}
        }
        // Nothing comes any more.
        self.reader.take();
    }

    fn put_away(&self, controller: &Rc<Controller>) {
        self.looks.stop();
        let weak = Rc::downgrade(controller);
        self.after.start(TimerMode::SingleShot, HISTORY_LATER, move || {
            if let Some(controller) = weak.upgrade() {
                controller.modules().clips.skip_pictures(false);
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
        let text = screen_text::compose(&lines.unwrap_or_default(), rules.lines);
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

/// The user wants the text of a part of the screen. `wait` until nothing of ours is in the way.
pub fn take_from_screen(controller: &Rc<Controller>, wait: Duration) {
    if controller.is_sample() {
        return println!("a sample presses no keys");
    }
    if !nimb_shell::keys_allowed() {
        // Otherwise nothing would happen, and nobody would know why.
        return controller.open_settings(Some(SettingsPage::Permissions));
    }
    if nimb_shell::system_keys(CROSS).is_none() {
        // The user has turned these keys off, and this is the place to turn them on.
        nimb_shell::open_system_keys();
        return;
    }
    let weak = Rc::downgrade(controller);
    Timer::single_shot(wait, move || {
        if let Some(controller) = weak.upgrade() {
            controller.take_text_from_screen();
        }
    });
}

/// Gives the picture to the reader, and to another one when no answer comes.
///
/// The system now and then never finishes, most of all right after it has built its models. The
/// next process then has them at once.
fn ask(
    mut reader: Option<Reader>,
    picture: Picture,
    mut patience: Duration,
    another: impl Fn() -> io::Result<Reader>,
) -> Lines {
    let picture: Arc<[u8]> = match picture {
        Picture::Bytes(bytes) => bytes,
        Picture::File(path) => std::fs::read(path)?,
    }
    .into();
    let (sender, answers) = mpsc::channel();
    // They end together with this function.
    let mut processes = Vec::new();
    let mut last = io::Error::other("no answer has come");
    for _ in 0..ATTEMPTS {
        let Reader { process, input, output } = match reader.take() {
            Some(reader) => reader,
            None => another()?,
        };
        processes.push(process);
        let (sender, picture) = (sender.clone(), picture.clone());
        // Fails only when another one was faster.
        thread::spawn(move || sender.send(exchange(input, output, &picture)));
        match answers.recv_timeout(patience) {
            Ok(Ok(lines)) => return Ok(lines),
            Ok(Err(error)) => last = error,
            Err(_) => {}
        }
        patience = LONG;
    }
    Err(last)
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
    let word = arguments.next();
    let mode = Mode::ALL.into_iter().find(|mode| word.as_deref() == Some(mode.word()));
    let Some(mode) = mode else { return Some(false) };
    let language = ScreenText { language: arguments.next(), ..ScreenText::default() }.language();
    let (sender, input) = mpsc::channel();
    thread::spawn(move || {
        let mut picture = Vec::new();
        report("take the picture", io::stdin().read_to_end(&mut picture));
        // Fails only when nobody has waited for it.
        let _ = sender.send(picture);
    });
    if mode == Mode::Load {
        nimb_shell::prepare_text(language);
    }
    let picture = input.recv().ok().filter(|picture: &Vec<u8>| !picture.is_empty());
    let Some(picture) = picture else { return Some(mode == Mode::Load) };
    let Some(lines) = nimb_shell::read_text(&picture, language) else { return Some(false) };
    let answer: String = [ANSWER.to_owned()].into_iter().chain(lines.iter().map(write)).collect();
    Some(report("give the lines", io::stdout().write_all(answer.as_bytes())).is_some())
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
#[allow(clippy::unwrap_used)]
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
        // Without a mode, or with one of another version, there is nothing to wait for.
        assert_eq!(started(&[ARGUMENT]), Some(false));
        assert_eq!(started(&[ARGUMENT, "ru-RU"]), Some(false));
    }

    /// A process that behaves as the script says.
    #[cfg(unix)]
    fn acting(script: &str) -> io::Result<Reader> {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        Reader::start(command)
    }

    #[cfg(unix)]
    const READS: &str = "cat > /dev/null; printf 'read\\n0\\t0\\t1\\t1\\tHello\\n'";

    #[cfg(unix)]
    #[test]
    fn a_reader_that_never_answers_is_replaced() {
        let begun = Instant::now();
        let hangs = acting("cat > /dev/null; exec sleep 30").unwrap();
        let another = || acting(READS);
        let picture = Picture::Bytes(vec![1; 1 << 20]);
        let lines = ask(Some(hangs), picture, Duration::from_millis(200), another).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello");
        // Nobody has waited for the first one, also not at the end.
        assert!(begun.elapsed() < Duration::from_secs(10), "{:?}", begun.elapsed());
    }

    #[cfg(unix)]
    #[test]
    fn a_reader_that_has_ended_is_replaced() {
        let picture = || Picture::Bytes(vec![1; 1 << 20]);
        let lines = ask(acting("exit 1").ok(), picture(), SHORT, || acting(READS));
        assert_eq!(lines.unwrap().len(), 1);
        // An answer without a line is one, and silence is not.
        let empty = "cat > /dev/null; echo read";
        assert!(ask(None, picture(), SHORT, || acting(empty)).unwrap().is_empty());
        assert!(ask(None, picture(), SHORT, || acting("cat > /dev/null")).is_err());
    }
}
