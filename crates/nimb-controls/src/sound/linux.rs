//! A bell of our own, because no sound is there on every desktop. It is made when it is needed and
//! takes the level that the user has chosen for the sounds of the system.

use std::{f32::consts::TAU, thread};

use crate::{Error, Result, audio::server::Server};

const RATE: u32 = 44_100;
const SECONDS: f32 = 1.1;
/// Two strokes: when each one comes, and how high it is.
const STROKES: [(f32, f32); 2] = [(0.0, 880.0), (0.16, 1_318.5)];
/// What sounds along with a stroke: how much higher, how strong, and how fast it fades.
const PARTS: [(f32, f32, f32); 3] = [(1.0, 1.0, 5.0), (2.0, 0.35, 8.0), (3.01, 0.12, 14.0)];
/// Both strokes together stay below the most that fits.
const STRENGTH: f32 = 0.3;
/// A stroke that begins at once would click.
const RISE: f32 = 0.004;

pub(super) fn play() -> Result<()> {
    let ring = || {
        if let Err(error) = Server::get().play(RATE, "Bell", bell()) {
            nimb_core::log_error!("cannot play the bell: {error}");
        }
    };
    thread::Builder::new().name("bell".into()).spawn(ring).map(drop).map_err(|error| Error::Os {
        call: "thread::spawn",
        code: error.raw_os_error().unwrap_or_default(),
    })
}

fn bell() -> Vec<u8> {
    let count = (RATE as f32 * SECONDS) as u32;
    let sound = (0..count).map(|number| {
        let at = number as f32 / RATE as f32;
        let strokes = STROKES.iter().filter(|(begins, _)| at >= *begins);
        let level: f32 = strokes.map(|(begins, height)| stroke(at - begins, *height)).sum();
        // The end comes before the sound has faded all the way.
        let fade = ((SECONDS - at) / 0.1).min(1.0);
        (level * fade * STRENGTH * f32::from(i16::MAX)) as i16
    });
    sound.flat_map(i16::to_le_bytes).collect()
}

fn stroke(at: f32, height: f32) -> f32 {
    let part = |(higher, strong, fades): &(f32, f32, f32)| {
        (TAU * height * higher * at).sin() * strong * (-fades * at).exp()
    };
    PARTS.iter().map(part).sum::<f32>() * (at / RISE).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bell_begins_and_ends_in_silence() {
        let sound: Vec<i16> =
            bell().chunks(2).map(|two| i16::from_le_bytes([two[0], two[1]])).collect();
        let most = |part: &[i16]| part.iter().map(|one| one.unsigned_abs()).max().unwrap();
        let end = sound.len() - 50;
        assert!(most(&sound[..4]) < 2_000 && most(&sound[end..]) < 100);
        assert!((8_000..30_000).contains(&most(&sound)), "{}", most(&sound));
    }
}
