//! What the search window knows about a translation: what is wanted, what is on its way, and what
//! has come. The translator itself works on another thread.

use std::collections::HashMap;

use nimb_core::{
    language::Language,
    search::{
        server,
        translate::{self, Browser, Translate, Wish, by_letters, guesses, same},
    },
};
use nimb_translate::{Answer, Session, Store, Trouble, find, has_system};
use nimb_ui::{SearchAct, SearchKind, SearchLine, SearchRow, SearchTile};
use slint::{ModelRc, SharedString, VecModel};

use super::{Line, Thing};
use crate::languages::{Languages, Way, megabytes};

/// Below these there is no use in a tab for the languages that are here, because English always is.
const FEW: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    text: String,
    from: Option<String>,
    to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    from: String,
    to: String,
    came: Came,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Came {
    Done(String),
    Same,
    /// These languages can be downloaded.
    Missing(Vec<&'static str>),
    /// Only the browser can help.
    Nothing,
    /// Everything is here, and still there is nothing.
    Failed,
}

pub struct Translator {
    /// It ends with the window.
    session: Session,
    /// The language of the program, as the system calls it.
    home: String,
    /// Whether this computer translates without the browser.
    works: bool,
    wish: Option<Wish>,
    /// Picked below the translation, instead of the one in the text.
    picked: Option<String>,
    offered: Vec<String>,
    spread: bool,
    /// Among all languages, those that are not here. Without a choice it depends on them.
    away: Option<bool>,
    busy: Option<Request>,
    last: Option<(Request, Outcome)>,
    /// Whether the system has a voice for a language, as far as it was asked.
    voices: HashMap<String, bool>,
}

/// The language of the interface, as the system calls it.
pub fn home(language: Language) -> &'static str {
    match language.code() {
        "" => "en",
        code => code,
    }
}

/// As it stands inside of a sentence.
pub fn spoken_name(code: &str, shown_in: &str) -> String {
    let name = nimb_translate::name(code, shown_in).or_else(|| translate::english_name(code));
    name.unwrap_or_else(|| code.to_owned())
}

