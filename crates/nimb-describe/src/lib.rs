//! Finds pictures and videos by a description, on this computer.
//!
//! A model turns pictures and phrases into numbers that can be compared, see
//! [`nimb_core::search::alike`]. It is SigLIP 2 by Google, made smaller, and it comes only when the
//! user wants it. Phrases are read in a second process, which begins with the first one of a
//! [`Reader`] and ends with it, so the memory for them is there only as long as it is needed.

mod model;
mod pieces;

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

use model::{Phrases, Pictures};
use nimb_core::search::alike::{Numbers, Pixels, is_phrase};
use nimb_extras::{Package, Part, Process, again, serve};
pub use nimb_extras::{Stop, Store, Trouble};
use serde_json::{Value, json};

/// The files with their sizes and sums. Written by packaging/model/model.py.
const LIST: &str = include_str!("../model.txt");
const CODE: &str = "describe";
/// The names of the files in the package.
const PICTURES: &str = "pictures.onnx";
const PHRASES: &str = "phrases.onnx";
const PIECES: &str = "pieces.txt";
/// The first argument of the second process.
const ARGUMENT: &str = "--describe-lines";

/// Whether this system has eyes that the model can see with.
pub const IS_AVAILABLE: bool = cfg!(any(target_os = "macos", windows));

static MODEL: LazyLock<(&str, Package)> = LazyLock::new(|| read(LIST));

fn read(list: &'static str) -> (&'static str, Package) {
    let (mut release, mut files) = ("", Vec::new());
    for line in list.lines() {
        let words: Vec<_> = line.split(' ').collect();
        match words[..] {
            ["release", name] => release = name,
            [name, packed, size, sum] => {
                let (Ok(packed), Ok(size)) = (packed.parse(), size.parse()) else { continue };
                files.push(Part { name: name.to_owned(), packed, size, sum });
            }
            _ => {}
        }
    }
    (release, Package { code: CODE, files })
}

/// The model, to download it.
pub fn package() -> &'static Package {
    &MODEL.1
}

fn find(code: &str) -> Option<&'static Package> {
    (code == CODE).then(package)
}

/// The model in a folder. It comes from a release of the program, or from another `server` for a
/// trial.
pub fn store(folder: PathBuf, server: Option<String>) -> Store {
    let store = Store::new(folder, MODEL.0, find);
    match server {
        Some(server) => store.from(server),
        None => store,
    }
}

/// Where the files of the model are, if they are here.
pub fn place(store: &Store) -> Option<PathBuf> {
    store.place_of(CODE)
}

/// Turns pictures into numbers, in this process. It takes the memory of the model until it goes.
pub struct Eye(Pictures);

impl Eye {
    /// `folder` is that of [`place`].
    pub fn open(folder: &Path) -> Option<Self> {
        let model = Pictures::open(&folder.join(PICTURES));
        model
            .map(Self)
            .map_err(|error| nimb_core::log_error!("cannot open the model: {error}"))
            .ok()
    }

    /// `None` if it cannot say anything about them.
    pub fn describe(&self, pictures: &[Pixels]) -> Option<Vec<Numbers>> {
        let done = self.0.describe(pictures);
        done.map_err(|error| nimb_core::log_error!("cannot describe a picture: {error}")).ok()
    }
}

/// Turns phrases into numbers, in a second process. That process ends with this.
#[derive(Debug)]
pub struct Reader {
    process: Process,
    folder: PathBuf,
}

impl Reader {
    /// `folder` is that of [`place`]. Nothing starts before the first phrase.
    pub fn new(folder: PathBuf) -> Self {
        Self { process: Process::default(), folder }
    }

    /// Takes a moment, so ask on a thread of its own. `None` if there is nothing to look for.
    pub fn describe(&self, phrase: &str) -> Option<Numbers> {
        if !is_phrase(phrase) {
            return None;
        }
        let wish = json!({ "phrase": phrase, "folder": self.folder.to_str()? });
        from_text(&self.process.wish(|| again(ARGUMENT), &wish)?)
    }
}

/// Answers if this process was started to read phrases. It ends with its input.
pub fn helper(mut arguments: impl Iterator<Item = String>) -> Option<bool> {
    if arguments.next()? != ARGUMENT {
        return None;
    }
    let mut open: Option<(PathBuf, Phrases)> = None;
    Some(serve(|wish| answer(&mut open, wish)))
}

