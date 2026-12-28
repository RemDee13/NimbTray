//! What happens to the sound of a program on its way: another level, and never above the end of
//! the scale. Runs on the thread of the audio system, so it neither waits nor allocates.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// How much of the way back the limiter goes in one buffer. A peak is gone at once, and the level
/// returns slowly enough that nobody hears it breathe.
const RELEASE: f32 = 0.05;

/// A number that two threads share.
#[derive(Debug, Default)]
pub(super) struct Number(AtomicU32);

impl Number {
    pub(super) fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }

    pub(super) fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }

    pub(super) fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Relaxed);
    }
}

/// Samples of several channels, one after the other.
pub(super) struct Block<S> {
    pub samples: S,
    pub channels: usize,
}

#[derive(Debug)]
pub(super) struct Blend {
    /// The level that the user wants.
    pub wanted: Number,
    /// Where the last buffer ended.
    level: Number,
    /// What the limiter takes away.
    hold: Number,
    /// Frames in a row without a sound, and buffers so far.
    silent: AtomicU32,
    buffers: AtomicU32,
}

impl Blend {
    pub(super) fn new(wanted: f32) -> Self {
        Self {
            wanted: Number::new(wanted),
            // From nothing, because a sound that begins at once clicks.
            level: Number::new(0.0),
            hold: Number::new(1.0),
            silent: AtomicU32::default(),
            buffers: AtomicU32::default(),
        }
    }

    pub(super) fn silent(&self) -> u32 {
        self.silent.load(Relaxed)
    }

    pub(super) fn buffers(&self) -> u32 {
        self.buffers.load(Relaxed)
    }

    /// Fills all of `output`, which holds nothing useful before.
    pub(super) fn run(&self, input: &Block<&[f32]>, output: &mut Block<&mut [f32]>) {
        self.buffers.fetch_add(1, Relaxed);
        output.samples.fill(0.0);
        let (from, to) = (input.channels, output.channels);
        if from == 0 || to == 0 {
            return;
        }
        let frames = (input.samples.len() / from).min(output.samples.len() / to);
        if frames == 0 {
            return;
        }
        let (start, end) = (self.level.get(), self.wanted.get());
        let step = (end - start) / frames as f32;
        let (mut level, mut peak, mut heard) = (start, 0.0_f32, false);
        let pairs = input.samples.chunks_exact(from).zip(output.samples.chunks_exact_mut(to));
        for (source, target) in pairs {
            level += step;
            heard |= source.iter().any(|sample| *sample != 0.0);
            for (channel, sample) in target.iter_mut().enumerate() {
                // One channel is for both ears. Everything else goes where it was.
                let channel = if from == 1 && channel < 2 { 0 } else { channel };
                let value = source.get(channel).copied().unwrap_or_default() * level;
                peak = peak.max(value.abs());
                *sample = value;
            }
        }
        self.level.set(end);
        self.limit(peak, output.samples);
        if heard {
            self.silent.store(0, Relaxed);
        } else {
            self.silent.fetch_add(u32::try_from(frames).unwrap_or(u32::MAX), Relaxed);
        }
    }

    fn limit(&self, peak: f32, samples: &mut [f32]) {
        let (before, wanted) = (self.hold.get(), if peak > 1.0 { peak.recip() } else { 1.0 });
        let hold = if wanted < before { wanted } else { before + (wanted - before) * RELEASE };
        self.hold.set(hold);
        if hold < 0.9999 {
            samples.iter_mut().for_each(|sample| *sample *= hold);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAMES: usize = 512;

    fn run(blend: &Blend, input: &[f32], from: usize, to: usize) -> Vec<f32> {
        let mut output = vec![9.0; input.len() / from * to];
        let input = Block { samples: input, channels: from };
        blend.run(&input, &mut Block { samples: &mut output, channels: to });
        output
    }

    fn square(level: f32) -> Vec<f32> {
        (0..FRAMES * 2).map(|sample| if sample % 4 < 2 { level } else { -level }).collect()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |peak: f32, sample| peak.max(sample.abs()))
    }

    #[test]
    fn the_level_moves_over_one_buffer() {
        let blend = Blend::new(1.0);
        let first = run(&blend, &square(0.5), 2, 2);
        assert!(first[0] < 0.01, "it begins with nothing");
        assert_eq!(run(&blend, &square(0.5), 2, 2), square(0.5), "and changes nothing at 100");
        blend.wanted.set(0.0);
        let last = run(&blend, &square(0.5), 2, 2);
        assert!(last[0] > 0.49 && last[FRAMES * 2 - 1].abs() < 0.001);
        assert_eq!(peak(&run(&blend, &square(0.5), 2, 2)), 0.0);
    }

    #[test]
    fn twice_as_loud_stays_on_the_scale() {
        let blend = Blend::new(2.0);
        run(&blend, &square(0.25), 2, 2);
        assert_eq!(peak(&run(&blend, &square(0.25), 2, 2)), 0.5);
        for _ in 0..3 {
            let loud = peak(&run(&blend, &square(0.9), 2, 2));
            assert!((0.99..=1.0001).contains(&loud), "{loud}");
        }
        // It lets go again, but not at once.
        let after = peak(&run(&blend, &square(0.25), 2, 2));
        assert!((0.25..0.35).contains(&after), "{after}");
        (0..200).for_each(|_| drop(run(&blend, &square(0.25), 2, 2)));
        assert_eq!(peak(&run(&blend, &square(0.25), 2, 2)), 0.5);
    }

    #[test]
    fn channels_stay_in_their_places() {
        let blend = Blend::new(1.0);
        run(&blend, &[0.0; 8], 1, 2);
        assert_eq!(run(&blend, &[0.1, 0.2], 1, 4), [0.1, 0.1, 0.0, 0.0, 0.2, 0.2, 0.0, 0.0]);
        assert_eq!(run(&blend, &[0.1, 0.2, 0.3, 0.4], 2, 1), [0.1, 0.3]);
        assert_eq!(run(&blend, &[0.1, 0.2, 0.3, 0.4], 4, 4), [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(run(&blend, &[0.1, 0.2], 2, 4), [0.1, 0.2, 0.0, 0.0]);
    }

    #[test]
    fn nothing_is_left_from_before() {
        let blend = Blend::new(1.0);
        let mut output = [9.0; 6];
        blend.run(
            &Block { samples: &[0.5, 0.5], channels: 2 },
            &mut Block { samples: &mut output, channels: 2 },
        );
        assert_eq!(output[2..], [0.0; 4], "the input was shorter");
        blend.run(
            &Block { samples: &[], channels: 0 },
            &mut Block { samples: &mut output, channels: 2 },
        );
        assert_eq!(output, [0.0; 6]);
    }

    #[test]
    fn silence_is_counted_until_a_sound_comes() {
        let blend = Blend::new(1.0);
        run(&blend, &[0.0; 8], 2, 2);
        run(&blend, &[0.0; 8], 2, 2);
        assert_eq!((blend.silent(), blend.buffers()), (8, 2));
        run(&blend, &[0.0, 0.0, 0.0, 0.00001], 2, 2);
        assert_eq!((blend.silent(), blend.buffers()), (0, 3));
    }
}
