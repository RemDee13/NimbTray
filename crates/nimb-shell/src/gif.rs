//! Reads moving pictures in the format GIF, one frame after the other. Only the whole picture of
//! the moment is in memory.

use std::time::Duration;

/// Many files name no time or next to none, and mean the usual one, as in browsers.
const USUAL: Duration = Duration::from_millis(100);
const SHORTEST: u16 = 2;
const LONGEST: u16 = 1000;
/// A file that wants more is broken, or somebody wants to fill the memory.
const MOST_PIXELS: usize = 4096 * 4096;
/// The longest code has 12 bits.
const MOST_CODES: usize = 1 << 12;

pub struct Gif<'a> {
    pub size: (u32, u32),
    pub frames: Vec<Frame<'a>>,
}

pub struct Frame<'a> {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    /// Three bytes for each.
    colours: &'a [u8],
    /// This colour is not drawn.
    clear: Option<u8>,
    interlaced: bool,
    after: After,
    /// How long the picture stays.
    pub stays: Duration,
    /// Bits of a colour in the data.
    bits: u8,
    data: Vec<&'a [u8]>,
}

/// What happens to a frame before the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    Stays,
    Goes,
    /// What was there before comes back.
    Before,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|taken| taken[0])
    }

    fn number(&mut self) -> Option<u16> {
        self.take(2).map(|taken| u16::from_le_bytes([taken[0], taken[1]]))
    }

    /// The colours that these flags announce.
    fn colours(&mut self, flags: u8) -> Option<&'a [u8]> {
        if flags & 0x80 == 0 { Some(&[]) } else { self.take(3 << ((flags & 7) + 1)) }
    }

    /// Data comes in short pieces. An empty one is the end, and so is the end of the file.
    fn pieces(&mut self) -> Vec<&'a [u8]> {
        let mut pieces = Vec::new();
        while let Some(length) = self.byte().filter(|length| *length > 0) {
            let Some(piece) = self.take(length.into()) else { break };
            pieces.push(piece);
        }
        pieces
    }
}

impl<'a> Gif<'a> {
    /// `None` if it is something else. What is missing at the end of a file does no harm.
    pub fn read(file: &'a [u8]) -> Option<Self> {
        let mut reader = Reader(file);
        if !matches!(reader.take(6)?, b"GIF87a" | b"GIF89a") {
            return None;
        }
        let size = (reader.number()?, reader.number()?);
        let flags = reader.byte()?;
        // The background and the shape of a pixel, which nobody uses.
        reader.take(2)?;
        let general = reader.colours(flags)?;
        let pixels = usize::from(size.0) * usize::from(size.1);
        if pixels == 0 || pixels > MOST_PIXELS {
            return None;
        }
        let mut gif = Self { size: (size.0.into(), size.1.into()), frames: Vec::new() };
        let mut about = About::default();
        while let Some(kind) = reader.byte() {
            match kind {
                0x21 => {
                    let label = reader.byte();
                    let pieces = reader.pieces();
                    if let (Some(0xF9), Some(piece)) = (label, pieces.first()) {
                        about = About::read(piece).unwrap_or_default();
                    }
                }
                0x2C => match Frame::read(&mut reader, general, std::mem::take(&mut about)) {
                    Some(frame) => gif.frames.push(frame),
                    None => break,
                },
                _ => break,
            }
        }
        (!gif.frames.is_empty()).then_some(gif)
    }
}

/// What stands before a frame.
struct About {
    clear: Option<u8>,
    after: After,
    stays: Duration,
}

impl Default for About {
    fn default() -> Self {
        Self { clear: None, after: After::Stays, stays: USUAL }
    }
}

impl About {
    fn read(piece: &[u8]) -> Option<Self> {
        let [flags, low, high, clear, ..] = *piece else { return None };
        let after = match flags >> 2 & 7 {
            2 => After::Goes,
            3 => After::Before,
            _ => After::Stays,
        };
        let stays = match u16::from_le_bytes([low, high]) {
            ..SHORTEST => USUAL,
            hundredths => Duration::from_millis(u64::from(hundredths.min(LONGEST)) * 10),
        };
        Some(Self { clear: (flags & 1 == 1).then_some(clear), after, stays })
    }
}

impl<'a> Frame<'a> {
    fn read(reader: &mut Reader<'a>, general: &'a [u8], about: About) -> Option<Self> {
        let mut number = || reader.number().map(usize::from);
        let (left, top, width, height) = (number()?, number()?, number()?, number()?);
        let flags = reader.byte()?;
        let own = reader.colours(flags)?;
        let bits = reader.byte().filter(|bits| (1..=8).contains(bits))?;
        Some(Self {
            left,
            top,
            width,
            height,
            colours: if own.is_empty() { general } else { own },
            clear: about.clear,
            interlaced: flags & 0x40 != 0,
            after: about.after,
            stays: about.stays,
            bits,
            data: reader.pieces(),
        })
    }

