//! The chirps around a message: making them, and finding the first one in a recording (Air Book,
//! sections 3 and 6).
//!
//! The ideas are explained in `docs/learn/32-chirps-and-matched-filters.md`.
//!
//! ```
//! use nerd_modem::profile::Profile;
//! use nerd_modem::sync::{Detector, lead_in};
//!
//! let recording = [vec![0.0; 1_234], lead_in(&Profile::AUDIBLE)].concat();
//! let start = Detector::new(&Profile::AUDIBLE).detect(&recording);
//! assert_eq!(start.map(|start| start.sample_index), Some(1_234));
//! ```

use std::f64::consts::TAU;
use std::fmt;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::input::clean;
use crate::modulate::ramp_gain;
use crate::profile::{Chirp, Profile};

/// How far the peak must stand out above the floor to count as a chirp, in dB.
///
/// Lower finds weaker chirps, higher raises fewer false alarms. With this value, at least 99 % of all
/// chirps are found in white noise at -16 dB SNR, where the tones after them can no longer be read. The
/// highest value that an hour of speech-like sound reached was 15 dB.
pub const THRESHOLD_DB: f64 = 18.0;

/// The samples on each side of a peak that belong to it: 1 ms at 48 000 samples per second. They do not
/// count as floor, and a peak is the highest point among them.
const PEAK_REACH: usize = 48;

/// The least floor. It is what the rounding of a 16-bit recording leaves in the filter's output: twice
/// the power of an error spread evenly over one step, 2^-15. So neither digital silence nor the
/// rounding errors of the FFT in it can make a tiny sound stand out.
const MIN_FLOOR: f64 = 2.0 / (32_768.0 * 32_768.0 * 12.0);

/// The start of a message: the chirp of the lead-in, then its silence. Header symbol 0 follows.
#[must_use]
pub fn lead_in(profile: &Profile) -> Vec<f32> {
    let mut samples = render(&profile.lead_in, profile);
    samples.resize(samples.len() + profile.lead_in_silence, 0.0);
    samples
}

/// The end of a message: a chirp that starts right after the guard of the last symbol.
#[must_use]
pub fn lead_out(profile: &Profile) -> Vec<f32> {
    render(&profile.lead_out, profile)
}

fn render(chirp: &Chirp, profile: &Profile) -> Vec<f32> {
    let rate = f64::from(profile.sample_rate);
    let seconds = chirp.len as f64 / rate;
    (0..chirp.len)
        .map(|n| {
            let t = n as f64 / rate;
            let turns = chirp.from_hz * t + (chirp.to_hz - chirp.from_hz) * t * t / (2.0 * seconds);
            let gain = ramp_gain(n, chirp.len, profile.ramp_len) * profile.peak;
            (gain * (TAU * turns).sin()) as f32
        })
        .collect()
}

/// Where a lead-in was found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncPoint {
    /// The position of the first sample of the chirp. Header symbol 0 starts
    /// [`lead_in`]`(profile).len()` samples later.
    pub sample_index: usize,
    /// How much later than `sample_index` the chirp really starts, in samples: from -0.5 to 0.5.
    pub fractional_offset: f64,
    /// How far the peak stands out above its surroundings, in dB: at least [`THRESHOLD_DB`].
    ///
    /// It is a hint and no proof. Anyone can play a chirp.
    pub peak_to_floor_db: f64,
}

/// Finds the chirp of a lead-in: a matched filter for it, and a test of the filter's output.
///
/// Making one takes longer than searching a second of sound, so keep it.
pub struct Detector {
    chirp_len: usize,
    /// The samples on each side of a position whose average is the floor there.
    floor_reach: usize,
    /// The spectrum that a block's spectrum is multiplied with. As long as a block.
    filter: Vec<Complex<f64>>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
}

impl Detector {
    /// A detector for the lead-in of `profile`.
    #[must_use]
    pub fn new(profile: &Profile) -> Self {
        let chirp = render(&profile.lead_in, profile);
        let floor_reach = (chirp.len() / 2).max(2 * PEAK_REACH);
        // At least half of a block's positions are then new ones.
        let size = (2 * (chirp.len() + 2 * floor_reach)).next_power_of_two();
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(size);
        let inverse = planner.plan_fft_inverse(size);

        // With an energy of 1, the correlation with white noise has the power of the noise itself. The
        // envelope below has twice that.
        let energy: f64 = chirp.iter().map(|&x| f64::from(x).powi(2)).sum();
        let scale = 1.0 / energy.sqrt();
        let mut filter: Vec<_> = chirp
            .iter()
            .map(|&x| Complex::new(f64::from(x) * scale, 0.0))
            .collect();
        filter.resize(size, Complex::default());
        forward.process(&mut filter);
        // The conjugate turns convolution into correlation. Without the negative frequencies, the result
        // is complex, and its absolute value is the envelope of the correlation: it does not depend on
        // the phase, which speakers and microphones change. `rustfft` leaves the division to us.
        for (bin, value) in filter.iter_mut().enumerate() {
            *value = if bin < size / 2 {
                value.conj() * 2.0 / size as f64
            } else {
                Complex::default()
            };
        }
        Self {
            chirp_len: chirp.len(),
            floor_reach,
            filter,
            forward,
            inverse,
        }
    }