fn answer(open: &mut Option<(PathBuf, Phrases)>, wish: &Value) -> Option<String> {
    let of = |key: &str| wish.get(key)?.as_str();
    let folder = Path::new(of("folder")?);
    if open.as_ref().is_none_or(|(known, _)| known != folder) {
        let model = Phrases::open(&folder.join(PHRASES), &folder.join(PIECES)).ok()?;
        *open = Some((folder.to_owned(), model));
    }
    let (_, model) = open.as_ref()?;
    model.describe(of("phrase")?).ok().map(|numbers| to_text(&numbers))
}

/// The scale and then the steps, with spaces between them.
fn to_text(numbers: &Numbers) -> String {
    let steps: Vec<_> = numbers.steps.iter().map(i8::to_string).collect();
    format!("{} {}", numbers.scale, steps.join(" "))
}

fn from_text(text: &str) -> Option<Numbers> {
    let (scale, steps) = text.split_once(' ')?;
    let steps = steps.split(' ').map(|step| step.parse().ok());
    Some(Numbers { scale: scale.parse().ok()?, steps: steps.collect::<Option<_>>()? })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_model_has_all_of_its_files() {
        let names: Vec<_> = package().files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, [PICTURES, PHRASES, PIECES]);
        assert!(MODEL.0.starts_with("models-"));
        assert!(package().files.iter().all(|file| file.sum.len() == 64));
        assert!((100_000_000..200_000_000).contains(&package().download()));
        assert!(package().size() > package().download());
    }

    #[test]
    fn numbers_go_from_one_process_to_the_other() {
        let numbers = Numbers::new(&[0.5, -0.25, 0.0, 1.0]).unwrap();
        assert_eq!(from_text(&to_text(&numbers)), Some(numbers));
        assert_eq!((from_text(""), from_text("0.1 5 x"), from_text("0.1 500")), (None, None, None));
    }

    #[test]
    fn without_the_model_there_is_no_answer() {
        let folder = std::env::temp_dir().join("no such model");
        let wish = json!({ "phrase": "кошка", "folder": folder });
        assert_eq!(answer(&mut None, &wish), None);
        assert_eq!(answer(&mut None, &json!(7)), None);
        assert!(Eye::open(&folder).is_none());
        assert_eq!(Reader::new(folder).describe("12"), None, "nobody starts for a number");
        assert_eq!(helper(["--other".to_owned()].into_iter()), None);
    }

    /// Downloads the model as the program does, compares single colours with their names, and
    /// removes it again. `NIMBTRAY_MODELS` is the server.
    #[test]
    #[ignore = "needs the files of the model, which take 151 MB"]
    fn the_model_knows_colours() {
        let server = std::env::var("NIMBTRAY_MODELS").unwrap();
        let models = std::env::temp_dir().join(format!("nimb-models-{}", std::process::id()));
        let store = store(models.clone(), Some(server));
        assert_eq!(place(&store), None);
        assert_eq!(store.get(package(), &Stop::default(), &mut |_| {}), Ok(()));
        let folder = place(&store).unwrap();
        let eye = Eye::open(&folder).unwrap();
        let of = |colour: [u8; 4]| Pixels(colour.repeat(256 * 256));
        let colours = [[220, 20, 20, 0], [20, 160, 40, 0], [20, 40, 220, 0]].map(of);
        let pictures = eye.describe(&colours).unwrap();
        let mut open = None;
        for names in [["красный цвет", "зелёный цвет", "синий цвет"], ["red", "green", "blue"]]
        {
            for (index, name) in names.into_iter().enumerate() {
                let wish = json!({ "phrase": name, "folder": folder });
                let phrase = from_text(&answer(&mut open, &wish).unwrap()).unwrap();
                let alike: Vec<_> = pictures.iter().map(|one| one.alike(&phrase)).collect();
                let best = (0..3).max_by(|one, other| alike[*one].total_cmp(&alike[*other]));
                assert_eq!(best, Some(index), "{name}: {alike:?}");
            }
        }
        // It can go while somebody still has it open.
        store.remove(CODE).unwrap();
        assert_eq!(place(&store), None);
        std::fs::remove_dir_all(models).unwrap();
    }
}
