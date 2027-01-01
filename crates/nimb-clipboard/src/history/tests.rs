use super::*;
use crate::testing::{TempDir, solid_png};

const HOUR: i64 = 60 * 60 * 1000;

fn open(dir: &TempDir) -> HistoryStore {
    HistoryStore::open(dir.path(), Limits::default()).unwrap()
}

fn open_with(dir: &TempDir, limits: Limits) -> HistoryStore {
    HistoryStore::open(dir.path(), limits).unwrap()
}

fn add(store: &mut HistoryStore, text: &str) -> EntryId {
    store.add(&Content::text(text), None).unwrap().id()
}

fn previews(store: &mut HistoryStore, query: &Query) -> Vec<String> {
    store.list(query).unwrap().into_iter().map(|entry| entry.preview).collect()
}

fn all(store: &mut HistoryStore) -> Vec<String> {
    previews(store, &Query::default())
}

fn search(store: &mut HistoryStore, text: &str) -> Vec<String> {
    previews(store, &Query { text: text.into(), ..Query::default() })
}

fn image_files(dir: &TempDir) -> usize {
    fs::read_dir(dir.path().join(IMAGES)).unwrap().count()
}

/// An absolute path on the system the test runs on.
fn absolute(path: &str) -> PathBuf {
    if cfg!(windows) { format!("C:{path}").into() } else { path.into() }
}

#[test]
fn every_kind_survives_reopening() {
    let dir = TempDir::new();
    let text = Content::Text(Text {
        plain: "hello".into(),
        rich: vec![
            Rich { kind: RichKind::Html, data: b"<b>hello</b>".to_vec() },
            Rich { kind: RichKind::Rtf, data: b"{\\rtf1 hello}".to_vec() },
        ],
    });
    let image = Content::Image(solid_png(640, 400, [1, 2, 3, 255]));
    let files = Content::Files(vec![absolute("/tmp/один.txt"), absolute("/tmp/two\nlines")]);
    let source = SourceApp { id: "com.example.editor".into() };

    let mut store = open(&dir);
    let ids = [&text, &image, &files].map(|item| store.add(item, Some(&source)).unwrap().id());
    drop(store);

    let mut store = open(&dir);
    for (id, content) in ids.into_iter().zip([&text, &image, &files]) {
        assert!(store.load(id).unwrap() == *content);
    }
    let list = store.list(&Query::default()).unwrap();
    assert_eq!(list.iter().map(|entry| entry.id).collect::<Vec<_>>(), [ids[2], ids[1], ids[0]]);
    assert!(list.iter().all(|entry| entry.source.as_ref() == Some(&source)));
    assert_eq!((list[0].kind, list[0].items), (Kind::Files, 2));
    assert_eq!((list[1].kind, list[1].dimensions), (Kind::Image, Some((640, 400))));
    assert_eq!((list[2].kind, list[2].size), (Kind::Text, text.size()));

    let thumb = store.thumbnail(ids[1]).unwrap().unwrap();
    assert_eq!(image::dimensions(&thumb), Some((320, 200)));
    assert_eq!(store.thumbnail(ids[0]).unwrap(), None);
}

#[test]
fn listing_returns_only_the_beginning_of_long_texts() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let long = format!("\n  начало {}", "я".repeat(10_000));
    let id = add(&mut store, &long);
    let list = store.list(&Query::default()).unwrap();
    assert_eq!(list[0].preview.chars().count(), PREVIEW_CHARS);
    assert!(list[0].preview.starts_with("начало"));
    assert_eq!(list[0].size, long.len() as u64);
    assert!(store.load(id).unwrap() == Content::text(long));
}

#[test]
fn repeated_copy_moves_to_the_top() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let first = add(&mut store, "a");
    add(&mut store, "b");
    assert_eq!(store.add(&Content::text("a"), None).unwrap(), Added::Moved(first));
    assert_eq!(all(&mut store), ["a", "b"]);

    let image = Content::Image(solid_png(4, 4, [5; 4]));
    let added = store.add(&image, None).unwrap();
    add(&mut store, "c");
    assert_eq!(store.add(&image, None).unwrap(), Added::Moved(added.id()));
    assert_eq!(image_files(&dir), 1);
    // The same characters as a text and as a different case are different entries.
    assert!(matches!(store.add(&Content::text("A"), None).unwrap(), Added::New(_)));
}

