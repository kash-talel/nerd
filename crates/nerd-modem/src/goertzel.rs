//! The strength of one frequency in a block of samples, measured with the Goertzel algorithm.
//!
//! The ideas are explained in `docs/learn/31-goertzel.md`.
//!
//! ```
//! use nerd_modem::goertzel::power;
//!
//! let tone: Vec<f64> = (0..1_920)
//!     .map(|n| 0.2 * (std::f64::consts::TAU * 1_800.0 * f64::from(n) / 48_000.0).sin())
//!     .collect();
//! // A sine wave of amplitude `a` that fills a block of `len` samples has the power (a·len/2)².
//! assert!((power(&tone, 48_000, 1_800.0) - 192.0_f64.powi(2)).abs() < 1e-6);
//! assert!(power(&tone, 48_000, 1_850.0) < 1e-6);
//! ```

use std::f64::consts::TAU;

/// The power of the frequency `hz` in `block`: `|Σ block[n] · e^(-2πi · hz · n / sample_rate)|²`.
///
/// If `hz` is a multiple of `sample_rate / block.len()`, this is the squared magnitude of that bin of
/// an FFT over the block, without any scaling. Other frequencies work as well.
///
/// All samples count the same: the block is seen through a **rectangular window**. A sound that is
/// steady over the whole block then adds nothing to a frequency that is a multiple of
/// `sample_rate / block.len()` away from it. For another window, multiply the samples by it first.
///
/// Never negative. The work is one multiplication and two additions for each sample. The samples must
/// be numbers of a sensible size (see [`input::clean`](crate::input::clean)); with others, or with a
/// `sample_rate` of 0, the result has no meaning, but nothing panics.
#[must_use]
pub fn power(block: &[f64], sample_rate: u32, hz: f64) -> f64 {
    let coefficient = 2.0 * (TAU * hz / f64::from(sample_rate)).cos();
    let (mut last, mut before) = (0.0, 0.0);
    for &x in block {
        (last, before) = (x + coefficient * last - before, last);
    }
    // Rounding can make the power of an absent frequency slightly negative.
    (last * last + before * before - coefficient * last * before).max(0.0)
}

#[cfg(test)]
mod tests;