    /// The rows in the order in which they are in the file.
    fn rows(&self) -> Vec<usize> {
        if !self.interlaced {
            return (0..self.height).collect();
        }
        let passes = [(0, 8), (4, 8), (2, 4), (1, 2)];
        passes.iter().flat_map(|(first, step)| (*first..self.height).step_by(*step)).collect()
    }

    /// The colours of all its pixels, or as many as there are.
    fn points(&self) -> Vec<u8> {
        let all = (self.width * self.height).min(MOST_PIXELS);
        let mut points = Vec::with_capacity(all);
        let (clear, end) = (1_usize << self.bits, (1_usize << self.bits) + 1);
        // Each code is an earlier one and one more colour.
        let mut known: Vec<(u16, u8)> = Vec::with_capacity(MOST_CODES);
        let start = |known: &mut Vec<(u16, u8)>| {
            known.clear();
            known.extend((0..=end).map(|code| (0, code as u8)));
        };
        start(&mut known);
        let (mut waiting, mut count) = (0_u32, 0_u32);
        let mut width = u32::from(self.bits) + 1;
        let mut last: Option<usize> = None;
        let mut first = 0_u8;
        let mut word = Vec::new();
        for byte in self.data.iter().flat_map(|piece| piece.iter()) {
            waiting |= u32::from(*byte) << count;
            count += 8;
            while count >= width {
                let code = (waiting & ((1 << width) - 1)) as usize;
                waiting >>= width;
                count -= width;
                if code == clear {
                    start(&mut known);
                    (width, last) = (u32::from(self.bits) + 1, None);
                    continue;
                }
                if code == end || points.len() >= all {
                    return points;
                }
                // A code that is only just being made is the last one and its own first colour.
                let mut at = match last {
                    _ if code < known.len() => code,
                    Some(last) if code == known.len() => {
                        word.push(first);
                        last
                    }
                    _ => return points,
                };
                while at > end {
                    let (before, colour) = known[at];
                    word.push(colour);
                    at = before.into();
                }
                first = at as u8;
                word.push(first);
                points.extend(word.drain(..).rev());
                if let Some(last) = last.filter(|_| known.len() < MOST_CODES) {
                    known.push((last as u16, first));
                }
                if known.len() == 1 << width && width < 12 {
                    width += 1;
                }
                last = Some(code);
            }
        }
        points
    }
}

/// The picture as it is now, with premultiplied pixels.
pub struct Canvas {
    pub points: Vec<u8>,
    size: (usize, usize),
    /// What has to be done before the next frame: the place, and what was there.
    undo: Option<([usize; 4], Option<Vec<u8>>)>,
}

impl Canvas {
    pub fn new(gif: &Gif<'_>) -> Self {
        let size = (gif.size.0 as usize, gif.size.1 as usize);
        Self { points: vec![0; size.0 * size.1 * 4], size, undo: None }
    }

    /// Call it with the frames in their order. The first one begins anew.
    pub fn draw(&mut self, frame: &Frame<'_>, is_first: bool) {
        if is_first {
            self.points.fill(0);
            self.undo = None;
        }
        if let Some((place, before)) = self.undo.take() {
            match before {
                Some(before) => self.points = before,
                None => self.clear(place),
            }
        }
        let place = [frame.left, frame.top, frame.width, frame.height];
        self.undo = match frame.after {
            After::Stays => None,
            After::Goes => Some((place, None)),
            After::Before => Some((place, Some(self.points.clone()))),
        };
        let points = frame.points();
        let seen = frame.width.min(self.size.0.saturating_sub(frame.left));
        for (y, row) in frame.rows().into_iter().zip(points.chunks(frame.width.max(1))) {
            let y = frame.top + y;
            if y >= self.size.1 || seen == 0 {
                continue;
            }
            let start = (y * self.size.0 + frame.left) * 4;
            let pixels = self.points[start..start + seen * 4].as_chunks_mut::<4>().0;
            for (pixel, colour) in pixels.iter_mut().zip(row) {
                let at = usize::from(*colour) * 3;
                if Some(*colour) != frame.clear
                    && let Some([red, green, blue]) = frame.colours.get(at..at + 3)
                {
                    *pixel = [*red, *green, *blue, 255];
                }
            }
        }
    }

