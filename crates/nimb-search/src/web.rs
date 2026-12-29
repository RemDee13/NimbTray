//! Answers to questions, from Wikipedia and Wikidata. Both work without a key and an account.
//!
//! Wikipedia gets the words of the question, and Wikidata the entry of the article and what is
//! asked about it. Nothing is stored.

use std::{collections::HashMap, thread};

use nimb_core::{
    calendar::date::Date,
    search::{
        facts::{self, Claim, Told, Value, When},
        in_address,
        question::{Fact, Question},
    },
};
use nimb_pictures::{Problem, download_as};
use serde::Deserialize;

/// Whoever runs a program for Wikipedia is asked to say which one it is and where it comes from.
/// It is the same for everybody.
const NAME: &str = concat!(
    "User-Agent: NimbTray/",
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);
const LONGEST: u64 = 1024 * 1024;
/// Letters of an article. A sentence that ends earlier is not worth the space it leaves.
const LONGEST_TEXT: usize = 320;
const SHORTEST_TEXT: usize = 80;
/// Articles for the user to choose from.
const MOST_ARTICLES: usize = 5;
/// The first article can be about somebody else with that name.
const MOST_TRIES: usize = 2;

/// The beginning of an article.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub title: String,
    pub text: String,
    pub address: String,
    /// What Wikidata calls it.
    entry: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// What was asked for, and the place of the article that it is about.
    pub told: Option<(Told, usize)>,
    pub articles: Vec<Article>,
}

/// Wikipedia and Wikidata, or a small server of a test in their place.
#[derive(Debug, Clone, Default)]
pub struct Web {
    instead: Option<String>,
}

impl Web {
    /// `today` is the date here, which an age depends on.
    pub fn ask(&self, question: &Question, today: Date) -> Result<Reply, Problem> {
        let russian = is_russian(&question.subject);
        let articles = self.articles(&question.subject, russian)?;
        let mut told = None;
        if let Some(fact) = question.fact {
            for (place, article) in articles.iter().enumerate().take(MOST_TRIES) {
                let Some(entry) = &article.entry else { continue };
                told = self.tell(fact, entry, today, russian)?.map(|told| (told, place));
                if told.is_some() {
                    break;
                }
            }
        }
        Ok(Reply { told, articles })
    }

    fn articles(&self, subject: &str, russian: bool) -> Result<Vec<Article>, Problem> {
        let language = if russian { "ru" } else { "en" };
        let query = format!(
            "/w/api.php?action=query&format=json&formatversion=2&generator=search&gsrlimit={MOST_ARTICLES}\
             &gsrsearch={}&prop=extracts|pageprops|info&exintro=1&explaintext=1&exchars=500\
             &exlimit={MOST_ARTICLES}&ppprop=wikibase_item|disambiguation&inprop=url",
            in_address(subject)
        );
        let answer = self.load(&format!("https://{language}.wikipedia.org"), &query)?;
        read_articles(&answer).ok_or(Problem::NoAnswer)
    }