/// With a capital letter, because it stands alone.
pub fn name(code: &str, shown_in: &str) -> String {
    let name = spoken_name(code, shown_in);
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// The languages that this computer has or can get, by their names.
pub fn listed(shown_in: &str) -> Vec<(&'static str, String)> {
    let mut codes: Vec<&'static str> =
        if has_system() { translate::of_system().collect() } else { vec!["en"] };
    for language in nimb_translate::languages() {
        // The system tells two countries apart where a download is for both.
        let is_known = codes.iter().any(|code| find(code).is_some_and(|own| own == language));
        if !is_known {
            codes.push(language.code);
        }
    }
    let mut all: Vec<_> = codes.into_iter().map(|code| (code, name(code, shown_in))).collect();
    all.sort_by_key(|(_, name)| name.to_lowercase());
    all
}

/// Those of the system that are on this computer. It takes a while.
pub fn of_system(session: &Session) -> Vec<String> {
    let codes: Vec<_> = translate::of_system().filter(|code| !same(code, "en")).collect();
    session.ready(&codes)
}

/// Without the country, where nothing else has the same name.
fn short(names: &[String]) -> Vec<String> {
    let cut = |name: &str| {
        let end = name.find(['(', '（', ',']).unwrap_or(name.len());
        name[..end].trim_end().to_owned()
    };
    let cuts: Vec<_> = names.iter().map(|name| cut(name)).collect();
    let is_one = |own: &String| cuts.iter().filter(|other| *other == own).count() == 1;
    let pairs = names.iter().zip(&cuts);
    pairs.map(|(name, cut)| if is_one(cut) { cut.clone() } else { name.clone() }).collect()
}

/// Waits for the system, so it runs on a thread of its own.
/// `ready` were downloaded.
pub fn work(
    session: &Session,
    request: &Request,
    rules: &Translate,
    home: &str,
    ready: &[String],
) -> Outcome {
    let text = &request.text;
    let from = request.from.clone().or_else(|| {
        let (likely, others) = guesses(home, &rules.recent, ready);
        session.detect(text, &likely, &others)
    });
    let from = from.unwrap_or_else(|| by_letters(text, home).to_owned());
    let to = request.to.clone().unwrap_or_else(|| rules.target(&from, home));
    let came = if same(&from, &to) {
        Came::Same
    } else {
        match session.translate(text, &from, &to) {
            Answer::Done(text) => Came::Done(text),
            Answer::Missing(languages) => Came::Missing(languages),
            Answer::Unknown => Came::Nothing,
            Answer::Failed => Came::Failed,
        }
    };
    Outcome { from, to, came }
}

impl Translator {
    pub fn new(language: Language, store: Store) -> Self {
        Self {
            session: Session::new(store),
            home: home(language).to_owned(),
            works: nimb_translate::is_available(),
            wish: None,
            picked: None,
            offered: Vec::new(),
            spread: false,
            away: None,
            busy: None,
            last: None,
            voices: HashMap::new(),
        }
    }

    pub fn session(&self) -> Session {
        self.session.clone()
    }

    pub fn home(&self) -> &str {
        &self.home
    }

    /// Without it, the answer needs no thread.
    pub fn works(&self) -> bool {
        self.works
    }

    pub fn wants(&mut self, wish: Option<Wish>, rules: &Translate, languages: &Languages) {
        let named = |wish: &Option<Wish>| wish.as_ref().map(|wish| wish.to);
        if named(&wish) != named(&self.wish) {
            self.picked = None;
            self.spread = false;
            self.offered.clear();
        }
        self.wish = wish;
        self.offer(rules, languages);
    }

    /// There is something to translate.
    pub fn is_on(&self) -> bool {
        self.wish.as_ref().is_some_and(|wish| !wish.text.is_empty())
    }

    /// The user wants a translation and nothing else, even if there is no text for it yet.
    pub fn is_alone(&self) -> bool {
        self.wish.as_ref().is_some_and(|wish| wish.is_plain)
    }

    fn request(&self) -> Option<Request> {
        let wish = self.wish.as_ref().filter(|_| self.is_on())?;
        Some(Request {
            text: wish.text.clone(),
            from: wish.from.map(str::to_owned),
            to: self.picked.clone().or_else(|| wish.to.map(str::to_owned)),
        })
    }

    /// What has come for the text that stands there now.
    fn outcome(&self) -> Option<&Outcome> {
        let (request, outcome) = self.last.as_ref()?;
        (self.request().as_ref() == Some(request)).then_some(outcome)
    }

    /// The next thing to translate. One at a time, because only the last one matters.
    pub fn next(&mut self) -> Option<Request> {
        if self.busy.is_some() || self.outcome().is_some() {
            return None;
        }
        self.busy = self.request();
        self.busy.clone()
    }

    /// Whether Return may still wait for it.
    pub fn arrive(&mut self, outcome: Outcome, rules: &Translate, languages: &Languages) -> bool {
        self.last = self.busy.take().map(|request| (request, outcome));
        self.offer(rules, languages);
        self.outcome().is_none_or(|outcome| matches!(outcome.came, Came::Done(_)))
    }

    /// The languages that the translation waits for.
    pub fn missing(&self) -> Option<&[&'static str]> {
        let outcome = self.outcome()?;
        if let Came::Missing(codes) = &outcome.came { Some(codes) } else { None }
    }

    /// One of them has come, and nothing else is on its way. True if it is worth another try.
    pub fn try_again(&mut self, languages: &Languages) -> bool {
        let has_come = self.missing().is_some_and(|codes| {
            !matches!(languages.way(codes), Way::Waits | Way::Comes { .. })
                && codes.iter().any(|code| languages.is_here(code))
        });
        if has_come {
            self.last = None;
        }
        has_come
    }

    /// The same text is worth another try.
    pub fn forget(&mut self) {
        self.last = None;
    }

    /// Other languages are ready than before.
    pub fn sort(&mut self, rules: &Translate, languages: &Languages) {
        self.offered.clear();
        self.offer(rules, languages);
    }

    /// The languages stay in their places as long as the one of the translation is among them.
    fn offer(&mut self, rules: &Translate, languages: &Languages) {
        let (from, to) = match (self.outcome(), self.request()) {
            (Some(outcome), _) => (outcome.from.clone(), outcome.to.clone()),
            (None, Some(Request { from, to: Some(to), .. })) => {
                (from.unwrap_or_else(|| self.home.clone()), to)
            }
            _ => return,
        };
        let is_there = self.offered.contains(&to);
        if !is_there || self.offered.iter().any(|other| *other != to && same(other, &from)) {
            self.offered = rules.offered(&to, &from, |code| languages.is_ready(code));
        }
    }

    /// All languages: those that are here, and those that can be downloaded.
    fn all(&self, languages: &Languages) -> (Vec<String>, Vec<String>) {
        let all = listed(&self.home).into_iter().map(|(code, _)| code.to_owned());
        let (ready, away): (Vec<_>, Vec<_>) = all.partition(|code| languages.is_ready(code));
        (ready, away.into_iter().filter(|code| find(code).is_some()).collect())
    }

    fn shows_away(&self, ready: usize, away: usize) -> bool {
        away > 0 && self.away.unwrap_or(ready < FEW)
    }

    fn shown(&self, languages: &Languages) -> Vec<String> {
        if !self.spread {
            return self.offered.clone();
        }
        let (ready, away) = self.all(languages);
        if self.shows_away(ready.len(), away.len()) { away } else { ready }
    }

    fn target(&self) -> Option<String> {
        let own = self.outcome().map(|outcome| outcome.to.clone());
        own.or_else(|| self.request()?.to)
    }

    pub fn pick(&mut self, index: usize, rules: &Translate, languages: &Languages) {
        if let Some(language) = self.shown(languages).get(index) {
            self.picked = Some(language.clone());
            self.spread = false;
            self.offer(rules, languages);
        }
    }

    pub fn step(&mut self, step: i32, rules: &Translate, languages: &Languages) {
        let count = self.offered.len();
        let Some(target) = self.target().filter(|_| count > 0) else { return };
        let now = self.offered.iter().position(|language| *language == target).unwrap_or(0);
        let next = if step > 0 { now + 1 } else { now + count - 1 } % count;
        self.spread = false;
        self.pick(next, rules, languages);
    }

    pub fn spread(&mut self) {
        self.spread = !self.spread;
        self.away = None;
    }

    /// Shows the other half of all languages.
    pub fn turn(&mut self, away: bool) {
        self.away = Some(away);
    }

    /// The language that a voice is wanted for, and nobody has looked for one yet.
    pub fn voice(&self) -> Option<String> {
        let outcome = self.outcome().filter(|outcome| matches!(outcome.came, Came::Done(_)))?;
        (!self.voices.contains_key(&outcome.to)).then(|| outcome.to.clone())
    }

    pub fn speaks(&mut self, language: String, speaks: bool) {
        self.voices.insert(language, speaks);
    }

    /// The translation that is shown, with its language.
    pub fn done(&self) -> Option<(&str, &str)> {
        let outcome = self.outcome()?;
        if let Came::Done(text) = &outcome.came { Some((text, &outcome.to)) } else { None }
    }

    /// The language that somebody learns or needs, which is not the own one.
    pub fn used(&self) -> Option<&str> {
        self.done().map(|(_, to)| to).filter(|to| !same(to, &self.home))
    }

    pub(super) fn lines(&self, rules: &Translate, languages: &Languages) -> Vec<Line> {
        let Some(request) = self.request() else { return Vec::new() };
        let (act, other) = match (nimb_shell::types(), rules.inserts) {
            (false, _) => (SearchAct::Copy, SearchAct::Nothing),
            (true, false) => (SearchAct::Copy, SearchAct::Insert),
            (true, true) => (SearchAct::Insert, SearchAct::Copy),
        };
        let row = |title: &str, note: &str, kind| SearchRow {
            line: SearchLine::Translation,
            title: title.into(),
            note: note.into(),
            kind,
            act,
            other,
            ..SearchRow::default()
        };
        let name = |code: &str| name(code, &self.home);
        let in_browser = |note: &str, to: &str| {
            let title = match &rules.browser {
                Browser::Own(form) => server(form),
                ready => ready.name().unwrap_or_default(),
            };
            let row = SearchRow {
                line: SearchLine::Item,
                act: SearchAct::Open,
                other: SearchAct::Nothing,
                ..row(title, note, SearchKind::Translator)
            };
            (row, Some(Thing::Web(rules.browser.address(&request.text, to))))
        };
        let mut lines = Vec::new();
        match self.outcome() {
            None => lines.push((row("…", "", SearchKind::Translating), Some(Thing::Translating))),
            Some(Outcome { from, to, came }) => {
                let way = format!("{} → {}", name(from), name(to));
                match came {
                    Came::Done(text) => {
                        let speaks = self.voices.get(to).copied().unwrap_or(false);
                        let row = SearchRow { speaks, ..row(text, &way, SearchKind::Nothing) };
                        lines.push((row, Some(Thing::Translation(text.clone()))));
                    }
                    Came::Same => {
                        let row = SearchRow {
                            act: SearchAct::Nothing,
                            other: SearchAct::Nothing,
                            ..row(&request.text, &name(to), SearchKind::Same)
                        };
                        lines.push((row, None));
                    }
                    Came::Missing(codes) => {
                        let address = rules.browser.address(&request.text, to);
                        let state = languages.way(codes);
                        lines.push(self.download(codes, state, &way, address));
                        if state != Way::Stopped(Trouble::Offline) {
                            lines.push(in_browser("", to));
                        }
                        // What stopped it comes first, and needs an answer.
                        if matches!(state, Way::Stopped(_)) {
                            return lines;
                        }
                    }
                    Came::Nothing => lines.push(in_browser(&way, to)),
                    Came::Failed => {
                        let row = SearchRow {
                            line: SearchLine::Item,
                            act: SearchAct::Open,
                            other: SearchAct::Web,
                            ..row("", &way, SearchKind::NotTranslated)
                        };
                        let address = rules.browser.address(&request.text, to);
                        lines.push((row, Some(Thing::Again(address))));
                        lines.push(in_browser("", to));
                    }
                }
            }
        }
        lines.extend(self.languages(languages));
        lines
    }

    /// The row about languages that are not here.
    fn download(&self, codes: &[&'static str], state: Way, way: &str, address: String) -> Line {
        let size: u64 = codes.iter().filter_map(|code| find(code)).map(|one| one.download()).sum();
        let plain = |place: usize| -> SharedString {
            codes.get(place).map(|code| spoken_name(code, &self.home)).unwrap_or_default().into()
        };
        let row = |kind, count| SearchRow {
            line: SearchLine::Item,
            title: plain(0),
            text: plain(1),
            kind,
            count,
            act: SearchAct::Open,
            other: SearchAct::Web,
            ..SearchRow::default()
        };
        let on_its_way = |kind, seen, share| SearchRow {
            line: SearchLine::Loading,
            title: codes.first().map(|code| name(code, &self.home)).unwrap_or_default().into(),
            seen,
            share,
            act: SearchAct::Nothing,
            ..row(kind, megabytes(size))
        };
        let get = |address| Some(Thing::Download(codes.to_vec(), address));
        match state {
            Way::Rests => {
                let note = way.into();
                (SearchRow { note, ..row(SearchKind::Download, megabytes(size)) }, get(address))
            }
            Way::Waits => (on_its_way(SearchKind::Waiting, 0, 0.0), Some(Thing::Loading(address))),
            Way::Comes { bytes, total } => {
                let share = bytes as f32 / total.max(1) as f32;
                // Nothing is there until the first megabyte is.
                let seen = (bytes / 1_000_000).try_into().unwrap_or(i32::MAX);
                (on_its_way(SearchKind::Loading, seen, share), Some(Thing::Loading(address)))
            }
            Way::Stopped(Trouble::Offline) => {
                let row = row(SearchKind::CutOff, megabytes(size));
                (SearchRow { other: SearchAct::Nothing, ..row }, get(String::new()))
            }
            Way::Stopped(Trouble::NoRoom { needed, free }) => {
                let seen = (free / 1_000_000).try_into().unwrap_or(i32::MAX);
                let row = row(SearchKind::NoRoom, megabytes(needed));
                (SearchRow { seen, ..row }, Some(Thing::NoRoom(address)))
            }
            Way::Stopped(Trouble::Failed | Trouble::Stopped) => {
                (row(SearchKind::NotLoaded, megabytes(size)), get(address))
            }
        }
    }

    /// The languages below the translation.
    fn languages(&self, languages: &Languages) -> Option<Line> {
        let shown = self.shown(languages);
        if shown.is_empty() {
            return None;
        }
        let target = self.target()?;
        let current = shown.iter().position(|language| *language == target);
        let current = current.or_else(|| {
            shown.iter().position(|one| find(one).is_some_and(|one| find(&target) == Some(one)))
        });
        let names: Vec<_> = shown.iter().map(|code| name(code, &self.home)).collect();
        let names = if self.spread { names } else { short(&names) };
        let tile = |(name, code): (String, &String)| SearchTile {
            name: name.into(),
            size: languages.missing(code),
            ..SearchTile::default()
        };
        let tiles = names.into_iter().zip(&shown).map(tile).collect::<VecModel<_>>();
        let count = |count: usize| count.try_into().unwrap_or(i32::MAX);
        let (ready, away) = if self.spread { self.all(languages) } else { Default::default() };
        let row = SearchRow {
            line: SearchLine::Languages,
            tiles: ModelRc::new(tiles),
            current: current.map_or(-1, count),
            spread: self.spread,
            ready: count(ready.len()),
            away: count(away.len()),
            shows_away: self.shows_away(ready.len(), away.len()),
            ..SearchRow::default()
        };
        Some((row, None))
    }
}

/// A thread may still work for it.
impl Drop for Translator {
    fn drop(&mut self) {
        self.session.end();
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use nimb_core::search::translate::read;
    use nimb_translate::store;
    use slint::Model;

    use super::*;

    fn translator() -> Translator {
        let mut translator = Translator::new(Language::Russian, store(PathBuf::new(), None));
        translator.works = true;
        translator
    }

    fn come(from: &str, to: &str, came: Came) -> Outcome {
        Outcome { from: from.to_owned(), to: to.to_owned(), came }
    }

    fn done(from: &str, to: &str, text: &str) -> Outcome {
        come(from, to, Came::Done(text.to_owned()))
    }

    /// A computer with these languages, whatever the one with the test has.
    fn computer() -> Languages {
        Languages::sample(&[], &["ru", "pt-BR", "es", "de", "fr", "th", "ja"])
    }

    fn things(
        translator: &Translator,
        rules: &Translate,
        languages: &Languages,
    ) -> Vec<Option<Thing>> {
        translator.lines(rules, languages).into_iter().map(|(_, thing)| thing).collect()
    }

    #[test]
    fn only_the_last_text_is_translated() {
        let (mut translator, rules, all) = (translator(), Translate::default(), computer());
        translator.wants(read("переведи при на бразильский"), &rules, &all);
        assert_eq!(things(&translator, &rules, &all), [Some(Thing::Translating), None]);
        assert_eq!(translator.next().map(|request| request.text).as_deref(), Some("при"));
        translator.wants(read("переведи привет на бразильский"), &rules, &all);
        assert_eq!(translator.next(), None, "one at a time");
        assert!(translator.arrive(done("ru", "pt-BR", "em"), &rules, &all), "Return still waits");
        assert_eq!(things(&translator, &rules, &all)[0], Some(Thing::Translating));
        assert_eq!(translator.next().map(|request| request.text).as_deref(), Some("привет"));
        assert!(translator.arrive(done("ru", "pt-BR", "olá"), &rules, &all));
        assert_eq!(translator.next(), None, "it is there");
        assert_eq!(translator.done(), Some(("olá", "pt-BR")));
        assert_eq!(translator.used(), Some("pt-BR"));
        assert_eq!(translator.voice().as_deref(), Some("pt-BR"));
        translator.speaks("pt-BR".to_owned(), true);
        assert_eq!(translator.voice(), None);
        assert!(translator.lines(&rules, &all)[0].0.speaks);
        translator.wants(read("привет"), &rules, &all);
        assert!(!translator.is_on() && translator.lines(&rules, &all).is_empty());
    }

    #[test]
    fn another_language_stays_until_the_text_names_one() {
        let (mut translator, rules, all) = (translator(), Translate::default(), computer());
        translator.wants(read("переведи привет"), &rules, &all);
        assert_eq!(translator.lines(&rules, &all).len(), 1, "nobody knows the language yet");
        translator.next();
        translator.arrive(done("ru", "en", "hello"), &rules, &all);
        assert_eq!(translator.offered, ["en", "es", "de", "fr"]);
        translator.step(1, &rules, &all);
        assert_eq!(translator.next().and_then(|request| request.to).as_deref(), Some("es"));
        translator.arrive(done("ru", "es", "hola"), &rules, &all);
        assert_eq!(translator.offered, ["en", "es", "de", "fr"], "nothing jumps");
        assert_eq!(translator.lines(&rules, &all)[1].0.current, 1);
        translator.step(-1, &rules, &all);
        translator.step(-1, &rules, &all);
        assert_eq!(translator.target().as_deref(), Some("fr"), "around the end");
        translator.wants(read("переведи привет мир"), &rules, &all);
        assert_eq!(translator.target().as_deref(), Some("fr"));
        translator.wants(read("переведи привет мир на тайский"), &rules, &all);
        assert_eq!(translator.target().as_deref(), Some("th"));
    }

    #[test]
    fn all_languages_are_one_press_away() {
        let (mut translator, rules, all) = (translator(), Translate::default(), computer());
        translator.wants(read("переведи кот на тайский"), &rules, &all);
        translator.spread();
        let row = translator.lines(&rules, &all).pop().unwrap_or_default().0;
        assert!(row.spread);
        let names = |row: &SearchRow| -> Vec<_> {
            row.tiles.iter().map(|tile| (tile.name.to_string(), tile.size)).collect()
        };
        let ready = names(&row);
        assert!(!row.shows_away && ready.iter().all(|(_, size)| *size == 0));
        assert_eq!(row.ready as usize, ready.len());
        translator.turn(true);
        let row = translator.lines(&rules, &all).pop().unwrap_or_default().0;
        let away = names(&row);
        assert!(row.shows_away && away.iter().all(|(_, size)| *size > 0));
        assert_eq!(row.away as usize, away.len());
        // Two countries can share a download, and "Portuguese" is one.
        assert!(away.len() + ready.len() >= nimb_translate::languages().len());
        translator.turn(false);
        let japanese = translator.shown(&all).iter().position(|code| code == "ja").unwrap_or(0);
        translator.pick(japanese, &rules, &all);
        assert!(!translator.spread);
        assert_eq!(translator.target().as_deref(), Some("ja"));
        assert_eq!(translator.offered[0], "ja");
    }

    #[test]
    fn what_the_system_does_not_know_goes_to_the_browser() {
        let (mut translator, rules, all) = (translator(), Translate::default(), computer());
        translator.wants(read("переведи привет на греческий"), &rules, &all);
        translator.next();
        assert!(
            !translator.arrive(come("ru", "el", Came::Nothing), &rules, &all),
            "nobody opens it"
        );
        let google = "https://translate.google.com/?sl=auto&tl=el&op=translate&text=";
        let is_google =
            |thing: &Option<Thing>| matches!(thing, Some(Thing::Web(to)) if to.starts_with(google));
        assert!(is_google(&things(&translator, &rules, &all)[0]));
        translator.last = None;
        translator.next();
        translator.arrive(come("ru", "el", Came::Failed), &rules, &all);
        let things = things(&translator, &rules, &all);
        assert!(matches!(&things[0], Some(Thing::Again(to)) if to.starts_with(google)));
        assert!(is_google(&things[1]));
        assert_eq!(translator.used(), None);
        translator.forget();
        assert!(translator.next().is_some(), "once more");
    }

    #[test]
    fn a_language_that_is_not_here_can_be_downloaded() {
        let (mut translator, rules, all) = (translator(), Translate::default(), computer());
        translator.wants(read("переведи привет на греческий"), &rules, &all);
        translator.next();
        let missing = come("ru", "el", Came::Missing(vec!["ru", "el"]));
        assert!(!translator.arrive(missing, &rules, &all), "Return does not get it by itself");
        assert_eq!(translator.missing(), Some(&["ru", "el"][..]));
        let lines = translator.lines(&rules, &all);
        let (row, thing) = &lines[0];
        assert!(matches!(thing, Some(Thing::Download(codes, _)) if codes == &["ru", "el"]));
        assert_eq!((row.kind, row.other), (SearchKind::Download, SearchAct::Web));
        assert!(row.count > 50, "both of them");
        assert!(matches!(lines[1], (_, Some(Thing::Web(_)))));
        assert_eq!(lines[2].0.tiles.iter().filter(|tile| tile.size > 0).count(), 1);
        assert!(!translator.try_again(&all));
        let here = Languages::sample(&["el"], &[]);
        assert!(translator.try_again(&here));
        assert!(translator.next().is_some());
    }

    #[test]
    fn every_way_of_a_download_has_a_row() {
        let translator = translator();
        let row = |state| {
            let (row, thing) = translator.download(&["el"], state, "way", "https://a.b".into());
            (row.kind, row.seen, row.count, row.act, row.other, thing.is_some())
        };
        let (open, nothing, web) = (SearchAct::Open, SearchAct::Nothing, SearchAct::Web);
        let size = find("el").map_or(0, |one| megabytes(one.download()));
        assert_eq!(row(Way::Rests), (SearchKind::Download, 0, size, open, web, true));
        assert_eq!(row(Way::Waits), (SearchKind::Waiting, 0, size, nothing, web, true));
        let comes = Way::Comes { bytes: 12_900_000, total: 26_000_000 };
        assert_eq!(row(comes), (SearchKind::Loading, 12, size, nothing, web, true));
        let stopped = |trouble| row(Way::Stopped(trouble));
        let offline = (SearchKind::CutOff, 0, size, open, nothing, true);
        assert_eq!(stopped(Trouble::Offline), offline);
        let no_room = Trouble::NoRoom { needed: 36_000_000, free: 20_500_000 };
        assert_eq!(stopped(no_room), (SearchKind::NoRoom, 20, 36, open, web, true));
        assert_eq!(stopped(Trouble::Failed), (SearchKind::NotLoaded, 0, size, open, web, true));
    }

    #[test]
    fn the_same_language_needs_another_one() {
        let (mut translator, rules, all) = (translator(), Translate::default(), computer());
        translator.wants(read("переведи привет на русский"), &rules, &all);
        translator.next();
        translator.arrive(come("ru", "ru", Came::Same), &rules, &all);
        assert_eq!(things(&translator, &rules, &all), [None, None]);
        translator.step(1, &rules, &all);
        assert_eq!(translator.target().as_deref(), Some("en"));
    }

    #[test]
    fn a_country_is_named_only_where_it_matters() {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let long = names(&["Португальский (Бразилия)", "Тайский", "Chinese, Simplified"]);
        assert_eq!(short(&long), ["Португальский", "Тайский", "Chinese"]);
        let two = names(&["Португальский (Бразилия)", "Португальский (Португалия)"]);
        assert_eq!(short(&two), two);
        assert_eq!(short(&names(&["ポルトガル語（ブラジル）"])), ["ポルトガル語"]);
    }

    /// With every language in the list the system once answered as it liked.
    #[cfg(target_os = "macos")] // Windows needs a sentence.
    #[test]
    fn a_word_has_the_same_language_every_time() {
        if !nimb_translate::is_available() {
            return;
        }
        let words = [
            ("привет", "ru"),
            ("вода", "ru"),
            ("дякую", "uk"),
            ("hello", "en"),
            ("obrigado", "pt"),
            ("สวัสดี", "th"),
            ("καλημέρα", "el"),
        ];
        let (likely, others) = guesses("ru", &[], &[]);
        for start in 0..8 {
            let session = Session::new(store(PathBuf::new(), None));
            for (word, language) in words {
                let found = session.detect(word, &likely, &others);
                assert_eq!(found.as_deref(), Some(language), "{word}, start {start}");
            }
            session.end();
        }
    }

    /// Asks the real system, where it can answer.
    #[test]
    fn a_computer_without_a_translator_opens_the_browser() {
        if nimb_translate::is_available() {
            return;
        }
        let request = Request { text: "привет".to_owned(), from: None, to: None };
        let session = Session::new(store(PathBuf::new(), None));
        let outcome = work(&session, &request, &Translate::default(), "ru", &[]);
        assert_eq!(outcome, come("ru", "en", Came::Nothing));
    }
}
