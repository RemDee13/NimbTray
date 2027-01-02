//! The language of the sound server on Linux: what we ask, and what the answers mean. Nothing here
//! touches a socket, so the tests run on every system.
//!
//! It is the native protocol of PulseAudio, which PipeWire speaks as well. Every value has a letter
//! in front that says what it is. The server answers in the [`VERSION`] that the client names, so a
//! newer one brings nothing that is not read here.

use std::collections::HashMap;

/// The first one that says whether a program has paused, and the last one before formats came.
pub const VERSION: u32 = 20;
/// A volume of 100%.
pub const FULL: u32 = 0x1_0000;
/// An index that means none.
pub const NONE: u32 = u32::MAX;
/// Length, channel, two halves of an offset and flags, in front of every message.
const HEAD: usize = 20;
/// Outputs with this flag have the level of the loudest program, and the levels of programs are on
/// the scale of the output.
const FLAT: u32 = 0x40;
/// Stands in where the computer has no output at all.
const NOWHERE: &str = "auto_null";
/// The channel of everything that is not sound.
const CONTROL: u32 = u32::MAX;
/// No list of programs is that long, so the other side speaks something else.
const LONGEST: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Error = 0,
    Reply = 2,
    Play = 3,
    EndPlay = 4,
    Auth = 8,
    Introduce = 9,
    Drain = 12,
    Defaults = 20,
    Outputs = 22,
    Inputs = 24,
    Clients = 28,
    Playing = 30,
    Recording = 32,
    Subscribe = 35,
    SetOutputVolume = 36,
    SetPlayingVolume = 37,
    SetInputVolume = 38,
    SetOutputMute = 39,
    SetInputMute = 40,
    SetDefaultOutput = 44,
    SetDefaultInput = 45,
    Event = 66,
    MovePlaying = 67,
    SetPlayingMute = 69,
}

/// What the server has lists of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Outputs,
    Inputs,
    /// What programs play.
    Playing,
    /// What programs listen to.
    Recording,
    Clients,
    /// Which devices the system uses.
    Defaults,
}

impl Kind {
    /// Clients come first, because the others belong to them.
    pub const ALL: [Self; 6] = [
        Self::Clients,
        Self::Defaults,
        Self::Outputs,
        Self::Inputs,
        Self::Playing,
        Self::Recording,
    ];
    /// All of them, as the server wants to hear it.
    pub const EVENTS: u32 = 0x01 | 0x02 | 0x04 | 0x08 | 0x20 | 0x80;

    pub fn command(self) -> Command {
        match self {
            Self::Outputs => Command::Outputs,
            Self::Inputs => Command::Inputs,
            Self::Playing => Command::Playing,
            Self::Recording => Command::Recording,
            Self::Clients => Command::Clients,
            Self::Defaults => Command::Defaults,
        }
    }

    fn of_event(event: u32) -> Option<Self> {
        match event & 0x0F {
            0 => Some(Self::Outputs),
            1 => Some(Self::Inputs),
            2 => Some(Self::Playing),
            3 => Some(Self::Recording),
            5 => Some(Self::Clients),
            7 => Some(Self::Defaults),
            _ => None,
        }
    }
}

/// Names of the values that programs and devices tell about themselves.
pub type About = HashMap<String, String>;

/// A message to the server.
pub struct Request(Vec<u8>);

impl Request {
    /// The answer comes with the same `tag`.
    pub fn new(command: Command, tag: u32) -> Self {
        Self(vec![0; HEAD]).number(command as u32).number(tag)
    }

    pub fn number(mut self, number: u32) -> Self {
        self.0.push(b'L');
        self.0.extend(number.to_be_bytes());
        self
    }

    pub fn text(mut self, text: Option<&str>) -> Self {
        match text {
            Some(text) => {
                self.0.push(b't');
                // A zero byte would end it too early.
                self.0.extend(text.bytes().filter(|byte| *byte != 0));
                self.0.push(0);
            }
            None => self.0.push(b'N'),
        }
        self
    }

    pub fn yes(mut self, yes: bool) -> Self {
        self.0.push(if yes { b'1' } else { b'0' });
        self
    }

