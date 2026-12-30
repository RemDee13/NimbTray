//! Searches for moving pictures on Giphy and for photos on Pexels.
//!
//! Nothing here runs by itself, and nothing works without a key that the user has got from the
//! service. All functions wait for an answer, so call them on a thread of their own.

mod fetch;
mod giphy;
mod pexels;

use std::fmt;

/// So many come at once.
pub const PAGE: u32 = 24;
/// An answer about [`PAGE`] pictures has about 200 KB.
const LONGEST_ANSWER: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    Giphy,
    Pexels,
}

impl Service {
    pub const ALL: [Self; 2] = [Self::Giphy, Self::Pexels];

    /// Where the user gets a key.
    pub fn key_page(self) -> &'static str {
        match self {
            Self::Giphy => "https://developers.giphy.com/dashboard/",
            Self::Pexels => "https://www.pexels.com/api/",
        }
    }

    /// Both ask to be named with a link.
    pub fn home(self) -> &'static str {
        match self {
            Self::Giphy => "https://giphy.com",
            Self::Pexels => "https://www.pexels.com",
        }
    }

    fn api(self) -> &'static str {
        match self {
            Self::Giphy => "https://api.giphy.com",
            Self::Pexels => "https://api.pexels.com",
        }
    }

    /// Answers name addresses, and only those of the service itself are opened.
    fn owns(self, address: &str) -> bool {
        let domain = match self {
            Self::Giphy => "giphy.com",
            Self::Pexels => "pexels.com",
        };
        let Some(rest) = address.strip_prefix("https://") else { return false };
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        host.strip_suffix(domain).is_some_and(|front| front.is_empty() || front.ends_with('.'))
            && !address.contains(|letter: char| letter.is_control() || letter == ' ')
    }
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Empty for what is popular now.
    pub text: String,
    /// How many of the results were seen already.
    pub skip: u32,
    pub russian: bool,
    /// Nothing for adults. Pexels has nothing of that kind.
    pub family: bool,
    /// Pictures without a background. Only Giphy has them.
    pub stickers: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub title: String,
    /// Who made it. Both services ask for the name to be shown.
    pub author: String,
    /// Pixels of the pictures for the list.
    pub size: (u32, u32),
    /// A small picture that does not move.
    pub still: String,
    /// The same one, moving.
    pub moving: Option<String>,
    /// What the user gets.
    pub full: String,
    /// The bytes of that, if the service tells.
    pub length: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The network or the service does not answer.
    NoAnswer,
    WrongKey,
    /// Too many questions within an hour.
    Limit,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoAnswer => "no answer",
            Self::WrongKey => "the service does not accept the key",
            Self::Limit => "too many questions, the service asks to wait",
        })
    }
}

impl std::error::Error for Problem {}

/// One small file from an address that belongs to this program, such as the exchange rates. Nothing
/// is sent but the question itself.
pub fn download(address: &str, limit: u64) -> Result<Vec<u8>, Problem> {
    download_with(address, None, limit)
}

/// The same with one line more in the head of the question, as `Name: value`. A test may have its
/// server on this computer.
pub fn download_as(header: &str, address: &str, limit: u64) -> Result<Vec<u8>, Problem> {
    download_with(address, Some(header), limit)
}

fn download_with(address: &str, header: Option<&str>, limit: u64) -> Result<Vec<u8>, Problem> {
    let protocol = if address.starts_with("http://127.0.0.1:") { "=http" } else { "=https" };
    let answer = fetch::ask(protocol, address, header, limit, &|_| true)?;
    if answer.status == 200 {
        Ok(answer.body)
    } else {
        nimb_core::log_error!("the server answers with {}", answer.status);
        Err(if answer.status == 429 { Problem::Limit } else { Problem::NoAnswer })
    }
}

/// The services on the internet, or a small server of a test in their place.
#[derive(Debug, Clone, Default)]
pub struct Network {
    instead: Option<String>,
}

