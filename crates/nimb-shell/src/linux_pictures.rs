//! Pictures and icons on Linux, where the system has no function for either. The decoders come with
//! the interface.

use std::{
    collections::HashMap,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use super::{
    cut::{cut, to_cover, to_fit},
    gif::{Canvas, Gif},
    linux_apps, linux_desk,
};
use crate::icon_theme::{self, Theme};

type Picture = SharedPixelBuffer<Rgba8Pixel>;

/// Themes that have something for most names, when the one of the user is not known.
const USUAL: [&str; 3] = ["Adwaita", "breeze", "hicolor"];
/// Themes can inherit from each other in a circle.
const MOST_THEMES: usize = 12;

/// A picture with premultiplied pixels.
struct Points {
    points: Vec<u8>,
    size: (u32, u32),
}

/// Decodes a picture so that it fits into a square with this side, with premultiplied pixels.
pub fn thumbnail(encoded: &[u8], side: u32) -> Option<Picture> {
    fit(&decode(encoded)?, side)
}

fn fit(picture: &Points, side: u32) -> Option<Picture> {
    let size = to_fit(picture.size, side);
    cut(&scaled(&picture.points, picture.size, size), size, size, 0.0)
}

/// Decodes a picture so that it fills `width` by `height` pixels, with round corners.
///
/// What does not fit is cut off on both sides alike. Safe to call on any thread.
pub fn cover(encoded: &[u8], size: (u32, u32), radius: f64) -> Option<Picture> {
    let picture = decode(encoded)?;
    let drawn = to_cover(picture.size, size);
    cut(&scaled(&picture.points, picture.size, drawn), drawn, size, radius)
}

/// Decodes a moving picture over and over, one frame after the other, as [`cover`] does. `show`
/// gets each frame and how long it stays, and says whether to go on. False for a picture that does
/// not move.
pub fn animate(
    encoded: &[u8],
    size: (u32, u32),
    radius: f64,
    mut show: impl FnMut(Picture, Duration) -> bool,
) -> bool {
    let Some(gif) = Gif::read(encoded).filter(|gif| gif.frames.len() > 1) else { return false };
    let drawn = to_cover(gif.size, size);
    let mut canvas = Canvas::new(&gif);
    loop {
        for (index, frame) in gif.frames.iter().enumerate() {
            canvas.draw(frame, index == 0);
            let points = scaled(&canvas.points, gif.size, drawn);
            let Some(picture) = cut(&points, drawn, size, radius) else { return false };
            if !show(picture, frame.stays) {
                return true;
            }
        }
    }
}

fn decode(encoded: &[u8]) -> Option<Points> {
    if let Some(gif) = Gif::read(encoded) {
        let mut canvas = Canvas::new(&gif);
        canvas.draw(gif.frames.first()?, true);
        return Some(Points { points: canvas.points, size: gif.size });
    }
    if let Some(size) = webp_size(encoded) {
        // The interface reads this format only inside of a drawing.
        let drawing = around(encoded, size);
        return points(&Image::load_from_data(drawing.as_bytes(), Some("svg")).ok()?);
    }
    let picture = points(&Image::load_from_data(encoded, None).ok()?)?;
    Some(turned(picture, icon_theme::orientation(encoded)))
}

/// The size of a picture in the format WebP, which has three kinds.
fn webp_size(encoded: &[u8]) -> Option<(u32, u32)> {
    if encoded.get(..4)? != b"RIFF" || encoded.get(8..12)? != b"WEBP" {
        return None;
    }
    let number = |at: usize| -> Option<u32> {
        let [low, middle, high] = *encoded.get(at..at + 3)?.first_chunk()?;
        Some(u32::from_le_bytes([low, middle, high, 0]))
    };
    match encoded.get(12..16)? {
        b"VP8 " => Some((number(26)? & 0x3FFF, number(28)? & 0x3FFF)),
        b"VP8L" => Some(((number(21)? & 0x3FFF) + 1, (number(22)? >> 6 & 0x3FFF) + 1)),
        b"VP8X" => Some((number(24)? + 1, number(27)? + 1)),
        _ => None,
    }
}

/// A drawing with nothing but this picture.
fn around(picture: &[u8], (width, height): (u32, u32)) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let size = format!("width=\"{width}\" height=\"{height}\"");
    let mut drawing = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" {size}><image {size} \
         href=\"data:image/webp;base64,"
    );
    for three in picture.chunks(3) {
        let bits = three.iter().fold(0, |all, byte| all << 8 | u32::from(*byte));
        let bits = bits << (8 * (3 - three.len()));
        for place in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * place) & 63) as usize];
            drawing.push(if place <= three.len() { letter.into() } else { '=' });
        }
    }
    drawing + "\"/></svg>"
}

