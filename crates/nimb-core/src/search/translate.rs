//! Wishes for a translation as people type them, in Russian and in English, and what the user can
//! choose about them.
//!
//! "переведи привет на бразильский", "как будет спасибо по-тайски", "hello in thai".

use serde::{Deserialize, Serialize};

use super::{PLACE, fill, in_address};
use crate::world::search::simple;

/// In an own address, what stands for the language.
pub const LANGUAGE: &str = "%l";
/// Beside each other below a translation.
pub const SHOWN: usize = 4;
/// More were not used lately.
const MOST_RECENT: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Translate {
    pub on: bool,
    /// For a text in the language of the user without a word about another one. `None` is the one
    /// that was used last.
    pub to: Option<String>,
    /// Return puts the translation into the application in front, and Return with the other key
    /// copies it.
    pub inserts: bool,
    pub browser: Browser,
    /// The languages that were chosen, the last one first.
    pub recent: Vec<String>,
}

impl Default for Translate {
    fn default() -> Self {
        Self { on: true, to: None, inserts: false, browser: Browser::default(), recent: Vec::new() }
    }
}

impl Translate {
    pub fn remember(&mut self, language: &str) {
        self.recent.retain(|other| other != language);
        self.recent.insert(0, language.to_owned());
        self.recent.truncate(MOST_RECENT);
    }

    /// The language for a text in `from`, when the user has named none.
    pub fn target(&self, from: &str, home: &str) -> String {
        if !same(from, home) {
            return home.to_owned();
        }
        let chosen = self.to.iter().chain(&self.recent).map(String::as_str);
        let mut all = chosen.chain(FIRST.iter().copied());
        all.find(|language| !same(language, from)).unwrap_or(home).to_owned()
    }

    /// The languages below a translation: the one that is there, those of last time, and then the
    /// ones that most people learn. What still has to be downloaded comes last.
    pub fn offered(&self, to: &str, from: &str, is_ready: impl Fn(&str) -> bool) -> Vec<String> {
        let mut offered = vec![to.to_owned()];
        let mut others: Vec<&str> = Vec::new();
        for language in self.recent.iter().map(String::as_str).chain(FIRST.iter().copied()) {
            let is_new = [from, to].iter().chain(&others).all(|known| !same(known, language));
            if is_new {
                others.push(language);
            }
        }
        // Those that are equal keep their order.
        others.sort_by_key(|language| !is_ready(language));
        offered.extend(others.into_iter().take(SHOWN - 1).map(str::to_owned));
        offered
    }
}

const FIRST: [&str; 6] = ["en", "es", "de", "fr", "zh-Hans", "it"];

/// The translator that the browser opens for a language that the system does not have.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Browser {
    #[default]
    Google,
    DeepL,
    Yandex,
    /// The address of the user, with [`PLACE`] and perhaps [`LANGUAGE`] in it.
    Own(String),
}

impl Browser {
    pub const READY: [Self; 3] = [Self::Google, Self::DeepL, Self::Yandex];

    pub fn name(&self) -> Option<&'static str> {
        match self {
            Self::Google => Some("Google"),
            Self::DeepL => Some("DeepL"),
            Self::Yandex => Some("Yandex"),
            Self::Own(_) => None,
        }
    }

    pub fn address(&self, text: &str, to: &str) -> String {
        let form = match self {
            Self::Google => "https://translate.google.com/?sl=auto&tl=%l&op=translate&text=%s",
            Self::DeepL => "https://www.deepl.com/translator#auto/%l/%s",
            Self::Yandex => "https://translate.yandex.ru/?source_lang=auto&target_lang=%l&text=%s",
            Self::Own(form) => form,
        };
        let short = to.split('-').next().unwrap_or(to);
        let language = match (self, to) {
            (Self::Google, "zh-Hans") => "zh-CN",
            (Self::Google, "zh-Hant") => "zh-TW",
            (Self::Google, "nb" | "nn") => "no",
            (Self::Google, "pt-PT") | (Self::Yandex | Self::DeepL, "pt-BR") => to,
            (Self::DeepL, "zh-Hans" | "zh-Hant" | "en-GB" | "en-US") => to,
            (Self::Yandex, "nb" | "nn") => "no",
            (Self::Own(_), _) => to,
            _ => short,
        };
        // The text comes last, because it may have the sign for the language in it.
        fill(&form.replacen(LANGUAGE, &in_address(language), 1), text)
    }

    /// Whether the address of the user has a place for the text.
    pub fn takes(form: &str) -> bool {
        // The rest of the address is checked without the sign for the language.
        super::is_address(&form.replacen(LANGUAGE, "en", 1)) && form.contains(PLACE)
    }
}