#[test]
fn repeated_copy_takes_the_newest_formatting_and_keeps_the_pin() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let styled = |html: &str| {
        let rich = vec![Rich { kind: RichKind::Html, data: html.into() }];
        Content::Text(Text { plain: "a".into(), rich })
    };
    let id = store.add(&styled("<i>a</i>"), None).unwrap().id();
    store.set_pinned(id, true).unwrap();
    store.add(&styled("<b>bold a</b>"), None).unwrap();
    assert!(store.load(id).unwrap() == styled("<b>bold a</b>"));
    let list = store.list(&Query::default()).unwrap();
    assert!(list[0].pinned);
    assert_eq!(list[0].size, styled("<b>bold a</b>").size());
}

#[test]
fn equal_hashes_do_not_merge_different_contents() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let id = add(&mut store, "a");
    let sql = "UPDATE entries SET hash = ?1 WHERE id = ?2";
    store.connection.execute(sql, params![hash(b"b"), id.0]).unwrap();
    assert!(matches!(store.add(&Content::text("b"), None).unwrap(), Added::New(_)));
    assert_eq!(all(&mut store), ["b", "a"]);
}

#[test]
fn hash_values_are_stable() {
    // Published FNV-1a test values. Saved hashes depend on them.
    assert_eq!(hash(b"").cast_unsigned(), 0xcbf2_9ce4_8422_2325);
    assert_eq!(hash(b"a").cast_unsigned(), 0xaf63_dc4c_8601_ec8c);
}

#[test]
fn search_ignores_case_in_any_language() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    add(&mut store, "Привет, Мир");
    add(&mut store, "Hello World");
    add(&mut store, "100%_done");
    store.add(&Content::Files(vec![absolute("/Reports/Отчёт.pdf")]), None).unwrap();
    store.add(&Content::Image(solid_png(2, 2, [0; 4])), None).unwrap();
    assert_eq!(search(&mut store, "МИР"), ["Привет, Мир"]);
    assert_eq!(search(&mut store, " world "), ["Hello World"]);
    assert_eq!(search(&mut store, "отчёт"), ["Отчёт.pdf"]);
    assert_eq!(search(&mut store, "reports"), ["Отчёт.pdf"]);
    // No character has a special meaning.
    assert_eq!(search(&mut store, "%_"), ["100%_done"]);
    assert!(search(&mut store, "missing").is_empty());
}

#[test]
fn search_looks_beyond_the_preview() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    add(&mut store, &format!("{}needle", "x".repeat(100_000)));
    assert_eq!(search(&mut store, "NEEDLE").len(), 1);
}

#[test]
fn filters_and_pages() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let ids: Vec<_> = (0..5).map(|n| add(&mut store, &format!("item {n}"))).collect();
    store.add(&Content::Image(solid_png(2, 2, [0; 4])), None).unwrap();
    store.set_pinned(ids[1], true).unwrap();

    let page = Query { text: "item".into(), offset: 1, limit: 2, ..Query::default() };
    assert_eq!(previews(&mut store, &page), ["item 3", "item 2"]);
    let pinned = Query { pinned: Some(true), ..Query::default() };
    assert_eq!(previews(&mut store, &pinned), ["item 1"]);
    let images = Query { kind: Some(Kind::Image), ..Query::default() };
    assert_eq!(store.list(&images).unwrap().len(), 1);
    assert_eq!(store.totals().unwrap().entries, 6);
    assert_eq!(store.totals().unwrap().pinned, 1);
}

#[test]
fn count_limit_drops_the_oldest_but_not_pinned() {
    let dir = TempDir::new();
    let mut store = open_with(&dir, Limits { max_entries: 2, ..Limits::default() });
    let pinned = add(&mut store, "pinned");
    store.set_pinned(pinned, true).unwrap();
    for text in ["a", "b", "c"] {
        add(&mut store, text);
    }
    assert_eq!(all(&mut store), ["c", "b", "pinned"]);
    store.set_pinned(pinned, false).unwrap();
    assert_eq!(all(&mut store), ["c", "b"]);
}

#[test]
fn size_limit_drops_old_entries_with_their_files() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let image = Content::Image(solid_png(64, 64, [7; 4]));
    store.add(&image, None).unwrap();
    add(&mut store, &"a".repeat(600));
    add(&mut store, &"b".repeat(600));
    assert_eq!(image_files(&dir), 1);

    let limits = Limits { max_total_bytes: 1300, ..Limits::default() };
    store.set_limits(limits).unwrap();
    assert_eq!(store.totals().unwrap(), Totals { entries: 2, pinned: 0, bytes: 1200 });
    assert_eq!(image_files(&dir), 0);
}