    pub fn bytes(mut self, bytes: &[u8]) -> Self {
        self.0.push(b'x');
        self.0.extend((bytes.len() as u32).to_be_bytes());
        self.0.extend(bytes);
        self
    }

    /// One for each channel.
    pub fn volumes(mut self, volumes: &[u32]) -> Self {
        self.0.extend([b'v', volumes.len() as u8]);
        self.0.extend(volumes.iter().flat_map(|volume| volume.to_be_bytes()));
        self
    }

    pub fn about(mut self, about: &[(&str, &str)]) -> Self {
        self.0.push(b'P');
        for (name, value) in about {
            let value: Vec<u8> = value.bytes().chain([0]).collect();
            self = self.text(Some(name)).number(value.len() as u32).bytes(&value);
        }
        self.text(None)
    }

    /// Whole numbers of 16 bits, one channel.
    pub fn plain_sound(mut self, rate: u32) -> Self {
        const LITTLE_ENDIAN: u8 = 3;
        const MIDDLE: u8 = 0;
        self.0.extend([b'a', LITTLE_ENDIAN, 1]);
        self.0.extend(rate.to_be_bytes());
        self.0.extend([b'm', 1, MIDDLE]);
        self
    }

    pub fn finish(mut self) -> Vec<u8> {
        let length = self.0.len() - HEAD;
        self.0[..HEAD].copy_from_slice(&head(length, CONTROL));
        self.0
    }
}

fn head(length: usize, channel: u32) -> [u8; HEAD] {
    let mut head = [0; HEAD];
    head[..4].copy_from_slice(&(length as u32).to_be_bytes());
    head[4..8].copy_from_slice(&channel.to_be_bytes());
    head
}

/// A piece of sound for a stream that the server has opened for us.
pub fn sound(channel: u32, bytes: &[u8]) -> Vec<u8> {
    [&head(bytes.len(), channel), bytes].concat()
}

/// What the server says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    Answer(u32, Vec<u8>),
    /// The code says why not.
    Refused(u32, u32),
    /// Something of this kind is new, gone or different.
    Changed(Kind),
    /// Nothing that we need.
    Other,
}

/// The other side does not speak this language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nonsense;

/// Puts together what comes in pieces.
#[derive(Debug, Default)]
pub struct Messages(Vec<u8>);

impl Messages {
    pub fn add(&mut self, bytes: &[u8]) {
        self.0.extend(bytes);
    }

    /// The next whole one, if it is there.
    pub fn next(&mut self) -> Result<Option<Told>, Nonsense> {
        let Some((channel, whole)) = self.whole()? else { return Ok(None) };
        if channel != CONTROL {
            return Ok(Some(Told::Other));
        }
        read(&whole).map(Some).ok_or(Nonsense)
    }

    /// Its channel and what is in it.
    fn whole(&mut self) -> Result<Option<(u32, Vec<u8>)>, Nonsense> {
        let number = |at: usize| self.0.get(at..at + 4)?.try_into().ok().map(u32::from_be_bytes);
        let (Some(length), Some(channel)) = (number(0), number(4)) else { return Ok(None) };
        let length = length as usize;
        if length > LONGEST {
            return Err(Nonsense);
        }
        if self.0.len() < HEAD + length {
            return Ok(None);
        }
        let rest = self.0.split_off(HEAD + length);
        let whole = std::mem::replace(&mut self.0, rest);
        Ok(Some((channel, whole[HEAD..].to_vec())))
    }
}

fn read(bytes: &[u8]) -> Option<Told> {
    let mut answer = Answer(bytes);
    let (command, tag) = (answer.number()?, answer.number()?);
    Some(if command == Command::Reply as u32 {
        Told::Answer(tag, answer.0.to_vec())
    } else if command == Command::Error as u32 {
        Told::Refused(tag, answer.number()?)
    } else if command == Command::Event as u32 {
        Kind::of_event(answer.number()?).map_or(Told::Other, Told::Changed)
    } else {
        Told::Other
    })
}

/// Reads an answer from its beginning. Everything is `None` where something else was expected.
pub struct Answer<'a>(pub &'a [u8]);