/// A language: its name in the system, the beginnings of its Russian adjectives, other words for
/// it, and its English name first among them.
struct Tongue {
    code: &'static str,
    adjectives: &'static [&'static str],
    words: &'static [&'static str],
}

const fn tongue(
    code: &'static str,
    adjectives: &'static [&'static str],
    words: &'static [&'static str],
) -> Tongue {
    Tongue { code, adjectives, words }
}

/// The first ones are those that macOS translates, for the lists of the user.
const TONGUES: &[Tongue] = &[
    tongue("en", &["английск"], &["english", "англ", "инглиш"]),
    tongue("es", &["испанск"], &["spanish", "исп"]),
    tongue("zh-Hans", &["китайск"], &["chinese", "simplified chinese", "mandarin"]),
    tongue("hi", &["индийск"], &["hindi", "хинди"]),
    tongue("ar", &["арабск", "египетск"], &["arabic"]),
    tongue("pt-BR", &["бразильск"], &["brazilian portuguese", "brazilian"]),
    tongue("pt-PT", &["португальск"], &["portuguese", "european portuguese"]),
    tongue("ru", &["русск"], &["russian", "рус"]),
    tongue("ja", &["японск"], &["japanese"]),
    tongue("de", &["немецк", "австрийск"], &["german", "нем"]),
    tongue("fr", &["французск"], &["french", "франц"]),
    tongue("ko", &["корейск"], &["korean"]),
    tongue("it", &["итальянск"], &["italian", "итал"]),
    tongue("tr", &["турецк"], &["turkish"]),
    tongue("vi", &["вьетнамск"], &["vietnamese"]),
    tongue("pl", &["польск"], &["polish"]),
    tongue("uk", &["украинск"], &["ukrainian", "укр"]),
    tongue("th", &["тайск", "таиландск"], &["thai"]),
    tongue("id", &["индонезийск"], &["indonesian"]),
    tongue("nl", &["голландск", "нидерландск"], &["dutch"]),
    tongue("sv", &["шведск"], &["swedish"]),
    tongue("da", &["датск"], &["danish"]),
    tongue("fi", &["финск"], &["finnish"]),
    tongue("nb", &["норвежск"], &["norwegian"]),
    tongue("he", &["израильск"], &["hebrew", "иврит", "иврите"]),
    tongue("ms", &["малайск", "малайзийск"], &["malay"]),
    tongue("zh-Hant", &["тайваньск"], &["traditional chinese", "taiwanese"]),
    tongue("es-MX", &["мексиканск"], &["mexican spanish", "mexican"]),
    tongue("en-GB", &["британск"], &["british english", "british"]),
    tongue("en-US", &["американск"], &["american english", "american"]),
    // The rest can be downloaded, or it is for the browser.
    tongue("af", &[], &["afrikaans", "африкаанс"]),
    tongue("sq", &["албанск"], &["albanian"]),
    tongue("am", &["амхарск"], &["amharic"]),
    tongue("hy", &["армянск"], &["armenian"]),
    tongue("az", &["азербайджанск"], &["azerbaijani"]),
    tongue("eu", &["баскск"], &["basque"]),
    tongue("ba", &["башкирск"], &["bashkir"]),
    tongue("be", &["белорусск", "беларуск"], &["belarusian"]),
    tongue("bn", &["бенгальск"], &["bengali", "бенгали"]),
    tongue("bs", &["боснийск"], &["bosnian"]),
    tongue("bg", &["болгарск"], &["bulgarian"]),
    tongue("my", &["бирманск"], &["burmese"]),
    tongue("yue", &["кантонск"], &["cantonese"]),
    tongue("ca", &["каталанск", "каталонск"], &["catalan"]),
    tongue("hr", &["хорватск"], &["croatian"]),
    tongue("cs", &["чешск"], &["czech"]),
    tongue("eo", &[], &["esperanto", "эсперанто"]),
    tongue("et", &["эстонск"], &["estonian"]),
    tongue("tl", &["филиппинск", "тагальск"], &["tagalog", "filipino", "тагалог"]),
    tongue("gl", &["галисийск"], &["galician"]),
    tongue("ka", &["грузинск"], &["georgian"]),
    tongue("el", &["греческ"], &["greek"]),
    tongue("gu", &[], &["gujarati", "гуджарати"]),
    tongue("hu", &["венгерск"], &["hungarian"]),
    tongue("is", &["исландск"], &["icelandic"]),
    tongue("ga", &["ирландск"], &["irish"]),
    tongue("kn", &[], &["kannada", "каннада"]),
    tongue("kk", &["казахск"], &["kazakh"]),
    tongue("km", &["кхмерск", "камбоджийск"], &["khmer"]),
    tongue("ky", &["киргизск", "кыргызск"], &["kyrgyz"]),
    tongue("lo", &["лаосск"], &["lao"]),
    tongue("la", &["латинск"], &["latin", "латынь", "латыни"]),
    tongue("lv", &["латышск", "латвийск"], &["latvian"]),
    tongue("lt", &["литовск"], &["lithuanian"]),
    tongue("lb", &["люксембургск"], &["luxembourgish"]),
    tongue("mk", &["македонск"], &["macedonian"]),
    tongue("ml", &[], &["malayalam", "малаялам"]),
    tongue("mt", &["мальтийск"], &["maltese"]),
    tongue("mr", &[], &["marathi", "маратхи"]),
    tongue("mn", &["монгольск"], &["mongolian"]),
    tongue("ne", &["непальск"], &["nepali"]),
    tongue("nn", &[], &["nynorsk", "нюнорск"]),
    tongue("fa", &["персидск", "иранск"], &["persian", "farsi", "фарси"]),
    tongue("ro", &["румынск", "молдавск"], &["romanian"]),
    tongue("sr", &["сербск"], &["serbian"]),
    tongue("si", &["сингальск"], &["sinhala"]),
    tongue("sk", &["словацк"], &["slovak"]),
    tongue("sl", &["словенск"], &["slovenian"]),
    tongue("sw", &[], &["swahili", "суахили"]),
    tongue("tg", &["таджикск"], &["tajik"]),
    tongue("ta", &["тамильск"], &["tamil"]),
    tongue("tt", &["татарск"], &["tatar"]),
    tongue("te", &[], &["telugu", "телугу"]),
    tongue("tk", &["туркменск"], &["turkmen"]),
    tongue("ur", &[], &["urdu", "урду"]),
    tongue("ug", &["уйгурск"], &["uyghur"]),
    tongue("uz", &["узбекск"], &["uzbek"]),
    tongue("cy", &["валлийск"], &["welsh"]),
    tongue("yi", &[], &["yiddish", "идиш"]),
];
/// So many of them are translated by macOS.
const OF_SYSTEM: usize = 27;

