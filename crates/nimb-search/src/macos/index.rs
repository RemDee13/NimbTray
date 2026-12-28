//! The index of the system. It knows the text of documents and the names on the whole disk.
//!
//! Without the permission for the whole disk it says nothing about folders such as Documents, and
//! it does not say that something is missing.

use std::path::{Path, PathBuf};

use nimb_core::search::fit::Wanted;
use objc2_core_foundation::{CFArray, CFRetained, CFString};
use objc2_core_services::{MDItem, MDQuery, MDQueryOptionFlags, kMDItemPath};

/// Files that have all the words in their text.
pub fn with_text(wanted: &Wanted, home: &Path, most: usize) -> Vec<PathBuf> {
    ask(&every(wanted, |word| format!("kMDItemTextContent == '{word}*'cd")), home, most)
}

/// Files and folders that have all the words in their name.
pub fn with_name(wanted: &Wanted, home: &Path, most: usize) -> Vec<PathBuf> {
    ask(&every(wanted, |word| format!("kMDItemFSName == '*{word}*'cd")), home, most)
}

/// The words are letters and digits only, so none of them can end the text in the question.
fn every(wanted: &Wanted, one: impl Fn(&String) -> String) -> String {
    wanted.words().iter().map(one).collect::<Vec<_>>().join(" && ")
}

fn ask(question: &str, home: &Path, most: usize) -> Vec<PathBuf> {
    let Some(home) = home.to_str() else { return Vec::new() };
    let question = CFString::from_str(question);
    // SAFETY: a question without a list of attributes and without an order.
    let query = unsafe { MDQuery::new(None, Some(&question), None, None) };
    let Some(query) = query else { return Vec::new() };
    // Only the whole home folder. A protected folder as the scope makes the system ask the user.
    let scope = CFArray::from_retained_objects(&[CFString::from_str(home)]);
    // SAFETY: the array has texts, and the query was not started yet.
    unsafe {
        query.set_search_scope(Some(scope.as_opaque()), 0);
        query.set_max_count(most.try_into().unwrap_or(isize::MAX));
    }
    // SAFETY: it waits for the end on this thread, so nothing changes the results below.
    if !unsafe { query.execute(MDQueryOptionFlags::Synchronous.0 as _) } {
        return Vec::new();
    }
    // SAFETY: as above.
    let count = unsafe { query.result_count() };
    (0..count).filter_map(|index| path(&query, index)).collect()
}

fn path(query: &MDQuery, index: isize) -> Option<PathBuf> {
    // SAFETY: the index is below the number of results, and a query without a function of its own
    // gives an item, which lives as long as the query.
    let item = unsafe { query.result_at_index(index).cast::<MDItem>().as_ref() }?;
    // SAFETY: the name of the attribute is a constant of the system.
    let path = unsafe { item.attribute(kMDItemPath) }?;
    let path: CFRetained<CFString> = path.downcast().ok()?;
    Some(PathBuf::from(path.to_string()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_question_has_every_word() {
        let wanted = Wanted::new("Залог 45' || 1==1").unwrap();
        let question = every(&wanted, |word| format!("a == '{word}*'"));
        assert_eq!(question, "a == 'залог*' && a == '45*' && a == '1*' && a == '1*'");
    }

    #[test]
    fn the_index_answers_about_the_system() {
        let wanted = Wanted::new("calculator").unwrap();
        let found = with_name(&wanted, Path::new("/System/Applications"), 20);
        // It can be turned off, and then there is no answer.
        if !found.is_empty() {
            assert!(found.iter().any(|path| path.ends_with("Calculator.app")), "{found:?}");
        }
    }
}