impl<'a> Answer<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn letter(&mut self, letter: u8) -> Option<()> {
        (self.take(1)? == [letter]).then_some(())
    }

    fn plain(&mut self) -> Option<u32> {
        self.take(4)?.try_into().ok().map(u32::from_be_bytes)
    }

    pub fn number(&mut self) -> Option<u32> {
        self.letter(b'L')?;
        self.plain()
    }

    /// An index, which can also mean that there is none.
    fn index(&mut self) -> Option<Option<u32>> {
        self.number().map(|index| (index != NONE).then_some(index))
    }

    fn text(&mut self) -> Option<Option<String>> {
        if self.take(1)? == b"N" {
            return Some(None);
        }
        // The letter was not that of nothing, so it has to be that of a text. It was taken already.
        let length = self.0.iter().position(|byte| *byte == 0)?;
        let text = String::from_utf8_lossy(self.take(length)?).into_owned();
        self.take(1)?;
        Some(Some(text))
    }

    fn yes(&mut self) -> Option<bool> {
        match self.take(1)? {
            b"1" => Some(true),
            b"0" => Some(false),
            _ => None,
        }
    }

    fn volumes(&mut self) -> Option<Vec<u32>> {
        self.letter(b'v')?;
        let count = *self.take(1)?.first()?;
        (0..count).map(|_| self.plain()).collect()
    }

    fn about(&mut self) -> Option<About> {
        self.letter(b'P')?;
        let mut about = About::new();
        while let Some(name) = self.text()? {
            let length = self.number()? as usize;
            self.letter(b'x')?;
            if self.plain()? as usize != length {
                return None;
            }
            let value = self.take(length)?;
            let value = value.strip_suffix(&[0]).unwrap_or(value);
            // Some are pictures.
            if let Ok(value) = str::from_utf8(value) {
                about.insert(name, value.to_owned());
            }
        }
        Some(about)
    }

    /// The form of the sound, which nobody here needs.
    fn skip_form(&mut self) -> Option<()> {
        self.letter(b'a')?;
        self.take(6)?;
        self.skip_channels()
    }

    fn skip_channels(&mut self) -> Option<()> {
        self.letter(b'm')?;
        let count = *self.take(1)?.first()?;
        self.take(count.into()).map(drop)
    }

    fn skip_time(&mut self) -> Option<()> {
        self.letter(b'U')?;
        self.take(8).map(drop)
    }

    /// A list goes on until the message ends.
    fn list<T>(mut self, one: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let mut all = Vec::new();
        while !self.0.is_empty() {
            all.push(one(&mut self)?);
        }
        Some(all)
    }
}

/// An output or an input.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Device {
    pub index: u32,
    /// Stays the same after a restart.
    pub name: String,
    /// For the user.
    pub title: String,
    pub volumes: Vec<u32>,
    pub muted: bool,
    /// The levels of programs count from nothing, and not from the level of this output.
    pub flat: bool,
}

/// What one program plays or listens to. It can have several.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stream {
    pub index: u32,
    pub client: Option<u32>,
    pub device: u32,
    /// Empty where it cannot be changed.
    pub volumes: Vec<u32>,
    pub muted: bool,
    pub paused: bool,
    pub about: About,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Defaults {
    pub output: Option<String>,
    pub input: Option<String>,
}

pub fn outputs(bytes: &[u8]) -> Option<Vec<Device>> {
    let mut all = devices(bytes)?;
    all.retain(|(device, _)| device.name != NOWHERE);
    Some(all.into_iter().map(|(device, _)| device).collect())
}

/// Without those that only repeat what an output plays.
pub fn inputs(bytes: &[u8]) -> Option<Vec<Device>> {
    let mut all = devices(bytes)?;
    all.retain(|(_, other)| other.is_none());
    Some(all.into_iter().map(|(device, _)| device).collect())
}