/// Those that macOS translates, without the ones that differ only by a country.
pub fn of_system() -> impl Iterator<Item = &'static str> {
    TONGUES[..OF_SYSTEM].iter().map(|tongue| tongue.code)
}

/// The English name, for a system that has no names.
pub fn english_name(code: &str) -> Option<String> {
    let tongue = TONGUES.iter().find(|tongue| tongue.code == code);
    let tongue = tongue.or_else(|| TONGUES.iter().find(|tongue| same(tongue.code, code)))?;
    let mut letters = tongue.words[0].chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

/// Whether two names of the system mean one language, as "pt" and "pt-BR" do. The two ways to
/// write Chinese are different ones.
pub fn same(one: &str, other: &str) -> bool {
    let base = |code: &str| code.split('-').next().map(str::to_owned);
    one == other
        || (base(one) == base(other) && !(one.starts_with("zh-") && other.starts_with("zh-")))
}

/// For a guess at the language of a text: those that can be translated, with the likely ones
/// first, and the others. `ready` were downloaded.
pub fn guesses(
    home: &str,
    recent: &[String],
    ready: &[String],
) -> (Vec<&'static str>, Vec<&'static str>) {
    let base = |code: &'static str| if code.starts_with("zh") { code } else { plain(code) };
    let mut likely = Vec::new();
    let known = |code: &str| TONGUES.iter().map(|tongue| tongue.code).find(|own| same(own, code));
    let used = recent.iter().chain(ready).map(String::as_str);
    let first = [home, "en"].into_iter().chain(used);
    for code in first.filter_map(known).chain(of_system()).map(base) {
        if !likely.contains(&code) {
            likely.push(code);
        }
    }
    let others = TONGUES[OF_SYSTEM..].iter().map(|tongue| base(tongue.code));
    let others = others.filter(|code| !likely.contains(code)).collect();
    (likely, others)
}

/// A guess by the letters alone, for a system that does not know languages. The browser guesses
/// better, so only the direction matters.
pub fn by_letters<'a>(text: &str, home: &'a str) -> &'a str {
    const CYRILLIC: [&str; 11] = ["ru", "uk", "be", "bg", "sr", "mk", "kk", "ky", "mn", "tg", "tt"];
    let of = |letter: char| match letter {
        '\u{400}'..='\u{52f}' => Some("ru"),
        '\u{370}'..='\u{3ff}' => Some("el"),
        '\u{590}'..='\u{5ff}' => Some("he"),
        '\u{600}'..='\u{6ff}' => Some("ar"),
        '\u{900}'..='\u{97f}' => Some("hi"),
        '\u{e00}'..='\u{e7f}' => Some("th"),
        '\u{10a0}'..='\u{10ff}' => Some("ka"),
        '\u{3040}'..='\u{30ff}' => Some("ja"),
        '\u{4e00}'..='\u{9fff}' => Some("zh-Hans"),
        '\u{ac00}'..='\u{d7af}' => Some("ko"),
        letter if letter.is_alphabetic() => Some("en"),
        _ => None,
    };
    let base = home.split('-').next().unwrap_or(home);
    let own = match base {
        base if CYRILLIC.contains(&base) => "ru",
        "el" | "he" | "ar" | "hi" | "th" | "ka" | "ja" | "ko" => base,
        "zh" => "zh-Hans",
        _ => "en",
    };
    // Japanese has Chinese signs too, so the first letters of its own decide.
    let mut found = text.chars().filter_map(of);
    let first = found.next().unwrap_or(own);
    let first = if first == "zh-Hans" && found.any(|other| other == "ja") { "ja" } else { first };
    if first == own { home } else { first }
}

