//! Questions to the index of Windows, which speaks a kind of SQL.

use std::path::{Path, PathBuf};

use nimb_core::search::fit::Wanted;

/// Files that have all the words in their text.
pub fn with_text(wanted: &Wanted, home: &Path, most: usize) -> Option<String> {
    let words = wanted.words().iter().map(|word| format!("\"{word}*\""));
    let words = words.collect::<Vec<_>>().join(" AND ");
    question(&format!("CONTAINS(System.Search.Contents, '{words}')"), home, most)
}

/// Files and folders that have all the words in their name.
pub fn with_name(wanted: &Wanted, home: &Path, most: usize) -> Option<String> {
    let words = wanted.words().iter().map(|word| format!("System.FileName LIKE '%{word}%'"));
    question(&words.collect::<Vec<_>>().join(" AND "), home, most)
}

/// The words are letters and digits only, so none of them can end a text in the question.
fn question(what: &str, home: &Path, most: usize) -> Option<String> {
    let home = home.to_str()?.replace('\\', "/").replace('\'', "''");
    Some(format!(
        "SELECT TOP {most} System.ItemUrl FROM SystemIndex WHERE SCOPE='file:{home}' AND {what}"
    ))
}

/// The index writes `file:C:/Users/…`, one in a line.
pub fn paths(answer: &str) -> Vec<PathBuf> {
    let path = |line: &str| {
        let path = line.trim().strip_prefix("file:")?;
        (!path.is_empty()).then(|| PathBuf::from(path.replace('/', std::path::MAIN_SEPARATOR_STR)))
    };
    answer.lines().filter_map(path).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_question_has_every_word_and_the_home_folder() {
        let wanted = Wanted::new("Залог 45' OR 1").unwrap();
        let home = Path::new("C:\\Users\\O'Neil");
        assert_eq!(
            with_text(&wanted, home, 60).unwrap(),
            "SELECT TOP 60 System.ItemUrl FROM SystemIndex WHERE SCOPE='file:C:/Users/O''Neil' \
             AND CONTAINS(System.Search.Contents, '\"залог*\" AND \"45*\" AND \"or*\" AND \"1*\"')"
        );
        let wanted = Wanted::new("отчёт 7").unwrap();
        let question = with_name(&wanted, home, 5).unwrap();
        assert!(question.ends_with("LIKE '%7%'") && question.contains("'%отч"), "{question}");
    }

    #[test]
    fn an_answer_is_a_list_of_paths() {
        let found = paths("file:/a/b c.txt\n\nmail:something\nfile:\nfile:/d.pdf");
        assert_eq!(found, [Path::new("/a/b c.txt"), Path::new("/d.pdf")]);
    }
}
