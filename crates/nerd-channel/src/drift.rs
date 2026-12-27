//! Clock drift: two sound cards that disagree about how long a second is.

use std::f64::consts::PI;

use rand_chacha::ChaCha8Rng;

use crate::Stage;

/// How many input samples on each side of a moment take part in the value there.
const HALF_WIDTH: usize = 32;
/// The largest drift that is simulated, 10%, so that a typing error cannot ask for gigabytes.
const MAX_PPM: f64 = 100_000.0;

/// The sender's sound card runs `ppm` parts per million faster than the receiver's.
///
/// A positive `ppm` makes the recording shorter and its pitches higher by the factor
/// `1 + ppm / 1_000_000`; a negative one makes it longer and lower. Two real sound cards differ by
/// some tens of ppm, rarely more than 100. The output has `input.len() / (1 + ppm / 1_000_000)`
/// samples, rounded, and starts at the input's first sample.
///
/// The value between two samples comes from **windowed-sinc interpolation**: a weighted sum of the 32
/// samples on each side, with a Blackman window. The error is below 0.001% of a tone's amplitude
/// (-100 dB) up to 12 kHz and below 0.013% (-78 dB) up to 20 kHz. Cubic interpolation needs only 4
/// samples but is wrong by up to 0.44% (-47 dB) at 4775 Hz, the highest tone of the Air Book, and by
/// 6% (-24 dB) at 10 kHz.
///
/// Before the start and after the end the input counts as silence. A sample that is infinite or not a
/// number spoils up to 32 output samples on each side of it. Zero `ppm` returns the input. More than
/// 100 000 ppm (10%) in either direction counts as 100 000. If `ppm` is not a number, the output is as
/// long as the input and all NaN, to keep the mistake visible.
#[derive(Clone, Debug)]
pub struct ClockDrift {
    /// How much faster the sender's clock is, in parts per million.
    pub ppm: f64,
}

impl Stage for ClockDrift {
    fn process(&mut self, input: &[f32], _rng: &mut ChaCha8Rng) -> Vec<f32> {
        if self.ppm.is_nan() {
            return vec![f32::NAN; input.len()];
        }
        // How many input samples pass during one output sample.
        let step = 1.0 + self.ppm.clamp(-MAX_PPM, MAX_PPM) / 1_000_000.0;
        let output_len = (input.len() as f64 / step).round() as usize;
        let interpolator = Interpolator::new();
        (0..output_len)
            // Multiplied, not summed up, so that rounding errors do not grow with the length.
            .map(|n| interpolator.value_at(input, n as f64 * step))
            .collect()
    }
}

/// What the weight of one input sample needs that is the same for every output sample.
struct Tap {
    /// The place of the input sample, counted from the last one at or before the wanted moment.
    offset: f64,
    /// 1 if `offset` is even, -1 if it is odd.
    sign: f64,
    /// The cosine and sine of `PI * offset / HALF_WIDTH`.
    cos: f64,
    sin: f64,
}

/// Finds values between samples: `sum of x[k] * sinc(t - k) * window(t - k)`, where
/// `sinc(d) = sin(PI * d) / (PI * d)`.
struct Interpolator {
    taps: Vec<Tap>,
}

impl Interpolator {
    fn new() -> Self {
        let taps = (0..2 * HALF_WIDTH)
            .map(|i| {
                let offset = i as f64 - (HALF_WIDTH - 1) as f64;
                let angle = PI * offset / HALF_WIDTH as f64;
                Tap {
                    offset,
                    sign: if i % 2 == HALF_WIDTH % 2 { -1.0 } else { 1.0 },
                    cos: libm::cos(angle),
                    sin: libm::sin(angle),
                }
            })
            .collect();
        Self { taps }
    }

    /// The value of `input` at `position`, in samples from its start. Must not be negative.
    fn value_at(&self, input: &[f32], position: f64) -> f32 {
        let whole = position.floor();
        let fraction = position - whole;
        let whole = whole as usize;
        if fraction == 0.0 {
            return input.get(whole).copied().unwrap_or(0.0);
        }
        // sin(PI * (fraction - offset)) is this, with the sign of the tap. Taking the nearer end keeps
        // it exact just below 1, where the sample after the moment has nearly all the weight.
        let sinc_sin = libm::sin(PI * fraction.min(1.0 - fraction)) / PI;
        let angle = PI * fraction / HALF_WIDTH as f64;
        let (cos, sin) = (libm::cos(angle), libm::sin(angle));

        // The first tap stands for input sample `whole - (HALF_WIDTH - 1)`, which may not exist.
        let missing = (HALF_WIDTH - 1).saturating_sub(whole);
        let first = (whole + missing + 1).saturating_sub(HALF_WIDTH);
        let samples = input.get(first..).unwrap_or_default();
        let mut sum = 0.0;
        for (&x, tap) in samples.iter().zip(&self.taps[missing..]) {
            // The Blackman window 0.42 + 0.5 cos(c) + 0.08 cos(2c), where c goes from -PI to PI over
            // its width. cos(c) comes from the rule for the cosine of a difference.
            let c = cos * tap.cos + sin * tap.sin;
            let window = 0.34 + c * (0.5 + 0.16 * c);
            sum += f64::from(x) * tap.sign * sinc_sin / (fraction - tap.offset) * window;
        }
        sum as f32
    }
}

#[cfg(test)]
mod tests;
