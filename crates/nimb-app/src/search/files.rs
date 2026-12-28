//! What the search window knows about files. The threads that look for them live as long as the
//! window.

use std::path::{Path, PathBuf};

use nimb_core::{
    calendar::date::Moment,
    search::{
        Choice, Filter, Group, Groups, Search,
        files::Kind,
        fit::{Excerpt, Wanted},
        looking::clock,
    },
};
use nimb_search::{
    finder::{self, Ask, File, Finder, KNOWS_TEXT, News, Shown, State, Text},
    look,
    names::Counts,
};
use nimb_ui::{
    SearchAct, SearchDay, SearchFilter, SearchKind, SearchLine, SearchRow, SearchState, SearchTab,
    SearchTile,
};
use slint::{Image, ModelRc, SharedString};

use crate::{calendar, looking::BASE};

#[derive(Default)]
pub struct Files {
    finder: Option<Finder>,
    pub filter: Filter,
    /// What the threads were asked last, as [`Wanted::text`] writes it.
    asked: String,
    names: (String, Vec<File>, Counts),
    elsewhere: (String, Vec<File>),
    texts: (String, Vec<Text>, usize),
    /// Pictures and videos by what they show.
    shown: (String, Vec<Shown>, Counts),
    sees: bool,
    /// Folders of the user that the system keeps closed.
    pub closed: Vec<PathBuf>,
    /// The user can let NimbTray see the text of all documents.
    pub is_text_closed: bool,
}

impl Files {
    pub fn new(
        rules: &Search,
        folder: Option<&Path>,
        tell: impl Fn(News) -> bool + Send + Clone + 'static,
    ) -> Self {
        if rules.files.choice != Choice::On {
            return Self::default();
        }
        let sees = rules.looking.on && (look::SEES_THINGS || look::SEES_TEXT);
        let sees = sees && folder.is_some();
        let (closed, folders) = folders(rules);
        let base = folder.map(|folder| folder.join(BASE));
        let home = std::env::home_dir();
        let rules =
            finder::Rules { base, folders, without: rules.files.without.clone(), home, sees };
        Self {
            finder: Some(Finder::start(rules, tell)),
            closed,
            sees,
            is_text_closed: KNOWS_TEXT && !nimb_shell::sees_whole_disk(),
            ..Self::default()
        }
    }

    pub fn is_on(&self) -> bool {
        self.finder.is_some()
    }

    pub fn ask(&mut self, wanted: &Wanted, groups: &Groups) {
        let Some(finder) = &self.finder else { return };
        let text = groups.only(self.filter).line(Group::Text);
        let lines = if text.on { text.rows as usize } else { 0 };
        finder.ask(&Ask { wanted: wanted.clone(), filter: self.filter, lines });
        wanted.text().clone_into(&mut self.asked);
    }

    pub fn was_asked(&self, wanted: &Wanted) -> bool {
        self.asked == wanted.text()
    }

    pub fn arrive(&mut self, news: News) {
        match news {
            News::Closed(folders) => self.closed = folders,
            News::Names(text, files, counts) => self.names = (text, files, counts),
            News::Elsewhere(text, files) => self.elsewhere = (text, files),
            News::Texts(text, texts, count) => self.texts = (text, texts, count),
            News::Shown(text, shown, counts) => self.shown = (text, shown, counts),
        }
    }

    /// Whether the names of files that fit are there.
    pub fn knows_names(&self, wanted: &Wanted) -> bool {
        self.finder.is_none() || self.names.0 == wanted.text()
    }

    pub fn knows_all(&self, wanted: &Wanted) -> bool {
        let knows_text = || !KNOWS_TEXT || self.texts.0 == wanted.text();
        let has_seen = || !self.sees || self.shown.0 == wanted.text();
        self.finder.is_none() || self.knows_names(wanted) && knows_text() && has_seen()
    }

    /// The same question again, because the answer is another one now.
    pub fn ask_again(&mut self, wanted: &Wanted, groups: &Groups) {
        self.ask(wanted, groups);
    }