fn points(image: &Image) -> Option<Points> {
    let pixels = image.to_rgba8_premultiplied()?;
    let size = (pixels.width(), pixels.height());
    (size.0 > 0 && size.1 > 0).then(|| Points { points: pixels.as_bytes().to_vec(), size })
}

/// Photos often lie on their side in the file and only say how they were taken.
fn turned(picture: Points, orientation: u8) -> Points {
    let (width, height) = picture.size;
    let (right, down) = (width - 1, height - 1);
    // Where the pixel of a place in the upright picture is.
    let from: fn(u32, u32, u32, u32) -> (u32, u32) = match orientation {
        2 => |x, y, right, _| (right - x, y),
        3 => |x, y, right, down| (right - x, down - y),
        4 => |x, y, _, down| (x, down - y),
        5 => |x, y, _, _| (y, x),
        6 => |x, y, _, down| (y, down - x),
        7 => |x, y, right, down| (right - y, down - x),
        8 => |x, y, right, _| (right - y, x),
        _ => return picture,
    };
    let size = if orientation >= 5 { (height, width) } else { (width, height) };
    let old = picture.points.as_chunks::<4>().0;
    let mut points = Vec::with_capacity(picture.points.len());
    for y in 0..size.1 {
        for x in 0..size.0 {
            let (x, y) = from(x, y, right, down);
            points.extend(old[y as usize * width as usize + x as usize]);
        }
    }
    Points { points, size }
}

/// For each new place the first old one that counts for it, and how much each of them does.
fn shares(own: u32, new: u32) -> Vec<(usize, Vec<f32>)> {
    let step = f64::from(own) / f64::from(new);
    let reach = step.max(1.0);
    let last = f64::from(own - 1);
    (0..new)
        .map(|place| {
            let middle = (f64::from(place) + 0.5) * step - 0.5;
            let first = (middle - reach).ceil().clamp(0.0, last) as usize;
            let end = (middle + reach).floor().clamp(0.0, last) as usize;
            let share = |at: usize| (1.0 - (at as f64 - middle).abs() / reach).max(0.0);
            let all: f64 = (first..=end).map(share).sum();
            (first, (first..=end).map(|at| (share(at) / all) as f32).collect())
        })
        .collect()
}

/// The same picture in another size. Every new pixel is made of all those that it covers.
fn scaled(
    points: &[u8],
    (own_width, own_height): (u32, u32),
    (width, height): (u32, u32),
) -> Vec<u8> {
    if (own_width, own_height) == (width, height) {
        return points.to_vec();
    }
    let sum = |from: &[[u8; 4]], first: usize, shares: &[f32], step: usize| {
        let mut all = [0.5_f32; 4];
        for (place, share) in shares.iter().enumerate() {
            let point = from[first + place * step];
            for (all, part) in all.iter_mut().zip(point) {
                *all += f32::from(part) * share;
            }
        }
        // More than 255 cannot come out, and the conversion would stop there.
        all.map(|all| all as u8)
    };
    let across = shares(own_width, width);
    let mut narrow = Vec::with_capacity(width as usize * own_height as usize);
    for row in points.as_chunks::<4>().0.chunks_exact(own_width as usize) {
        narrow.extend(across.iter().map(|(first, shares)| sum(row, *first, shares, 1)));
    }
    let wide = width as usize;
    let mut points = Vec::with_capacity(wide * height as usize * 4);
    for (first, shares) in shares(own_height, height) {
        for x in 0..wide {
            points.extend(sum(&narrow, first * wide + x, &shares, wide));
        }
    }
    points
}

/// The icon of a file, a folder or an application, as the theme of the desktop has it.
pub fn file_icon(path: &Path, side: u32) -> Option<Picture> {
    names(path).iter().find_map(|name| draw(&find(name, side)?, side))
}

fn draw(file: &Path, side: u32) -> Option<Picture> {
    let bytes = fs::read(file).ok()?;
    if file.extension().is_some_and(|end| end == "svg") {
        let drawing = String::from_utf8(bytes).ok()?;
        let drawing = icon_theme::with_side(&drawing, side).unwrap_or(drawing);
        let image = Image::load_from_data(drawing.as_bytes(), Some("svg")).ok()?;
        fit(&points(&image)?, side)
    } else {
        thumbnail(&bytes, side)
    }
}

