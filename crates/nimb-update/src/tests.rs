//! The whole way from a server to a checked list. The files in `fixtures/` were signed once with
//! a key that exists nowhere else any more, and `stranger.minisig` with another one.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{Shutdown, TcpListener},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, SystemTime},
};

use nimb_core::{files, version::Version};

use crate::{
    PAUSE, Problem, REPOSITORY, Source, TRIAL, Updates, fetch, manifest, signature, state::State,
};

const KEY: &str = "RWQY/yhvQbF2+uucK59f9x3sbdDaWsenBXWSoxYiDTCZEpDWfwfmtugt";
const LIST: &str = include_str!("../fixtures/update.toml");
const SIGNATURE: &str = include_str!("../fixtures/update.toml.minisig");
const STRANGER: &str = include_str!("../fixtures/stranger.minisig");
const OLD_FORM: &str = include_str!("../fixtures/old-form.minisig");
const PACKAGE: &str = include_str!("../fixtures/package.zip");

const LIST_PATH: &str = "/releases/latest/download/update.toml";
const SIGNATURE_PATH: &str = "/releases/latest/download/update.toml.minisig";
const NOW: SystemTime = SystemTime::UNIX_EPOCH;
const PATIENCE: Duration = Duration::from_secs(10);

/// A server on this computer that answers with these files and writes down what it was asked.
struct Server {
    updates: Updates,
    files: Arc<Mutex<BTreeMap<String, String>>>,
    requests: Arc<Mutex<Vec<String>>>,
    folder: PathBuf,
}

impl Server {
    fn start(name: &str, files: &[(&str, &str)]) -> Self {
        let folder =
            std::env::temp_dir().join(format!("nimb-update-{name}-{}", std::process::id()));
        files::create_private_dir(&folder).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        // The list is older than the packages for Linux, and nobody can sign another one.
        let own = manifest::PACKAGE.filter(|name| LIST.contains(name));
        let source = Source {
            repository: format!("http://{}", listener.local_addr().unwrap()),
            keys: vec![KEY.into()],
            protocol: "=http",
            package: own.or(Some("windows-x64")),
        };
        let files = files.iter().map(|(path, text)| (path.to_string(), text.to_string()));
        let files = Arc::new(Mutex::new(files.collect::<BTreeMap<_, _>>()));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (shown, asked) = (files.clone(), requests.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let lines: Vec<_> =
                    lines.map_while(Result::ok).take_while(|line| !line.is_empty()).collect();
                let path = lines[0].split(' ').nth(1).unwrap().to_owned();
                asked.lock().unwrap().push(lines.join("\n"));
                let answer = match shown.lock().unwrap().get(&path) {
                    // Without a length, so that only our own limit can stop a file that is too large.
                    Some(text) if text.starts_with("to ") => {
                        format!("HTTP/1.1 302 Found\r\nLocation: {}\r\n\r\n", &text[3..])
                    }
                    Some(text) => format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{text}"),
                    None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".into(),
                };
                // The other side may have heard enough.
                let _ = stream.write_all(answer.as_bytes());
                // It hangs up first. Otherwise Windows may reset the connection, and the answer
                // is lost.
                let _ = stream.shutdown(Shutdown::Write);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let _ = io::copy(&mut stream, &mut io::sink());
            }
        });
        let updates = Updates::with(folder.clone(), source, Version(0, 1, 0));
        Self { updates, files, requests, folder }
    }

    fn put(&self, path: &str, text: &str) {
        self.files.lock().unwrap().insert(path.into(), text.into());
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.requests.lock().unwrap())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn a_new_version_is_found_and_remembered() {
    let server = Server::start("found", &[(LIST_PATH, LIST), (SIGNATURE_PATH, SIGNATURE)]);
    assert_eq!(server.updates.known(), None);
    let now = NOW + Duration::from_secs(2_000_000_000);
    let found = server.updates.check(now).unwrap();
    assert!(found.as_ref().unwrap().package.is_some());
    assert_eq!(found.as_ref().unwrap().version, Version(9, 0, 0));
    assert_eq!(server.updates.known(), found);
    assert!(!server.updates.is_due(now));

    // The request says nothing about the user or this computer.
    let requests = server.asked();
    assert_eq!(requests.len(), 2);
    let headers: Vec<_> =
        requests[0].lines().skip(1).filter(|line| !line.starts_with("Host: ")).collect();
    assert_eq!(headers, ["User-Agent: NimbTray", "Accept: */*"]);

    // The same list needs no second look at the signature.
    server.updates.check(now).unwrap();
    assert_eq!(server.asked().len(), 1);
}