fn plain(code: &'static str) -> &'static str {
    code.split('-').next().unwrap_or(code)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    /// With the letters and the signs of the user. Empty while the user has not come to it yet.
    pub text: String,
    pub from: Option<&'static str>,
    pub to: Option<&'static str>,
    /// The user has said "translate", so nothing else is wanted. Without it, the text can also be
    /// the name of a file.
    pub is_plain: bool,
}

/// What stands before the text. With `false` it is a wish only together with a language.
const BEGINS: &[(&str, bool)] = &[
    ("переведи мне", true),
    ("переведи", true),
    ("переведите", true),
    ("перевести", true),
    ("как переводится", true),
    ("как перевести", true),
    ("перевод", false),
    ("как будет", false),
    ("как сказать", false),
    ("как называется", false),
    ("как пишется", false),
    ("скажи", false),
    ("как", false),
    ("translate", true),
    ("translation of", false),
    ("how do you say", false),
    ("how do i say", false),
    ("how would you say", false),
    ("how to say", false),
    ("how do you write", false),
    ("what is", false),
    ("whats", false),
    ("say", false),
];

/// They say what kind of text comes and do not belong to it.
const KINDS: &[&str] = &[
    "слово",
    "слова",
    "фразу",
    "фраза",
    "фразы",
    "предложение",
    "предложения",
    "текст",
    "текста",
    "word",
    "phrase",
    "sentence",
    "text",
];

/// Between the language and the text, as in "как по-тайски будет спасибо".
const BETWEEN: &[&str] = &["будет", "сказать", "называется", "пишется", "звучит"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    From,
    To,
}

/// A word with the place where it stands.
struct Word {
    begin: usize,
    end: usize,
    simple: String,
}

/// `None` when nobody wants a translation.
pub fn read(text: &str) -> Option<Wish> {
    let all = words(text);
    let mut words = &all[..];
    let polite = |word: &Word| ["пожалуйста", "please"].contains(&word.simple.as_str());
    while let Some((_, rest)) = words.split_last().filter(|(last, _)| polite(last)) {
        words = rest;
    }
    let begins = BEGINS.iter().find_map(|(form, enough)| Some((after(words, form)?, *enough)));
    let (mut rest, is_enough) = begins.unwrap_or((words, false));
    let has_verb = begins.is_some();

    let (mut from, mut to) = (None, None);
    let mut keep = |role, language| {
        let place = if role == Role::From { &mut from } else { &mut to };
        let is_free = place.is_none();
        if is_free {
            *place = Some(language);
        }
        is_free
    };
    if has_verb {
        while let Some((role, language, others)) = first_language(rest) {
            if !keep(role, language) {
                break;
            }
            rest = others;
        }
    }
    // Only the plain word "как" is too little for a text that comes first, as in "как дела".
    let is_how = has_verb && after(words, "как").is_some_and(|others| others.len() == rest.len());
    while let Some((role, language, others)) = last_language(rest, has_verb) {
        if is_how || !keep(role, language) {
            break;
        }
        rest = others;
    }
    // One language alone says from which one only together with the verb.
    if to.is_none() && !is_enough {
        return None;
    }
    if to.is_some() || from.is_some() {
        rest = rest
            .split_first()
            .filter(|(word, _)| BETWEEN.contains(&&*word.simple))
            .map_or(rest, |(_, rest)| rest);
    }
    if let Some((_, others)) = rest
        .split_first()
        .filter(|(word, rest)| has_verb && !rest.is_empty() && KINDS.contains(&&*word.simple))
    {
        rest = others;
    }
    let inside = match (rest.first(), rest.last()) {
        (Some(first), Some(last)) => bare(&text[first.begin..last.end]),
        _ => "",
    };
    // Without a verb there is no wish before the text is there.
    if inside.is_empty() && !has_verb {
        return None;
    }
    Some(Wish { text: inside.to_owned(), from, to, is_plain: has_verb })
}

fn words(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut end = 0;
    for part in text.split_whitespace() {
        // Every part comes after the one before.
        let begin = end + text[end..].find(part).unwrap_or(0);
        end = begin + part.len();
        words.push(Word { begin, end, simple: simple(part) });
    }
    words
}

/// The words that come after a form.
fn after<'a>(words: &'a [Word], form: &str) -> Option<&'a [Word]> {
    let mut rest = words;
    for wanted in form.split(' ') {
        let (word, others) = rest.split_first()?;
        if word.simple != wanted {
            return None;
        }
        rest = others;
    }
    Some(rest)
}

