//! PNG helpers. The history stores every image as PNG.

use png::{BitDepth, ColorType, Compression, Decoder, Encoder, Transformations};
use std::io::Cursor;

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Guards against a small file that unpacks into gigabytes.
const MAX_PIXELS: u64 = 200_000_000;

/// Width and height from the file header, without decoding.
pub fn dimensions(png: &[u8]) -> Option<(u32, u32)> {
    let header = png.strip_prefix(SIGNATURE)?.get(4..16)?;
    let (name, size) = header.split_at(4);
    let (width, height) = size.split_at(4);
    let width = u32::from_be_bytes(width.try_into().ok()?);
    let height = u32::from_be_bytes(height.try_into().ok()?);
    (name == b"IHDR" && width > 0 && height > 0).then_some((width, height))
}

/// A smaller copy that fits into `max_width` by `max_height`.
///
/// Rows are averaged as they are decoded, so even a large screenshot needs only one row of
/// source pixels in memory. Interlaced files, which are rare, get no thumbnail.
pub fn thumbnail(png: &[u8], max_width: u32, max_height: u32) -> Option<Vec<u8>> {
    let (width, height) = dimensions(png)?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let (out_width, out_height) = fit(width, height, max_width, max_height);

    let mut decoder = Decoder::new(Cursor::new(png));
    decoder.set_transformations(Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    if reader.info().interlaced {
        return None;
    }
    let channels = reader.output_color_type().0.samples();

    let mut pixels = Vec::with_capacity(out_width as usize * out_height as usize * 4);
    let mut sums = vec![[0u64; 5]; out_width as usize];
    let mut out_row = 0;
    for y in 0..height {
        let row = reader.next_row().ok()??;
        for (x, pixel) in row.data().chunks_exact(channels).enumerate() {
            let column = scale(x as u32, out_width, width) as usize;
            let [r, g, b, a] = to_rgba(pixel);
            // Colours are weighted by opacity, or transparent pixels would darken the edges.
            let [red, green, blue, alpha, count] = &mut sums[column];
            *red += u64::from(r) * u64::from(a);
            *green += u64::from(g) * u64::from(a);
            *blue += u64::from(b) * u64::from(a);
            *alpha += u64::from(a);
            *count += 1;
        }
        let next_row = if y + 1 == height { out_height } else { scale(y + 1, out_height, height) };
        if next_row != out_row {
            for sum in &mut sums {
                pixels.extend(average(std::mem::take(sum)));
            }
            out_row = next_row;
        }
    }
    encode(out_width, out_height, ColorType::Rgba, &pixels)
}

/// Makes a file of pixels whose colours are multiplied by their opacity, as they are drawn.
pub fn from_premultiplied(width: u32, height: u32, pixels: &[u8]) -> Option<Vec<u8>> {
    let mut plain = pixels.to_vec();
    for pixel in plain.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        for color in &mut pixel[..3] {
            let full = (u32::from(*color) * 255 + alpha / 2).checked_div(alpha).unwrap_or(0);
            *color = full.min(255) as u8;
        }
    }
    encode(width, height, ColorType::Rgba, &plain)
}

/// Encodes 8-bit samples.
pub fn encode(width: u32, height: u32, color: ColorType, samples: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(BitDepth::Eight);
    encoder.set_compression(Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(samples).ok()?;
    writer.finish().ok()?;
    Some(out)
}

fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let (w, h) = (u64::from(width), u64::from(height));
    let (max_w, max_h) = (u64::from(max_width), u64::from(max_height));
    // Compare the aspect ratios to find the side that limits the size.
    let (out_w, out_h) =
        if w * max_h > h * max_w { (max_w, h * max_w / w) } else { (w * max_h / h, max_h) };
    (out_w.max(1) as u32, out_h.max(1) as u32)
}

fn scale(position: u32, out_size: u32, size: u32) -> u32 {
    (u64::from(position) * u64::from(out_size) / u64::from(size)) as u32
}

fn to_rgba(pixel: &[u8]) -> [u8; 4] {
    match *pixel {
        [v] => [v, v, v, 255],
        [v, a] => [v, v, v, a],
        [r, g, b] => [r, g, b, 255],
        [r, g, b, a, ..] => [r, g, b, a],
        [] => [0; 4],
    }
}

fn average([red, green, blue, alpha, count]: [u64; 5]) -> [u8; 4] {
    if alpha == 0 {
        return [0; 4];
    }
    let channel = |sum: u64| ((sum + alpha / 2) / alpha) as u8;
    [channel(red), channel(green), channel(blue), ((alpha + count / 2) / count) as u8]
}