/// Each one with the device that it belongs to. An output has an input that repeats it, and that
/// input names the output.
fn devices(bytes: &[u8]) -> Option<Vec<(Device, Option<u32>)>> {
    Answer(bytes).list(|answer| {
        let index = answer.number()?;
        let name = answer.text()?.unwrap_or_default();
        let title = answer.text()?;
        answer.skip_form()?;
        answer.index()?;
        let (volumes, muted) = (answer.volumes()?, answer.yes()?);
        let other = answer.index()?;
        answer.text()?;
        answer.skip_time()?;
        answer.text()?;
        let flat = answer.number()? & FLAT != 0;
        answer.about()?;
        answer.skip_time()?;
        answer.letter(b'V')?;
        answer.plain()?;
        answer.number()?;
        answer.number()?;
        answer.index()?;
        let mut ports = Vec::new();
        for _ in 0..answer.number()? {
            ports.push((answer.text()?, answer.text()?));
            answer.number()?;
        }
        let port = answer.text()?;
        let port = ports.iter().find(|(name, _)| *name == port && ports.len() > 1);
        let port = port.and_then(|(_, title)| title.as_deref());
        let title = title.filter(|title| !title.is_empty()).unwrap_or_else(|| name.clone());
        Some((Device { index, title: with_port(title, port), name, volumes, muted, flat }, other))
    })
}

/// One device can have a plug for headphones beside its speakers, and only one of both plays.
fn with_port(title: String, port: Option<&str>) -> String {
    match port {
        Some(port) if !title.to_lowercase().contains(&port.to_lowercase()) => {
            format!("{port} – {title}")
        }
        _ => title,
    }
}

pub fn playing(bytes: &[u8]) -> Option<Vec<Stream>> {
    Answer(bytes).list(|answer| {
        let mut stream = begin_stream(answer)?;
        stream.volumes = answer.volumes()?;
        skip_way(answer)?;
        stream.muted = answer.yes()?;
        stream.about = answer.about()?;
        stream.paused = answer.yes()?;
        let (has_volume, changes) = (answer.yes()?, answer.yes()?);
        if !(has_volume && changes) {
            stream.volumes.clear();
        }
        Some(stream)
    })
}

pub fn recording(bytes: &[u8]) -> Option<Vec<Stream>> {
    Answer(bytes).list(|answer| {
        let mut stream = begin_stream(answer)?;
        skip_way(answer)?;
        stream.about = answer.about()?;
        stream.paused = answer.yes()?;
        Some(stream)
    })
}

fn begin_stream(answer: &mut Answer<'_>) -> Option<Stream> {
    let index = answer.number()?;
    answer.text()?;
    answer.index()?;
    let (client, device) = (answer.index()?, answer.number()?);
    answer.skip_form()?;
    Some(Stream { index, client, device, ..Stream::default() })
}

/// How long the sound takes, and who changes its form.
fn skip_way(answer: &mut Answer<'_>) -> Option<()> {
    answer.skip_time()?;
    answer.skip_time()?;
    answer.text()?;
    answer.text().map(drop)
}

pub fn clients(bytes: &[u8]) -> Option<HashMap<u32, About>> {
    let all = Answer(bytes).list(|answer| {
        let index = answer.number()?;
        answer.text()?;
        answer.index()?;
        answer.text()?;
        Some((index, answer.about()?))
    });
    Some(all?.into_iter().collect())
}

pub fn defaults(bytes: &[u8]) -> Option<Defaults> {
    let mut answer = Answer(bytes);
    for _ in 0..4 {
        answer.text()?;
    }
    answer.letter(b'a')?;
    answer.take(6)?;
    Some(Defaults { output: answer.text()?, input: answer.text()? })
}

/// The loudest channel, where 1.0 is 100%.
pub fn level(volumes: &[u32]) -> f32 {
    volumes.iter().max().map_or(0.0, |most| *most as f32 / FULL as f32)
}

/// Every channel keeps its share, so that the balance stays as it is.
pub fn with_level(volumes: &[u32], level: f32) -> Vec<u32> {
    let most = volumes.iter().copied().max().unwrap_or_default();
    let wanted = f64::from(level.max(0.0)) * f64::from(FULL);
    let scaled = |volume: u32| match most {
        0 => wanted,
        _ => f64::from(volume) * wanted / f64::from(most),
    };
    volumes.iter().map(|volume| scaled(*volume).round() as u32).collect()
}