/// The names of icons for this path, the best one first. One that begins with a slash is a file.
fn names(path: &Path) -> Vec<String> {
    let own = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let Ok(about) = fs::metadata(path) else { return Vec::new() };
    if about.is_dir() {
        return own(&["folder", "inode-directory"]);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let runs = about.permissions().mode() & 0o111 != 0;
    let entry = if path.extension().is_some_and(|end| end == "desktop") {
        Some(path.to_owned())
    } else if runs {
        linux_apps::app_of(&name)
    } else {
        None
    };
    if let Some(icon) = entry.and_then(|entry| linux_apps::icon_name(&entry)) {
        return vec![icon, "application-x-executable".to_owned()];
    }
    let (kinds, general) = known_kinds();
    let mut names = match icon_theme::kind_of(&name, kinds) {
        Some(kind) => icon_theme::icons_of(kind, general),
        None if runs => own(&["application-x-executable"]),
        None => Vec::new(),
    };
    names.extend(own(&["text-x-generic", "unknown"]));
    names
}

/// What the system knows about the names of files, read once.
fn known_kinds() -> &'static (HashMap<String, String>, String) {
    static KINDS: OnceLock<(HashMap<String, String>, String)> = OnceLock::new();
    KINDS.get_or_init(|| {
        let read = |name: &str| {
            let files = linux_apps::data_folders().into_iter().map(|folder| folder.join(name));
            let texts = files.filter_map(|file| fs::read_to_string(file).ok());
            texts.collect::<Vec<_>>().join("\n")
        };
        (icon_theme::kinds(&read("mime/globs2")), read("mime/generic-icons"))
    })
}

/// The themes of the user with all folders where they have something.
fn themes() -> &'static [(Vec<PathBuf>, Theme)] {
    static THEMES: OnceLock<Vec<(Vec<PathBuf>, Theme)>> = OnceLock::new();
    THEMES.get_or_init(|| {
        let bases = bases();
        let mut wanted: Vec<String> = linux_desk::icon_theme().into_iter().collect();
        let mut themes: Vec<(Vec<PathBuf>, Theme)> = Vec::new();
        let mut next = 0;
        let mut usual = USUAL.iter();
        while themes.len() < MOST_THEMES {
            let Some(name) = wanted.get(next).cloned() else {
                let Some(name) = usual.next() else { break };
                if !wanted.iter().any(|known| known == *name) {
                    wanted.push((*name).to_owned());
                }
                continue;
            };
            next += 1;
            let places: Vec<PathBuf> =
                bases.iter().map(|base| base.join(&name)).filter(|place| place.is_dir()).collect();
            let index =
                places.iter().find_map(|place| fs::read_to_string(place.join("index.theme")).ok());
            let theme = icon_theme::theme(&index.unwrap_or_default());
            for parent in theme.inherits.iter().rev() {
                // It comes last, whoever asks for it.
                if parent != "hicolor" && !wanted.contains(parent) {
                    wanted.insert(next, parent.clone());
                }
            }
            themes.push((places, theme));
        }
        themes
    })
}

fn bases() -> Vec<PathBuf> {
    let old = env::home_dir().map(|home| home.join(".icons"));
    let folders = linux_apps::data_folders().into_iter().map(|folder| folder.join("icons"));
    old.into_iter().chain(folders).collect()
}

