//! The numbers that define how a message sounds (Air Book, sections 1 and 2).

use std::array;

/// How many tones sound at once, each in its own part of the spectrum.
pub const SUB_BANDS: usize = 4;

/// The settings of the tones. Sender and receiver must use the same ones.
///
/// [`Profile::AUDIBLE`] is the only profile of the air format. The fields are public so that tests and
/// tools can measure what a changed value does; such a sound is not an Air Book message.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// Samples per second.
    pub sample_rate: u32,
    /// The length of the tones of a symbol in samples, ramps included.
    pub tone_len: usize,
    /// The silence after the tones of a symbol, in samples.
    pub guard_len: usize,
    /// The length of the fade at each end of a tone, in samples.
    pub ramp_len: usize,
    /// The frequency of tone 0 of each sub-band in even symbols, in Hz.
    pub base_hz: [f64; SUB_BANDS],
    /// The distance between neighbouring tones of a sub-band, in Hz.
    pub spacing_hz: f64,
    /// How much higher all tones of odd symbols are, in Hz.
    pub odd_offset_hz: f64,
    /// The largest absolute value that a sample may have.
    pub peak: f64,
}

impl Profile {
    /// The profile `audible`.
    pub const AUDIBLE: Self = Self {
        sample_rate: 48_000,
        tone_len: 1_920,
        guard_len: 480,
        ramp_len: 192,
        base_hz: [1_600.0, 2_400.0, 3_200.0, 4_000.0],
        spacing_hz: 50.0,
        odd_offset_hz: 25.0,
        peak: 0.8,
    };

    /// The length of a symbol in samples: the tones and the silence after them.
    #[must_use]
    pub const fn symbol_len(&self) -> usize {
        self.tone_len + self.guard_len
    }

    /// The amplitude of each tone. Even if all tones of a symbol reach their highest point in the same
    /// sample, their sum is no more than [`peak`](Self::peak).
    #[must_use]
    pub const fn tone_amplitude(&self) -> f64 {
        self.peak / SUB_BANDS as f64
    }

    /// The frequencies in Hz of the tones with the indices `tones`, one per sub-band, in the symbol
    /// with the number `symbol_index`. Symbol 0 is the first one of the header.
    #[must_use]
    pub fn frequencies(&self, symbol_index: usize, tones: [u8; SUB_BANDS]) -> [f64; SUB_BANDS] {
        let offset = if symbol_index % 2 == 1 {
            self.odd_offset_hz
        } else {
            0.0
        };
        array::from_fn(|band| {
            self.base_hz[band] + self.spacing_hz * f64::from(tones[band]) + offset
        })
    }
}
