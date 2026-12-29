use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
};

use nimb_core::search::question;

use super::*;

/// Answers on this computer, and keeps what it was asked.
fn serve(answer: fn(&str) -> String) -> (Web, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, kept) = (stream.unwrap(), kept.clone());
            thread::spawn(move || {
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let head: Vec<_> =
                    lines.map_while(Result::ok).take_while(|line| !line.is_empty()).collect();
                let Some(path) = head.first().and_then(|line| line.split(' ').nth(1)) else {
                    return;
                };
                let body = answer(path);
                kept.lock().unwrap().push(head.join("\n"));
                let status = if body.is_empty() { 503 } else { 200 };
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
        }
    });
    (Web { instead: Some(base) }, asked)
}

fn today() -> Date {
    Date::new(2026, 12, 28).unwrap()
}

fn ask(web: &Web, text: &str) -> Result<Reply, Problem> {
    web.ask(&question::read(text).unwrap(), today())
}

const ARTICLES: &str = r#"{"batchcomplete":true,"query":{"pages":[
    {"pageid":2,"title":"Another Reeves","index":3,"extract":"Somebody else.",
     "fullurl":"https://en.wikipedia.org/wiki/Another","pageprops":{"wikibase_item":"Q5"}},
    {"pageid":3,"title":"Reeves","index":1,"extract":"Reeves may refer to:",
     "pageprops":{"wikibase_item":"Q6","disambiguation":""}},
    {"pageid":1,"title":"Keanu Reeves","index":2,
     "extract":"Keanu Reeves ( ; born 1964)\n is an actor.",
     "fullurl":"https://en.wikipedia.org/wiki/Keanu_Reeves",
     "pageprops":{"wikibase_item":"Q43416"}}]}}"#;

fn actor(path: &str) -> String {
    if path.contains("generator=search") {
        return ARTICLES.into();
    }
    if path.contains("property=P569") {
        return r#"{"claims":{"P569":[{"mainsnak":{"datavalue":{"value":{
            "time":"+1964-09-02T00:00:00Z","precision":11},"type":"time"}},"rank":"normal"}]}}"#
            .into();
    }
    // Wikidata writes an empty list where there could be a map.
    r#"{"claims":[]}"#.into()
}

#[test]
fn an_age_is_counted_from_the_day_of_birth() {
    let (web, asked) = serve(actor);
    let reply = ask(&web, "how old is Keanu Reeves").unwrap();
    let (told, place) = reply.told.unwrap();
    assert_eq!((told.text.as_str(), place), ("62 years", 0));
    assert!(told.note.contains("1964"), "{}", told.note);
    let titles: Vec<_> = reply.articles.iter().map(|article| article.title.as_str()).collect();
    assert_eq!(titles, ["Keanu Reeves", "Another Reeves"], "in the order of the search");
    assert_eq!(reply.articles[0].text, "Keanu Reeves (born 1964) is an actor.");

    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 4, "one search and three properties");
    assert!(asked[0].contains("gsrsearch=Keanu%20Reeves&"), "without the question: {}", asked[0]);
    assert!(asked.iter().all(|head| head.contains("https://github.com/RemDee13/NimbTray")));
    let others = &asked[1..];
    assert!(others.iter().all(|head| head.contains("entity=Q43416&")), "{others:?}");
}

fn country(path: &str) -> String {
    if path.contains("generator=search") {
        return r#"{"query":{"pages":[{"title":"Австралия","index":1,"extract":"Государство.",
            "fullurl":"https://ru.wikipedia.org/wiki/A","pageprops":{"wikibase_item":"Q408"}}]}}"#
            .into();
    }
    if path.contains("wbgetentities") {
        return r#"{"entities":{"Q3114":{"labels":{"ru":{"language":"ru","value":"Канберра"}}}}}"#
            .into();
    }
    r#"{"claims":{"P36":[
        {"mainsnak":{"datavalue":{"value":{"id":"Q3141"},"type":"wikibase-entityid"}},
         "rank":"normal","qualifiers":{"P582":[{"datavalue":{"value":{
         "time":"+1927-05-09T00:00:00Z","precision":11},"type":"time"}}]}},
        {"mainsnak":{"datavalue":{"value":{"id":"Q3114"},"type":"wikibase-entityid"}},
         "rank":"preferred"}]}}"#
        .into()
}

#[test]
fn a_name_is_asked_for_in_the_language_of_the_question() {
    let (web, asked) = serve(country);
    let (told, _) = ask(&web, "столица Австралии").unwrap().told.unwrap();
    assert_eq!(told.text, "Канберра", "and not the one that it was before");
    let last = asked.lock().unwrap().last().unwrap().clone();
    assert!(last.contains("ids=Q3114&props=labels&languages=ru%7Cen"), "{last}");
}

