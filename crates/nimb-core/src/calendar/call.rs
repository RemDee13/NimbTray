//! Finds the address of a call in the texts of an event.

use crate::link;

/// A service for calls, by the hosts of its addresses and how the address of a call begins there.
/// A name also covers everything below it: `zoom.us` is `us02web.zoom.us` as well.
struct Service {
    name: &'static str,
    host: &'static str,
    paths: &'static [&'static str],
}

const fn service(
    name: &'static str,
    host: &'static str,
    paths: &'static [&'static str],
) -> Service {
    Service { name, host, paths }
}

const ANY: &[&str] = &["/"];

const SERVICES: &[Service] = &[
    service("Zoom", "zoom.us", &["/j/", "/my/", "/w/", "/s/", "/wc/"]),
    service("Zoom", "zoom.com", &["/j/", "/my/", "/w/", "/s/", "/wc/"]),
    service("Zoom", "zoomgov.com", &["/j/", "/my/", "/w/", "/s/"]),
    service("Meet", "meet.google.com", ANY),
    service("Teams", "teams.microsoft.com", &["/l/meetup-join/", "/meet/"]),
    service("Teams", "teams.live.com", &["/meet/"]),
    service("FaceTime", "facetime.apple.com", &["/join"]),
    service("Webex", "webex.com", &["/meet/", "/join/", "/wbxmjs/", "/m/", "/j.php", "/webappng/"]),
    service("Telemost", "telemost.yandex.ru", &["/j/"]),
    service("Telemost", "telemost.360.yandex.ru", &["/j/"]),
    service("Telemost", "telemost.yandex.com", &["/j/"]),
    service("Jazz", "jazz.sber.ru", ANY),
    service("Jazz", "salutejazz.ru", ANY),
    service("Kontur Talk", "ktalk.ru", ANY),
    service("VK", "vk.com", &["/call/join/"]),
    service("VK", "vk.ru", &["/call/join/"]),
    service("Discord", "discord.gg", ANY),
    service("Slack", "app.slack.com", &["/huddle/"]),
    service("Jitsi", "meet.jit.si", ANY),
    service("Whereby", "whereby.com", ANY),
    service("GoTo", "meet.goto.com", ANY),
    service("GoTo", "gotomeet.me", ANY),
    service("GoTo", "global.gotomeeting.com", &["/join/"]),
    service("BlueJeans", "bluejeans.com", ANY),
    service("Chime", "chime.aws", ANY),
    service("Around", "around.co", &["/r/", "/m/"]),
    service("Skype", "join.skype.com", ANY),
    service("Signal", "signal.link", &["/call/"]),
    service("WhatsApp", "call.whatsapp.com", ANY),
    service("Zoho", "meeting.zoho.com", ANY),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub service: &'static str,
    pub address: String,
}

/// The first address of a call in these texts. The texts are tried in their order, so the field for
/// the address comes before the notes.
pub fn find<'a>(texts: impl IntoIterator<Item = &'a str>) -> Option<Call> {
    texts.into_iter().flat_map(addresses).find_map(|address| {
        let service = service_of(&address)?;
        Some(Call { service, address })
    })
}

/// The name of the service that an address belongs to.
fn service_of(address: &str) -> Option<&'static str> {
    let rest = address.split_once("://")?.1;
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    // What stands before an @ is not the host. Nobody sends an honest address like this.
    if host.contains('@') {
        return None;
    }
    let host = host.split(':').next()?.trim_end_matches('.').to_ascii_lowercase();
    let known = SERVICES.iter().find(|service| {
        let same = host
            .strip_suffix(service.host)
            .is_some_and(|before| before.is_empty() || before.ends_with('.'));
        // The start page of a service is not a call.
        same && path.len() > 1 && service.paths.iter().any(|start| path.starts_with(start))
    })?;
    Some(known.name)
}

/// Every web address in a text, also in one that came as HTML.
fn addresses(text: &str) -> impl Iterator<Item = String> + '_ {
    let starts = text.match_indices("http").map(|(at, _)| at);
    starts.filter_map(|at| {
        // A text can be long, an address is not.
        let rest = &text[at..];
        let end = rest
            .find(|letter: char| {
                letter.is_whitespace() || letter.is_control() || "<>\"'`{}|\\^«»“”".contains(letter)
            })
            .unwrap_or(rest.len());
        let address = rest.get(..end)?.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']']);
        let address = address.replace("&amp;", "&");
        (address.len() <= 2048 && link::is_web(&address)).then_some(address)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_found_in_every_kind_of_text() {
        for (text, name, address) in [
            (
                "Join: https://us02web.zoom.us/j/81234567890?pwd=Zm9v.",
                "Zoom",
                "https://us02web.zoom.us/j/81234567890?pwd=Zm9v",
            ),
            ("(https://zoom.us/my/anna)", "Zoom", "https://zoom.us/my/anna"),
            (
                "https://meet.google.com/abc-defg-hij",
                "Meet",
                "https://meet.google.com/abc-defg-hij",
            ),
            (
                "Собрание <https://teams.microsoft.com/l/meetup-join/19%3ameeting/0?context=%7b%7d>",
                "Teams",
                "https://teams.microsoft.com/l/meetup-join/19%3ameeting/0?context=%7b%7d",
            ),
            (
                "<a href=\"https://teams.live.com/meet/934?p=1&amp;x=2\">Join</a>",
                "Teams",
                "https://teams.live.com/meet/934?p=1&x=2",
            ),
            (
                "Ссылка:https://telemost.yandex.ru/j/123, до встречи",
                "Telemost",
                "https://telemost.yandex.ru/j/123",
            ),
            ("HTTPS://x.example/a https://meet.jit.si/Room", "Jitsi", "https://meet.jit.si/Room"),
            ("https://acme.webex.com/meet/anna", "Webex", "https://acme.webex.com/meet/anna"),
        ] {
            let found = find([text]);
            let expected = Call { service: name, address: address.to_owned() };
            assert_eq!(found, Some(expected), "{text}");
        }
    }

    #[test]
    fn other_addresses_are_not_calls() {
        for text in [
            "",
            "http",
            "https://",
            "https://zoom.us",
            "https://zoom.us/",
            "https://zoom.us/pricing",
            "https://notzoom.us/j/1",
            "https://zoom.us.example.com/j/1",
            "https://zoom.us@example.com/j/1",
            "https://example.com/?next=zoom.us/j/1",
            "zoom.us/j/1",
            "file:///zoom.us/j/1",
            "https://support.google.com/meet",
        ] {
            assert_eq!(find([text]), None, "{text}");
        }
    }

    #[test]
    fn the_first_text_wins() {
        let found = find(["", "Room 5", "https://zoom.us/j/1", "https://meet.google.com/a-b"]);
        assert_eq!(found.map(|call| call.service), Some("Zoom"));
    }
}
