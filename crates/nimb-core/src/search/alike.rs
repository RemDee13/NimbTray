//! What a picture shows and what a phrase says, as numbers. A model makes them, see the crate
//! `nimb-describe`. Those of what is alike point the same way.

use super::words::stems;

/// One of these many pixels in a row and in a column is what the model sees of a picture.
pub const SIDE: usize = 256;
/// From here on a picture shows what was typed. In a trial with 50 pictures and 41 phrases, 19 to
/// 25 of 38 right pictures came that far, and one wrong one. The next one is where 34 of them came,
/// with 7 wrong ones.
const SURE: f32 = 0.1;
/// Below that it is chance.
const LEAST: f32 = 0.08;
/// Some phrases, such as "report", are a little like every picture. So much of that is taken away,
/// but not more than the second number, because all pictures of somebody can show the sea.
const COMMON: f32 = 0.5;
const MOST_COMMON: f32 = 0.025;
/// Among fewer of them nothing is usual.
const FEW: usize = 12;
/// Beside a very good one, the others that are so much worse are only similar.
const BEHIND: f32 = 0.045;
/// Two pictures of a video that are nearly the same.
const SAME: f32 = 0.97;
/// A shorter word says too little.
const LETTERS: usize = 3;

/// A picture for the model: [`SIDE`] times [`SIDE`] pixels of four bytes, the last one unused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels(pub Vec<u8>);

impl Pixels {
    /// How light the picture is in `side` times `side` parts of it.
    pub fn light(&self, side: usize) -> Vec<u8> {
        let part = SIDE / side;
        let mut sums = vec![0_u32; side * side];
        for (index, point) in self.0.as_chunks::<4>().0.iter().enumerate().take(SIDE * SIDE) {
            let (x, y) = (index % SIDE / part, index / SIDE / part);
            let light = point[..3].iter().map(|colour| u32::from(*colour)).sum::<u32>();
            sums[y * side + x] += light;
        }
        let count = (part * part * 3) as u32;
        sums.into_iter().map(|sum| (sum / count) as u8).collect()
    }
}

/// A direction. A byte for each number is exact enough, and four times smaller.
#[derive(Debug, Clone, PartialEq)]
pub struct Numbers {
    /// What one step of a byte means.
    pub scale: f32,
    pub steps: Vec<i8>,
}

impl Numbers {
    /// `None` if they point nowhere.
    pub fn new(exact: &[f32]) -> Option<Self> {
        let length = exact.iter().map(|number| number * number).sum::<f32>().sqrt();
        let most = exact.iter().fold(0.0_f32, |most, number| most.max(number.abs()));
        if !length.is_finite() || length <= 0.0 {
            return None;
        }
        let step = most / f32::from(i8::MAX);
        let steps = exact.iter().map(|number| (number / step).round() as i8).collect();
        Some(Self { scale: step / length, steps })
    }

    /// From -1 to 1. Other models give other numbers of them, and those have nothing in common.
    pub fn alike(&self, other: &Self) -> f32 {
        self.alike_steps(other.scale, other.steps.iter().copied(), other.steps.len())
    }

    /// The same for one that is still in the base.
    pub fn alike_bytes(&self, scale: f32, bytes: &[u8]) -> f32 {
        self.alike_steps(scale, bytes.iter().map(|byte| byte.cast_signed()), bytes.len())
    }

    fn alike_steps(&self, scale: f32, steps: impl Iterator<Item = i8>, count: usize) -> f32 {
        if count != self.steps.len() {
            return 0.0;
        }
        let both = self.steps.iter().zip(steps);
        let sum: i32 = both.map(|(one, other)| i32::from(*one) * i32::from(other)).sum();
        sum as f32 * self.scale * scale
    }

    pub fn is_same(&self, other: &Self) -> bool {
        self.alike(other) >= SAME
    }
}

/// How well something fits a phrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Likeness {
    /// How sure it is, of a hundred.
    Shows(u8),
    /// Only similar, and shown apart.
    Similar(u8),
}

/// Knows how much everything is like a phrase, and says what that means for one of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Judge {
    common: f32,
    best: f32,
}

impl Judge {
    /// `all` are the numbers of [`Numbers::alike`], in any order.
    pub fn new(all: &mut [f32]) -> Self {
        let middle = all.len() / 2;
        let common = if all.len() < FEW {
            0.0
        } else {
            let (_, usual, _) = all.select_nth_unstable_by(middle, f32::total_cmp);
            (*usual * COMMON).clamp(0.0, MOST_COMMON)
        };
        let best = all.iter().copied().fold(0.0, f32::max) - common;
        Self { common, best }
    }

