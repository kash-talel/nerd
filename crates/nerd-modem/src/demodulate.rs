//! The receiver's ear: samples to half bytes, each with how sure it is (Air Book, section 2).
//!
//! The reverse of [`modulate`](crate::modulate). It needs to be told where each symbol starts. The
//! ideas are explained in `docs/learn/31-goertzel.md`.
//!
//! ```
//! use nerd_modem::demodulate::demodulate;
//! use nerd_modem::modulate::{render, symbols_from_bytes};
//! use nerd_modem::profile::Profile;
//!
//! let samples = render(&symbols_from_bytes(b"nerd"), &Profile::AUDIBLE);
//! let symbols = demodulate(&samples, &[0, 2_400], &Profile::AUDIBLE)?;
//! assert_eq!(symbols[0].nibbles, [0x6, 0xE, 0x6, 0x5]);
//! assert_eq!(symbols[1].bytes(), *b"rd");
//! assert!(symbols[1].confidence.iter().all(|&c| c > 10.0));
//! # Ok::<(), nerd_modem::demodulate::AudioTooShort>(())
//! ```

use std::array;
use std::error::Error;
use std::fmt;

use crate::goertzel;
use crate::input::clean;
use crate::modulate::ramp_gain;
use crate::profile::{Profile, SUB_BANDS};

/// The highest [`confidence`](SoftSymbol::confidence): the loudest tone has a million times the power
/// of the next one (60 dB).
pub const MAX_CONFIDENCE: f64 = 1e6;

/// What the receiver heard in one symbol.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftSymbol {
    /// The half byte, 0 to 15, of the loudest tone in each sub-band, starting with the lowest sub-band.
    pub nibbles: [u8; SUB_BANDS],
    /// How clear the choice was in each sub-band: the power of the loudest tone divided by the power of
    /// the second loudest. From 1, a mere guess, to [`MAX_CONFIDENCE`]; silence gives 1.
    ///
    /// It is a hint and no proof. Whoever plays a louder tone gets a high confidence for it.
    pub confidence: [f64; SUB_BANDS],
}

impl SoftSymbol {
    /// The two bytes that the symbol carries. The first two sub-bands make the first one.
    #[must_use]
    pub const fn bytes(&self) -> [u8; 2] {
        let [a, b, c, d] = self.nibbles;
        [(a << 4) | b, (c << 4) | d]
    }
}

/// The samples end before the tones of a symbol do, so there is nothing to measure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioTooShort {
    /// The position of the first such symbol in the list of starts.
    pub symbol: usize,
}

impl fmt::Display for AudioTooShort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the audio ends before symbol {} does", self.symbol)
    }
}

impl Error for AudioTooShort {}

/// Listens to one symbol for each entry of `starts`, the positions of their first samples.
///
/// As in [`render`](crate::modulate::render), the first one counts as symbol number 0, the next as
/// number 1 and so on, and odd ones are measured on the higher grid of tones. So `starts` must begin
/// with a symbol that has an even number, as the header and the program area do.
///
/// Only the [`Profile::tone_len`] samples of the tones are measured, through a **window** with the shape
/// of the sender's own ramps: each sample counts as much as the sender's volume at that moment. In
/// white noise no other window finds a tone of this shape more reliably (a matched filter). The guard after them, where the
/// echo is all there is, is skipped and may be missing at the end of `samples`.
///
/// `samples` may be anything: they are [cleaned](clean) first. The work and the memory are the same for
/// each entry of `starts`, so the caller must limit how many there are (security model, U3 and U4).
///
/// # Errors
///
/// [`AudioTooShort`] if the tones of a symbol are not completely inside `samples`.
pub fn demodulate(
    samples: &[f32],
    starts: &[usize],
    profile: &Profile,
) -> Result<Vec<SoftSymbol>, AudioTooShort> {
    let mut block = Vec::new();
    starts
        .iter()
        .enumerate()
        .map(|(symbol, &start)| {
            let tones = start
                .checked_add(profile.tone_len)
                .and_then(|end| samples.get(start..end))
                .ok_or(AudioTooShort { symbol })?;
            Ok(listen(tones.iter().copied(), symbol, profile, &mut block))
        })
        .collect()
}

/// Listens to symbol number `index`, whose tones are the [`Profile::tone_len`] samples of `tones`.
/// `block` is memory to work in; what is in it does not matter.
pub(crate) fn listen(
    tones: impl Iterator<Item = f32>,
    index: usize,
    profile: &Profile,
    block: &mut Vec<f64>,
) -> SoftSymbol {
    block.clear();
    block.extend(
        tones
            .take(profile.tone_len)
            .enumerate()
            .map(|(n, x)| f64::from(clean(x)) * ramp_gain(n, profile.tone_len, profile.ramp_len)),
    );
    measure(block, index, profile)
}

/// Finds the loudest tone of each sub-band in `block`, the windowed tone part of symbol number `index`.
fn measure(block: &[f64], index: usize, profile: &Profile) -> SoftSymbol {
    // The power of tone i in every sub-band.
    let powers: [[f64; SUB_BANDS]; 16] = array::from_fn(|tone| {
        profile
            .frequencies(index, [tone as u8; SUB_BANDS])
            .map(|hz| goertzel::power(block, profile.sample_rate, hz))
    });
    let choices: [_; SUB_BANDS] = array::from_fn(|band| choose(powers.map(|tone| tone[band])));
    SoftSymbol {
        nibbles: choices.map(|(tone, _)| nibble_from_tone(tone)),
        confidence: choices.map(|(_, confidence)| confidence),
    }
}

/// The index of the loudest of 16 tones and the [confidence](SoftSymbol::confidence) in it.
fn choose(powers: [f64; 16]) -> (u8, f64) {
    let (mut tone, mut loudest, mut second) = (0, 0.0, 0.0);
    for (i, power) in (0..).zip(powers) {
        if power > loudest {
            (tone, loudest, second) = (i, power, loudest);
        } else if power > second {
            second = power;
        }
    }
    let confidence = if loudest > 0.0 {
        (loudest / second).min(MAX_CONFIDENCE) // `second` may be 0, which gives infinity.
    } else {
        1.0
    };
    (tone, confidence)
}

/// The half byte that tone `tone` (0 to 15) of a sub-band carries (Gray code).
const fn nibble_from_tone(tone: u8) -> u8 {
    tone ^ (tone >> 1)
}

#[cfg(test)]
mod tests;
