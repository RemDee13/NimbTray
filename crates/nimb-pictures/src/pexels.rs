//! <https://www.pexels.com/api/documentation/>

use serde::Deserialize;

use crate::{Found, PAGE, Query, encoded};

#[derive(Deserialize)]
struct Answer {
    photos: Vec<Photo>,
}

#[derive(Deserialize)]
struct Photo {
    width: u32,
    height: u32,
    #[serde(default)]
    alt: Option<String>,
    #[serde(default)]
    photographer: String,
    src: Sizes,
}

#[derive(Deserialize)]
struct Sizes {
    /// 350 pixels high.
    medium: String,
    /// At most 1880 by 1300 pixels, enough for a message.
    large2x: String,
}

pub(crate) fn address(base: &str, query: &Query) -> String {
    let (page, text) = (query.skip / PAGE + 1, query.text.trim());
    if text.is_empty() {
        return format!("{base}/v1/curated?per_page={PAGE}&page={page}");
    }
    let locale = if query.russian { "ru-RU" } else { "en-US" };
    let text = encoded(text);
    format!("{base}/v1/search?query={text}&per_page={PAGE}&page={page}&locale={locale}")
}

pub(crate) fn read(body: &[u8]) -> serde_json::Result<Vec<Found>> {
    let answer: Answer = serde_json::from_slice(body)?;
    let found = |photo: Photo| Found {
        title: photo.alt.unwrap_or_default(),
        author: photo.photographer,
        size: (photo.width, photo.height),
        still: photo.src.medium,
        moving: None,
        full: photo.src.large2x,
        length: None,
    };
    Ok(answer.photos.into_iter().map(found).collect())
}