/// Takes the signs off that only stand around a text.
fn bare(text: &str) -> &str {
    let text = text.trim_start_matches([':', '-', '—', '–', ' ']).trim();
    const PAIRS: [(char, char); 7] =
        [('"', '"'), ('«', '»'), ('“', '”'), ('„', '“'), ('\'', '\''), ('‘', '’'), ('”', '”')];
    let inside = PAIRS.iter().find_map(|(open, close)| {
        let inside = text.strip_prefix(*open)?.strip_suffix(*close)?;
        // Two texts in quotes beside each other are not one.
        (!inside.contains([*open, *close])).then_some(inside.trim())
    });
    inside.unwrap_or(text)
}

const TO: [&str; 4] = ["на", "to", "into", "in"];
const FROM: [&str; 3] = ["с", "со", "from"];

/// "на тайский", "по-тайски" or "from thai" at the beginning, and the words after it.
fn first_language(words: &[Word]) -> Option<(Role, &'static str, &[Word])> {
    let (first, rest) = words.split_first()?;
    if let Some(language) = first.simple.strip_prefix("по ").and_then(adverb) {
        return Some((Role::To, language, rest));
    }
    if first.simple == "по" {
        let (second, rest) = rest.split_first()?;
        return Some((Role::To, adverb(&second.simple)?, rest));
    }
    let role = role(&first.simple)?;
    let (language, length) = [2, 1].into_iter().find_map(|length| {
        let name = rest.get(..length)?;
        Some((named(name, true)?, length))
    })?;
    let rest = &rest[length..];
    let is_noun = |word: &Word| ["язык", "языке", "языка"].contains(&&*word.simple);
    let rest = rest.split_first().filter(|(word, _)| is_noun(word)).map_or(rest, |(_, rest)| rest);
    Some((role, language, rest))
}