/// Conversion between PNG and the device-independent bitmap that Windows apps exchange.
#[cfg(any(windows, test))]
pub mod dib {
    use super::*;

    const INFO_HEADER: usize = 40;
    const BI_RGB: u32 = 0;
    const BI_BITFIELDS: u32 = 3;

    /// Reads `CF_DIB` data with 24 or 32 bits per pixel. The fourth byte is ignored, because
    /// apps that care about transparency also offer PNG and the others leave garbage there.
    pub fn to_png(dib: &[u8]) -> Option<Vec<u8>> {
        let header_size = usize::try_from(u32_at(dib, 0)?).ok()?;
        if header_size < INFO_HEADER {
            return None;
        }
        let width = u32::try_from(i32_at(dib, 4)?).ok()?;
        let signed_height = i32_at(dib, 8)?;
        let height = signed_height.unsigned_abs();
        let bits = u32::from(u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?));
        let compression = u32_at(dib, 16)?;
        let palette = usize::try_from(u32_at(dib, 32)?).ok()?.checked_mul(4)?;
        let pixel_count = u64::from(width) * u64::from(height);
        if pixel_count == 0 || pixel_count > MAX_PIXELS {
            return None;
        }

        let mut offset = header_size.checked_add(palette)?;
        let shifts = match (bits, compression) {
            (24 | 32, BI_RGB) => [16, 8, 0],
            (32, BI_BITFIELDS) => {
                if header_size == INFO_HEADER {
                    offset = offset.checked_add(12)?;
                }
                // The masks sit at the same place, in the longer headers or right after this one.
                let mut shifts = [0; 3];
                for (index, shift) in shifts.iter_mut().enumerate() {
                    let mask = u32_at(dib, INFO_HEADER + index * 4)?;
                    *shift = mask.trailing_zeros();
                    if mask.checked_shr(*shift) != Some(0xff) {
                        return None;
                    }
                }
                shifts
            }
            _ => return None,
        };

        let bytes = bits as usize / 8;
        let used = width as usize * bytes;
        let stride = used.next_multiple_of(4);
        let data = dib.get(offset..)?;
        // The padding after the last row may be missing.
        if data.len() < stride * (height as usize - 1) + used {
            return None;
        }

