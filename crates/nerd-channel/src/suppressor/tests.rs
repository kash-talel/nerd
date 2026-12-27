//! Tests of the noise suppressor.

use std::f64::consts::TAU;

use approx::assert_abs_diff_eq;
use rustfft::num_complex::Complex;

use super::{FRAME, NoiseSuppressor, fft};
use crate::tests::tone;
use crate::{Awgn, Channel};

const SEED: u64 = 24;
/// One second at 48 000 samples per second.
const SECOND: usize = 48_000;

fn suppressor(after_ms: f64, attenuation_db: f64) -> NoiseSuppressor {
    NoiseSuppressor {
        after_ms,
        attenuation_db,
    }
}

fn heard(stage: NoiseSuppressor, input: &[f32]) -> Vec<f32> {
    Channel::new(SEED).then(stage).run(input)
}

fn rms_db(samples: &[f32]) -> f64 {
    let squares = samples.iter().map(|&x| f64::from(x).powi(2));
    10.0 * (squares.sum::<f64>() / samples.len() as f64).log10()
}

fn assert_close(output: &[f32], input: &[f32], epsilon: f32) {
    assert_eq!(output.len(), input.len());
    for (y, x) in output.iter().zip(input) {
        assert_abs_diff_eq!(*y, *x, epsilon = epsilon);
    }
}

#[test]
fn the_transform_matches_the_sum_it_stands_for() {
    let angle = |k: usize| -TAU * k as f64 / FRAME as f64;
    let turn = |k: usize| Complex::new(angle(k).cos(), angle(k).sin());
    let twiddles: Vec<_> = (0..FRAME / 2).map(turn).collect();
    let input: Vec<_> = (0..FRAME)
        .map(|n| Complex::new((n * 37 % 101) as f64 / 101.0, 0.0))
        .collect();
    let mut output = input.clone();
    fft(&mut output, &twiddles);
    for k in [0, 1, 2, 100, FRAME / 2, FRAME - 1] {
        let sum: Complex<f64> = input
            .iter()
            .enumerate()
            .map(|(n, x)| x * turn(k * n % FRAME))
            .sum();
        assert_abs_diff_eq!((output[k] - sum).norm(), 0.0, epsilon = 1e-9);
    }
}

#[test]
fn a_long_steady_tone_is_turned_down_and_a_short_one_is_not() {
    let long = tone(2_000.0, 0.5, 2 * SECOND);
    let out = heard(suppressor(500.0, 20.0), &long);
    assert_eq!(out.len(), long.len());
    // The first half second passes, then the tone is 20 dB down.
    let change = |from: usize, to: usize| rms_db(&out[from..to]) - rms_db(&long[from..to]);
    assert_abs_diff_eq!(change(4_800, 21_600), 0.0, epsilon = 0.1);
    assert_abs_diff_eq!(change(SECOND, 2 * SECOND - FRAME), -20.0, epsilon = 0.5);

    // 50 ms of tone after and before silence, late enough that the window is full.
    let mut short = vec![0.0; SECOND];
    short.extend(tone(2_000.0, 0.5, 2_400));
    short.extend(vec![0.0; SECOND]);
    assert_close(&heard(suppressor(500.0, 20.0), &short), &short, 1e-4);
}

#[test]
fn a_tone_that_hops_passes_and_hiss_does_not() {
    // As nerd. sends: 40 ms of tone and 10 ms of guard, four pitches in turn.
    let mut hops = Vec::new();
    for i in 0..60 {
        hops.extend(tone(1_600.0 + 800.0 * f64::from(i % 4), 0.2, 1_920));
        hops.extend([0.0; 480]);
    }
    let out = heard(suppressor(500.0, 20.0), &hops);
    assert_abs_diff_eq!(rms_db(&out), rms_db(&hops), epsilon = 0.5);

    let hiss = Channel::new(SEED)
        .then(Awgn { snr_db: 0.0 })
        .run(&[0.1; 3 * SECOND])
        .iter()
        .map(|x| x - 0.1)
        .collect::<Vec<_>>();
    let out = heard(suppressor(500.0, 20.0), &hiss);
    let change = rms_db(&out[SECOND..2 * SECOND]) - rms_db(&hiss[SECOND..2 * SECOND]);
    assert!(change < -10.0, "{change} dB");
}

#[test]
fn without_attenuation_the_input_comes_back() {
    for len in [0, 1, 255, 256, 257, 5_000] {
        let input = tone(1_234.0, 0.5, len);
        assert_close(&heard(suppressor(0.0, 0.0), &input), &input, 1e-6);
    }
}

#[test]
fn extreme_and_broken_settings() {
    let input = tone(2_000.0, 0.5, 9_600);
    for stage in [
        suppressor(f64::INFINITY, 20.0),
        suppressor(1e300, f64::INFINITY),
    ] {
        assert_close(&heard(stage, &input), &input, 1e-6);
    }
    for stage in [
        suppressor(-1.0, f64::INFINITY),
        suppressor(f64::NEG_INFINITY, 20.0),
    ] {
        assert!(heard(stage, &input).iter().all(|x| x.is_finite()));
    }
    for stage in [
        suppressor(f64::NAN, 20.0),
        suppressor(500.0, f64::NAN),
        suppressor(500.0, -1.0),
    ] {
        assert!(heard(stage, &input).iter().all(|x| x.is_nan()));
    }
    for broken in [f32::NAN, f32::INFINITY] {
        let out = heard(suppressor(500.0, 20.0), &[0.5, broken]);
        assert!(out.len() == 2 && out.iter().all(|x| x.is_nan()));
    }
}

#[test]
fn a_short_pause_does_not_make_a_tone_new() {
    // 40 ms of the same tone, again and again. The limits are documented on the type.
    let change = |pause_ms: usize| {
        let mut input = Vec::new();
        while input.len() < 3 * SECOND {
            input.extend(tone(2_000.0, 0.5, 1_920));
            input.extend(vec![0.0; pause_ms * 48]);
        }
        let out = heard(suppressor(500.0, 20.0), &input);
        rms_db(&out[SECOND..]) - rms_db(&input[SECOND..])
    };
    assert_abs_diff_eq!(change(10), -20.0, epsilon = 0.5);
    assert_abs_diff_eq!(change(50), -20.0, epsilon = 0.5);
    assert_abs_diff_eq!(change(100), 0.0, epsilon = 0.5);
}
