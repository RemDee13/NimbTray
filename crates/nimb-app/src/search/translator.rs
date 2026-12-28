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
use nimb_translate::{Answer, Session};
use nimb_ui::{SearchAct, SearchKind, SearchLine, SearchRow, SearchTile};
use slint::{Image, ModelRc, SharedString, VecModel};

use super::{Line, Thing};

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
    /// The system can get the language.
    Missing,
    /// Only the browser can help.
    Nothing,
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

/// With a capital letter, because it stands alone.
pub fn name(code: &str, shown_in: &str) -> String {
    let name = nimb_translate::name(code, shown_in).or_else(|| translate::english_name(code));
    let name = name.unwrap_or_else(|| code.to_owned());
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// The languages for a list, by their names.
pub fn listed(shown_in: &str) -> Vec<(&'static str, String)> {
    let mut all: Vec<_> = translate::listed().map(|code| (code, name(code, shown_in))).collect();
    all.sort_by_key(|(_, name)| name.to_lowercase());
    all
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
pub fn work(session: &Session, request: &Request, rules: &Translate, home: &str) -> Outcome {
    let text = &request.text;
    let from = request.from.clone().or_else(|| {
        let (likely, others) = guesses(home, &rules.recent);
        session.detect(text, &likely, &others)
    });
    let from = from.unwrap_or_else(|| by_letters(text, home).to_owned());
    let to = request.to.clone().unwrap_or_else(|| rules.target(&from, home));
    let came = if same(&from, &to) {
        Came::Same
    } else {
        match session.translate(text, &from, &to) {
            Answer::Done(text) => Came::Done(text),
            Answer::Missing => Came::Missing,
            Answer::Unknown | Answer::Failed => Came::Nothing,
        }
    };
    Outcome { from, to, came }
}

impl Translator {
    pub fn new(language: Language) -> Self {
        Self {
            session: Session::default(),
            home: home(language).to_owned(),
            works: nimb_translate::is_available(),
            wish: None,
            picked: None,
            offered: Vec::new(),
            spread: false,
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

    pub fn wants(&mut self, wish: Option<Wish>, rules: &Translate) {
        let named = |wish: &Option<Wish>| wish.as_ref().map(|wish| wish.to);
        if named(&wish) != named(&self.wish) {
            self.picked = None;
            self.spread = false;
            self.offered.clear();
        }
        self.wish = wish;
        self.offer(rules);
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
    pub fn arrive(&mut self, outcome: Outcome, rules: &Translate) -> bool {
        self.last = self.busy.take().map(|request| (request, outcome));
        self.offer(rules);
        self.outcome().is_none_or(|outcome| matches!(outcome.came, Came::Done(_)))
    }

    /// The languages stay in their places as long as the one of the translation is among them.
    fn offer(&mut self, rules: &Translate) {
        let (from, to) = match (self.outcome(), self.request()) {
            (Some(outcome), _) => (outcome.from.clone(), outcome.to.clone()),
            (None, Some(Request { from, to: Some(to), .. })) => {
                (from.unwrap_or_else(|| self.home.clone()), to)
            }
            _ => return,
        };
        let is_there = self.offered.contains(&to);
        if !is_there || self.offered.iter().any(|other| *other != to && same(other, &from)) {
            self.offered = rules.offered(&to, &from);
        }
    }

    fn shown(&self) -> Vec<String> {
        if !self.spread {
            return self.offered.clone();
        }
        listed(&self.home).into_iter().map(|(code, _)| code.to_owned()).collect()
    }

    fn target(&self) -> Option<String> {
        let own = self.outcome().map(|outcome| outcome.to.clone());
        own.or_else(|| self.request()?.to)
    }

    pub fn pick(&mut self, index: usize, rules: &Translate) {
        if let Some(language) = self.shown().get(index) {
            self.picked = Some(language.clone());
            self.spread = false;
            self.offer(rules);
        }
    }

    pub fn step(&mut self, step: i32, rules: &Translate) {
        let count = self.offered.len();
        let Some(target) = self.target().filter(|_| count > 0) else { return };
        let now = self.offered.iter().position(|language| *language == target).unwrap_or(0);
        let next = if step > 0 { now + 1 } else { now + count - 1 } % count;
        self.spread = false;
        self.pick(next, rules);
    }

    pub fn spread(&mut self) {
        self.spread = !self.spread;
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

    pub(super) fn lines(&self, rules: &Translate) -> Vec<Line> {
        let Some(request) = self.request() else { return Vec::new() };
        let (act, other) = match (nimb_shell::TYPES, rules.inserts) {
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
        let item = |kind, title: &str, note: &str| SearchRow {
            line: SearchLine::Item,
            act: SearchAct::Open,
            other: SearchAct::Nothing,
            ..row(title, note, kind)
        };
        let mut lines = Vec::new();
        let in_browser = |lines: &mut Vec<Line>, note: &str, to: &str| {
            let title = match &rules.browser {
                Browser::Own(form) => server(form),
                ready => ready.name().unwrap_or_default(),
            };
            let address = rules.browser.address(&request.text, to);
            let row = item(SearchKind::Translator, title, note);
            lines.push((row, Some(Thing::Web(address))));
        };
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
                    Came::Missing => {
                        // Nobody has to get the language that the whole computer speaks.
                        let missing = if same(to, &self.home) { from } else { to };
                        let row = item(SearchKind::Download, &name(missing), "");
                        lines.push((row, Some(Thing::Download)));
                        in_browser(&mut lines, &way, to);
                    }
                    Came::Nothing => in_browser(&mut lines, &way, to),
                }
            }
        }
        let shown = self.shown();
        if !shown.is_empty() {
            let target = self.target();
            let current = shown.iter().position(|language| Some(language) == target.as_ref());
            let names: Vec<_> = shown.iter().map(|code| name(code)).collect();
            let names = if self.spread { names } else { short(&names) };
            let tile = |name: String| SearchTile {
                picture: Image::default(),
                name: SharedString::from(name),
                place: 0.0,
            };
            let row = SearchRow {
                line: SearchLine::Languages,
                tiles: ModelRc::new(names.into_iter().map(tile).collect::<VecModel<_>>()),
                current: current.and_then(|index| index.try_into().ok()).unwrap_or(-1),
                spread: self.spread,
                ..SearchRow::default()
            };
            lines.push((row, None));
        }
        lines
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
    use nimb_core::search::translate::read;
    use slint::Model;

    use super::*;

    fn translator() -> Translator {
        let mut translator = Translator::new(Language::Russian);
        translator.works = true;
        translator
    }

    fn come(from: &str, to: &str, came: Came) -> Outcome {
        Outcome { from: from.to_owned(), to: to.to_owned(), came }
    }

    fn done(from: &str, to: &str, text: &str) -> Outcome {
        come(from, to, Came::Done(text.to_owned()))
    }

    fn things(translator: &Translator, rules: &Translate) -> Vec<Option<Thing>> {
        translator.lines(rules).into_iter().map(|(_, thing)| thing).collect()
    }

    #[test]
    fn only_the_last_text_is_translated() {
        let (mut translator, rules) = (translator(), Translate::default());
        translator.wants(read("переведи при на бразильский"), &rules);
        assert_eq!(things(&translator, &rules), [Some(Thing::Translating), None]);
        assert_eq!(translator.next().map(|request| request.text).as_deref(), Some("при"));
        translator.wants(read("переведи привет на бразильский"), &rules);
        assert_eq!(translator.next(), None, "one at a time");
        assert!(translator.arrive(done("ru", "pt-BR", "em"), &rules), "Return still waits");
        assert_eq!(things(&translator, &rules)[0], Some(Thing::Translating));
        assert_eq!(translator.next().map(|request| request.text).as_deref(), Some("привет"));
        assert!(translator.arrive(done("ru", "pt-BR", "olá"), &rules));
        assert_eq!(translator.next(), None, "it is there");
        assert_eq!(translator.done(), Some(("olá", "pt-BR")));
        assert_eq!(translator.used(), Some("pt-BR"));
        assert_eq!(translator.voice().as_deref(), Some("pt-BR"));
        translator.speaks("pt-BR".to_owned(), true);
        assert_eq!(translator.voice(), None);
        assert!(translator.lines(&rules)[0].0.speaks);
        translator.wants(read("привет"), &rules);
        assert!(!translator.is_on() && translator.lines(&rules).is_empty());
    }

    #[test]
    fn another_language_stays_until_the_text_names_one() {
        let (mut translator, rules) = (translator(), Translate::default());
        translator.wants(read("переведи привет"), &rules);
        assert_eq!(translator.lines(&rules).len(), 1, "nobody knows the language yet");
        translator.next();
        translator.arrive(done("ru", "en", "hello"), &rules);
        assert_eq!(translator.offered, ["en", "es", "de", "fr"]);
        translator.step(1, &rules);
        assert_eq!(translator.next().and_then(|request| request.to).as_deref(), Some("es"));
        translator.arrive(done("ru", "es", "hola"), &rules);
        assert_eq!(translator.offered, ["en", "es", "de", "fr"], "nothing jumps");
        assert_eq!(translator.lines(&rules)[1].0.current, 1);
        translator.step(-1, &rules);
        translator.step(-1, &rules);
        assert_eq!(translator.target().as_deref(), Some("fr"), "around the end");
        translator.wants(read("переведи привет мир"), &rules);
        assert_eq!(translator.target().as_deref(), Some("fr"));
        translator.wants(read("переведи привет мир на тайский"), &rules);
        assert_eq!(translator.target().as_deref(), Some("th"));
    }

    #[test]
    fn all_languages_are_one_press_away() {
        let (mut translator, rules) = (translator(), Translate::default());
        translator.wants(read("переведи кот на тайский"), &rules);
        translator.spread();
        let row = translator.lines(&rules).pop().unwrap_or_default().0;
        assert!(row.spread);
        let names: Vec<_> = row.tiles.iter().map(|tile| tile.name.to_string()).collect();
        assert_eq!(names.len(), translate::listed().count());
        let japanese = listed("ru").iter().position(|(code, _)| *code == "ja").unwrap_or(0);
        translator.pick(japanese, &rules);
        assert!(!translator.spread);
        assert_eq!(translator.target().as_deref(), Some("ja"));
        assert_eq!(translator.offered[0], "ja");
    }

    #[test]
    fn what_the_system_does_not_know_goes_to_the_browser() {
        let (mut translator, rules) = (translator(), Translate::default());
        translator.wants(read("переведи привет на греческий"), &rules);
        translator.next();
        assert!(!translator.arrive(come("ru", "el", Came::Nothing), &rules), "nobody opens it");
        let google = "https://translate.google.com/?sl=auto&tl=el&op=translate&text=";
        let is_google =
            |thing: &Option<Thing>| matches!(thing, Some(Thing::Web(to)) if to.starts_with(google));
        assert!(is_google(&things(&translator, &rules)[0]));
        translator.last = None;
        translator.next();
        translator.arrive(come("ru", "el", Came::Missing), &rules);
        let things = things(&translator, &rules);
        assert_eq!(things[0], Some(Thing::Download));
        assert!(is_google(&things[1]));
        assert_eq!(translator.used(), None);
    }

    #[test]
    fn the_same_language_needs_another_one() {
        let (mut translator, rules) = (translator(), Translate::default());
        translator.wants(read("переведи привет на русский"), &rules);
        translator.next();
        translator.arrive(come("ru", "ru", Came::Same), &rules);
        assert_eq!(things(&translator, &rules), [None, None]);
        translator.step(1, &rules);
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
        let (likely, others) = guesses("ru", &[]);
        for start in 0..8 {
            let session = Session::default();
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
        let outcome = work(&Session::default(), &request, &Translate::default(), "ru");
        assert_eq!(outcome, come("ru", "en", Came::Nothing));
    }
}
