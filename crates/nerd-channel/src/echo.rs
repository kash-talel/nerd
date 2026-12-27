//! Room echo: a synthetic impulse response, applied with an FFT.

use rand_chacha::ChaCha8Rng;
use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

use crate::Stage;
use crate::stages::{draw, gaussian_pair};

const SAMPLE_RATE: f64 = 48_000.0;
/// The longest RT60 that is simulated, so that a typing error cannot ask for gigabytes.
const MAX_RT60_S: f64 = 10.0;
/// Early reflections arrive 1 to 30 ms after the direct sound, in samples.
const EARLY_DELAYS: std::ops::RangeInclusive<u32> = 48..=1_440;
/// The part of the echo's energy that the early reflections carry. The tail has the rest.
const EARLY_SHARE: f64 = 0.3;
/// The input is rounded to steps of 2^-18 of its peak (rounded up to a power of two): -108 dB.
/// Finer steps would let the FFT's error reach one half for the worst input of the longest echo.
const INPUT_BITS: i32 = 18;
/// The impulse response is rounded to steps of 2^-22.
const RESPONSE_BITS: i32 = 22;

/// The echo of a room: every sound is followed by a few distinct reflections and a noise-like tail
/// that fades away.
///
/// The room's impulse response is made from the stage's random numbers, so another seed is another
/// room with the same settings. Its first sample is the direct sound, which is therefore not
/// delayed. Its energy is 1: the echo leaves the power of a noise-like sound about the same, while a
/// steady tone gets louder or quieter depending on how its reflections add up.
///
/// The output is longer than the input by one sample less than the response, about `rt60_s`, because
/// the room rings on after the sound stops. An empty input stays empty. If a sample is infinite or
/// not a number, every output sample is NaN, to keep a broken signal visible.
///
/// An [`Awgn`](crate::Awgn) after this stage counts the ringing as signal. The ringing is quieter than
/// the sound itself, so the measured power drops and the noise gets quieter: while the sound plays,
/// the real SNR is higher than `snr_db`, by several dB for a short sound in a room that rings long.
#[derive(Clone, Debug)]
pub struct RoomEcho {
    /// The seconds the echo takes to fall by 60 dB. The response ends there. Zero, less, or not a
    /// number means no echo at all; more than 10 counts as 10.
    pub rt60_s: f64,
    /// The energy of the direct sound over the energy of everything after it, in dB. It falls as the
    /// microphone moves away from the speaker. Must be a number.
    pub direct_to_reverb_db: f64,
    /// How many distinct reflections arrive in the first 30 ms, on top of the tail.
    pub early_reflections: u32,
}

impl RoomEcho {
    /// A small room full of soft furniture, devices close together: RT60 0.15 s.
    #[must_use]
    pub const fn dry() -> Self {
        Self {
            rt60_s: 0.15,
            direct_to_reverb_db: 10.0,
            early_reflections: 3,
        }
    }

    /// A furnished living room: RT60 0.4 s.
    #[must_use]
    pub const fn living_room() -> Self {
        Self {
            rt60_s: 0.4,
            direct_to_reverb_db: 5.0,
            early_reflections: 5,
        }
    }

    /// A kitchen with hard worktops and cupboards: RT60 0.7 s.
    #[must_use]
    pub const fn kitchen() -> Self {
        Self {
            rt60_s: 0.7,
            direct_to_reverb_db: 2.0,
            early_reflections: 7,
        }
    }

    /// A tiled bathroom, the hardest preset: RT60 1.2 s.
    #[must_use]
    pub const fn bathroom() -> Self {
        Self {
            rt60_s: 1.2,
            direct_to_reverb_db: 0.0,
            early_reflections: 8,
        }
    }

    /// Makes the impulse response: at least one sample, with energy 1.
    pub(crate) fn impulse_response(&self, rng: &mut ChaCha8Rng) -> Vec<f64> {
        // Not `min`, which would turn NaN into the longest echo. The cast makes NaN and negative
        // numbers 0.
        let rt60_s = if self.rt60_s > MAX_RT60_S {
            MAX_RT60_S
        } else {
            self.rt60_s
        };
        let len = (rt60_s * SAMPLE_RATE).round() as usize;
        if len < 2 {
            return vec![1.0];
        }
        // An amplitude of 10^-3 is 60 dB down.
        let envelope = |n: usize| libm::pow(10.0, -3.0 * n as f64 / len as f64);

        let mut early = vec![0.0; len];
        for _ in 0..self.early_reflections {
            let delay = draw(&EARLY_DELAYS, rng) as usize;
            // A very short response can end before the reflection arrives.
            if let Some(sample) = early.get_mut(delay) {
                *sample += envelope(delay);
            }
        }
        let mut tail = Vec::with_capacity(len + 1);
        while tail.len() < len {
            tail.extend(gaussian_pair(rng));
        }
        tail.truncate(len);
        for (n, sample) in tail.iter_mut().enumerate() {
            *sample *= envelope(n);
        }
        // The first sample belongs to the direct sound.
        tail[0] = 0.0;

        let early_share = if energy(&early) > 0.0 {
            EARLY_SHARE
        } else {
            0.0
        };
        scale_to_energy(&mut early, early_share);
        scale_to_energy(&mut tail, 1.0 - early_share);
        let mut response: Vec<f64> = early.iter().zip(&tail).map(|(e, t)| e + t).collect();

        // Written so that an infinite ratio gives a share of 0 or 1.
        let reverb_share = 1.0 / (1.0 + libm::pow(10.0, self.direct_to_reverb_db / 10.0));
        scale_to_energy(&mut response, reverb_share);
        response[0] = (1.0 - reverb_share).sqrt();
        response
    }
}