    /// Whether it is worth a second look, before the others are known.
    pub fn is_near(alike: f32) -> bool {
        alike >= LEAST
    }

    /// `None` if it is only chance.
    pub fn of(&self, alike: f32) -> Option<Likeness> {
        let alike = alike - self.common;
        if alike < LEAST {
            return None;
        }
        // Even the best ones are far away from 1. What the system has a word for is sure from 25
        // to 100, so both can stand in one order.
        let sure = (50.0 + (alike - SURE) * 900.0).clamp(1.0, 99.0) as u8;
        let shows = alike >= SURE && alike >= self.best - BEHIND;
        Some(if shows { Likeness::Shows(sure) } else { Likeness::Similar(sure) })
    }
}

/// Whether a picture can be looked for with this. A number or two letters say nothing.
pub fn is_phrase(text: &str) -> bool {
    text.split_whitespace()
        .any(|word| word.chars().filter(|letter| letter.is_alphabetic()).count() >= LETTERS)
}

/// The same for all forms of its words, to know a phrase again that was wrong for a picture.
pub fn key(text: &str) -> String {
    stems(text).join(" ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_byte_is_exact_enough() {
        let one: Vec<f32> = (0..768).map(|index| (index as f32 * 0.37).sin()).collect();
        let other: Vec<f32> = (0..768).map(|index| (index as f32 * 0.38).sin() + 0.2).collect();
        let dot = |one: &[f32], other: &[f32]| -> f32 {
            one.iter().zip(other).map(|(one, other)| one * other).sum()
        };
        let exact = dot(&one, &other) / (dot(&one, &one) * dot(&other, &other)).sqrt();
        let (one, other) = (Numbers::new(&one).unwrap(), Numbers::new(&other).unwrap());
        assert!((one.alike(&other) - exact).abs() < 0.002, "{} {exact}", one.alike(&other));
        assert!((one.alike(&one) - 1.0).abs() < 0.002);
        let bytes: Vec<u8> = other.steps.iter().map(|step| step.cast_unsigned()).collect();
        assert_eq!(one.alike_bytes(other.scale, &bytes), one.alike(&other));
        assert!(one.is_same(&one) && !one.is_same(&other));
    }

    #[test]
    fn a_small_picture_has_the_same_light() {
        let half = SIDE * SIDE / 2;
        let points = [[30_u8, 60, 90, 7].repeat(half), [255; 4].repeat(half)].concat();
        let light = Pixels(points).light(16);
        assert_eq!((light.len(), light[0], light[127], light[128]), (256, 60, 60, 255));
    }

    #[test]
    fn nothing_points_nowhere() {
        assert_eq!(Numbers::new(&[0.0, 0.0]), None);
        assert_eq!(Numbers::new(&[f32::NAN, 1.0]), None);
        let (two, three) = (Numbers::new(&[1.0, 0.0]), Numbers::new(&[1.0, 0.0, 0.0]));
        assert_eq!(two.unwrap().alike(&three.unwrap()), 0.0, "of another model");
    }

    #[test]
    fn what_is_far_behind_the_best_is_only_similar() {
        let judge = Judge::new(&mut [0.01, 0.17, 0.12]);
        assert!(matches!(judge.of(0.17), Some(Likeness::Shows(90..))));
        assert!(matches!(judge.of(0.13), Some(Likeness::Shows(50..=80))));
        assert!(matches!(judge.of(0.12), Some(Likeness::Similar(_))));
        assert_eq!(judge.of(0.05), None);
        assert!(matches!(Judge::new(&mut [0.12]).of(0.12), Some(Likeness::Shows(_))));
        assert!(matches!(Judge::new(&mut [0.09]).of(0.09), Some(Likeness::Similar(_))));
        assert_eq!(Judge::new(&mut []).of(0.0), None);
    }

    #[test]
    fn a_word_for_everything_says_little() {
        // As "report" was in the trial, and "a road at the ocean".
        let mut report = [vec![0.049; 40], vec![0.099]].concat();
        assert_eq!(Judge::new(&mut report).of(0.099), None);
        let mut road = [vec![0.005; 40], vec![0.087]].concat();
        assert!(matches!(Judge::new(&mut road).of(0.087), Some(Likeness::Similar(_))));
        // Everybody shows the sea.
        assert!(matches!(Judge::new(&mut [0.13; 40]).of(0.13), Some(Likeness::Shows(_))));
    }

    #[test]
    fn a_phrase_has_a_word() {
        assert!(is_phrase("человек в красной куртке") && is_phrase("cat"));
        assert!(!is_phrase("12.05") && !is_phrase("a b") && !is_phrase("на 5"));
        assert_eq!(key("красные куртки"), key("красная куртка"));
    }
}
