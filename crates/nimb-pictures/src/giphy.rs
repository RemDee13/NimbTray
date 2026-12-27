//! <https://developers.giphy.com/docs/api/endpoint/>

use serde::Deserialize;

use crate::{Found, PAGE, Query, encoded};

#[derive(Deserialize)]
struct Answer {
    data: Vec<Gif>,
}

#[derive(Deserialize)]
struct Gif {
    #[serde(default)]
    title: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    user: Option<User>,
    /// The site that it comes from.
    #[serde(default)]
    source_tld: String,
    #[serde(default)]
    images: Images,
}

#[derive(Deserialize)]
struct User {
    #[serde(default)]
    display_name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Images {
    fixed_width: Rendition,
    fixed_width_still: Rendition,
    downsized_medium: Rendition,
    original: Rendition,
}

/// Every field can be missing or empty.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Rendition {
    url: String,
    width: String,
    height: String,
    size: String,
}

pub(crate) fn address(base: &str, key: &str, query: &Query) -> String {
    let (skip, text) = (query.skip, query.text.trim());
    let what = if query.stickers { "stickers" } else { "gifs" };
    let kind = if text.is_empty() { "trending" } else { "search" };
    let mut address = format!("{base}/v1/{what}/{kind}?api_key={key}&limit={PAGE}&offset={skip}");
    if !text.is_empty() {
        let language = if query.russian { "ru" } else { "en" };
        address += &format!("&q={}&lang={language}", encoded(text));
    }
    if query.family {
        address += "&rating=g";
    }
    address
}

pub(crate) fn read(body: &[u8]) -> serde_json::Result<Vec<Found>> {
    let answer: Answer = serde_json::from_slice(body)?;
    Ok(answer.data.into_iter().filter_map(found).collect())
}

fn found(gif: Gif) -> Option<Found> {
    let names = [gif.user.map(|user| user.display_name).unwrap_or_default(), gif.username];
    let author = names.into_iter().find(|name| !name.is_empty()).unwrap_or(gif.source_tld);
    let Images { fixed_width: small, fixed_width_still: still, downsized_medium, original } =
        gif.images;
    let full = [downsized_medium, original].into_iter().find(|one| !one.url.is_empty())?;
    let size = (small.width.parse().ok()?, small.height.parse().ok()?);
    let moving = Some(small.url).filter(|url| !url.is_empty());
    Some(Found {
        title: gif.title,
        author,
        size,
        still: still.url,
        moving,
        full: full.url,
        length: full.size.parse().ok(),
    })
}