    /// Those that fit. While the threads are looking, that is what is left of the last answer.
    pub fn names<'a>(&'a self, wanted: &'a Wanted) -> impl Iterator<Item = File> + 'a {
        let files = self.names.1.iter().chain(&self.elsewhere.1);
        files.filter(|file| self.filter.takes(Group::of(file.kind))).filter_map(|file| {
            let fit = wanted.fit(file.path.file_name()?.to_str()?)?;
            Some(File { fit, ..file.clone() })
        })
    }

    pub fn texts(&self, wanted: &Wanted) -> &[Text] {
        let is_near = !self.texts.0.is_empty() && wanted.text().starts_with(&self.texts.0);
        if is_near && self.filter.takes(Group::Text) { &self.texts.1 } else { &[] }
    }

    /// Pictures and videos that show it. They stay while the word grows, as the texts do.
    pub fn shown(&self, wanted: &Wanted) -> impl Iterator<Item = &Shown> {
        let is_near = !self.shown.0.is_empty() && wanted.text().starts_with(&self.shown.0);
        let shown = self.shown.1.iter().filter(move |_| is_near);
        shown.filter(|shown| self.filter.takes(Group::of(shown.file.kind)))
    }

    /// Of all files that fit, not only of those that came here.
    pub fn count(&self, group: Group) -> usize {
        let elsewhere = self.elsewhere.1.iter().filter(|file| Group::of(file.kind) == group);
        // Some of them have the word in their name too.
        let is_named = |shown: &&Shown| {
            let mut files = self.names.1.iter().chain(&self.elsewhere.1);
            Group::of(shown.file.kind) == group && files.any(|file| file.path == shown.file.path)
        };
        let twice = self.shown.1.iter().filter(is_named).count();
        let (counts, shown) = (self.names.2, self.shown.2);
        let own = match group {
            Group::Files => counts.files,
            Group::Pictures => counts.pictures + shown.pictures,
            Group::Videos => counts.videos + shown.videos,
            Group::Text => return self.texts.2,
            Group::Programs | Group::Own => return 0,
        };
        (own + elsewhere.count()).saturating_sub(twice)
    }

    pub fn tabs(&self) -> Vec<SearchTab> {
        let tab = |filter| {
            let (filter, group) = match filter {
                Filter::All => (SearchFilter::All, None),
                Filter::Files => (SearchFilter::Files, Some(Group::Files)),
                Filter::Pictures => (SearchFilter::Pictures, Some(Group::Pictures)),
                Filter::Videos => (SearchFilter::Videos, Some(Group::Videos)),
                Filter::Text => (SearchFilter::Text, Some(Group::Text)),
            };
            let count = group.map_or(0, |group| self.count(group));
            SearchTab { filter, count: count.try_into().unwrap_or(i32::MAX) }
        };
        let has_text = |filter: &Filter| *filter != Filter::Text || KNOWS_TEXT;
        Filter::ALL.into_iter().filter(has_text).map(tab).collect()
    }
}

/// The folders where the search looks: those that the system keeps closed until the user has
/// allowed them, and the others. The process that looks at pictures has the same ones, because
/// both keep the names in one base.
pub fn folders(rules: &Search) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let sees_all = nimb_shell::sees_whole_disk();
    let is_closed =
        |folder: &PathBuf| !sees_all && !rules.files.asked && nimb_shell::is_guarded(folder);
    let looking = &rules.looking;
    let more = [&looking.picture_places, &looking.video_places].into_iter().flatten().flatten();
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in rules.files.places.iter().chain(more.filter(|_| looking.on)) {
        folders.extend(nimb_shell::path_of(folder).filter(|folder| !folders.contains(folder)));
    }
    folders.into_iter().partition(is_closed)
}

/// The type of the file says which icon it has, except for folders and programs.
pub fn icon_key(file: &File) -> PathBuf {
    match file.path.extension() {
        Some(end) if file.kind != Kind::Folder && end != "app" => {
            Path::new("*").with_extension(end.to_ascii_lowercase())
        }
        _ => file.path.clone(),
    }
}