#[test]
fn age_limit_counts_from_the_last_use() {
    let dir = TempDir::new();
    let limits = Limits { max_age: Duration::from_secs(24 * 60 * 60), ..Limits::default() };
    let mut store = open_with(&dir, limits);
    let start = now() - 30 * HOUR;
    let old = store.add_at(&Content::text("old"), None, start).unwrap().id();
    store.add_at(&Content::text("reused"), None, start).unwrap();
    store.add_at(&Content::text("fresh"), None, start + 10 * HOUR).unwrap();
    store.add_at(&Content::text("reused"), None, start + 20 * HOUR).unwrap();

    // Listing removes what has expired since, from the disk as well.
    assert_eq!(all(&mut store), ["reused", "fresh"]);
    assert!(matches!(store.load(old), Err(Error::NotFound)));
}

#[test]
fn age_limit_also_holds_while_the_history_is_off() {
    let dir = TempDir::new();
    let limits = |days: u64| {
        let max_age = Duration::from_secs(days * 24 * 60 * 60);
        Limits { max_age, ..Limits::default() }
    };
    HistoryStore::trim(dir.path(), limits(1)).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "nothing is created");

    let mut store = open(&dir);
    let start = now() - 5 * 24 * HOUR;
    store.add_at(&Content::Image(solid_png(8, 8, [1; 4])), None, start).unwrap();
    let pinned = store.add_at(&Content::text("pinned"), None, start).unwrap().id();
    store.set_pinned(pinned, true).unwrap();
    store.add_at(&Content::text("fresh"), None, now()).unwrap();
    drop(store);

    // Counted without another look at the limits.
    let entries = || {
        let connection = schema::open(&dir.path().join(DATABASE)).unwrap();
        connection.query_row("SELECT count(*) FROM entries", [], |r| r.get::<_, i64>(0)).unwrap()
    };
    HistoryStore::trim(dir.path(), limits(7)).unwrap();
    assert_eq!((entries(), image_files(&dir)), (3, 1));
    HistoryStore::trim(dir.path(), limits(1)).unwrap();
    assert_eq!((entries(), image_files(&dir)), (2, 0));
}

#[test]
fn clock_set_back_does_not_break_order_or_expiry() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let present = now();
    store.add_at(&Content::text("from the future"), None, present + 1000 * HOUR).unwrap();
    store.add_at(&Content::text("now"), None, present).unwrap();
    assert_eq!(all(&mut store), ["now", "from the future"]);
    let newest: i64 = store
        .connection
        .query_row("SELECT max(used_at) FROM entries", [], |row| row.get(0))
        .unwrap();
    assert!(newest <= now());
}

#[test]
fn unusable_contents_are_refused() {
    let dir = TempDir::new();
    let mut store = open_with(&dir, Limits { max_entry_bytes: 10, ..Limits::default() });
    let mut add = |content| store.add(&content, None);
    assert!(matches!(add(Content::text(" \n\t")), Err(Error::Empty)));
    assert!(matches!(add(Content::Files(vec![])), Err(Error::Empty)));
    assert!(matches!(add(Content::text("x".repeat(11))), Err(Error::TooLarge { size: 11, .. })));
    assert!(matches!(add(Content::Image(b"junk".to_vec())), Err(Error::InvalidImage)));
    assert!(matches!(add(Content::Files(vec!["a".into()])), Err(Error::InvalidPath)));
    assert_eq!(store.totals().unwrap(), Totals::default());
}

#[test]
fn deleting_removes_the_image_file() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let id = store.add(&Content::Image(solid_png(8, 8, [3; 4])), None).unwrap().id();
    assert_eq!(image_files(&dir), 1);
    store.delete(id).unwrap();
    assert_eq!(image_files(&dir), 0);
    assert!(matches!(store.load(id), Err(Error::NotFound)));
    assert!(matches!(store.delete(id), Err(Error::NotFound)));
    // A new entry never gets the number of a deleted one.
    assert!(add(&mut store, "next") > id);
}

#[test]
fn clearing_with_and_without_pinned() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let pinned = store.add(&Content::Image(solid_png(8, 8, [3; 4])), None).unwrap().id();
    store.set_pinned(pinned, true).unwrap();
    store.add(&Content::Image(solid_png(9, 9, [3; 4])), None).unwrap();
    add(&mut store, "a");

    store.clear(Clear::KeepPinned).unwrap();
    assert_eq!(store.totals().unwrap().entries, 1);
    assert_eq!(image_files(&dir), 1);
    store.clear(Clear::Everything).unwrap();
    assert_eq!(store.totals().unwrap(), Totals::default());
    assert_eq!(image_files(&dir), 0);
}