#[test]
fn an_article_is_an_answer_too() {
    let (web, asked) = serve(actor);
    let reply = ask(&web, "why is the sky blue").unwrap();
    assert!(reply.told.is_none() && !reply.articles.is_empty());
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[test]
fn nothing_found_is_no_problem_but_no_answer_is() {
    let (web, _) = serve(|_| r#"{"batchcomplete":true}"#.into());
    assert_eq!(ask(&web, "how old is Qwxz").unwrap(), Reply { told: None, articles: Vec::new() });
    for answer in [(|_| String::new()) as fn(&str) -> String, |_| "<html>".into()] {
        let (web, _) = serve(answer);
        assert!(matches!(ask(&web, "how old is Qwxz"), Err(Problem::NoAnswer)));
    }
}

#[test]
fn a_long_text_ends_with_a_sentence_or_a_word() {
    assert_eq!(tidy("Short."), "Short.");
    assert_eq!(tidy("It was cut in the mid..."), "It was cut in the…");
    let first = "Слово ".repeat(20).trim_end().to_owned() + ".";
    let long = format!("{first} {}", "другое ".repeat(60));
    assert_eq!(tidy(&long), first);
    let endless = "слово, ".repeat(100);
    let tidied = tidy(&endless);
    assert!(tidied.ends_with("слово…") && tidied.chars().count() <= LONGEST_TEXT, "{tidied}");
}

#[test]
fn a_date_is_as_exact_as_wikidata_knows_it() {
    let when = |time, precision| match read_time(time, precision) {
        Some(Value::When(when)) => Some((when.year, when.month, when.day)),
        _ => None,
    };
    assert_eq!(when("+1964-09-02T00:00:00Z", 11), Some((1964, 9, 2)));
    assert_eq!(when("+1964-09-00T00:00:00Z", 10), Some((1964, 9, 0)));
    assert_eq!(when("-0384-00-00T00:00:00Z", 9), Some((-384, 0, 0)));
    assert_eq!(when("+1500-00-00T00:00:00Z", 7), None, "a century");
    assert_eq!(when("nonsense", 11), None);
}

#[test]
fn an_entry_can_be_nothing_else() {
    assert!(is_entry("Q42"));
    for text in ["", "Q", "42", "Q42&action=edit", "P42"] {
        assert!(!is_entry(text), "{text}");
    }
}

/// `cargo test -p nimb-search -- --ignored --nocapture`
#[test]
#[ignore = "asks the real Wikipedia"]
fn wikipedia_knows_the_answers() {
    for (text, expected) in [
        ("сколько лет Киану Ривзу", "62 года"),
        ("расстояние до Луны", "км"),
        ("высота Эвереста", "8"),
        ("глубина Байкала", "1"),
        ("столица Австралии", "Канберра"),
        ("кто написал Мастер и Маргарита", "Булгаков"),
        ("how old is Keanu Reeves", "62"),
        ("capital of Australia", "Canberra"),
    ] {
        let begin = std::time::Instant::now();
        let reply = ask(&Web::default(), text).unwrap();
        let (told, place) = reply.told.unwrap();
        let article = &reply.articles[place];
        println!("{text}: {told:?}, {}, {:?}", article.title, begin.elapsed());
        assert!(told.text.contains(expected), "{text}: {}", told.text);
    }
}

#[test]
fn a_name_can_be_the_same_in_every_language() {
    let answer = r#"{"entities":{
        "Q1":{"labels":{"mul":{"language":"mul","value":"Ada"}}},
        "Q2":{"labels":{"en":{"language":"en","value":"Bea"},
                        "mul":{"language":"mul","value":"Beatrice"}}}}}"#;
    assert_eq!(read_names(answer.as_bytes(), &["Q1", "Q2"], true).unwrap(), ["Ada", "Bea"]);
}

#[test]
fn a_death_without_a_date_is_known() {
    let read = |kind: &str| {
        let answer = format!(r#"{{"claims":{{"P570":[{{"rank":"normal","mainsnak":{kind}}}]}}}}"#);
        read_claims(answer.as_bytes()).unwrap().into_iter().map(|claim| claim.value).next()
    };
    assert_eq!(read(r#"{"snaktype":"somevalue"}"#), Some(Value::Unknown));
    assert_eq!(read(r#"{"snaktype":"novalue"}"#), None);
    let decade = r#"{"snaktype":"value","datavalue":{"type":"time","value":{
        "time":"+1950-00-00T00:00:00Z","precision":8}}}"#;
    assert_eq!(read(decade), Some(Value::Unknown));
}
