//! The simple stages: noise, gain, clipping, start offset and mixing.

use std::f64::consts::TAU;
use std::ops::RangeInclusive;

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::RngCore;

use crate::Stage;

/// A sample is quiet when it is this far below the peak of the input or further: 60 dB.
const QUIET_BELOW_PEAK: f32 = 0.001;
/// This many quiet samples in a row are silence: 1 ms at 48 000 samples per second.
const SILENCE_RUN: usize = 48;

/// Adds white Gaussian noise (hiss) at a chosen signal-to-noise ratio.
///
/// The signal's power is the mean square of the input **without its silences**. A silence is a run of
/// at least 48 samples (1 ms) that are all 60 dB or more below the input's peak. So the pauses of a
/// message, and the silence an [`Offset`] adds, do not lower the measured power: `snr_db` is the
/// ratio while a sound is playing. The noise itself is added to every sample, silences included.
///
/// An input that is empty or all zeros has no power to compare with and comes out unchanged. To get
/// noise alone, [`Mix`] it in.
///
/// Everything that is not silent counts as signal, noise from an earlier stage included. So does the
/// ringing of a [`RoomEcho`](crate::RoomEcho) before this stage: the SNR while the sound itself plays
/// is then higher than `snr_db`.
/// `snr_db` must be a number; infinity adds no noise.
#[derive(Clone, Debug)]
pub struct Awgn {
    /// Signal power over noise power, in dB.
    pub snr_db: f64,
}

impl Stage for Awgn {
    fn process(&mut self, input: &[f32], rng: &mut ChaCha8Rng) -> Vec<f32> {
        let Some(power) = active_power(input) else {
            return input.to_vec();
        };
        // The noise's standard deviation: the square root of its power.
        let sigma = (power / libm::pow(10.0, self.snr_db / 10.0)).sqrt();
        let mut output = Vec::with_capacity(input.len());
        for pair in input.chunks(2) {
            let noise = gaussian_pair(rng);
            output.extend(
                pair.iter()
                    .zip(noise)
                    .map(|(&x, z)| (f64::from(x) + sigma * z) as f32),
            );
        }
        output
    }
}

/// The mean square of the samples outside silences, or `None` if there is no sound at all.
pub(crate) fn active_power(samples: &[f32]) -> Option<f64> {
    let peak = samples.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
    let limit = peak * QUIET_BELOW_PEAK;
    let is_quiet = |x: &f32| x.abs() <= limit;

    let mut sum = 0.0;
    let mut count = 0_u64;
    for run in samples.chunk_by(|a, b| is_quiet(a) == is_quiet(b)) {
        if run.len() >= SILENCE_RUN && run.first().is_some_and(is_quiet) {
            continue;
        }
        for &x in run {
            sum += f64::from(x) * f64::from(x);
            count += 1;
        }
    }
    (sum > 0.0).then_some(sum / count as f64)
}

/// Two independent values from the normal distribution with mean 0 and standard deviation 1
/// (the Box-Muller transform).
pub(crate) fn gaussian_pair(rng: &mut ChaCha8Rng) -> [f64; 2] {
    // The top 53 bits of a draw fill an f64 exactly: a uniform value in [0, 1).
    let mut uniform = || (rng.next_u64() >> 11) as f64 / (1_u64 << 53) as f64;
    // 1 - u is in (0, 1], so the logarithm is finite.
    let radius = (-2.0 * libm::log(1.0 - uniform())).sqrt();
    let angle = TAU * uniform();
    [radius * libm::cos(angle), radius * libm::sin(angle)]
}

/// Makes the signal louder or quieter by `db` decibels. +20 dB is 10 times the amplitude and
/// 100 times the power.
#[derive(Clone, Debug)]
pub struct Gain {
    /// The change in dB. Negative is quieter.
    pub db: f64,
}

impl Stage for Gain {
    fn process(&mut self, input: &[f32], _rng: &mut ChaCha8Rng) -> Vec<f32> {
        // Amplitude, not power: 20 dB per factor of 10.
        let factor = libm::pow(10.0, self.db / 20.0);
        input
            .iter()
            .map(|&x| (f64::from(x) * factor) as f32)
            .collect()
    }
}

/// Flattens every peak above `level`, as an overloaded microphone or amplifier does. A sample that is
/// not a number stays so, to keep a broken signal visible.
#[derive(Clone, Debug)]
pub struct Clip {
    /// The largest absolute value that passes. Below zero or not a number counts as zero.
    pub level: f32,
}

impl Stage for Clip {
    fn process(&mut self, input: &[f32], _rng: &mut ChaCha8Rng) -> Vec<f32> {
        // Comparisons, not `clamp`, which panics on a negative or NaN bound, and not `max` and `min`,
        // which hide a NaN sample and may give either sign of zero, depending on the processor.
        let level = if self.level > 0.0 { self.level } else { 0.0 };
        input
            .iter()
            .map(|&x| {
                if x > level {
                    level
                } else if x < -level {
                    -level
                } else {
                    x
                }
            })
            .collect()
    }
}

/// Adds silence before and after the signal, so a receiver cannot assume where a message starts.
///
/// Each run draws both lengths, in samples, from their ranges, every value equally likely. A range of
/// one value, such as `480..=480`, gives a known start. A range whose end is below its start counts
/// as its start.
#[derive(Clone, Debug)]
pub struct Offset {
    /// How many zero samples come before the signal.
    pub leading_silence: RangeInclusive<u32>,
    /// How many zero samples come after it.
    pub trailing_silence: RangeInclusive<u32>,
}

impl Stage for Offset {
    fn process(&mut self, input: &[f32], rng: &mut ChaCha8Rng) -> Vec<f32> {
        let leading = draw(&self.leading_silence, rng) as usize;
        let trailing = draw(&self.trailing_silence, rng) as usize;
        let mut output = vec![0.0; leading];
        output.extend_from_slice(input);
        output.resize(output.len() + trailing, 0.0);
        output
    }
}

/// A value from `range`. The multiply-and-shift maps a 64-bit draw onto the range; its bias is below
/// one part in 2^32.
pub(crate) fn draw(range: &RangeInclusive<u32>, rng: &mut ChaCha8Rng) -> u32 {
    let (start, end) = (*range.start(), *range.end());
    let choices = u64::from(end.saturating_sub(start)) + 1;
    let step = (u128::from(rng.next_u64()) * u128::from(choices)) >> 64;
    // `step` is below `choices`, so the sum is at most `end` (or `start` for an empty range).
    start + step as u32
}

/// Adds another signal on top, such as speech or a second sender.
///
/// The two start together and are added sample by sample. The output is as long as the input: a
/// longer `signal` is cut, and a shorter one leaves the rest of the input as it was. Set its level
/// before, or with a [`Gain`] in a channel of its own.
#[derive(Clone, Debug)]
pub struct Mix {
    /// The signal to add.
    pub signal: Vec<f32>,
}

impl Stage for Mix {
    fn process(&mut self, input: &[f32], _rng: &mut ChaCha8Rng) -> Vec<f32> {
        let mut output = input.to_vec();
        for (out, &other) in output.iter_mut().zip(&self.signal) {
            *out += other;
        }
        output
    }
}
