//! What a speaker and a microphone do to the loudness of each pitch: second-order filters.

use std::f64::consts::{FRAC_1_SQRT_2, TAU};

use rand_chacha::ChaCha8Rng;

use crate::{SAMPLE_RATE, Stage};

/// A filter that makes some pitches quieter or louder.
///
/// The formulas are the ones of Robert Bristow-Johnson's "Audio EQ Cookbook"
/// (<https://www.w3.org/TR/audio-eq-cookbook/>), with `Q` as the measure of width.
///
/// The output is as long as the input. What still rings when the input ends is cut off: put an
/// [`Offset`](crate::Offset) with trailing silence before the filter to keep it. From a sample that
/// is infinite or not a number on, every output sample is infinite or NaN.
///
/// A `freq_hz` must be above 0 and below 24 000 (half the sample rate), `q` above 0, and `gain_db`
/// finite. With other settings there is no such filter and every output sample is NaN, so that a
/// mistake cannot pass for an easy channel.
#[derive(Clone, Debug)]
pub enum Biquad {
    /// Removes what is below `freq_hz`: well below it, 12 dB less for every halving of the frequency.
    HighPass {
        /// The corner frequency, where the gain is `q` as a factor of the amplitude.
        freq_hz: f64,
        /// 0.707 (1/√2) is the flattest: -3 dB at the corner. More gives a peak at the corner.
        q: f64,
    },
    /// Removes what is above `freq_hz`: well above it, at least 12 dB less for every doubling.
    LowPass {
        /// The corner frequency, where the gain is `q` as a factor of the amplitude.
        freq_hz: f64,
        /// 0.707 (1/√2) is the flattest: -3 dB at the corner. More gives a peak at the corner.
        q: f64,
    },
    /// Raises or lowers the pitches around `freq_hz` and leaves those far away as they are.
    Peaking {
        /// The middle of the bump.
        freq_hz: f64,
        /// `freq_hz` over the width of the bump: more is narrower. The width is measured where the
        /// gain in dB is half of `gain_db`, and shrinks close to 24 000 Hz.
        q: f64,
        /// The gain in the middle, in dB. Negative makes a dip.
        gain_db: f64,
    },
}

/// The numbers of `y[n] = b0·x[n] + b1·x[n-1] + b2·x[n-2] - a1·y[n-1] - a2·y[n-2]`.
struct Coefficients {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    /// The cookbook's formulas, divided by its `a0`, or `None` if the settings are impossible.
    fn coefficients(&self) -> Option<Coefficients> {
        let (Self::HighPass { freq_hz, q }
        | Self::LowPass { freq_hz, q }
        | Self::Peaking { freq_hz, q, .. }) = *self;
        // NaN fails both comparisons.
        if !(freq_hz > 0.0 && freq_hz < SAMPLE_RATE / 2.0 && q > 0.0) {
            return None;
        }
        let w0 = TAU * freq_hz / SAMPLE_RATE;
        let cos = libm::cos(w0);
        let alpha = libm::sin(w0) / (2.0 * q);

        let (b, a0, a2) = match *self {
            Self::HighPass { .. } => {
                let half = (1.0 + cos) / 2.0;
                ([half, -2.0 * half, half], 1.0 + alpha, 1.0 - alpha)
            }
            Self::LowPass { .. } => {
                let half = (1.0 - cos) / 2.0;
                ([half, 2.0 * half, half], 1.0 + alpha, 1.0 - alpha)
            }
            Self::Peaking { gain_db, .. } => {
                // The square root of the gain: half of it comes from `b`, half from `a`.
                let root = libm::pow(10.0, gain_db / 40.0);
                (
                    [1.0 + alpha * root, -2.0 * cos, 1.0 - alpha * root],
                    1.0 + alpha / root,
                    1.0 - alpha / root,
                )
            }
        };
        let b = b.map(|x| x / a0);
        let a = [-2.0 * cos / a0, a2 / a0];
        // Settings so extreme that the formulas overflow.
        b.iter()
            .chain(&a)
            .all(|x| x.is_finite())
            .then_some(Coefficients { b, a })
    }
}

impl Stage for Biquad {
    fn process(&mut self, input: &[f32], _rng: &mut ChaCha8Rng) -> Vec<f32> {
        let Some(Coefficients { b, a }) = self.coefficients() else {
            return vec![f32::NAN; input.len()];
        };
        // The last two inputs and outputs, newest first. The memory is `f64`: rounding it to `f32`
        // would add noise that a low corner frequency amplifies.
        let mut x_before = [0.0; 2];
        let mut y_before = [0.0; 2];
        input
            .iter()
            .map(|&x| {
                let x = f64::from(x);
                let y = b[0] * x + b[1] * x_before[0] + b[2] * x_before[1]
                    - a[0] * y_before[0]
                    - a[1] * y_before[1];
                x_before = [x, x_before[0]];
                y_before = [y, y_before[0]];
                y as f32
            })
            .collect()
    }
}

/// A laptop's small speaker heard through a laptop's microphone.
///
/// Three [`Biquad`]s in a row: a high-pass at 400 Hz (a small speaker cannot move enough air for low
/// notes), a bump of 6 dB at 3000 Hz (the speaker and its case resonate), and a low-pass at 12 kHz.
/// The bump is in the middle of the tones of the Air Book's `audible` profile, so the receiver hears
/// them unevenly loud. These are plausible values, not measurements of one laptop.
///
/// The bump can lift a signal above 1: put a [`Clip`](crate::Clip) after it if that matters.
#[derive(Clone, Debug)]
pub struct LaptopResponse;

impl LaptopResponse {
    const fn filters() -> [Biquad; 3] {
        [
            Biquad::HighPass {
                freq_hz: 400.0,
                q: FRAC_1_SQRT_2,
            },
            Biquad::Peaking {
                freq_hz: 3_000.0,
                q: 2.0,
                gain_db: 6.0,
            },
            Biquad::LowPass {
                freq_hz: 12_000.0,
                q: FRAC_1_SQRT_2,
            },
        ]
    }
}

impl Stage for LaptopResponse {
    fn process(&mut self, input: &[f32], rng: &mut ChaCha8Rng) -> Vec<f32> {
        let mut signal = input.to_vec();
        for mut filter in Self::filters() {
            signal = filter.process(&signal, rng);
        }
        signal
    }
}

#[cfg(test)]
mod tests;
