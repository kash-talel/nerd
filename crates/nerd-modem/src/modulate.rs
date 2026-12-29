//! The sender's tones: bytes to symbols, and symbols to samples (Air Book, sections 1 and 2).
//!
//! The ideas are explained in `docs/learn/30-tones-and-mfsk.md`.
//!
//! ```
//! use nerd_modem::modulate::{render, symbols_from_bytes};
//! use nerd_modem::profile::Profile;
//!
//! let symbols = symbols_from_bytes(&[0x6E, 0x64]);
//! assert_eq!(symbols[0].tones(), [4, 11, 4, 7]);
//!
//! let samples = render(&symbols, &Profile::AUDIBLE);
//! assert_eq!(samples.len(), 2_400); // 50 ms
//! ```

use std::f64::consts::{PI, TAU};
use std::iter::repeat_n;

use crate::profile::{Profile, SUB_BANDS};

/// Two bytes as the four tones that carry them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symbol {
    tones: [u8; SUB_BANDS],
}

impl Symbol {
    /// The symbol for two bytes: each half byte picks the tone of one sub-band.
    #[must_use]
    pub const fn from_bytes([first, second]: [u8; 2]) -> Self {
        Self {
            tones: [
                tone_from_nibble(first >> 4),
                tone_from_nibble(first & 0x0F),
                tone_from_nibble(second >> 4),
                tone_from_nibble(second & 0x0F),
            ],
        }
    }

    /// The index of the tone in each sub-band, 0 to 15, starting with the lowest sub-band.
    #[must_use]
    pub const fn tones(self) -> [u8; SUB_BANDS] {
        self.tones
    }
}

/// The index of the tone that carries `nibble` (0 to 15): the inverse of `i ^ (i >> 1)`, so the
/// nibbles of neighbouring tones differ in one bit.
const fn tone_from_nibble(nibble: u8) -> u8 {
    nibble ^ (nibble >> 1) ^ (nibble >> 2) ^ (nibble >> 3)
}

/// The symbols that carry `bytes`, two bytes each.
///
/// The header and the program area always have an even number of bytes. If `bytes` has an odd number,
/// the last symbol carries `0x00` as its second byte.
#[must_use]
pub fn symbols_from_bytes(bytes: &[u8]) -> Vec<Symbol> {
    bytes
        .chunks(2)
        .map(|pair| match *pair {
            [first, second] => Symbol::from_bytes([first, second]),
            [first] => Symbol::from_bytes([first, 0]),
            _ => Symbol::from_bytes([0, 0]), // `chunks(2)` gives one or two bytes.
        })
        .collect()
}

/// The sound of `symbols`: [`Profile::symbol_len`] samples for each, none above [`Profile::peak`].
///
/// The first symbol counts as number 0, the next as number 1 and so on; odd ones use the higher grid
/// of tones. So `symbols` must be a whole message, or a part of it that starts at an even number, as
/// the program area does.
///
/// Allocates nothing but the result.
#[must_use]
pub fn render(symbols: &[Symbol], profile: &Profile) -> Vec<f32> {
    let amplitude = profile.tone_amplitude();
    let mut samples = Vec::with_capacity(symbols.len() * profile.symbol_len());
    for (index, symbol) in symbols.iter().enumerate() {
        let steps = profile
            .frequencies(index, symbol.tones)
            .map(|hz| TAU * hz / f64::from(profile.sample_rate));
        samples.extend((0..profile.tone_len).map(|n| {
            let sum: f64 = steps.iter().map(|step| (step * n as f64).sin()).sum();
            (ramp_gain(n, profile.tone_len, profile.ramp_len) * amplitude * sum) as f32
        }));
        samples.extend(repeat_n(0.0, profile.guard_len));
    }
    samples
}

/// The volume of sample `n` of a sound of `len` samples that fades in and out over `ramp_len` samples
/// each, from 0 to 1. `n` must be less than `len`.
pub(crate) fn ramp_gain(n: usize, len: usize, ramp_len: usize) -> f64 {
    let from_edge = n.min(len - 1 - n);
    if from_edge < ramp_len {
        0.5 * (1.0 - (PI * (from_edge as f64 + 0.5) / ramp_len as f64).cos())
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests;