pub fn row(file: &File, today: Moment) -> SearchRow {
    let name = file.path.file_name().unwrap_or(file.path.as_os_str());
    let is_away = file.state == State::Away;
    let note = if is_away { finder::disk(&file.path) } else { file.path.parent() };
    let mut row = SearchRow {
        line: SearchLine::Item,
        kind: SearchKind::File,
        title: name.to_string_lossy().as_ref().into(),
        note: note.map(nimb_shell::folder_name).unwrap_or_default().into(),
        state: match file.state {
            State::Here => SearchState::Here,
            State::Far => SearchState::Cloud,
            State::Away => SearchState::Away,
        },
        act: if is_away { SearchAct::Nothing } else { SearchAct::Open },
        other: if is_away { SearchAct::Nothing } else { SearchAct::Folder },
        previews: !is_away && file.state == State::Here && previews(file.kind),
        ..SearchRow::default()
    };
    if file.modified > 0 && !is_away {
        let date = Moment::at(file.modified, calendar::offset).date;
        match today.date.days() - date.days() {
            0 => row.day = SearchDay::Today,
            1 => row.day = SearchDay::Yesterday,
            _ => {
                let (year, month, day) = date.parts();
                row.date_day = day.into();
                row.date_month = month.into();
                row.date_year = if year == today.date.year() { 0 } else { year };
            }
        }
    }
    row
}

pub fn text_row(text: &Text, today: Moment) -> SearchRow {
    let row = row(&text.file, today);
    let Some(Excerpt { before, found, after }) = &text.excerpt else {
        return SearchRow { kind: SearchKind::Text, ..row };
    };
    SearchRow {
        kind: SearchKind::Text,
        before: before.into(),
        found: found.into(),
        after: after.into(),
        page: text.page.and_then(|page| page.try_into().ok()).unwrap_or(0),
        // The line is more useful than the date.
        day: SearchDay::None,
        date_day: 0,
        ..row
    }
}

/// Whether this computer can show what is in such a file.
fn previews(kind: Kind) -> bool {
    nimb_shell::SHOWS_DOCUMENTS && kind != Kind::Folder
}

/// A video that shows it, with the times. One that has only the name is a row like any file.
pub fn video_row(shown: &Shown, today: Moment, picture: Image) -> SearchRow {
    let length = shown.length.max(1);
    let tile = |second: &u32| SearchTile {
        name: clock(*second).into(),
        place: *second as f32 / length as f32,
        ..SearchTile::default()
    };
    let tiles: Vec<_> = starts(shown).iter().map(tile).collect();
    let row = SearchRow {
        line: SearchLine::Video,
        picture,
        tiles: ModelRc::from(tiles.as_slice()),
        minutes: (shown.length.max(60) + 30).div_euclid(60).try_into().unwrap_or(i32::MAX),
        doubtful: shown.text.is_none(),
        previews: shown.file.state == State::Here && nimb_shell::PLAYS_VIDEOS,
        ..row(&shown.file, today)
    };
    with_words(row, shown.text.as_ref())
}

/// When it begins to show it, each time.
pub fn starts(shown: &Shown) -> Vec<u32> {
    shown.spans.iter().map(|span| span.from).collect()
}

/// A picture with the words on it.
pub fn picture_row(shown: &Shown, today: Moment) -> SearchRow {
    let row = SearchRow { day: SearchDay::None, date_day: 0, ..row(&shown.file, today) };
    with_words(row, shown.text.as_ref())
}

/// Pictures beside each other.
pub fn pictures_row(shown: &[Shown], pictures: Vec<Image>) -> SearchRow {
    let tiles: Vec<_> = shown
        .iter()
        .zip(pictures)
        .map(|(shown, picture)| {
            let name = shown.file.path.file_name().unwrap_or_default();
            SearchTile {
                picture,
                name: name.to_string_lossy().as_ref().into(),
                ..SearchTile::default()
            }
        })
        .collect();
    SearchRow {
        line: SearchLine::Pictures,
        kind: SearchKind::File,
        tiles: ModelRc::from(tiles.as_slice()),
        doubtful: true,
        act: SearchAct::Open,
        other: SearchAct::Folder,
        previews: previews(Kind::Picture),
        ..SearchRow::default()
    }
}

