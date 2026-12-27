//! Tests of the clock drift.

use std::f64::consts::{PI, TAU};

use approx::assert_abs_diff_eq;

use super::{ClockDrift, HALF_WIDTH, Interpolator};
use crate::Channel;
use crate::tests::{fingerprint, phasor, tone};

const SEED: u64 = 23;

fn drift(ppm: f64, input: &[f32]) -> Vec<f32> {
    Channel::new(SEED).then(ClockDrift { ppm }).run(input)
}

/// The frequency of a tone near `freq_hz`, from how far its phase moves between two windows of one
/// second. Unambiguous within half a hertz.
fn measured_hz(samples: &[f32], freq_hz: f64) -> f64 {
    let (_, early) = phasor(&samples[48_000..96_000], freq_hz);
    let (_, late) = phasor(&samples[96_000..144_000], freq_hz);
    let turns = (late - early) / TAU;
    freq_hz + turns - turns.round()
}

#[test]
fn a_tone_changes_pitch_by_the_drift() {
    let input = tone(1_000.0, 0.8, 192_000);
    for (ppm, expected) in [
        (100.0, 1_000.1),
        (-100.0, 999.9),
        (20.0, 1_000.02),
        (0.0, 1_000.0),
    ] {
        let measured = measured_hz(&drift(ppm, &input), 1_000.0);
        assert_abs_diff_eq!(measured, expected, epsilon = 0.001);
    }
}

#[test]
fn the_length_changes_by_the_drift() {
    for (len, ppm, expected) in [
        (480_000, 100.0, 479_952),
        (480_000, -100.0, 480_048),
        // The longest message, 20.35 s: about 2 ms.
        (976_800, 100.0, 976_702),
        (480_000, 0.0, 480_000),
        // Too short to lose a sample.
        (1_000, 100.0, 1_000),
        (1, 100.0, 1),
        (0, 100.0, 0),
    ] {
        assert_eq!(drift(ppm, &vec![0.0; len]).len(), expected, "{len} {ppm}");
    }
}

/// Compares every sample with the exact tone at that moment. The documentation of [`ClockDrift`]
/// quotes these limits.
#[test]
fn the_interpolation_error_is_as_documented() {
    // Large enough for every fraction of a sample to come up.
    for ppm in [100.0, -1_234.5] {
        for freq_hz in [50.0, 1_000.0, 4_775.0, 12_000.0, 18_000.0, 20_000.0] {
            let output = drift(ppm, &tone(freq_hz, 1.0, 24_000));
            // At the ends the tone starts and stops, which no sum of 64 samples can follow.
            let inside = HALF_WIDTH + 1..output.len() - 2 * HALF_WIDTH;
            let worst = inside
                .map(|n| {
                    let position = n as f64 * (1.0 + ppm / 1e6);
                    let exact = libm::sin(TAU * freq_hz * position / 48_000.0);
                    (f64::from(output[n]) - exact).abs()
                })
                .fold(0.0, f64::max);
            // -100 dB and -78 dB.
            let limit = if freq_hz <= 12_000.0 { 1e-5 } else { 1.26e-4 };
            assert!(worst < limit, "{freq_hz} Hz at {ppm} ppm: {worst}");
        }
    }
}

/// Near the ends, and for inputs shorter than the 64 samples, some of the sum is missing. This writes
/// the definition out, without the shortcuts of the code.
#[test]
fn the_ends_count_as_surrounded_by_silence() {
    for (len, ppm) in [
        (1, -50_000.0),
        (10, 30_000.0),
        (40, -30_000.0),
        (200, 100.0),
    ] {
        let input: Vec<f32> = (0..len).map(|n| [0.5, -0.25, 1.0][n % 3]).collect();
        for (n, &y) in drift(ppm, &input).iter().enumerate() {
            let position = n as f64 * (1.0 + ppm / 1e6);
            let expected: f64 = input
                .iter()
                .enumerate()
                .map(|(k, &x)| (f64::from(x), position - k as f64))
                .filter(|(_, d)| d.abs() < HALF_WIDTH as f64)
                .map(|(x, d)| {
                    let sinc = if d == 0.0 {
                        1.0
                    } else {
                        (PI * d).sin() / (PI * d)
                    };
                    let angle = PI * d / HALF_WIDTH as f64;
                    x * sinc * (0.42 + 0.5 * angle.cos() + 0.08 * (2.0 * angle).cos())
                })
                .sum();
            assert_abs_diff_eq!(f64::from(y), expected, epsilon = 1e-6);
        }
    }
}

/// Every 10 000th output sample at 100 ppm falls on an input sample, or a rounding error beside it.
#[test]
fn a_moment_next_to_a_sample_gives_that_sample() {
    let input = tone(4_775.0, 1.0, 400_000);
    let output = drift(100.0, &input);
    for turn in 1..39 {
        assert_abs_diff_eq!(output[turn * 10_000], input[turn * 10_001], epsilon = 1e-6);
    }
    // The loop may only meet exact hits, so ask for the nearest moments on both sides too.
    let interpolator = Interpolator::new();
    for whole in 1_001..1_101_u32 {
        // Not `next_down` and `next_up`: they need Rust 1.86.
        let bits = f64::from(whole).to_bits();
        for beside in [bits - 1, bits + 1].map(f64::from_bits) {
            let y = interpolator.value_at(&input, beside);
            assert_abs_diff_eq!(y, input[whole as usize], epsilon = 1e-6);
        }
    }
}

#[test]
fn no_drift_returns_the_input() {
    let input = tone(1_000.0, 0.5, 1_000);
    assert_eq!(drift(0.0, &input), input);
}

#[test]
fn extreme_settings_are_limited_and_broken_input_stays_visible() {
    let input = tone(1_000.0, 0.5, 1_100);
    for (ppm, len) in [
        (1e12, 1_000),
        (f64::INFINITY, 1_000),
        (-1e6, 1_222),
        (f64::NEG_INFINITY, 1_222),
    ] {
        let output = drift(ppm, &input);
        assert_eq!(output.len(), len);
        assert!(output.iter().all(|y| y.is_finite()));
    }
    let output = drift(f64::NAN, &input);
    assert_eq!(output.len(), input.len());
    assert!(output.iter().all(|y| y.is_nan()));

    for broken in [f32::NAN, f32::INFINITY] {
        let mut input = input.clone();
        input[500] = broken;
        let output = drift(100.0, &input);
        for (n, y) in output.iter().enumerate() {
            let near = (500 - HALF_WIDTH..500 + HALF_WIDTH).contains(&n);
            assert_eq!(!y.is_finite(), near, "sample {n}: {y}");
        }
    }
}

/// Like the test of the same kind for the other stages: CI compares the bits on every system.
#[test]
fn the_drift_has_the_same_bits_on_every_system() {
    let input: Vec<f32> = (0..20_000_u32)
        .map(|n| (n * 37 % 101) as f32 / 128.0 - 0.39)
        .collect();
    assert_eq!(
        fingerprint(&drift(100.0, &input)),
        13_197_759_711_098_524_010
    );
}