#[test]
fn what_came_from_one_application_can_go() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let app = |id: &str| SourceApp { id: id.into() };
    let mut add_from = |content: &Content, id: &str| {
        let app = (!id.is_empty()).then(|| app(id));
        store.add(content, app.as_ref()).unwrap().id()
    };
    add_from(&Content::text("a"), "com.example.Chat");
    // The identifier may have been written in another way once.
    add_from(&Content::text("b"), "com.example.chat");
    add_from(&Content::Image(solid_png(8, 8, [3; 4])), "com.example.Chat");
    let pinned = add_from(&Content::text("pinned"), "com.example.Chat");
    add_from(&Content::text("other"), "com.example.Editor");
    add_from(&Content::text("nobody"), "");
    store.set_pinned(pinned, true).unwrap();
    let counts = store.sources().unwrap();
    assert_eq!(counts.get("com.example.chat"), Some(&3));
    assert_eq!(counts.get("com.example.editor"), Some(&1));
    assert_eq!(counts.len(), 2);

    store.delete_from(&app("COM.EXAMPLE.CHAT")).unwrap();
    assert_eq!(all(&mut store), ["nobody", "other", "pinned"]);
    assert_eq!(image_files(&dir), 0);
    assert_eq!(store.sources().unwrap().get("com.example.chat"), None);
    store.delete_from(&app("com.example.nobody")).unwrap();
    assert_eq!(store.totals().unwrap().entries, 3);
}

#[test]
fn deleted_text_is_gone_from_the_file() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let secret = "correct horse battery staple ".repeat(500);
    let id = add(&mut store, &secret);
    let contains = || {
        let bytes = fs::read(dir.path().join(DATABASE)).unwrap();
        bytes.windows(20).any(|part| part == &secret.as_bytes()[..20])
    };
    assert!(contains());
    let full = fs::metadata(dir.path().join(DATABASE)).unwrap().len();
    store.delete(id).unwrap();
    assert!(!contains());
    assert!(fs::metadata(dir.path().join(DATABASE)).unwrap().len() < full);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "no journal is left behind");
}

#[test]
fn leftovers_of_a_crash_are_cleaned_up() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    let lost = store.add(&Content::Image(solid_png(8, 8, [3; 4])), None).unwrap().id();
    let kept = store.add(&Content::Image(solid_png(9, 9, [3; 4])), None).unwrap().id();
    drop(store);
    fs::remove_file(image_path(&dir.path().join(IMAGES), lost.0)).unwrap();
    fs::write(dir.path().join(IMAGES).join("999.png"), b"orphan").unwrap();
    fs::write(dir.path().join(IMAGES).join("5.png.tmp"), b"half").unwrap();

    let mut store = open(&dir);
    let list = store.list(&Query::default()).unwrap();
    assert_eq!(list.iter().map(|entry| entry.id).collect::<Vec<_>>(), [kept]);
    assert_eq!(image_files(&dir), 1);
}

#[test]
fn damaged_database_is_reported_and_can_be_erased() {
    let dir = TempDir::new();
    fs::write(dir.path().join(DATABASE), "not a database ".repeat(100)).unwrap();
    assert!(matches!(HistoryStore::open(dir.path(), Limits::default()), Err(Error::Database(_))));
    fs::write(dir.path().join("note.txt"), b"unrelated").unwrap();
    HistoryStore::erase(dir.path()).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    HistoryStore::erase(dir.path()).unwrap();
    assert!(all(&mut open(&dir)).is_empty());
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_the_files() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    let mut store = open(&dir);
    let id = store.add(&Content::Image(solid_png(8, 8, [3; 4])), None).unwrap().id();
    let images = dir.path().join(IMAGES);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir.path().join(DATABASE)), 0o600);
    assert_eq!(mode(&images), 0o700);
    assert_eq!(mode(&image_path(&images, id.0)), 0o600);

    // The journal exists only during a write, so look at it from inside one.
    let transaction = begin(&mut store.connection).unwrap();
    transaction.execute("UPDATE entries SET pinned = 1", []).unwrap();
    assert_eq!(mode(&dir.path().join("history.db-journal")), 0o600);
}

#[test]
fn debug_output_shows_no_contents() {
    let dir = TempDir::new();
    let mut store = open(&dir);
    add(&mut store, "secret");
    let list = store.list(&Query::default()).unwrap();
    let query = Query { text: "secret".into(), ..Query::default() };
    assert!(!format!("{list:?} {query:?}").contains("secret"));
}
