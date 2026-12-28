//! Questions as people type them, in Russian and in English.
//!
//! An encyclopedia finds the right article for "Keanu Reeves" and a wrong one for "how old is
//! Keanu Reeves", so the words of the question are taken off and say what is wanted.

use crate::world::search::simple;

/// What can be told in one number or one name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fact {
    Age,
    /// Of a person or of something that stands there.
    Height,
    Weight,
    /// From the Earth.
    Distance,
    Population,
    Capital,
    Depth,
    Length,
    Area,
    Born,
    Died,
    Founded,
    Head,
    Government,
    Author,
    Director,
    Inventor,
    Composer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// What it is about, with the letters of the user.
    pub subject: String,
    /// `None` when only an article can answer it.
    pub fact: Option<Fact>,
}

/// The words around the subject. Longer ones stand before those that they begin with.
type Form = (&'static str, &'static str);

const FORMS: &[(Fact, &[Form])] = &[
    (
        Fact::Age,
        &[
            ("сколько сейчас лет", ""),
            ("сколько лет было", ""),
            ("сколько лет", ""),
            ("какой возраст у", ""),
            ("какой возраст", ""),
            ("возраст", ""),
            ("", "сколько лет"),
            ("", "возраст"),
            ("how old is", ""),
            ("how old was", ""),
            ("how old are", ""),
            ("what is the age of", ""),
            ("age of", ""),
            ("", "age"),
        ],
    ),
    (
        Fact::Height,
        &[
            ("какой рост у", ""),
            ("какого роста", ""),
            ("рост", ""),
            ("какая высота у", ""),
            ("какова высота", ""),
            ("какая высота", ""),
            ("какой высоты", ""),
            ("высота", ""),
            ("", "рост"),
            ("", "высота"),
            ("how tall is", ""),
            ("how tall are", ""),
            ("how high is", ""),
            ("what is the height of", ""),
            ("height of", ""),
            ("", "height"),
        ],
    ),
    (
        Fact::Weight,
        &[
            ("сколько весит", ""),
            ("сколько весят", ""),
            ("какой вес у", ""),
            ("вес", ""),
            ("какая масса у", ""),
            ("какова масса", ""),
            ("масса", ""),
            ("", "масса"),
            ("", "вес"),
            ("how much does", "weigh"),
            ("how much do", "weigh"),
            ("how heavy is", ""),
            ("what is the mass of", ""),
            ("mass of", ""),
            ("weight of", ""),
        ],
    ),
    (
        Fact::Distance,
        &[
            ("какое расстояние от земли до", ""),
            ("расстояние от земли до", ""),
            ("какое расстояние до", ""),
            ("расстояние до", ""),
            ("сколько километров до", ""),
            ("сколько км до", ""),
            ("сколько до", ""),
            ("как далеко до", ""),
            ("как далеко", ""),
            ("distance from earth to the", ""),
            ("distance from earth to", ""),
            ("what is the distance to the", ""),
            ("what is the distance to", ""),
            ("distance to the", ""),
            ("distance to", ""),
            ("how far away is", ""),
            ("how far is", ""),
        ],
    ),
    (
        Fact::Population,
        &[
            ("какое население в", ""),
            ("какое население у", ""),
            ("какое население", ""),
            ("численность населения", ""),
            ("население", ""),
            ("сколько людей живет в", ""),
            ("сколько человек живет в", ""),
            ("сколько людей в", ""),
            ("сколько жителей в", ""),
            ("", "население"),
            ("what is the population of", ""),
            ("population of", ""),
            ("how many people live in", ""),
            ("how many people are in", ""),
            ("", "population"),
        ],
    ),
    (
        Fact::Capital,
        &[
            ("какая столица у", ""),
            ("какая столица в", ""),
            ("какая столица", ""),
            ("столица", ""),
            ("", "столица"),
            ("what is the capital city of", ""),
            ("what is the capital of", ""),
            ("capital city of", ""),
            ("capital of", ""),
            ("", "capital"),
        ],
    ),
    (
        Fact::Depth,
        &[
            ("какая глубина у", ""),
            ("какова глубина", ""),
            ("какая глубина", ""),
            ("глубина", ""),
            ("", "глубина"),
            ("how deep is", ""),
            ("what is the depth of", ""),
            ("depth of", ""),
            ("", "depth"),
        ],
    ),
    (
        Fact::Length,
        &[
            ("какая длина у", ""),
            ("какова длина", ""),
            ("какая длина", ""),
            ("длина", ""),
            ("протяженность", ""),
            ("", "длина"),
            ("how long is", ""),
            ("what is the length of", ""),
            ("length of", ""),
        ],
    ),
    (
        Fact::Area,
        &[
            ("какая площадь у", ""),
            ("какова площадь", ""),
            ("какая площадь", ""),
            ("площадь", ""),
            ("", "площадь"),
            ("how big is", ""),
            ("how large is", ""),
            ("what is the area of", ""),
            ("area of", ""),
        ],
    ),
    (
        Fact::Born,
        &[
            ("в каком году родился", ""),
            ("в каком году родилась", ""),
            ("когда родился", ""),
            ("когда родилась", ""),
            ("когда день рождения у", ""),
            ("дата рождения", ""),
            ("год рождения", ""),
            ("день рождения", ""),
            ("when was", "born"),
            ("what year was", "born"),
            ("date of birth of", ""),
            ("birthday of", ""),
        ],
    ),
    (
        Fact::Died,
        &[
            ("в каком году умер", ""),
            ("в каком году умерла", ""),
            ("когда умер", ""),
            ("когда умерла", ""),
            ("дата смерти", ""),
            ("год смерти", ""),
            ("when did", "die"),
            ("what year did", "die"),
            ("date of death of", ""),
        ],
    ),
    (
        Fact::Founded,
        &[
            ("в каком году основали", ""),
            ("в каком году основана", ""),
            ("в каком году основан", ""),
            ("в каком году основано", ""),
            ("когда основали", ""),
            ("когда основана", ""),
            ("когда основано", ""),
            ("когда основан", ""),
            ("дата основания", ""),
            ("год основания", ""),
            ("when was", "founded"),
            ("when was", "established"),
            ("what year was", "founded"),
        ],
    ),
    (
        Fact::Head,
        &[
            ("кто сейчас президент", ""),
            ("кто президент", ""),
            ("кто король", ""),
            ("президент", ""),
            ("who is the president of the", ""),
            ("who is the president of", ""),
            ("who is the king of", ""),
            ("president of", ""),
        ],
    ),
    (
        Fact::Government,
        &[
            ("кто премьер министр", ""),
            ("премьер министр", ""),
            ("кто мэр", ""),
            ("мэр", ""),
            ("who is the prime minister of", ""),
            ("prime minister of", ""),
            ("who is the mayor of", ""),
            ("mayor of", ""),
        ],
    ),
    (
        Fact::Composer,
        &[
            ("кто написал музыку к", ""),
            ("кто написал оперу", ""),
            ("композитор", ""),
            ("who composed", ""),
        ],
    ),
    (
        Fact::Author,
        &[
            ("кто написал книгу", ""),
            ("кто написал роман", ""),
            ("кто написал", ""),
            ("кто автор", ""),
            ("автор книги", ""),
            ("автор", ""),
            ("who wrote", ""),
            ("who is the author of", ""),
            ("author of", ""),
        ],
    ),
    (
        Fact::Director,
        &[
            ("кто снял фильм", ""),
            ("кто снял", ""),
            ("кто режиссер фильма", ""),
            ("кто режиссер", ""),
            ("режиссер фильма", ""),
            ("режиссер", ""),
            ("who directed", ""),
            ("director of", ""),
        ],
    ),
    (
        Fact::Inventor,
        &[
            ("кто изобрел", ""),
            ("кто придумал", ""),
            ("изобретатель", ""),
            ("who invented", ""),
            ("inventor of", ""),
        ],
    ),
];