        let mut samples = Vec::with_capacity(width as usize * height as usize * 3);
        for y in 0..height as usize {
            // A positive height means the bottom row comes first.
            let row = if signed_height > 0 { height as usize - 1 - y } else { y };
            for pixel in data[row * stride..][..used].chunks_exact(bytes) {
                let fourth = pixel.get(3).copied().unwrap_or(0);
                let value = u32::from_le_bytes([pixel[0], pixel[1], pixel[2], fourth]);
                samples.extend(shifts.map(|shift| (value >> shift) as u8));
            }
        }
        encode(width, height, ColorType::Rgb, &samples)
    }

    /// Builds opaque 32-bit `CF_DIB` data. Transparent areas become white.
    pub fn from_png(png: &[u8]) -> Option<Vec<u8>> {
        let (width, height) = dimensions(png)?;
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return None;
        }
        let mut decoder = Decoder::new(Cursor::new(png));
        decoder.set_transformations(Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let channels = reader.output_color_type().0.samples();
        let mut samples = vec![0; reader.output_buffer_size()?];
        reader.next_frame(&mut samples).ok()?;

        let image_size = width.checked_mul(height)?.checked_mul(4)?;
        let mut out = Vec::with_capacity(INFO_HEADER + image_size as usize);
        out.extend((INFO_HEADER as u32).to_le_bytes());
        out.extend(i32::try_from(width).ok()?.to_le_bytes());
        out.extend(i32::try_from(height).ok()?.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend(BI_RGB.to_le_bytes());
        out.extend(image_size.to_le_bytes());
        out.extend([0; 16]);
        for row in samples.chunks_exact(width as usize * channels).rev() {
            for pixel in row.chunks_exact(channels) {
                let [r, g, b, a] = to_rgba(pixel);
                let blend = |value: u8| {
                    let (value, alpha) = (u32::from(value), u32::from(a));
                    ((value * alpha + 255 * (255 - alpha) + 127) / 255) as u8
                };
                out.extend([blend(b), blend(g), blend(r), 255]);
            }
        }
        Some(out)
    }

    fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
        Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?))
    }

    fn i32_at(data: &[u8], offset: usize) -> Option<i32> {
        Some(i32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::solid_png;

    fn decode(png: &[u8]) -> (ColorType, Vec<u8>) {
        let mut reader = Decoder::new(Cursor::new(png)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        (reader.output_color_type().0, pixels)
    }

    #[test]
    fn reads_dimensions_from_the_header() {
        assert_eq!(dimensions(&solid_png(7, 3, [1, 2, 3, 255])), Some((7, 3)));
        assert_eq!(dimensions(b"not a png"), None);
        assert_eq!(dimensions(SIGNATURE), None);
    }

    #[test]
    fn premultiplied_pixels_get_their_colours_back() {
        let png = from_premultiplied(2, 1, &[100, 50, 0, 128, 0, 0, 0, 0]).unwrap();
        assert_eq!(dimensions(&png), Some((2, 1)));
        assert_eq!(decode(&png).1, [199, 100, 0, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn thumbnail_keeps_shape_and_colour() {
        let thumb = thumbnail(&solid_png(100, 50, [10, 20, 30, 255]), 20, 20).unwrap();
        assert_eq!(dimensions(&thumb), Some((20, 10)));
        let (_, pixels) = decode(&thumb);
        assert_eq!(pixels, [10, 20, 30, 255].repeat(200));
    }

    #[test]
    fn thumbnail_does_not_enlarge_and_survives_extreme_shapes() {
        let size = |png: &[u8]| dimensions(&thumbnail(png, 20, 20).unwrap()).unwrap();
        assert_eq!(size(&solid_png(5, 4, [0; 4])), (5, 4));
        assert_eq!(size(&solid_png(1000, 1, [9; 4])), (20, 1));
        assert_eq!(size(&solid_png(1, 1000, [9; 4])), (1, 20));
        assert_eq!(size(&solid_png(21, 21, [9; 4])), (20, 20));
    }

    #[test]
    fn transparent_pixels_do_not_change_the_colour() {
        let pixels = [[200, 100, 50, 255], [0, 0, 0, 0]].concat();
        let png = encode(2, 1, ColorType::Rgba, &pixels).unwrap();
        let (_, pixels) = decode(&thumbnail(&png, 1, 1).unwrap());
        assert_eq!(pixels, [200, 100, 50, 128]);
    }

    #[test]
    fn damaged_file_gives_no_thumbnail() {
        let png = solid_png(50, 50, [1, 2, 3, 255]);
        assert_eq!(thumbnail(&png[..png.len() / 2], 10, 10), None);
    }

    #[test]
    fn bitmap_round_trip_blends_transparency_with_white() {
        let pixels = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 0, 0]];
        let png = encode(2, 2, ColorType::Rgba, &pixels.concat()).unwrap();
        let (color, pixels) = decode(&dib::to_png(&dib::from_png(&png).unwrap()).unwrap());
        assert_eq!(color, ColorType::Rgb);
        assert_eq!(pixels, [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
    }

    fn bitmap(height: i32, bits: u16, compression: u32, rest: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(40u32.to_le_bytes());
        out.extend(1i32.to_le_bytes());
        out.extend(height.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(bits.to_le_bytes());
        out.extend(compression.to_le_bytes());
        out.extend([0; 20]);
        out.extend(rest);
        out
    }

    #[test]
    fn bitmap_variants() {
        // 24 bits, padded rows, bottom row first.
        let data = bitmap(2, 24, 0, &[3, 2, 1, 0, 6, 5, 4, 0]);
        assert_eq!(decode(&dib::to_png(&data).unwrap()).1, [4, 5, 6, 1, 2, 3]);
        // Top row first, padding of the last row missing.
        let data = bitmap(-2, 24, 0, &[3, 2, 1, 0, 6, 5, 4]);
        assert_eq!(decode(&dib::to_png(&data).unwrap()).1, [1, 2, 3, 4, 5, 6]);
        // Channel masks in reverse order.
        let masks = [0xffu32, 0xff00, 0xff_0000].map(u32::to_le_bytes).concat();
        let data = bitmap(1, 32, 3, &[masks, vec![7, 8, 9, 0]].concat());
        assert_eq!(decode(&dib::to_png(&data).unwrap()).1, [7, 8, 9]);
    }

    #[test]
    fn broken_bitmaps_are_refused() {
        assert_eq!(dib::to_png(&[]), None);
        assert_eq!(dib::to_png(&bitmap(1, 32, 0, &[1, 2])), None);
        assert_eq!(dib::to_png(&bitmap(1, 8, 0, &[1, 2, 3, 4])), None);
        assert_eq!(dib::to_png(&bitmap(i32::MIN, 32, 0, &[0; 64])), None);
        assert_eq!(dib::to_png(&bitmap(1, 32, 3, &[0; 16])), None);
    }
}