/// The same at the end, with the words before it. Without a verb, "на тайском" only says how
/// something is written, as in "договор на английском".
fn last_language(words: &[Word], has_verb: bool) -> Option<(Role, &'static str, &[Word])> {
    let (last, before) = words.split_last()?;
    if let Some(language) = last.simple.strip_prefix("по ").and_then(adverb) {
        return Some((Role::To, language, before));
    }
    if let Some((role, rest)) = before.split_last()
        && role.simple == "по"
        && let Some(language) = adverb(&last.simple)
    {
        return Some((Role::To, language, rest));
    }
    let is_noun = ["язык", "языке", "языка"].contains(&&*last.simple);
    let words = if is_noun { before } else { words };
    [2, 1].into_iter().find_map(|length| {
        let (rest, name) = words.split_at(words.len().checked_sub(length)?);
        let language = named(name, has_verb)?;
        let (preposition, rest) = rest.split_last()?;
        let role = role(&preposition.simple)?;
        // "hello in thai" is a wish, and "welcome to thai" is not.
        let says_enough = has_verb || ["на", "in"].contains(&&*preposition.simple);
        says_enough.then_some((role, language, rest))
    })
}

fn role(preposition: &str) -> Option<Role> {
    if TO.contains(&preposition) {
        Some(Role::To)
    } else {
        FROM.contains(&preposition).then_some(Role::From)
    }
}

/// The language that one or two words name. `loosely` takes every form of an adjective, and not
/// only the one that answers "into which language".
fn named(words: &[Word], loosely: bool) -> Option<&'static str> {
    if let [first, second] = words {
        let whole = format!("{} {}", first.simple, second.simple);
        if let Some(tongue) = TONGUES.iter().find(|tongue| tongue.words.contains(&&*whole)) {
            return Some(tongue.code);
        }
        // "бразильский португальский" is the first of them.
        let codes = [first, second].map(|word| one_word(&word.simple, loosely));
        let [Some(one), Some(other)] = codes else { return None };
        return (same(one, other) && one.contains('-')).then_some(one);
    }
    words.first().and_then(|word| one_word(&word.simple, loosely))
}

fn one_word(word: &str, loosely: bool) -> Option<&'static str> {
    const ENDS: [&str; 4] = ["ий", "ом", "ого", "ому"];
    let ends = if loosely { &ENDS[..] } else { &ENDS[..1] };
    let fits = |tongue: &&Tongue| {
        let is_form =
            |begin: &&str| word.strip_prefix(*begin).is_some_and(|end| ends.contains(&end));
        tongue.words.contains(&word) || tongue.adjectives.iter().any(is_form)
    };
    TONGUES.iter().find(fits).map(|tongue| tongue.code)
}