/// They are taken off as well, but only an article can say more.
const WHAT_IS: &[&str] = &[
    "кто такой",
    "кто такая",
    "кто такие",
    "что такое",
    "что это такое",
    "что значит",
    "расскажи про",
    "расскажи о",
    "who is",
    "who was",
    "who are",
    "what is a",
    "what is an",
    "what is the",
    "what is",
    "what are",
    "what does",
    "tell me about",
];

/// A text that begins with one of them is a question.
const BEGINS: &[&str] = &[
    "почему",
    "зачем",
    "как",
    "где",
    "когда",
    "сколько",
    "кто",
    "что",
    "какой",
    "какая",
    "какое",
    "какие",
    "каков",
    "какова",
    "чем",
    "куда",
    "откуда",
    "чей",
    "чья",
    "можно ли",
    "правда ли",
    "why",
    "how",
    "where",
    "when",
    "who",
    "whose",
    "what",
    "which",
    "is",
    "are",
    "was",
    "were",
    "does",
    "do",
    "did",
    "can",
    "should",
];

/// `None` when the text is no question.
pub fn read(text: &str) -> Option<Question> {
    let asks = text.trim_end().ends_with('?');
    let words = words(text);
    for (fact, forms) in FORMS {
        for form in *forms {
            if let Some(subject) = inside(&words, *form) {
                return Some(Question { subject, fact: Some(*fact) });
            }
        }
    }
    // The question itself has no subject yet.
    let unfinished = |form: &str| {
        let mut words = words.iter().map(|word| word.1.as_str());
        form.split(' ').all(|word| words.next() == Some(word)) && words.next().is_none()
    };
    let forms = FORMS.iter().flat_map(|(_, forms)| *forms).map(|form| form.0);
    if forms.chain(WHAT_IS.iter().copied()).any(unfinished) {
        return None;
    }
    for form in WHAT_IS {
        if let Some(subject) = inside(&words, (form, "")) {
            return Some(Question { subject, fact: None });
        }
    }
    let begins = |form: &&str| inside(&words, (form, "")).is_some();
    let is_question = (asks && words.len() > 1) || BEGINS.iter().any(begins);
    is_question.then(|| Question { subject: join(&words), fact: None })
}