impl Network {
    pub fn search(
        &self,
        service: Service,
        key: &str,
        query: &Query,
    ) -> Result<Vec<Found>, Problem> {
        let key = key.trim();
        // Otherwise it could say something else to `curl` or to the service.
        if key.is_empty() || !key.chars().all(|letter| letter.is_ascii_alphanumeric()) {
            return Err(Problem::WrongKey);
        }
        let base = self.instead.as_deref().unwrap_or(service.api());
        let (address, header) = match service {
            Service::Giphy => (giphy::address(base, key, query), None),
            Service::Pexels => {
                (pexels::address(base, query), Some(format!("Authorization: {key}")))
            }
        };
        let answer =
            fetch::ask(self.protocol(), &address, header.as_deref(), LONGEST_ANSWER, &|_| true)?;
        match answer.status {
            200 => {}
            401 | 403 => return Err(Problem::WrongKey),
            429 => return Err(Problem::Limit),
            status => {
                nimb_core::log_error!("{service:?} answers with {status}");
                return Err(Problem::NoAnswer);
            }
        }
        let found = match service {
            Service::Giphy => giphy::read(&answer.body),
            Service::Pexels => pexels::read(&answer.body),
        };
        let mut found = found.map_err(|error| {
            nimb_core::log_error!("cannot read the answer of {service:?}: {error}");
            Problem::NoAnswer
        })?;
        found.retain(|one| {
            let mut all = [Some(&one.still), one.moving.as_ref(), Some(&one.full)].into_iter();
            all.all(|address| address.is_none_or(|address| self.trusts(service, address)))
                && one.size.0 > 0
                && one.size.1 > 0
        });
        Ok(found)
    }

    /// Downloads several small files. `done` gets each of them as soon as it is there, with its
    /// place in the list, and says whether to go on. Those that fail are left out.
    pub fn load(
        &self,
        addresses: &[String],
        limit: u64,
        done: impl Fn(usize, Vec<u8>) -> bool + Sync,
    ) {
        fetch::load(self.protocol(), addresses, limit, &done);
    }

    /// Downloads one file. `heard` gets the number of bytes that are there from time to time, and
    /// says whether to go on.
    pub fn get(
        &self,
        address: &str,
        limit: u64,
        heard: impl Fn(u64) -> bool,
    ) -> Result<Vec<u8>, Problem> {
        let answer = fetch::ask(self.protocol(), address, None, limit, &heard)?;
        if answer.status == 200 { Ok(answer.body) } else { Err(Problem::NoAnswer) }
    }

    fn trusts(&self, service: Service, address: &str) -> bool {
        match &self.instead {
            Some(base) => address.starts_with(&**base),
            None => service.owns(address),
        }
    }

    fn protocol(&self) -> &'static str {
        if self.instead.is_some() { "=http" } else { "=https" }
    }
}