/// "тайски" after "по".
fn adverb(word: &str) -> Option<&'static str> {
    let begin = word.strip_suffix('и')?;
    TONGUES.iter().find(|tongue| tongue.adjectives.contains(&begin)).map(|tongue| tongue.code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(text: &str) -> (String, Option<&'static str>, Option<&'static str>) {
        let Some(wish) = read(text) else { panic!("{text} is a wish") };
        (wish.text, wish.from, wish.to)
    }

    #[test]
    fn a_wish_names_a_text_and_a_language() {
        for (text, inside, to) in [
            ("переведи \"привет\" на бразильский", "привет", "pt-BR"),
            ("Переведи «Привет, мир!» на Тайский", "Привет, мир!", "th"),
            ("переведи привет на английский язык", "привет", "en"),
            ("переведи мне слово кот на испанский, пожалуйста", "кот", "es"),
            ("переведи на тайский спасибо", "спасибо", "th"),
            ("переведи на тайский: Где здесь аптека?", "Где здесь аптека?", "th"),
            ("переведи на английский язык я опоздаю", "я опоздаю", "en"),
            ("перевод кот на тайский", "кот", "th"),
            ("перевод слова кот на тайский", "кот", "th"),
            ("привет на бразильский", "привет", "pt-BR"),
            ("привет по-испански", "привет", "es"),
            ("привет по испански", "привет", "es"),
            ("как будет спасибо на японском", "спасибо", "ja"),
            ("как будет спасибо по-японски?", "спасибо", "ja"),
            ("как по-тайски будет спасибо", "спасибо", "th"),
            ("как по-тайски спасибо", "спасибо", "th"),
            ("как на грузинском языке спасибо", "спасибо", "ka"),
            ("как сказать я тебя люблю по-итальянски", "я тебя люблю", "it"),
            ("переведи кот на бразильский португальский", "кот", "pt-BR"),
            ("переведи кот на иврит", "кот", "he"),
            ("переведи кот на хинди", "кот", "hi"),
            ("переведи на пол упала ложка на немецкий", "на пол упала ложка", "de"),
            ("translate hello to spanish", "hello", "es"),
            ("Translate \"good morning\" into Brazilian Portuguese", "good morning", "pt-BR"),
            ("translate to thai: thank you!", "thank you!", "th"),
            ("hello in thai", "hello", "th"),
            ("how do you say thank you in Portuguese?", "thank you", "pt-PT"),
            ("what is water in traditional chinese", "water", "zh-Hant"),
        ] {
            assert_eq!(wish(text), (inside.to_owned(), None, Some(to)), "{text}");
        }
    }

    #[test]
    fn the_language_can_be_left_out_after_a_verb() {
        assert_eq!(wish("переведи Bom dia, tudo bem?"), ("Bom dia, tudo bem?".into(), None, None));
        assert_eq!(wish("translate good morning"), ("good morning".into(), None, None));
        assert_eq!(wish("как переводится lease"), ("lease".into(), None, None));
        assert_eq!(wish("переведи hola с испанского"), ("hola".into(), Some("es"), None));
        let both = ("hello".into(), Some("en"), Some("th"));
        assert_eq!(wish("переведи hello с английского на тайский"), both);
        assert_eq!(wish("переведи с английского на тайский hello"), both);
        assert_eq!(wish("translate hello from english to thai"), both);
    }

    #[test]
    fn an_unfinished_wish_has_no_text() {
        for (text, to) in [("переведи", None), ("переведи на тайский", Some("th"))]
        {
            let expected = Wish { text: String::new(), from: None, to, is_plain: true };
            assert_eq!(read(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn other_texts_are_no_wishes() {
        for text in [
            "",
            "на",
            "тайский",
            "на тайский",
            "по-тайски",
            "перевод",
            "перевод договора",
            "перевод денег.pdf",
            "договор на английском",
            "учебник английский",
            "как дела",
            "как сварить кофе",
            "как будет погода",
            "поездка на море",
            "скажи привет",
            "say hello",
            "what is water",
            "welcome to german",
            "time in Tokyo",
            "10 cm in inches",
            "сколько лет Киану Ривзу",
            "translate.txt",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_foreign_text_comes_home() {
        let mut rules = Translate::default();
        assert_eq!(rules.target("pt", "ru"), "ru");
        assert_eq!(rules.target("ru", "ru"), "en");
        assert_eq!(rules.target("en", "en"), "es");
        rules.remember("th");
        rules.remember("pt-BR");
        rules.remember("th");
        assert_eq!(rules.recent, ["th", "pt-BR"]);
        assert_eq!(rules.target("ru", "ru"), "th");
        rules.to = Some("de".to_owned());
        assert_eq!(rules.target("ru", "ru"), "de");
        assert_eq!(rules.target("de", "de"), "th", "the same language would be no translation");
        let all = |_: &str| true;
        assert_eq!(rules.offered("pt-BR", "ru", all), ["pt-BR", "th", "en", "es"]);
        assert_eq!(rules.offered("ka", "en", all), ["ka", "th", "pt-BR", "es"]);
        let some = |code: &str| ["en", "fr", "pt-BR"].contains(&code);
        assert_eq!(rules.offered("th", "ru", some), ["th", "pt-BR", "en", "fr"]);
    }

    #[test]
    fn languages_with_a_country_are_the_same_ones() {
        assert!(same("pt", "pt-BR"));
        assert!(same("en-GB", "en"));
        assert!(!same("zh-Hans", "zh-Hant"));
        assert!(!same("ru", "uk"));
    }

    #[test]
    fn a_guess_begins_with_the_language_of_the_user() {
        let (likely, others) =
            guesses("ru", &["pt-BR".to_owned(), "ka".to_owned()], &["cs".to_owned()]);
        assert_eq!(likely[..5], ["ru", "en", "pt", "ka", "cs"]);
        assert!(likely.contains(&"zh-Hant") && !likely.contains(&"pt-BR"));
        assert!(others.contains(&"el") && !others.contains(&"ka") && !others.contains(&"en"));
    }

    #[test]
    fn letters_say_whether_a_text_is_foreign() {
        for (text, home, language) in [
            ("привет", "ru", "ru"),
            ("привіт", "uk", "uk"),
            ("«привет»", "en", "ru"),
            ("hello", "ru", "en"),
            ("bom dia", "pt-BR", "pt-BR"),
            ("สวัสดี", "ru", "th"),
            ("日本語です", "zh-Hans", "ja"),
            ("你好", "zh-Hans", "zh-Hans"),
            ("123", "de", "de"),
        ] {
            assert_eq!(by_letters(text, home), language, "{text}");
        }
    }

    #[test]
    fn the_browser_gets_the_text_and_the_language() {
        let of = |browser: Browser, to| browser.address("a & b %l", to);
        assert_eq!(
            of(Browser::Google, "zh-Hans"),
            "https://translate.google.com/?sl=auto&tl=zh-CN&op=translate&text=a%20%26%20b%20%25l"
        );
        assert_eq!(
            of(Browser::DeepL, "el"),
            "https://www.deepl.com/translator#auto/el/a%20%26%20b%20%25l"
        );
        assert!(of(Browser::Yandex, "es-MX").contains("target_lang=es&"));
        let own = "https://example.com/%l?q=%s";
        assert!(Browser::takes(own) && Browser::takes("https://example.com/?q=%s"));
        assert!(!Browser::takes("https://example.com/%l") && !Browser::takes("example.com/%s"));
        let own = Browser::Own(own.to_owned());
        assert_eq!(of(own, "ka"), "https://example.com/ka?q=a%20%26%20b%20%25l");
    }

    #[test]
    fn every_language_has_one_name() {
        let mut codes: Vec<_> = TONGUES.iter().map(|tongue| tongue.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), TONGUES.len());
        assert_eq!(of_system().last(), Some("zh-Hant"));
        assert_eq!(english_name("pt-BR").as_deref(), Some("Brazilian portuguese"));
        assert_eq!(english_name("pt").as_deref(), Some("Brazilian portuguese"));
        assert_eq!(english_name("xx"), None);
    }
}
