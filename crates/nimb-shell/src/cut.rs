//! Cuts pictures to size, for systems that have no function for it.

use slint::{Rgba8Pixel, SharedPixelBuffer};

/// A color can be so much above the alpha without meaning anything.
const ROUNDING: u8 = 4;

/// The middle of a picture with premultiplied pixels, in the wanted size and with round corners.
/// `None` if the picture is smaller than that, or if its size does not fit its pixels.
pub fn cut(
    points: &[u8],
    (own_width, own_height): (u32, u32),
    (width, height): (u32, u32),
    radius: f64,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let fits = points.len() == own_width as usize * own_height as usize * 4;
    if !fits || width == 0 || height == 0 || own_width < width || own_height < height {
        return None;
    }
    let radius = radius.min(f64::from(width) / 2.0).min(f64::from(height) / 2.0);
    let (left, top) = ((own_width - width) / 2, (own_height - height) / 2);
    let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let rows = picture.make_mut_slice().chunks_exact_mut(width as usize);
    for (y, row) in (0..height).zip(rows) {
        let begin = ((top + y) as usize * own_width as usize + left as usize) * 4;
        let from = points[begin..].as_chunks::<4>().0;
        for ((x, pixel), point) in (0..width).zip(row).zip(from) {
            let share = covered((x, y), (width, height), radius);
            let part = |value: u8| (f64::from(value) * share).round() as u8;
            // A color above the alpha would make the renderer count beyond 255.
            let alpha = part(point[3]);
            let color = |value: u8| part(value).min(alpha);
            *pixel = Rgba8Pixel::new(color(point[0]), color(point[1]), color(point[2]), alpha);
        }
    }
    Some(picture)
}

/// Multiplies the colors with the alpha where that was not done yet. Icons come in both ways, and
/// nothing says which one it is. Some are a little off because of rounding.
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows has such icons"))]
pub fn multiply(points: &mut [u8]) {
    let points = points.as_chunks_mut::<4>().0;
    let is_plain = |[red, green, blue, alpha]: &[u8; 4]| {
        *red.max(green).max(blue) > alpha.saturating_add(ROUNDING)
    };
    if points.iter().any(is_plain) {
        for [red, green, blue, alpha] in points {
            for color in [red, green, blue] {
                *color = ((u16::from(*color) * u16::from(*alpha) + 127) / 255) as u8;
            }
        }
    }
}

/// How much of a pixel is inside the round corners, from 0 to 1.
fn covered((x, y): (u32, u32), (width, height): (u32, u32), radius: f64) -> f64 {
    // How far the middle of the pixel is beyond the middle of the nearest corner.
    let beyond = |place: u32, side: u32| {
        let place = f64::from(place) + 0.5;
        (radius - place).max(place - (f64::from(side) - radius)).max(0.0)
    };
    let (right, down) = (beyond(x, width), beyond(y, height));
    if right == 0.0 || down == 0.0 {
        return 1.0;
    }
    (radius - right.hypot(down) + 0.5).clamp(0.0, 1.0)
}

/// How large a picture has to be drawn so that it fills this place.
pub fn to_cover((own_width, own_height): (u32, u32), (width, height): (u32, u32)) -> (u32, u32) {
    let (own_width, own_height) = (own_width.max(1), own_height.max(1));
    let scale =
        (f64::from(width) / f64::from(own_width)).max(f64::from(height) / f64::from(own_height));
    let long = |own: u32, least: u32| ((f64::from(own) * scale).round() as u32).max(least);
    (long(own_width, width), long(own_height, height))
}

/// The same for a picture that has to fit into a square. Small ones keep their size.
pub fn to_fit((own_width, own_height): (u32, u32), side: u32) -> (u32, u32) {
    let scale = (f64::from(side) / f64::from(own_width.max(own_height).max(1))).min(1.0);
    let long = |own: u32| ((f64::from(own) * scale).round() as u32).max(1);
    (long(own_width), long(own_height))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_is_left_and_the_corners_are_round() {
        // Four red columns, eight blue ones, four red ones.
        let row: Vec<u8> = (0..16)
            .flat_map(|x| if (4..12).contains(&x) { [0, 0, 255, 255] } else { [255, 0, 0, 255] })
            .collect();
        let picture = cut(&row.repeat(8), (16, 8), (8, 8), 3.0).unwrap();
        let pixels = picture.as_slice();
        assert_eq!((picture.width(), picture.height()), (8, 8));
        assert!(pixels.iter().all(|pixel| pixel.r == 0), "the red ones are cut off");
        assert_eq!(pixels[0].a, 0, "a round corner");
        assert_eq!((pixels[4].b, pixels[4].a), (255, 255), "up to the edges");
        assert_eq!(pixels[8 * 4].a, 255);
        // Still premultiplied.
        assert!(pixels.iter().all(|pixel| pixel.b == pixel.a));
        assert!(pixels.iter().any(|pixel| (1..255).contains(&pixel.a)), "with soft edges");
    }

    #[test]
    fn colors_never_exceed_the_alpha() {
        let mut plain = [255, 100, 0, 128, 0, 0, 0, 0];
        multiply(&mut plain);
        assert_eq!(plain, [128, 50, 0, 128, 0, 0, 0, 0]);
        let mut ready = [130, 50, 0, 128, 255, 255, 255, 255];
        multiply(&mut ready);
        assert_eq!(ready, [130, 50, 0, 128, 255, 255, 255, 255], "it was ready");
        let picture = cut(&ready, (2, 1), (2, 1), 0.0).unwrap();
        assert_eq!((picture.as_slice()[0].r, picture.as_slice()[0].a), (128, 128));
    }

    #[test]
    fn a_square_corner_loses_nothing() {
        let picture = cut(&[9; 4 * 4 * 4], (4, 4), (4, 4), 0.0).unwrap();
        assert!(picture.as_bytes().iter().all(|value| *value == 9));
    }

    #[test]
    fn a_wrong_size_gives_no_picture() {
        assert!(cut(&[0; 15], (2, 2), (2, 2), 0.0).is_none());
        assert!(cut(&[0; 16], (2, 2), (3, 2), 0.0).is_none());
        assert!(cut(&[0; 16], (2, 2), (0, 2), 0.0).is_none());
    }

    #[test]
    fn sizes_keep_the_shape() {
        assert_eq!(to_cover((1920, 1080), (168, 100)), (178, 100));
        assert_eq!(to_cover((1080, 1920), (168, 100)), (168, 299));
        assert_eq!(to_cover((2, 1), (40, 40)), (80, 40));
        assert_eq!(to_cover((0, 0), (40, 40)), (40, 40));
        assert_eq!(to_fit((400, 200), 72), (72, 36));
        assert_eq!(to_fit((2, 1), 64), (2, 1), "small ones stay as they are");
        assert_eq!(to_fit((5000, 1), 64), (64, 1));
    }
}
