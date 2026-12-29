//! Short loud noises: keyboard clicks, cups, a door that slams.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::RngCore;

use crate::stages::{draw, gaussian_pair};
use crate::{SAMPLE_RATE, Stage};

/// The most bursts per second that are simulated.
const MAX_RATE_HZ: f64 = 100.0;
/// The longest burst that is simulated. With [`MAX_RATE_HZ`], it bounds the work of a typing error.
const MAX_DURATION_MS: f64 = 2_000.0;

/// Adds short bursts of noise at random moments.
///
/// The input is cut into as many equal slots as there are bursts, and each slot gets one burst at a
/// random place in it. So the bursts are spread over the whole signal and, while they are shorter
/// than a slot, do not overlap. A longer one starts anywhere in its slot and runs into the next. There are `rate_hz` times the input's seconds of them; a fraction of
/// a burst is rounded up or down at random, so that the average over many seeds is exact.
///
/// A burst is white Gaussian noise that starts at once and fades by 20 dB over `duration_ms`, then
/// stops. A burst that reaches the end of the input is cut off there. The output is as long as the
/// input.
///
/// The level does not depend on the signal: a slammed door is as loud whether the message is loud or
/// not. Real clicks have their energy at some pitches more than others; these have it at all alike.
///
/// A rate or duration of zero or less adds nothing. A rate above 100 counts as 100, and a duration
/// above 2000 ms as 2000. If a setting is not a number, every output sample is NaN.
#[derive(Clone, Debug)]
pub struct Bursts {
    /// Bursts per second.
    pub rate_hz: f64,
    /// How long one burst lasts, in milliseconds.
    pub duration_ms: f64,
    /// The RMS level at the start of a burst, in dB relative to an amplitude of 1 (dBFS).
    pub level_db: f64,
}

impl Stage for Bursts {
    fn process(&mut self, input: &[f32], rng: &mut ChaCha8Rng) -> Vec<f32> {
        if self.rate_hz.is_nan() || self.duration_ms.is_nan() || self.level_db.is_nan() {
            return vec![f32::NAN; input.len()];
        }
        let rate_hz = self.rate_hz.clamp(0.0, MAX_RATE_HZ);
        let duration_ms = self.duration_ms.clamp(0.0, MAX_DURATION_MS);
        let duration = (duration_ms / 1_000.0 * SAMPLE_RATE).round() as usize;
        let mut output = input.to_vec();
        if duration == 0 {
            return output;
        }

        // A uniform value in [0, 1), which turns the fraction of a burst into a chance of one.
        let chance = (rng.next_u64() >> 11) as f64 / (1_u64 << 53) as f64;
        let expected = rate_hz * input.len() as f64 / SAMPLE_RATE;
        let count = ((expected + chance).floor() as usize).min(input.len());
        let amplitude = libm::pow(10.0, self.level_db / 20.0);
        // Where slot `index` starts. In u128, as the product of two lengths may not fit in a usize.
        let edge = |index: usize| (index as u128 * input.len() as u128 / count as u128) as usize;
        for index in 0..count {
            let slot = edge(index + 1) - edge(index);
            // A burst that does not fit starts anywhere in its slot and runs on past the end of it.
            let room = slot.checked_sub(duration).unwrap_or(slot - 1);
            let room = u32::try_from(room).unwrap_or(u32::MAX);
            let start = edge(index) + draw(&(0..=room), rng) as usize;
            let mut noise = [0.0; 2];
            for (n, out) in output.iter_mut().skip(start).take(duration).enumerate() {
                if n % 2 == 0 {
                    noise = gaussian_pair(rng);
                }
                // An amplitude of 10^-1 is 20 dB down.
                let envelope = libm::pow(10.0, -(n as f64) / duration as f64);
                *out += (amplitude * envelope * noise[n % 2]) as f32;
            }
        }
        output
    }
}

#[cfg(test)]
mod tests;