/// For a part of an address.
fn encoded(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(byte.into());
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use super::*;

    /// Answers on this computer, and keeps what it was asked.
    fn serve(answer: fn(&str, &str) -> (u16, Vec<u8>)) -> (Network, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (kept, own) = (asked.clone(), base.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut stream, kept, own) = (stream.unwrap(), kept.clone(), own.clone());
                thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    loop {
                        let mut request = String::new();
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                                return;
                            }
                            if line.trim().is_empty() {
                                break;
                            }
                            request.push_str(&line);
                        }
                        let path = request.split(' ').nth(1).unwrap().to_owned();
                        kept.lock().unwrap().push(request);
                        let (status, body) = answer(&path, &own);
                        let head = format!(
                            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n",
                            body.len()
                        );
                        stream.write_all(head.as_bytes()).unwrap();
                        stream.write_all(&body).unwrap();
                    }
                });
            }
        });
        (Network { instead: Some(base) }, asked)
    }

    fn giphy_answer(_path: &str, base: &str) -> (u16, Vec<u8>) {
        let one = |name: &str, base: &str| {
            format!(
                r#"{{"id":"{name}","title":"{name} GIF","username":"ann",
                "source_tld":"cats.example","user":{{"display_name":"Ann B."}},"images":{{
                "fixed_width":{{"url":"{base}/{name}/200w.gif","width":"200","height":"150"}},
                "fixed_width_still":{{"url":"{base}/{name}/200w_s.gif","width":"200","height":"150"}},
                "downsized_medium":{{"url":"{base}/{name}/medium.gif","width":"480","height":"360","size":"1200"}},
                "original":{{"url":"{base}/{name}/giphy.gif","width":"480","height":"360"}}}}}}"#
            )
        };
        let (own, other) = (one("cat", base), one("trap", "http://elsewhere.example"));
        (
            200,
            format!(r#"{{"data":[{own},{other},{{"id":"empty"}}],"meta":{{"status":200}}}}"#)
                .into(),
        )
    }

    #[test]
    fn giphy_is_asked_and_understood() {
        let (network, asked) = serve(giphy_answer);
        let query = Query {
            text: "кот & pizza".into(),
            skip: 24,
            russian: true,
            family: true,
            stickers: false,
        };
        let found = network.search(Service::Giphy, " abc123\n", &query).unwrap();
        assert_eq!(found.len(), 1, "only addresses of the service: {found:?}");
        assert_eq!((found[0].title.as_str(), found[0].size), ("cat GIF", (200, 150)));
        assert_eq!(found[0].author, "Ann B.");
        assert!(found[0].still.ends_with("/cat/200w_s.gif"));
        assert!(found[0].moving.as_ref().unwrap().ends_with("/cat/200w.gif"));
        assert!(found[0].full.ends_with("/cat/medium.gif"));
        assert_eq!(found[0].length, Some(1200));
        let popular = Query { stickers: true, ..Query::default() };
        network.search(Service::Giphy, "abc123", &popular).unwrap();
        let asked = asked.lock().unwrap();
        for part in [
            "GET /v1/gifs/search?api_key=abc123&",
            "&q=%D0%BA%D0%BE%D1%82%20%26%20pizza",
            "&offset=24",
            "&lang=ru",
            "&rating=g",
        ] {
            assert!(asked[0].contains(part), "{part} is not in {}", asked[0]);
        }
        assert!(asked[1].contains("GET /v1/stickers/trending?api_key=abc123&"), "{}", asked[1]);
        assert!(!asked[1].contains("rating"), "{}", asked[1]);
        assert!(asked[0].contains("User-Agent: NimbTray\r\n"));
    }

    #[test]
    fn pexels_is_asked_and_understood() {
        let (network, asked) = serve(|_, base| {
            let photo = format!(
                r#"{{"photos":[{{"width":6000,"height":4000,"alt":"A lake","photographer":"Ann",
                "src":{{"original":"{base}/o.jpeg","large":"{base}/l.jpeg","large2x":"{base}/l2.jpeg",
                "medium":"{base}/m.jpeg"}}}}],"page":2}}"#
            );
            (200, photo.into())
        });
        let query =
            Query { text: "озеро".into(), skip: 24, russian: true, ..Query::default() };
        let found = network.search(Service::Pexels, "key7", &query).unwrap();
        assert_eq!((found[0].title.as_str(), found[0].size), ("A lake", (6000, 4000)));
        assert_eq!(found[0].author, "Ann");
        assert!(found[0].still.ends_with("/m.jpeg") && found[0].full.ends_with("/l2.jpeg"));
        assert_eq!(found[0].moving, None);
        network.search(Service::Pexels, "key7", &Query::default()).unwrap();
        let asked = asked.lock().unwrap();
        assert!(asked[0].contains("GET /v1/search?query=%D0%BE%D0%B7"), "{}", asked[0]);
        assert!(asked[0].contains("&page=2") && asked[0].contains("&locale=ru-RU"));
        assert!(asked[0].contains("Authorization: key7\r\n"), "{}", asked[0]);
        assert!(asked[1].contains("GET /v1/curated?"), "{}", asked[1]);
    }

    #[test]
    fn every_refusal_has_its_reason() {
        let ask = |answer, key: &str| {
            let (network, asked) = serve(answer);
            let answer = network.search(Service::Pexels, key, &Query::default());
            (answer.unwrap_err(), asked.lock().unwrap().len())
        };
        assert_eq!(ask(|_, _| (401, Vec::new()), "a"), (Problem::WrongKey, 1));
        assert_eq!(ask(|_, _| (403, Vec::new()), "a"), (Problem::WrongKey, 1));
        assert_eq!(ask(|_, _| (429, Vec::new()), "a"), (Problem::Limit, 1));
        assert_eq!(ask(|_, _| (500, Vec::new()), "a"), (Problem::NoAnswer, 1));
        assert_eq!(ask(|_, _| (200, b"<html>".to_vec()), "a"), (Problem::NoAnswer, 1));
        for key in ["", " ", "a b", "a\"\nurl = \"x"] {
            assert_eq!(ask(|_, _| (200, Vec::new()), key), (Problem::WrongKey, 0), "{key:?}");
        }
        let nobody = Network { instead: Some("http://127.0.0.1:9".into()) };
        let answer = nobody.search(Service::Giphy, "a", &Query::default());
        assert_eq!(answer.unwrap_err(), Problem::NoAnswer);
    }

    #[test]
    fn files_arrive_one_by_one() {
        let (network, asked) = serve(|path, _| match path {
            "/missing" => (404, b"not here".to_vec()),
            "/large" => (200, vec![7; 5000]),
            _ => (200, [path.as_bytes(), b"\n\0\nbytes"].concat()),
        });
        let base = network.instead.clone().unwrap();
        let mut names: Vec<String> = (0..20).map(|number| format!("/file{number}")).collect();
        names[3] = "/missing".into();
        names[4] = "/large".into();
        let addresses: Vec<_> = names.iter().map(|name| format!("{base}{name}")).collect();
        let got = Mutex::new(Vec::new());
        network.load(&addresses, 1000, |index, bytes| {
            got.lock().unwrap().push((index, bytes));
            true
        });
        let mut got = got.into_inner().unwrap();
        got.sort_unstable();
        let expected = names.iter().enumerate().filter(|(at, _)| ![3, 4].contains(at));
        let expected: Vec<_> =
            expected.map(|(at, name)| (at, [name.as_bytes(), b"\n\0\nbytes"].concat())).collect();
        assert_eq!(got, expected);
        assert_eq!(asked.lock().unwrap().len(), 20);

        let count = AtomicUsize::new(0);
        network.load(&addresses, 1000, |_, _| {
            count.fetch_add(1, Ordering::Relaxed);
            false
        });
        assert!(count.into_inner() <= fetch::LANES, "nobody waits for the others");
    }

    #[test]
    fn one_file_tells_how_far_it_is() {
        let (network, _) = serve(|path, _| match path {
            "/missing" => (404, Vec::new()),
            _ => (200, vec![7; 300_000]),
        });
        let base = network.instead.clone().unwrap();
        let heard = Mutex::new(Vec::new());
        let get = |name: &str, limit| {
            network.get(&format!("{base}/{name}"), limit, |bytes| {
                heard.lock().unwrap().push(bytes);
                true
            })
        };
        assert_eq!(get("cat.gif", 400_000).unwrap(), vec![7; 300_000]);
        let steps = std::mem::take(&mut *heard.lock().unwrap());
        assert!(steps.len() > 2 && steps.is_sorted(), "{steps:?}");
        assert!(steps.iter().all(|bytes| *bytes <= 300_000), "{steps:?}");
        let given_up = network.get(&format!("{base}/cat.gif"), 400_000, |_| false);
        assert_eq!(given_up.unwrap_err(), Problem::NoAnswer);
        assert_eq!(get("cat.gif", 1000).unwrap_err(), Problem::NoAnswer);
        assert_eq!(get("missing", 1000).unwrap_err(), Problem::NoAnswer);
    }

    #[test]
    fn only_addresses_of_the_service_count() {
        for good in ["https://media1.giphy.com/media/a/200w.gif?cid=1", "https://giphy.com/x"] {
            assert!(Service::Giphy.owns(good), "{good}");
        }
        for bad in [
            "http://media.giphy.com/a.gif",
            "https://notgiphy.com/a.gif",
            "https://giphy.com.example.org/a.gif",
            "https://example.org/giphy.com",
            "https://example.org#.giphy.com",
            "https://giphy.com/a\"\noutput = \"b",
            "file:///etc/hosts",
        ] {
            assert!(!Service::Giphy.owns(bad), "{bad}");
        }
        assert!(Service::Pexels.owns("https://images.pexels.com/photos/1/a.jpeg?h=350"));
    }
}
