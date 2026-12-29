//! The Goertzel power against an FFT and against the sum that defines it.

use approx::assert_abs_diff_eq;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};
use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

use super::*;
use crate::profile::{Profile, SUB_BANDS};

const NOISE_SEED: u64 = 31;
const SAMPLE_RATE: u32 = 48_000;
const LEN: usize = 1_920;
const BIN_HZ: usize = 25;

/// The largest accepted difference, as a share of the power that a tone of amplitude 1 has.
const TOLERANCE: f64 = 1e-9;

fn full_power(len: usize) -> f64 {
    (len as f64 / 2.0).powi(2)
}

fn tone(hz: f64, amplitude: f64) -> Vec<f64> {
    (0..LEN)
        .map(|n| amplitude * (TAU * hz * n as f64 / f64::from(SAMPLE_RATE)).sin())
        .collect()
}

fn noise(len: usize) -> Vec<f64> {
    let mut rng = ChaCha8Rng::seed_from_u64(NOISE_SEED);
    (0..len)
        .map(|_| f64::from(rng.next_u32()) / f64::from(u32::MAX) * 2.0 - 1.0)
        .collect()
}

/// The squared magnitudes of an unscaled FFT.
fn fft_powers(block: &[f64]) -> Vec<f64> {
    let mut bins: Vec<_> = block.iter().map(|&x| Complex::new(x, 0.0)).collect();
    FftPlanner::new()
        .plan_fft_forward(bins.len())
        .process(&mut bins);
    bins.iter().map(Complex::norm_sqr).collect()
}

#[test]
fn power_matches_the_fft_bin() {
    // On a bin, between two bins, and everything at once.
    for block in [tone(1_800.0, 0.2), tone(3_237.0, 1.0), noise(LEN)] {
        let fft = fft_powers(&block);
        for symbol in 0..2 {
            for index in 0..16 {
                for hz in Profile::AUDIBLE.frequencies(symbol, [index; SUB_BANDS]) {
                    assert_abs_diff_eq!(
                        power(&block, SAMPLE_RATE, hz),
                        fft[hz as usize / BIN_HZ],
                        epsilon = TOLERANCE * full_power(LEN)
                    );
                }
            }
        }
    }
}

#[test]
fn power_matches_the_definition_between_bins() {
    for len in [1, 2, 777, LEN] {
        let block = noise(len);
        for hz in [312.5, 1_607.3, 4_775.0, 20_001.0] {
            let sum: Complex<f64> = block
                .iter()
                .enumerate()
                .map(|(n, &x)| {
                    Complex::from_polar(x, -TAU * hz * n as f64 / f64::from(SAMPLE_RATE))
                })
                .sum();
            assert_abs_diff_eq!(
                power(&block, SAMPLE_RATE, hz),
                sum.norm_sqr(),
                epsilon = TOLERANCE * full_power(LEN)
            );
        }
    }
}

#[test]
fn useless_input_does_not_panic() {
    assert_eq!(power(&[], SAMPLE_RATE, 1_600.0), 0.0);
    assert_eq!(power(&[0.0; 100], SAMPLE_RATE, 1_600.0), 0.0);
    for block in [[f64::NAN; 3], [f64::INFINITY; 3], [f64::MAX; 3], [1.0; 3]] {
        for (rate, hz) in [(SAMPLE_RATE, 1_600.0), (0, 1_600.0), (0, 0.0)] {
            assert!(power(&block, rate, hz) >= 0.0);
        }
    }
}