    fn tell(
        &self,
        fact: Fact,
        entry: &str,
        today: Date,
        russian: bool,
    ) -> Result<Option<Told>, Problem> {
        // One property has some hundred bytes, and a whole entry can have half a megabyte.
        let ask = |property: &'static str| {
            let query = format!(
                "/w/api.php?action=wbgetclaims&format=json&entity={entry}&property={property}"
            );
            let answer = self.load(WIKIDATA, &query)?;
            read_claims(&answer).ok_or(Problem::NoAnswer)
        };
        let answers: Vec<Result<Vec<Claim>, Problem>> = thread::scope(|scope| {
            let asked: Vec<_> = fact
                .properties()
                .iter()
                .map(|property| scope.spawn(move || ask(property)))
                .collect();
            asked.into_iter().map(|asked| asked.join().unwrap_or(Err(Problem::NoAnswer))).collect()
        });
        let mut claims = Vec::new();
        for answer in answers {
            claims.extend(answer?);
        }
        let entries = facts::entries(fact, &claims);
        let names = if entries.is_empty() { Vec::new() } else { self.names(&entries, russian)? };
        Ok(facts::tell(fact, &claims, &names, today, russian))
    }

    fn names(&self, entries: &[&str], russian: bool) -> Result<Vec<String>, Problem> {
        let query = format!(
            "/w/api.php?action=wbgetentities&format=json&ids={}&props=labels&languages={}",
            entries.join("|"),
            // The last one is a name that is the same everywhere.
            if russian { "ru|en|mul" } else { "en|mul" }
        );
        let answer = self.load(WIKIDATA, &query)?;
        read_names(&answer, entries, russian).ok_or(Problem::NoAnswer)
    }

    fn load(&self, server: &str, query: &str) -> Result<Vec<u8>, Problem> {
        let server = self.instead.as_deref().unwrap_or(server);
        download_as(NAME, &format!("{server}{}", query.replace('|', "%7C")), LONGEST)
    }
}

const WIKIDATA: &str = "https://www.wikidata.org";

/// The language of the question is the one of the answer.
fn is_russian(text: &str) -> bool {
    text.chars().any(|letter| matches!(letter, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'))
}

fn read_articles(answer: &[u8]) -> Option<Vec<Article>> {
    #[derive(Deserialize)]
    struct Answer {
        // Missing when nothing was found.
        query: Option<Query>,
    }
    #[derive(Deserialize)]
    struct Query {
        #[serde(default)]
        pages: Vec<Page>,
    }
    #[derive(Deserialize)]
    struct Page {
        title: String,
        #[serde(default)]
        index: u32,
        #[serde(default)]
        extract: String,
        #[serde(default)]
        fullurl: String,
        #[serde(default)]
        pageprops: Properties,
    }
    #[derive(Default, Deserialize)]
    struct Properties {
        wikibase_item: Option<String>,
        disambiguation: Option<String>,
    }
    let answer: Answer = serde_json::from_slice(answer).ok()?;
    let mut pages = answer.query.map(|query| query.pages).unwrap_or_default();
    pages.sort_by_key(|page| page.index);
    // A page that only lists others with the same name answers nothing.
    let pages = pages.into_iter().filter(|page| page.pageprops.disambiguation.is_none());
    let article = |page: Page| Article {
        title: page.title,
        text: tidy(&page.extract),
        address: page.fullurl,
        entry: page.pageprops.wikibase_item.filter(|entry| is_entry(entry)),
    };
    Some(pages.map(article).collect())
}

/// It becomes a part of an address.
fn is_entry(entry: &str) -> bool {
    entry.strip_prefix('Q').is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|letter| letter.is_ascii_digit())
    })
}

/// The first sentences in one paragraph, without what was cut out of them, such as the sounds of a
/// name.
fn tidy(text: &str) -> String {
    let mut tidy = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for (torn, whole) in
        [("( ", "("), (" )", ")"), ("(; ", "("), ("(, ", "("), (" ()", ""), (" ,", ",")]
    {
        tidy = tidy.replace(torn, whole);
    }
    let cut = tidy.trim_end_matches(['.', '…', ' ']).len();
    let was_cut = tidy.ends_with("...") || tidy.ends_with('…');
    let end = tidy.char_indices().nth(LONGEST_TEXT).map_or(tidy.len(), |(end, _)| end);
    if end == tidy.len() && !was_cut {
        return tidy;
    }
    let start = &tidy[..end.min(cut)];
    let sentence = start.rfind(". ").filter(|at| start[..*at].chars().count() > SHORTEST_TEXT);
    match sentence {
        Some(at) => start[..=at].to_owned(),
        None => {
            let whole = start.rfind(' ').map_or(start, |at| &start[..at]);
            format!("{}…", whole.trim_end_matches([',', ';', ':', ' ']))
        }
    }
}