#[test]
fn a_list_without_our_signature_changes_nothing() {
    let changed = LIST.replace("9.0.0", "9.0.1");
    let cut = &LIST[..LIST.len() - 1];
    let server = Server::start("refused", &[(LIST_PATH, LIST), (SIGNATURE_PATH, SIGNATURE)]);
    let good = server.updates.check(NOW).unwrap();
    for (list, signature) in [
        (changed.as_str(), SIGNATURE),
        (cut, SIGNATURE),
        (&changed, STRANGER),
        (cut, "not a signature"),
        (cut, ""),
    ] {
        server.put(LIST_PATH, list);
        server.put(SIGNATURE_PATH, signature);
        assert_eq!(server.updates.check(NOW), Err(Problem::NotVerified));
        assert_eq!(server.updates.known(), good, "the last good answer stays");
    }
    for signature in [STRANGER, OLD_FORM] {
        let checked = signature::check(&[KEY.into()], signature, &mut LIST.as_bytes());
        assert_eq!(checked, Err(Problem::NotVerified));
    }
    // Every key that is built in counts.
    let keys = [crate::KEYS[0].into(), KEY.into()];
    assert_eq!(signature::check(&keys, SIGNATURE, &mut LIST.as_bytes()), Ok(()));
}

#[test]
fn an_older_or_equal_version_is_no_news() {
    let mut server = Server::start("older", &[(LIST_PATH, LIST), (SIGNATURE_PATH, SIGNATURE)]);
    for current in [Version(9, 0, 0), Version(9, 0, 1), Version(10, 0, 0)] {
        server.updates.current = current;
        assert_eq!(server.updates.check(NOW), Ok(None));
        assert_eq!(server.updates.known(), None);
    }
}

#[test]
fn a_silent_or_strange_server_is_no_answer() {
    let server = Server::start("silent", &[]);
    assert_eq!(server.updates.check(NOW), Err(Problem::NoAnswer), "no such file");
    let long = "x".repeat(200_000);
    server.put(LIST_PATH, &long);
    assert_eq!(server.updates.check(NOW), Err(Problem::NotVerified), "too large");
    // A redirect may lead to another place, but not to a file of this computer.
    server.put(LIST_PATH, "to /elsewhere");
    server.put("/elsewhere", LIST);
    server.put(SIGNATURE_PATH, SIGNATURE);
    assert!(server.updates.check(NOW).unwrap().is_some());
    server.put(LIST_PATH, "to file:///etc/hosts");
    assert_eq!(server.updates.check(NOW), Err(Problem::NoAnswer));
}

#[test]
fn a_package_is_checked_like_the_list() {
    let path = "/releases/download/v9.0.0/package.zip";
    let server = Server::start(
        "package",
        &[(LIST_PATH, LIST), (SIGNATURE_PATH, SIGNATURE), (path, PACKAGE)],
    );
    let download = |limit| {
        let mut bytes = Vec::new();
        fetch::file(&server.updates.source, &path[1..], limit, PATIENCE, &mut bytes).map(|()| bytes)
    };
    let size = PACKAGE.len() as u64;
    assert_eq!(download(size).unwrap(), PACKAGE.as_bytes());
    assert_eq!(download(size - 1), Err(Problem::NotVerified), "larger than the list says");

    let package = server.updates.check(NOW).unwrap().unwrap().package.unwrap();
    let keys = [KEY.to_owned()];
    let check =
        |contents: &str| signature::check(&keys, &package.signature, &mut contents.as_bytes());
    assert_eq!(package.size, size);
    assert_eq!(check(PACKAGE), Ok(()));
    assert_eq!(check(&PACKAGE[1..]), Err(Problem::NotVerified));
    assert_eq!(check(LIST), Err(Problem::NotVerified));
}

#[test]
fn a_check_is_due_once_a_day() {
    let folder = std::env::temp_dir().join(format!("nimb-update-due-{}", std::process::id()));
    files::create_private_dir(&folder).unwrap();
    let updates = Updates::new(folder.clone());
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000_000);
    assert!(updates.is_due(now), "never checked");
    let state = State { checked: 2_000_000_000, ..State::default() };
    state.save(&folder).unwrap();
    assert!(!updates.is_due(now));
    assert!(!updates.is_due(now + PAUSE - Duration::from_secs(1)));
    assert!(updates.is_due(now + PAUSE));
    assert!(updates.is_due(now - Duration::from_secs(60)), "the clock was put back");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_check_counts_even_if_it_cannot_be_written_down() {
    let server = Server::start("unwritten", &[]);
    // A file where the folder should be.
    fs::remove_dir_all(&server.folder).unwrap();
    fs::write(&server.folder, "").unwrap();
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000_000);
    assert!(server.updates.is_due(now));
    assert!(server.updates.check(now).is_err());
    assert!(!server.updates.is_due(now + Duration::from_secs(60)));
    assert!(server.updates.is_due(now + PAUSE));
    fs::remove_file(&server.folder).unwrap();
}

#[test]
fn only_a_trial_build_asks_another_place() {
    let official = Source::new(None);
    assert_eq!(official.repository, REPOSITORY);
    assert_eq!(official.protocol, "=https");
    assert_eq!(official.keys.len(), 2);
    assert!(official.keys.iter().all(|key| signature::is_key(key)));
    let trial = Source::new(Some("http://127.0.0.1:1 KEY"));
    assert_eq!((trial.repository.as_str(), trial.keys[0].as_str()), ("http://127.0.0.1:1", "KEY"));
    assert_eq!(TRIAL, None, "tests are not a trial build");
}
