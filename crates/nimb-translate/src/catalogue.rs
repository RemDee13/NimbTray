//! The languages that can be downloaded, with their files. The list is a part of the program, so
//! nothing goes to the internet before somebody wants a language.

use std::sync::LazyLock;

use nimb_core::search::translate::same;
/// Of one language, both directions belong together: from it to English, and to it. The code is
/// that of the system, such as "el" or "zh-Hans".
pub use nimb_extras::Package as Language;
use nimb_extras::Part;

const LIST: &str = include_str!("../languages.txt");

struct Catalogue {
    /// Where the files are among the releases of the program.
    release: &'static str,
    languages: Vec<Language>,
}

static CATALOGUE: LazyLock<Catalogue> = LazyLock::new(|| read(LIST));

fn read(list: &'static str) -> Catalogue {
    let mut catalogue = Catalogue { release: "", languages: Vec::<Language>::new() };
    for line in list.lines() {
        let words: Vec<_> = line.split(' ').collect();
        match words[..] {
            ["release", release] => catalogue.release = release,
            [code, way @ ("from" | "to"), part, packed, size, sum] => {
                let (Ok(packed), Ok(size)) = (packed.parse(), size.parse()) else { continue };
                // Such as "from-model" or "to-vocab".
                let file = Part { name: format!("{way}-{part}"), packed, size, sum };
                match catalogue.languages.last_mut() {
                    Some(last) if last.code == code => last.files.push(file),
                    _ => catalogue.languages.push(Language { code, files: vec![file] }),
                }
            }
            _ => {}
        }
    }
    catalogue
}

pub(crate) fn release() -> &'static str {
    CATALOGUE.release
}

/// All of them. English is in every one and not a language of its own.
pub fn languages() -> &'static [Language] {
    &CATALOGUE.languages
}

/// The one for "pt-BR" is "pt".
pub fn find(code: &str) -> Option<&'static Language> {
    languages().iter().find(|language| same(language.code, code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_all_of_its_files() {
        assert_eq!(languages().len(), 57);
        assert!(release().starts_with("languages-"));
        for language in languages() {
            let names: Vec<_> = language.files.iter().map(|file| file.name.as_str()).collect();
            for way in ["from", "to"] {
                let has = |part| names.contains(&format!("{way}-{part}").as_str());
                assert!(has("model"), "{language:?}");
                assert!(has("vocab") != (has("source") && has("target")), "{language:?}");
            }
            assert!(language.files.iter().all(|file| file.sum.len() == 64));
            assert!((25_000_000..100_000_000).contains(&language.download()), "{language:?}");
            assert!(language.size() > language.download());
        }
        // Every line that is no comment and not the release is a file.
        let files: usize = languages().iter().map(|language| language.files.len()).sum();
        assert_eq!(files, LIST.lines().filter(|line| !line.starts_with('#')).count() - 1);
    }

    #[test]
    fn a_country_makes_no_other_language() {
        let of = |code| find(code).map(|language| language.code);
        assert_eq!(of("pt-BR"), Some("pt"));
        assert_eq!(of("es-MX"), Some("es"));
        assert_eq!(of("zh-Hant"), Some("zh-Hant"));
        assert_eq!((of("en"), of("en-GB"), of("ka"), of("nn")), (None, None, None, None));
    }
}
