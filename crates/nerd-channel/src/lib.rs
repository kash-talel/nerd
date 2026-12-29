//! A simulated acoustic channel, so tests never play audio.
//!
//! A [`Channel`] is a seed and a list of [`Stage`]s. Each stage takes the samples the one before it
//! produced and returns new ones:
//!
//! ```
//! use nerd_channel::{Awgn, Channel, Gain, Offset};
//!
//! let sound = vec![0.2_f32; 4_800];
//! let heard = Channel::new(7)
//!     .then(Offset {
//!         leading_silence: 0..=480,
//!         trailing_silence: 480..=480,
//!     })
//!     .then(Gain { db: -12.0 })
//!     .then(Awgn { snr_db: 20.0 })
//!     .run(&sound);
//! assert!(heard.len() >= sound.len() + 480);
//! ```
//!
//! [`presets`] holds ready-made channels that stand for a situation, such as two laptops a metre
//! apart.
//!
//! The same seed, stages and input give bit-identical output on every operating system.
//!
//! It defines nothing on the air, so it implements no spec section. It exists to test the receiver
//! rules of section 7 of the Air Book (`docs/spec/air-book.md`). Explained in `docs/learn`
//! chapter 20 (`docs/learn/20-the-channel.md`).
//!
//! For tests and development tools only. Its input is made by the test itself, never read from the
//! air, so it does not check its settings the way the receiver checks untrusted input.

mod agc;
mod bursts;
mod drift;
mod echo;
pub mod presets;
mod response;
mod stages;
mod suppressor;

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;

pub use agc::Agc;
pub use bursts::Bursts;
pub use drift::ClockDrift;
pub use echo::RoomEcho;
pub use response::{Biquad, LaptopResponse};
pub use stages::{Awgn, Clip, Gain, Mix, Offset};
pub use suppressor::NoiseSuppressor;

/// Samples per second, fixed by section 1 of the Air Book.
const SAMPLE_RATE: f64 = 48_000.0;

/// One effect of the channel.
pub trait Stage {
    /// Returns what comes out of this stage when `input` goes in. The output may be longer or
    /// shorter than the input.
    ///
    /// All randomness comes from `rng`. A stage keeps nothing from one call to the next, so that
    /// running a channel again gives the same result. To give that result on every operating
    /// system, a stage uses `libm` for `sin`, `ln`, `pow` and the like, not the `f32`/`f64` methods,
    /// and draws fixed-width integers, never `usize`. [`RoomEcho`] also uses an FFT whose last bits
    /// differ between systems, and rounds them away.
    fn process(&mut self, input: &[f32], rng: &mut ChaCha8Rng) -> Vec<f32>;
}

/// A seeded list of stages.
pub struct Channel {
    seed: u64,
    stages: Vec<Box<dyn Stage>>,
}

impl Channel {
    /// A channel without stages: [`run`](Self::run) returns its input.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            stages: Vec::new(),
        }
    }

    /// Adds a stage after the ones already there.
    #[must_use]
    pub fn then(mut self, stage: impl Stage + 'static) -> Self {
        self.stages.push(Box::new(stage));
        self
    }

    /// Sends `samples` through every stage in order.
    ///
    /// The stage at position `i`, counted from 1, gets stream `i` of the seeded generator. Stream 0 is
    /// what a test gets from `ChaCha8Rng::seed_from_u64`, so a payload made from the same seed shares
    /// no random numbers with the channel.
    ///
    /// What one stage draws does not move the random numbers of another: changing the range of an
    /// [`Offset`] leaves the noise of a later [`Awgn`] as it was. Every call starts the streams again.
    pub fn run(&mut self, samples: &[f32]) -> Vec<f32> {
        let mut signal = samples.to_vec();
        for (stream, stage) in (1_u64..).zip(&mut self.stages) {
            let mut rng = ChaCha8Rng::seed_from_u64(self.seed);
            rng.set_stream(stream);
            signal = stage.process(&signal, &mut rng);
        }
        signal
    }
}

#[cfg(test)]
mod conventions;
#[cfg(test)]
mod tests;