impl Stage for RoomEcho {
    fn process(&mut self, input: &[f32], rng: &mut ChaCha8Rng) -> Vec<f32> {
        let response = self.impulse_response(rng);
        if input.is_empty() || response.len() == 1 {
            return input.to_vec();
        }
        convolve(input, &response)
    }
}

pub(crate) fn energy(samples: &[f64]) -> f64 {
    samples.iter().map(|x| x * x).sum()
}

/// Scales `samples` to the energy `target`. Silence stays silence.
fn scale_to_energy(samples: &mut [f64], target: f64) {
    let now = energy(samples);
    if now > 0.0 {
        let factor = (target / now).sqrt();
        samples.iter_mut().for_each(|x| *x *= factor);
    }
}

/// Convolves `input` with `response`, whose energy is at most about 1. Neither may be empty.
///
/// `rustfft` picks different instructions on different processors and takes its sines from the
/// operating system, so the last bits of its results differ between systems. To keep the promise of
/// identical bits, both signals are first rounded to whole numbers. The exact result is then a whole
/// number too, and rounding removes the error of the FFT, which is far below one half.
pub(crate) fn convolve(input: &[f32], response: &[f64]) -> Vec<f32> {
    if input.iter().any(|x| !x.is_finite()) {
        return vec![f32::NAN; input.len() + response.len() - 1];
    }
    let peak = input.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
    // The peak is below 2^exponent. Scaling by a power of two is exact.
    let (_, exponent) = libm::frexp(f64::from(peak));
    let to_steps = libm::ldexp(1.0, INPUT_BITS - exponent);
    let response_to_steps = libm::ldexp(1.0, RESPONSE_BITS);
    let from_steps = libm::ldexp(1.0, exponent - INPUT_BITS - RESPONSE_BITS);

    let input: Vec<f64> = input
        .iter()
        .map(|&x| (f64::from(x) * to_steps).round())
        .collect();
    let response: Vec<f64> = response
        .iter()
        .map(|h| (h * response_to_steps).round())
        .collect();
    convolve_whole(&input, &response)
        .iter()
        .map(|y| (y * from_steps) as f32)
        .collect()
}

/// Overlap-add convolution of two signals of whole numbers, exact as long as the input is at most
/// 2^[`INPUT_BITS`] and the energy of the response about 2^(2 · [`RESPONSE_BITS`]).
///
/// The input is cut into blocks. The response of the room to each block is longer than the block, so
/// it overlaps the next ones, and the overlaps are added.
pub(crate) fn convolve_whole(input: &[f64], response: &[f64]) -> Vec<f64> {
    let output_len = input.len() + response.len() - 1;
    // Multiplying spectra convolves in a circle: what runs over the end comes back at the start. A
    // block and its echo together fit in `size`, so nothing runs over.
    let size = (2 * response.len()).min(output_len).next_power_of_two();
    let block_len = size - response.len() + 1;

    let mut planner = FftPlanner::<f64>::new();
    let forward = planner.plan_fft_forward(size);
    let inverse = planner.plan_fft_inverse(size);
    let spectrum = |samples: &[f64]| {
        let mut buffer: Vec<Complex<f64>> = samples.iter().map(Complex::from).collect();
        buffer.resize(size, Complex::default());
        forward.process(&mut buffer);
        buffer
    };

    let response_spectrum = spectrum(response);
    let mut output = vec![0.0; output_len];
    for (index, block) in input.chunks(block_len).enumerate() {
        let mut buffer = spectrum(block);
        for (x, h) in buffer.iter_mut().zip(&response_spectrum) {
            *x *= h;
        }
        inverse.process(&mut buffer);
        // The last block may be short: `zip` stops at the end of the output, past which there are
        // only zeros. `rustfft` leaves the division by `size` to its caller.
        for (out, y) in output[index * block_len..].iter_mut().zip(&buffer) {
            *out += (y.re / size as f64).round();
        }
    }
    output
}

#[cfg(test)]
mod tests;