fn read_claims(answer: &[u8]) -> Option<Vec<Claim>> {
    #[derive(Deserialize)]
    struct Answer {
        claims: serde_json::Value,
    }
    #[derive(Deserialize)]
    struct Statement {
        mainsnak: Snak,
        rank: String,
        #[serde(default)]
        qualifiers: HashMap<String, Vec<Snak>>,
    }
    #[derive(Deserialize)]
    struct Snak {
        #[serde(default)]
        snaktype: String,
        datavalue: Option<serde_json::Value>,
    }
    // Since when, until when, and on which day it was counted.
    const SINCE: &str = "P580";
    const UNTIL: &str = "P582";
    const AT: &str = "P585";
    const DIED: &str = "P570";

    let answer: Answer = serde_json::from_slice(answer).ok()?;
    if answer.claims.is_array() {
        // Without any it is an empty list.
        return Some(Vec::new());
    }
    let claims: HashMap<String, Vec<Statement>> = serde_json::from_value(answer.claims).ok()?;
    let mut read = Vec::new();
    for (property, statements) in claims {
        for statement in statements.into_iter().filter(|statement| statement.rank != "deprecated") {
            let snak = &statement.mainsnak;
            let value = snak.datavalue.as_ref().and_then(read_value);
            // Somebody has died, even if nobody knows when.
            let is_unknown = property == DIED && snak.snaktype != "novalue";
            let Some(value) = value.or(is_unknown.then_some(Value::Unknown)) else { continue };
            let when = |name: &str| {
                let snak = statement.qualifiers.get(name)?.first()?;
                match read_value(snak.datavalue.as_ref()?)? {
                    Value::When(when) => Some(when),
                    _ => None,
                }
            };
            read.push(Claim {
                property: property.clone(),
                value,
                preferred: statement.rank == "preferred",
                ended: statement.qualifiers.contains_key(UNTIL),
                since: when(AT).or_else(|| when(SINCE)),
            });
        }
    }
    Some(read)
}

fn read_value(value: &serde_json::Value) -> Option<Value> {
    let inside = &value["value"];
    let entry_of = |address: &str| {
        address.rsplit('/').next().filter(|entry| is_entry(entry)).map(str::to_owned)
    };
    match value["type"].as_str()? {
        "time" => read_time(inside["time"].as_str()?, inside["precision"].as_u64()?),
        "quantity" => {
            let number = inside["amount"].as_str()?.parse().ok()?;
            Some(Value::Amount(number, inside["unit"].as_str().and_then(entry_of)))
        }
        "wikibase-entityid" => inside["id"]
            .as_str()
            .filter(|entry| is_entry(entry))
            .map(|entry| Value::Entry(entry.into())),
        _ => None,
    }
}

/// "+1964-09-02T00:00:00Z". Below the precision there is nothing to rely on: 11 is a day, 10 a
/// month and 9 a year.
fn read_time(time: &str, precision: u64) -> Option<Value> {
    let (sign, rest) = match time.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, time.strip_prefix('+').unwrap_or(time)),
    };
    let mut parts = rest.split(['-', 'T']);
    let year: i32 = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    (precision >= 9 && year != 0).then_some(Value::When(When {
        year: sign * year,
        month: if precision >= 10 { month } else { 0 },
        day: if precision >= 11 { day } else { 0 },
    }))
}

fn read_names(answer: &[u8], entries: &[&str], russian: bool) -> Option<Vec<String>> {
    let answer: serde_json::Value = serde_json::from_slice(answer).ok()?;
    let name = |entry: &&str| {
        let labels = &answer["entities"][*entry]["labels"];
        let label = |language: &str| labels[language]["value"].as_str();
        let own = if russian { label("ru") } else { None };
        own.or_else(|| label("en")).or_else(|| label("mul")).map(str::to_owned)
    };
    Some(entries.iter().filter_map(name).collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
