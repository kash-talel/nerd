//! Noise suppression: the operating system removes what stays the same for a while.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use rand_chacha::ChaCha8Rng;
use rustfft::num_complex::Complex;

use crate::{SAMPLE_RATE, Stage};

/// Samples in one analysed piece: 21 ms. Its pitches are 46.875 Hz apart.
const FRAME: usize = 1_024;
/// How far one piece starts after the one before it.
const HOP: usize = FRAME / 4;
/// A pitch is steady while its power is at most this many times its recent minimum: 9 dB.
const STEADY_WITHIN: f64 = 8.0;
/// How much of the last power a new one keeps. Noise jumps from piece to piece; this calms it.
const SMOOTHING: f64 = 0.8;
/// The longest `after_ms` that is simulated.
const MAX_AFTER_MS: f64 = 60_000.0;

/// Turns down every pitch that has been there, without a break, for longer than `after_ms`.
///
/// The input is analysed in overlapping pieces of 1024 samples (a short-time Fourier transform). For
/// each of the 513 pitches of a piece, the stage keeps the smallest power of the last `after_ms`. A
/// pitch whose power is at most 9 dB above that minimum was never much quieter in that time, so it
/// counts as steady and is turned down by `attenuation_db`. A sound that comes and goes has a quiet
/// moment in its recent past and passes. Before the input there is silence.
///
/// Limits of this model. It is not the suppressor of any operating system, which are secret, and
/// often neural networks:
/// - It decides for each pitch on its own and switches at once, with no smooth change of gain.
/// - It only sees pitches to about 47 Hz and moments to about 21 ms, and the smoothing makes it slow to
///   notice a pause: a tone that comes back after 50 ms or less counts as never having stopped. It
///   passes untouched only after pauses of about 100 ms.
/// - A sound that is steady from the start passes for the first `after_ms`, where real suppressors may
///   already know the hiss of the room.
///
/// The output is as long as the input. An `after_ms` of zero or less counts as one piece, and more
/// than 60 000 as 60 000. If `after_ms` is not a number, `attenuation_db` is negative or not a number,
/// or a sample is infinite or not a number, every output sample is NaN.
///
/// It has its own Fourier transform, with `libm` sines: `rustfft` gives last bits that differ between
/// systems, and this stage's decisions would pass them on.
#[derive(Clone, Debug)]
pub struct NoiseSuppressor {
    /// How long a pitch must have lasted to be turned down, in milliseconds.
    pub after_ms: f64,
    /// How far it is turned down, in dB. Infinity removes it.
    pub attenuation_db: f64,
}

/// What the stage remembers about one pitch.
#[derive(Default)]
struct Pitch {
    smoothed: f64,
    /// Powers of earlier pieces that can still become the minimum, with their piece numbers. The
    /// powers rise from front to back, so the front is the minimum.
    lows: VecDeque<(usize, f64)>,
}

impl Pitch {
    /// Takes the power in piece `number` and says whether the pitch is steady over `window` pieces.
    fn is_steady(&mut self, power: f64, number: usize, window: usize) -> bool {
        self.smoothed = SMOOTHING * self.smoothed + (1.0 - SMOOTHING) * power;
        while self.lows.back().is_some_and(|&(_, p)| p >= self.smoothed) {
            self.lows.pop_back();
        }
        self.lows.push_back((number, self.smoothed));
        while self
            .lows
            .front()
            .is_some_and(|&(n, _)| n + window <= number)
        {
            self.lows.pop_front();
        }
        // While the window reaches back before the input, its minimum is that silence.
        number + 1 >= window
            && self
                .lows
                .front()
                .is_some_and(|&(_, low)| self.smoothed <= STEADY_WITHIN * low)
    }
}

/// The fast Fourier transform of [`FRAME`] values, in place. `twiddles` holds
/// `exp(-2πik / FRAME)` for the first half of the circle.
fn fft(values: &mut [Complex<f64>], twiddles: &[Complex<f64>]) {
    // Puts every value where its index with the bits reversed is.
    let bits = values.len().trailing_zeros();
    for i in 0..values.len() {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            values.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= values.len() {
        let stride = FRAME / size;
        for block in values.chunks_mut(size) {
            let (low, high) = block.split_at_mut(size / 2);
            for ((a, b), w) in low
                .iter_mut()
                .zip(high)
                .zip(twiddles.iter().step_by(stride))
            {
                let turned = *b * w;
                *b = *a - turned;
                *a += turned;
            }
        }
        size *= 2;
    }
}

impl Stage for NoiseSuppressor {
    fn process(&mut self, input: &[f32], _rng: &mut ChaCha8Rng) -> Vec<f32> {
        if self.after_ms.is_nan()
            || self.attenuation_db.is_nan()
            || self.attenuation_db < 0.0
            || input.iter().any(|x| !x.is_finite())
        {
            return vec![f32::NAN; input.len()];
        }
        let after_ms = self.after_ms.clamp(0.0, MAX_AFTER_MS);
        let window = ((after_ms / 1_000.0 * SAMPLE_RATE / HOP as f64).round() as usize).max(1);
        let low_gain = libm::pow(10.0, -self.attenuation_db / 20.0);

        let angle = |k: usize| TAU * k as f64 / FRAME as f64;
        let twiddles: Vec<Complex<f64>> = (0..FRAME / 2)
            .map(|k| Complex::new(libm::cos(angle(k)), -libm::sin(angle(k))))
            .collect();
        // A Hann window, used before and after. Its squares, a hop apart, add up to 1.5.
        let hann: Vec<f64> = (0..FRAME)
            .map(|n| 0.5 - 0.5 * libm::cos(angle(n)))
            .collect();

        // Silence on both sides, so that every input sample is in four pieces.
        let mut padded = vec![0.0; FRAME - HOP];
        padded.extend(input.iter().map(|&x| f64::from(x)));
        padded.resize(padded.len() + FRAME, 0.0);

        let mut pitches: Vec<Pitch> = std::iter::repeat_with(Pitch::default)
            .take(FRAME / 2 + 1)
            .collect();
        let mut output = vec![0.0; padded.len()];
        let mut piece = vec![Complex::default(); FRAME];
        let pieces = (FRAME - HOP + input.len()).div_ceil(HOP);
        for number in 0..pieces {
            let start = number * HOP;
            for ((value, &x), &w) in piece.iter_mut().zip(&padded[start..]).zip(&hann) {
                *value = Complex::new(x * w, 0.0);
            }
            fft(&mut piece, &twiddles);
            for (k, pitch) in pitches.iter_mut().enumerate() {
                if pitch.is_steady(piece[k].norm_sqr(), number, window) {
                    piece[k] *= low_gain;
                    // A real signal has every pitch twice, mirrored.
                    if k > 0 && k < FRAME / 2 {
                        piece[FRAME - k] *= low_gain;
                    }
                }
            }
            // The inverse transform is the forward one between two mirrorings of the imaginary part.
            piece.iter_mut().for_each(|x| *x = x.conj());
            fft(&mut piece, &twiddles);
            for ((out, value), &w) in output[start..].iter_mut().zip(&piece).zip(&hann) {
                *out += value.re / FRAME as f64 * w / 1.5;
            }
        }
        output
            .iter()
            .skip(FRAME - HOP)
            .take(input.len())
            .map(|&y| y as f32)
            .collect()
    }
}

#[cfg(test)]
mod tests;