fn with_words(row: SearchRow, text: Option<&Excerpt>) -> SearchRow {
    let Some(Excerpt { before, found, after }) = text else { return row };
    SearchRow { before: before.into(), found: found.into(), after: after.into(), ..row }
}

/// The folders that are closed, in one row.
pub fn closed_row(folders: &[PathBuf]) -> SearchRow {
    let names: Vec<_> = folders.iter().map(|folder| nimb_shell::folder_name(folder)).collect();
    SearchRow { title: names.join(", ").into(), kind: SearchKind::Closed, ..allow_row() }
}

pub fn text_closed_row() -> SearchRow {
    SearchRow { kind: SearchKind::Disk, title: SharedString::default(), ..allow_row() }
}

fn allow_row() -> SearchRow {
    SearchRow { line: SearchLine::Item, act: SearchAct::Allow, ..SearchRow::default() }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_core::search::fit::Fit;

    use super::*;

    fn file(name: &str) -> File {
        let path = Path::new("/somewhere/Work").join(name);
        let kind = Kind::of_file(name);
        File { path, kind, fit: Fit::Inside, modified: 0, state: State::Here }
    }

    fn wanted(text: &str) -> Wanted {
        Wanted::new(text).unwrap()
    }

    #[test]
    fn what_was_found_stays_until_the_next_answer() {
        let mut files = Files::default();
        let list = vec![file("Report 1.txt"), file("Repair.png")];
        let counts = Counts { files: 7, pictures: 1, videos: 0 };
        files.arrive(News::Names("rep".into(), list, counts));
        files.arrive(News::Elsewhere("rep".into(), vec![file("Old report.txt")]));
        assert_eq!(files.names(&wanted("rep")).count(), 3);
        let left: Vec<_> = files.names(&wanted("repo")).map(|file| file.fit).collect();
        assert_eq!(left, [Fit::Begins, Fit::Word], "the picture does not fit any more");
        assert_eq!((files.count(Group::Files), files.count(Group::Pictures)), (8, 1));
        files.filter = Filter::Pictures;
        assert_eq!(files.names(&wanted("rep")).count(), 1);
    }

    #[test]
    fn a_text_stays_while_its_word_grows() {
        let mut files = Files::default();
        let text = Text { file: file("a.txt"), excerpt: None, page: None };
        files.arrive(News::Texts("dep".into(), vec![text], 40));
        assert_eq!(files.texts(&wanted("dep")).len(), 1);
        assert_eq!(files.texts(&wanted("deposit")).len(), 1);
        assert!(files.texts(&wanted("rent")).is_empty());
        assert_eq!(files.count(Group::Text), 40);
        files.filter = Filter::Files;
        assert!(files.texts(&wanted("dep")).is_empty());
    }

    #[test]
    fn a_row_says_where_and_when() {
        let today = calendar::now();
        let mut report = file("Report.txt");
        let row = |file: &File| super::row(file, today);
        assert_eq!((row(&report).title, row(&report).note), ("Report.txt".into(), "Work".into()));
        assert_eq!((row(&report).day, row(&report).date_day), (SearchDay::None, 0));
        // The first of June 2020 at noon in most places.
        report.modified = 1_591_012_800;
        assert_eq!((row(&report).date_month, row(&report).date_year), (6, 2020));
        report.state = State::Away;
        assert_eq!((row(&report).act, row(&report).state), (SearchAct::Nothing, SearchState::Away));
        assert_eq!(icon_key(&file("A.TXT")), icon_key(&file("b.txt")));
        assert_ne!(icon_key(&file("One.app")), icon_key(&file("Two.app")));
    }
}