/// The whole text as the subject, if it is no question but the user asks about it anyway.
pub fn about(text: &str) -> Question {
    read(text).unwrap_or_else(|| Question { subject: join(&words(text)), fact: None })
}

/// A word as it was typed and as it is compared.
type Word<'a> = (&'a str, String);

fn words(text: &str) -> Vec<Word<'_>> {
    let part = |letter: char| letter.is_whitespace() || matches!(letter, '-' | '—' | '–');
    // A sign inside, as in "C++" or "AC/DC", belongs to the word.
    let around = |letter: char| {
        matches!(letter, '?' | '!' | '.' | ',' | ':' | '"' | '«' | '»' | '“' | '”' | '(' | ')')
    };
    // A hyphen parts only the words of a question, so the subject keeps its own.
    let spaced = text.split_whitespace().flat_map(|word| {
        let whole = !["премьер", "сколько"].iter().any(|first| simple(word).starts_with(first));
        if whole { vec![word] } else { word.split(part).collect() }
    });
    spaced
        .map(|word| word.trim_matches(around))
        .filter(|word| word.chars().any(|letter| !part(letter)))
        .map(|word| (word, simple(word)))
        .collect()
}

fn join(words: &[Word<'_>]) -> String {
    words.iter().map(|(word, _)| *word).collect::<Vec<_>>().join(" ")
}

fn inside(words: &[Word<'_>], (before, after): (&str, &str)) -> Option<String> {
    let before = before.split(' ').filter(|word| !word.is_empty());
    let after = after.split(' ').filter(|word| !word.is_empty());
    let (first, last) = (before.clone().count(), after.clone().count());
    // There has to be something in between.
    let subject =
        words.get(first..words.len().checked_sub(last)?).filter(|rest| !rest.is_empty())?;
    let same = |(word, form): (&Word<'_>, &str)| word.1 == form;
    let fits = words.iter().zip(before).all(same)
        && words[first + subject.len()..].iter().zip(after).all(same);
    fits.then(|| join(subject))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_says_what_it_is_about() {
        for (text, fact, subject) in [
            ("сколько лет Киану Ривзу", Fact::Age, "Киану Ривзу"),
            ("Сколько лет Киану Ривзу?", Fact::Age, "Киану Ривзу"),
            ("киану ривз возраст", Fact::Age, "киану ривз"),
            ("how old is Keanu Reeves", Fact::Age, "Keanu Reeves"),
            ("расстояние до Луны", Fact::Distance, "Луны"),
            ("какое расстояние от Земли до Марса?", Fact::Distance, "Марса"),
            ("how far away is the Moon", Fact::Distance, "the Moon"),
            ("высота Эвереста", Fact::Height, "Эвереста"),
            ("рост Леброна Джеймса", Fact::Height, "Леброна Джеймса"),
            ("сколько весит слон", Fact::Weight, "слон"),
            ("how much does an elephant weigh", Fact::Weight, "an elephant"),
            ("глубина Байкала", Fact::Depth, "Байкала"),
            ("столица Австралии", Fact::Capital, "Австралии"),
            ("сколько людей живёт в Токио", Fact::Population, "Токио"),
            ("кто написал «Мастер и Маргарита»", Fact::Author, "Мастер и Маргарита"),
            ("кто снял Бригаду", Fact::Director, "Бригаду"),
            ("when was Mozart born?", Fact::Born, "Mozart"),
            ("when did Mozart die?", Fact::Died, "Mozart"),
            ("when was IKEA founded", Fact::Founded, "IKEA"),
            ("премьер-министр Японии", Fact::Government, "Японии"),
            ("кто президент Франции", Fact::Head, "Франции"),
            ("столица Гвинеи-Бисау", Fact::Capital, "Гвинеи-Бисау"),
        ] {
            let expected = Question { subject: subject.to_owned(), fact: Some(fact) };
            assert_eq!(read(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn other_questions_need_an_article() {
        for (text, subject) in [
            ("почему небо голубое", "почему небо голубое"),
            ("что такое квазар?", "квазар"),
            ("who is Ada Lovelace", "Ada Lovelace"),
            ("чай полезен?", "чай полезен"),
            ("how do planes fly", "how do planes fly"),
        ] {
            let expected = Question { subject: subject.to_owned(), fact: None };
            assert_eq!(read(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn a_name_is_no_question() {
        for text in [
            "",
            "?",
            "safari",
            "договор аренды",
            "возраст",
            "сколько лет",
            "столица",
            "какао",
            "island",
            "договор?",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(about(" Ада  Лавлейс ").subject, "Ада Лавлейс");
    }
}