    /// Finds the first chirp that is completely inside `samples`, or `None` if there is none.
    ///
    /// At every position, the samples from there on are multiplied with the chirp and summed up. The
    /// power of that sum is compared with its average over the 100 ms before and after, without the
    /// nearest 1 ms: the **floor**. A chirp is the highest point within 1 ms that is [`THRESHOLD_DB`] or
    /// more above its floor. So the volume of the recording does not matter. Before and after `samples`,
    /// silence is assumed.
    ///
    /// To search on after a message that failed, pass the samples after its chirp.
    ///
    /// `samples` may be anything: they are [cleaned](clean) first. The search takes them in blocks of a
    /// fixed size, so the memory does not depend on their number, and the work is at most a constant
    /// amount for each block (security model, U3 and U4). The caller must limit how many there are.
    #[must_use]
    pub fn detect(&self, samples: &[f32]) -> Option<SyncPoint> {
        if self.chirp_len == 0 {
            return None;
        }
        let last = samples.len().checked_sub(self.chirp_len)?;
        let size = self.filter.len();
        let reach = self.floor_reach;
        // The filter needs `chirp_len` samples for each position, and the floor needs positions on both
        // sides. What is left are the positions that this block can judge.
        let positions = size - self.chirp_len + 1;
        let step = positions - 2 * reach;

        let mut buffer = Vec::with_capacity(size);
        let mut scratch = vec![
            Complex::default();
            self.forward
                .get_inplace_scratch_len()
                .max(self.inverse.get_inplace_scratch_len())
        ];
        let mut output = Output::default();
        for first in (0..=last).step_by(step) {
            // Position `i` of the block is position `first + i - reach` of the recording.
            buffer.clear();
            buffer.resize(reach.saturating_sub(first), Complex::default());
            let heard = samples
                .get(first.saturating_sub(reach)..)
                .unwrap_or_default();
            buffer.extend(
                heard
                    .iter()
                    .take(size - buffer.len())
                    .map(|&x| Complex::new(f64::from(clean(x)), 0.0)),
            );
            buffer.resize(size, Complex::default());

            self.forward.process_with_scratch(&mut buffer, &mut scratch);
            for (x, h) in buffer.iter_mut().zip(&self.filter) {
                *x *= h;
            }
            self.inverse.process_with_scratch(&mut buffer, &mut scratch);
            output.load(&buffer[..positions]);

            let judged = step.min(last - first + 1);
            let found = (0..judged).find_map(|i| Some((i, output.chirp_at(i + reach, reach)?)));
            if let Some((i, (fractional_offset, peak_to_floor_db))) = found {
                return Some(SyncPoint {
                    sample_index: first + i,
                    fractional_offset,
                    peak_to_floor_db,
                });
            }
        }
        None
    }
}

impl fmt::Debug for Detector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Detector")
            .field("chirp_len", &self.chirp_len)
            .finish_non_exhaustive()
    }
}

/// The output of the matched filter for one block.
#[derive(Default)]
struct Output {
    /// The power at each position.
    power: Vec<f64>,
    /// `sums[i]` is the sum of the powers before position `i`.
    sums: Vec<f64>,
}

impl Output {
    fn load(&mut self, filtered: &[Complex<f64>]) {
        self.power.clear();
        self.power.extend(filtered.iter().map(Complex::norm_sqr));
        self.sums.clear();
        self.sums.push(0.0);
        let mut sum = 0.0;
        self.sums.extend(self.power.iter().map(|power| {
            sum += power;
            sum
        }));
    }

    /// The fraction of a sample and the dB above the floor, if there is a chirp at position `i`. There
    /// must be `reach` positions on each side of it, and `reach` must be more than [`PEAK_REACH`].
    fn chirp_at(&self, i: usize, reach: usize) -> Option<(f64, f64)> {
        let sum = |reach: usize| self.sums[i + reach + 1] - self.sums[i - reach];
        let floor = (sum(reach) - sum(PEAK_REACH)) / (2 * (reach - PEAK_REACH)) as f64;
        let peak = self.power[i];
        let peak_to_floor_db = 10.0 * (peak / floor.max(MIN_FLOOR)).log10();
        // The costly look at the neighbours comes last: noise hardly ever gets there.
        let is_chirp = peak_to_floor_db >= THRESHOLD_DB
            && self.power[i - PEAK_REACH..=i + PEAK_REACH]
                .iter()
                .all(|&power| power <= peak);
        is_chirp.then(|| {
            let [before, at, after] = [i - 1, i, i + 1].map(|i| self.power[i].sqrt());
            (parabola_top(before, at, after), peak_to_floor_db)
        })
    }
}

/// Where the parabola through three neighbouring points has its top, in samples from the middle one,
/// which must be the highest: from -0.5 to 0.5.
fn parabola_top(before: f64, at: f64, after: f64) -> f64 {
    let bend = 2.0 * at - before - after;
    if bend > 0.0 {
        // The clamp is for rounding errors only.
        ((after - before) / (2.0 * bend)).clamp(-0.5, 0.5)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests;
