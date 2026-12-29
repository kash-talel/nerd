//! Automatic gain control: the operating system turns the microphone up and down.

use rand_chacha::ChaCha8Rng;

use crate::{SAMPLE_RATE, Stage};

/// The most the gain is turned up. Without a limit, silence would ask for an infinite gain.
const MAX_GAIN_DB: f64 = 30.0;
/// The level is the mean square over about this long.
const LEVEL_MS: f64 = 5.0;

/// Moves the gain so that what is heard is about as loud as `target_db`.
///
/// The level of the input is its mean square over about 5 ms. The gain that would bring this level to
/// the target is the wanted gain, at most +30 dB. The real gain follows it slowly: after `attack_ms`
/// it has covered 63% of the way down (the input got louder), after `release_ms` 63% of the way up
/// (the input got quieter). It starts at 0 dB.
///
/// This is what makes a modem's life hard, and it is called **pumping**: in a pause the gain creeps
/// up and lifts the noise, and the first tone after the pause arrives too loud. The output can exceed
/// 1: put a [`Clip`](crate::Clip) after it if that matters.
///
/// The output is as long as the input. From a sample that is infinite or not a number on, every output
/// sample is infinite or NaN. A time of 0 means at once. If a time is negative or not a number, or
/// `target_db` is not finite, every output sample is NaN.
#[derive(Clone, Debug)]
pub struct Agc {
    /// How fast the gain goes down, in milliseconds.
    pub attack_ms: f64,
    /// How fast the gain goes up, in milliseconds.
    pub release_ms: f64,
    /// The wanted RMS level, in dB relative to an amplitude of 1 (dBFS).
    pub target_db: f64,
}

/// The share of the way to its goal that a value with the time constant `ms` covers in one sample.
fn per_sample(ms: f64) -> f64 {
    // A time of 0 divides to infinity, whose exponential is 0.
    1.0 - libm::exp(-1_000.0 / (ms.abs() * SAMPLE_RATE))
}

impl Stage for Agc {
    fn process(&mut self, input: &[f32], _rng: &mut ChaCha8Rng) -> Vec<f32> {
        // NaN fails both comparisons.
        if !(self.attack_ms >= 0.0 && self.release_ms >= 0.0 && self.target_db.is_finite()) {
            return vec![f32::NAN; input.len()];
        }
        let attack = per_sample(self.attack_ms);
        let release = per_sample(self.release_ms);
        let level = per_sample(LEVEL_MS);
        let mut power = 0.0;
        let mut gain_db = 0.0;
        input
            .iter()
            .map(|&x| {
                let x = f64::from(x);
                power += level * (x * x - power);
                // Not `min`, which would turn the NaN of a broken input into the largest gain.
                let mut wanted = self.target_db - 10.0 * libm::log10(power);
                if wanted > MAX_GAIN_DB {
                    wanted = MAX_GAIN_DB;
                }
                let share = if wanted < gain_db { attack } else { release };
                gain_db += share * (wanted - gain_db);
                (x * libm::pow(10.0, gain_db / 20.0)) as f32
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