    fn clear(&mut self, [left, top, width, height]: [usize; 4]) {
        let (right, bottom) = ((left + width).min(self.size.0), (top + height).min(self.size.1));
        for y in top..bottom {
            if left < right {
                self.points[(y * self.size.0 + left) * 4..(y * self.size.0 + right) * 4].fill(0);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const NOTHING: [u8; 4] = [0; 4];

    /// Writes codes of a growing width, as the format wants it, without using any word twice.
    fn packed(points: &[u8]) -> Vec<u8> {
        let (mut bytes, mut waiting, mut count) = (Vec::new(), 0_u32, 0);
        let mut write = |code: u32| {
            waiting |= code << count;
            count += 3;
            while count >= 8 {
                bytes.push(waiting as u8);
                waiting >>= 8;
                count -= 8;
            }
        };
        // Beginning anew after every second colour keeps the codes at three bits.
        for pair in points.chunks(2) {
            write(4);
            pair.iter().for_each(|point| write((*point).into()));
        }
        write(5);
        write(0);
        write(0);
        let mut data = vec![2, bytes.len() as u8];
        data.extend(bytes);
        data.push(0);
        data
    }

    fn header(width: u8, height: u8) -> Vec<u8> {
        // Four colours: red, blue, green, black.
        let mut file = b"GIF89a".to_vec();
        file.extend([width, 0, height, 0, 0x81, 0, 0]);
        file.extend([255, 0, 0, 0, 0, 255, 0, 255, 0, 0, 0, 0]);
        file
    }

    fn frame(flags: u8, hundredths: u8, place: [u8; 4], points: &[u8]) -> Vec<u8> {
        let mut frame = vec![0x21, 0xF9, 4, flags, hundredths, 0, 3, 0, 0x2C];
        place.iter().for_each(|number| frame.extend([*number, 0]));
        frame.push(0);
        frame.extend(packed(points));
        frame
    }

    fn at(canvas: &Canvas, place: usize) -> [u8; 4] {
        canvas.points.as_chunks::<4>().0[place]
    }

    #[test]
    fn frames_follow_each_other() {
        let mut file = header(2, 2);
        // Blue in the corner goes away again, and the black one is not drawn.
        file.extend(frame(0, 20, [0, 0, 2, 2], &[0, 0, 0, 1]));
        file.extend(frame(3 << 2 | 1, 0, [0, 0, 2, 1], &[1, 3]));
        file.extend(frame(2 << 2, 5, [1, 1, 1, 1], &[0]));
        file.push(0x3B);
        let gif = Gif::read(&file).unwrap();
        assert_eq!((gif.size, gif.frames.len()), ((2, 2), 3));
        let stays: Vec<_> = gif.frames.iter().map(|frame| frame.stays.as_millis()).collect();
        assert_eq!(stays, [200, 100, 50]);

        let mut canvas = Canvas::new(&gif);
        canvas.draw(&gif.frames[0], true);
        assert_eq!([0, 1, 2, 3].map(|place| at(&canvas, place)), [RED, RED, RED, BLUE]);
        canvas.draw(&gif.frames[1], false);
        assert_eq!([0, 1, 2, 3].map(|place| at(&canvas, place)), [BLUE, RED, RED, BLUE]);
        canvas.draw(&gif.frames[2], false);
        assert_eq!([0, 1, 2, 3].map(|place| at(&canvas, place)), [RED; 4]);
        canvas.draw(&gif.frames[1], false);
        assert_eq!(at(&canvas, 3), NOTHING, "the last one has left nothing behind");
        canvas.draw(&gif.frames[0], true);
        assert_eq!(at(&canvas, 3), BLUE);
    }

    #[test]
    fn long_codes_are_read() {
        // Ten times the same colour: every code is the last one and its own first colour.
        let codes = [4_u32, 0, 6, 7, 8, 5];
        let widths = [3, 3, 3, 3, 4, 4];
        let (mut all, mut count) = (0_u32, 0);
        for (code, width) in codes.iter().zip(widths) {
            all |= code << count;
            count += width;
        }
        let bytes = all.to_le_bytes();
        let mut file = header(5, 2);
        file.extend([0x2C, 0, 0, 0, 0, 5, 0, 2, 0, 0, 2, 4]);
        file.extend(bytes);
        file.push(0);
        let gif = Gif::read(&file).unwrap();
        assert_eq!(gif.frames[0].points(), [0; 10]);
    }

    #[test]
    fn rows_can_come_in_another_order() {
        let mut file = header(1, 9);
        file.extend(frame(0, 0, [0, 0, 1, 9], &[0; 9]));
        // The flag is the last byte before the data.
        let flag = header(1, 9).len() + 17;
        file[flag] = 0x40;
        let gif = Gif::read(&file).unwrap();
        assert_eq!(gif.frames[0].rows(), [0, 8, 4, 2, 6, 1, 3, 5, 7]);
    }

    #[test]
    fn broken_files_do_no_harm() {
        let mut file = header(2, 2);
        // It reaches over the edge.
        file.extend(frame(2 << 2, 0, [1, 1, 200, 200], &[0; 8]));
        for length in 0..file.len() {
            if let Some(gif) = Gif::read(&file[..length]) {
                let mut canvas = Canvas::new(&gif);
                gif.frames.iter().for_each(|frame| canvas.draw(frame, false));
                gif.frames.iter().for_each(|frame| canvas.draw(frame, false));
            }
        }
        assert!(Gif::read(b"PNG").is_none());
        assert!(Gif::read(&header(0, 2)).is_none());
    }
}