/// The file of an icon that fits this size best. The first theme that has one wins.
fn find(name: &str, side: u32) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|file| file.is_file());
    }
    // Some applications write the ending, which does not belong there.
    let name = name.strip_suffix(".png").or_else(|| name.strip_suffix(".svg")).unwrap_or(name);
    let files = ["svg", "png"].map(|end| format!("{name}.{end}"));
    for (places, theme) in themes() {
        let mut best: Option<(u32, PathBuf)> = None;
        for folder in &theme.folders {
            let distance = folder.distance(side);
            if best.as_ref().is_some_and(|(known, _)| *known <= distance) {
                continue;
            }
            let inside = places.iter().map(|place| place.join(&folder.name));
            let mut found =
                inside.flat_map(|inside| files.each_ref().map(|file| inside.join(file)));
            if let Some(file) = found.find(|file| file.is_file()) {
                best = Some((distance, file));
            }
        }
        if let Some((_, file)) = best {
            return Some(file);
        }
    }
    // From before there were themes.
    let old = linux_apps::data_folders().into_iter().map(|folder| folder.join("pixmaps"));
    let mut old = old.flat_map(|folder| files.each_ref().map(|file| folder.join(file)));
    old.find(|file| file.is_file())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Red, green, blue, white from left to right, in two rows.
    fn stripes() -> Points {
        let row = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255; 4]];
        Points { points: [row, row].concat().concat(), size: (4, 2) }
    }

    fn at(points: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        points.as_chunks::<4>().0[y * width + x]
    }

    #[test]
    fn a_picture_keeps_its_colours_in_another_size() {
        let picture = Points { points: [10, 20, 30, 40].repeat(7 * 5), size: (7, 5) };
        for size in [(3, 2), (1, 1), (14, 11), (7, 1)] {
            let points = scaled(&picture.points, picture.size, size);
            assert_eq!(points.len(), (size.0 * size.1 * 4) as usize);
            assert!(points.as_chunks::<4>().0.iter().all(|point| *point == [10, 20, 30, 40]));
        }
        let half = scaled(&stripes().points, (4, 2), (2, 1));
        let (left, right) = (at(&half, 2, 0, 0), at(&half, 2, 1, 0));
        assert!(left[0] > left[2] && right[2] > right[0], "red is at the left, blue at the right");
    }

    #[test]
    fn a_photo_stands_upright() {
        const RED: [u8; 4] = [255, 0, 0, 255];
        // Where the upper left corner of the file belongs.
        let places = [
            (1, (4, 2), (0, 0)),
            (2, (4, 2), (3, 0)),
            (3, (4, 2), (3, 1)),
            (4, (4, 2), (0, 1)),
            (5, (2, 4), (0, 0)),
            (6, (2, 4), (1, 0)),
            (7, (2, 4), (1, 3)),
            (8, (2, 4), (0, 3)),
        ];
        for (orientation, size, (x, y)) in places {
            let mut picture = stripes();
            // Only one corner is red.
            picture.points[16..20].copy_from_slice(&[0; 4]);
            let upright = turned(picture, orientation);
            assert_eq!(upright.size, size, "{orientation}");
            assert_eq!(at(&upright.points, size.0 as usize, x, y), RED, "{orientation}");
        }
    }

    #[test]
    fn a_picture_is_decoded_and_cut() {
        let picture = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\">\
                        <rect width=\"40\" height=\"20\" fill=\"#c86432\"/></svg>";
        let small = thumbnail(picture, 10).unwrap();
        assert_eq!((small.width(), small.height()), (10, 5));
        assert_eq!(small.as_slice()[22], Rgba8Pixel::new(200, 100, 50, 255));
        let filled = cover(picture, (16, 16), 8.0).unwrap();
        assert_eq!((filled.width(), filled.height()), (16, 16));
        assert_eq!(filled.as_slice()[0].a, 0, "the corner is round");
        assert_eq!(filled.as_slice()[8 * 16 + 8].a, 255);
        assert!(thumbnail(b"no picture", 10).is_none());
    }

    #[test]
    fn a_picture_from_the_web_is_decoded() {
        // One pixel, without loss.
        let small = [
            0x52, 0x49, 0x46, 0x46, 0x1A, 0, 0, 0, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38, 0x4C,
            0x0D, 0, 0, 0, 0x2F, 0, 0, 0, 0x10, 0x07, 0x10, 0x11, 0x11, 0x88, 0x88, 0xFE, 0x07, 0,
        ];
        assert_eq!(webp_size(&small), Some((1, 1)));
        assert!(
            around(&small, (1, 1))
                .contains("base64,UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==\"")
        );
        let picture = decode(&small).unwrap();
        assert_eq!(picture.size, (1, 1));

        let mut large = b"RIFF....WEBPVP8X............".to_vec();
        large[24..].copy_from_slice(&[0xFF, 1, 0, 0x3F]);
        large.extend([1, 0]);
        assert_eq!(webp_size(&large), Some((512, 320)));
        assert_eq!(webp_size(b"RIFF....WAVE"), None);
    }

    #[test]
    fn a_picture_moves() {
        // Two pixels wide. First red, then blue.
        let mut file = b"GIF89a".to_vec();
        file.extend([1, 0, 1, 0, 0x80, 0, 0, 255, 0, 0, 0, 0, 255]);
        for colour in [0x44, 0x4C] {
            file.extend([0x21, 0xF9, 4, 0, 7, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
            file.extend([2, 2, colour, 1, 0]);
        }
        file.push(0x3B);
        let mut seen = Vec::new();
        let moves = animate(&file, (1, 1), 0.0, |picture, stays| {
            seen.push((picture.as_slice()[0], stays.as_millis()));
            seen.len() < 3
        });
        let (red, blue) = (Rgba8Pixel::new(255, 0, 0, 255), Rgba8Pixel::new(0, 0, 255, 255));
        assert!(moves);
        assert_eq!(seen, [(red, 70), (blue, 70), (red, 70)]);
        assert!(thumbnail(&file, 8).is_some());
    }

    #[test]
    fn a_drawing_is_as_large_as_it_has_to_be() {
        let folder = env::temp_dir().join(format!("nimbtray-icon-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("dot.svg");
        let drawing = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\">\
                       <rect width=\"16\" height=\"16\" fill=\"#ff0000\"/></svg>";
        fs::write(&file, drawing).unwrap();
        let icon = draw(&file, 64).unwrap();
        assert_eq!((icon.width(), icon.height()), (64, 64));
        assert_eq!(icon.as_slice()[64 * 32 + 32], Rgba8Pixel::new(255, 0, 0, 255));
        fs::remove_dir_all(&folder).unwrap();
    }
}