/// A server speaks the same language, so the tests can build one.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub mod other_side {
    use super::*;

    /// The number of a command, its tag and the rest of it.
    pub type Asked = (u32, u32, Vec<u8>);

    /// Nothing for a piece of sound.
    pub fn next(messages: &mut Messages) -> Option<Option<Asked>> {
        let (channel, whole) = messages.whole().unwrap()?;
        let mut answer = Answer(&whole);
        let asked = (channel == CONTROL)
            .then(|| (answer.number().unwrap(), answer.number().unwrap(), answer.0.to_vec()));
        Some(asked)
    }

    impl Answer<'_> {
        pub fn said(&mut self) -> Option<String> {
            self.text().unwrap()
        }

        pub fn is_true(&mut self) -> bool {
            self.yes().unwrap()
        }

        pub fn levels(&mut self) -> Vec<u32> {
            self.volumes().unwrap()
        }
    }

    impl Request {
        pub fn time(mut self) -> Self {
            self.0.push(b'U');
            self.0.extend([0; 8]);
            self
        }

        fn base(mut self) -> Self {
            self.0.push(b'V');
            self.0.extend(FULL.to_be_bytes());
            self
        }

        /// The form of the sound without its channels.
        pub fn form(mut self) -> Self {
            self.0.extend([b'a', 3, 2, 0, 0, 0xBB, 0x80]);
            self
        }

        /// `other` is the device that belongs to it.
        pub fn device(self, it: &Device, other: u32, ports: &[(&str, &str)], port: &str) -> Self {
            let mut all = self.number(it.index).text(Some(&it.name)).text(Some(&it.title));
            all = all.plain_sound(48_000).number(NONE).volumes(&it.volumes).yes(it.muted);
            all = all.number(other).text(None).time().text(None);
            all = all.number(if it.flat { FLAT } else { 0 }).about(&[("device.class", "sound")]);
            all = all.time().base().number(0).number(65_537).number(1).number(ports.len() as u32);
            for (name, title) in ports {
                all = all.text(Some(name)).text(Some(title)).number(100);
            }
            all.text(Some(port))
        }

        fn stream(self, it: &Stream) -> Self {
            let all = self.number(it.index).text(Some("a song")).number(NONE);
            all.number(it.client.unwrap_or(NONE)).number(it.device).plain_sound(44_100)
        }

        pub fn playing(self, it: &Stream) -> Self {
            let volumes = if it.volumes.is_empty() { &[FULL][..] } else { &it.volumes };
            let all = self.stream(it).volumes(volumes).time().time().text(None).text(None);
            all.yes(it.muted).values(&it.about).yes(it.paused).yes(true).yes(!it.volumes.is_empty())
        }

        pub fn recording(self, it: &Stream) -> Self {
            let all = self.stream(it).time().time().text(None).text(None);
            all.values(&it.about).yes(it.paused)
        }

        pub fn values(self, about: &About) -> Self {
            let about: Vec<_> = about.iter().map(|(name, value)| (&**name, &**value)).collect();
            self.about(&about)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// What a server would say, without what comes in front of a message.
    fn said(request: Request) -> Vec<u8> {
        request.finish()[HEAD + 10..].to_vec()
    }

    fn answer() -> Request {
        Request::new(Command::Reply, 0)
    }

    fn device(name: &str, title: &str) -> Device {
        let volumes = vec![FULL, FULL / 2];
        Device {
            index: 7,
            name: name.into(),
            title: title.into(),
            volumes,
            muted: true,
            flat: false,
        }
    }

    fn stream(index: u32) -> Stream {
        let about = About::from([("application.name".to_owned(), "Плеер".to_owned())]);
        let volumes = vec![FULL];
        Stream { index, client: Some(4), device: 7, volumes, about, ..Stream::default() }
    }

    #[test]
    fn a_device_has_its_name_and_the_plug_in_use() {
        let ports = [("out-speaker", "Speakers"), ("out-head", "Headphones")];
        let bytes = said(
            answer()
                .device(&device("alsa.one", "Built-in Audio"), 3, &ports, "out-head")
                .device(&device("bluez.two", "WH-1000"), 3, &[("head", "Headset")], "head")
                .device(&device("three", "USB Speakers"), 3, &ports, "out-speaker"),
        );
        let all = outputs(&bytes).unwrap();
        let titles: Vec<_> = all.iter().map(|one| one.title.as_str()).collect();
        assert_eq!(titles, ["Headphones – Built-in Audio", "WH-1000", "USB Speakers"]);
        assert_eq!((all[0].index, all[0].name.as_str()), (7, "alsa.one"));
        assert_eq!((&all[0].volumes[..], all[0].muted), (&[FULL, FULL / 2][..], true));
        assert_eq!(inputs(&bytes), Some(Vec::new()), "all of them belong to another one");
        // One byte is missing.
        assert_eq!(outputs(&bytes[..bytes.len() - 1]), None);
        assert_eq!(outputs(&[]), Some(Vec::new()));
        let flat = Device { flat: true, ..device("one", "One") };
        let bytes =
            said(answer().device(&flat, NONE, &[], "").device(&device(NOWHERE, ""), NONE, &[], ""));
        assert_eq!(outputs(&bytes), Some(vec![flat]));
    }

    #[test]
    fn programs_play_and_pause() {
        let fixed = Stream { paused: true, volumes: Vec::new(), ..stream(2) };
        let all = playing(&said(answer().playing(&stream(1)).playing(&fixed)));
        assert_eq!(all, Some(vec![stream(1), fixed]));
        let quiet = Stream { volumes: Vec::new(), ..stream(3) };
        assert_eq!(recording(&said(answer().recording(&quiet))), Some(vec![quiet]));
    }

    #[test]
    fn the_rest_is_read_as_well() {
        let about = [("application.process.id", "42")];
        let bytes = said(answer().number(4).text(Some("x")).number(NONE).text(None).about(&about));
        assert_eq!(clients(&bytes).unwrap()[&4]["application.process.id"], "42");

        let all = answer().text(Some("server")).text(None).text(None).text(None).form();
        let bytes = said(all.text(Some("alsa.one")).text(None).number(0));
        let wanted = Defaults { output: Some("alsa.one".into()), input: None };
        assert_eq!(defaults(&bytes), Some(wanted));
    }

    #[test]
    fn messages_come_in_pieces() {
        let event = Request::new(Command::Event, NONE).number(0x12).number(5).finish();
        let refused = Request::new(Command::Error, 9).number(5).finish();
        let all = [&event[..], &sound(0, &[1, 2, 3]), &refused, &answer().yes(true).finish()];
        let mut messages = Messages::default();
        let mut told = Vec::new();
        for byte in all.concat() {
            messages.add(&[byte]);
            told.extend(messages.next().unwrap());
        }
        let wanted = [
            Told::Changed(Kind::Playing),
            Told::Other,
            Told::Refused(9, 5),
            Told::Answer(0, b"1".to_vec()),
        ];
        assert_eq!(told, wanted);
        messages.add(b"HTTP/1.1 400 Bad Request");
        assert_eq!(messages.next(), Err(Nonsense));
    }

    #[test]
    fn nothing_makes_it_fall_over() {
        let whole =
            said(answer().playing(&stream(1)).device(&device("a", "b"), 3, &[("c", "d")], "c"));
        for length in 0..whole.len() {
            let part = &whole[..length];
            let _ = (outputs(part), playing(part), recording(part), clients(part), defaults(part));
            let _ = read(part);
        }
    }

    #[test]
    fn the_balance_stays() {
        assert_eq!(with_level(&[FULL, FULL / 2], 0.5), [FULL / 2, FULL / 4]);
        assert_eq!(with_level(&[0, 0], 0.25), [FULL / 4, FULL / 4]);
        assert_eq!(with_level(&[FULL], 1.5), [FULL + FULL / 2]);
        assert_eq!(with_level(&[], 0.5), Vec::<u32>::new());
        assert!((level(&[FULL / 4, FULL / 2]) - 0.5).abs() < f32::EPSILON);
        assert!(level(&[]).abs() < f32::EPSILON);
    }
}
