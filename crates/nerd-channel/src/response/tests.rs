//! Tests of the filters.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

use approx::assert_abs_diff_eq;

use super::{Biquad, LaptopResponse};
use crate::tests::{fingerprint, phasor, tone};
use crate::{Channel, SAMPLE_RATE, Stage};

const SEED: u64 = 23;
/// Multiples of 10 Hz, so that the measured second holds whole periods.
const TEST_FREQUENCIES: [f64; 14] = [
    50.0, 100.0, 200.0, 400.0, 800.0, 1_000.0, 1_600.0, 3_000.0, 4_770.0, 8_000.0, 12_000.0,
    16_000.0, 20_000.0, 23_000.0,
];

/// The gain of a steady tone in dB: one second to settle, one second measured.
fn measured_db(stage: impl Stage + 'static, freq_hz: f64) -> f64 {
    let input = tone(freq_hz, 0.5, 96_000);
    let output = Channel::new(SEED).then(stage).run(&input);
    assert_eq!(output.len(), input.len());
    20.0 * (phasor(&output[48_000..], freq_hz).0 / 0.5).log10()
}

/// The gain the design asks for in dB, from the analogue filter the cookbook starts with and the
/// frequency warping of the bilinear transform. It shares no formula with the code.
fn designed_db(filter: &Biquad, freq_hz: f64) -> f64 {
    let warped = |f: f64| (PI * f / SAMPLE_RATE).tan();
    let (Biquad::HighPass { freq_hz: f0, q }
    | Biquad::LowPass { freq_hz: f0, q }
    | Biquad::Peaking { freq_hz: f0, q, .. }) = *filter;
    let w = warped(freq_hz) / warped(f0);
    let power = |real: f64, imaginary: f64| real * real + imaginary * imaginary;
    let gain = match *filter {
        Biquad::HighPass { .. } => power(w * w, 0.0) / power(1.0 - w * w, w / q),
        Biquad::LowPass { .. } => 1.0 / power(1.0 - w * w, w / q),
        Biquad::Peaking { gain_db, .. } => {
            let root = 10.0_f64.powf(gain_db / 40.0);
            power(1.0 - w * w, w * root / q) / power(1.0 - w * w, w / (root * q))
        }
    };
    10.0 * gain.log10()
}

#[test]
fn every_filter_has_the_designed_gain() {
    let mut filters = LaptopResponse::filters().to_vec();
    for (freq_hz, q) in [(100.0, 0.5), (1_000.0, 4.0), (16_000.0, 1.0)] {
        filters.extend([
            Biquad::HighPass { freq_hz, q },
            Biquad::LowPass { freq_hz, q },
            Biquad::Peaking {
                freq_hz,
                q,
                gain_db: 12.0,
            },
            Biquad::Peaking {
                freq_hz,
                q,
                gain_db: -12.0,
            },
        ]);
    }
    for filter in filters {
        for freq_hz in TEST_FREQUENCIES {
            let designed = designed_db(&filter, freq_hz);
            let measured = measured_db(filter.clone(), freq_hz);
            assert!(
                (measured - designed).abs() < 0.5,
                "{filter:?} at {freq_hz} Hz: {measured} dB, designed {designed} dB"
            );
        }
    }
}

/// Values anyone can check by hand, in case the design formulas above are wrong.
#[test]
fn the_filters_have_the_textbook_gains() {
    let q = FRAC_1_SQRT_2;
    let high_pass = Biquad::HighPass { freq_hz: 400.0, q };
    let low_pass = Biquad::LowPass { freq_hz: 400.0, q };
    let peaking = Biquad::Peaking {
        freq_hz: 1_000.0,
        q: 2.0,
        gain_db: 9.0,
    };
    for (filter, freq_hz, db) in [
        (&high_pass, 400.0, -3.0),
        (&high_pass, 100.0, -24.1),
        (&high_pass, 8_000.0, 0.0),
        (&low_pass, 400.0, -3.0),
        (&low_pass, 1_600.0, -24.1),
        (&low_pass, 20.0, 0.0),
        (&peaking, 1_000.0, 9.0),
        (&peaking, 20.0, 0.0),
        (&peaking, 20_000.0, 0.0),
    ] {
        assert_abs_diff_eq!(measured_db(filter.clone(), freq_hz), db, epsilon = 0.1);
    }
}

#[test]
fn the_laptop_loses_both_ends_and_has_a_bump() {
    for (freq_hz, db) in [
        (100.0, -24.0),
        (400.0, -3.0),
        (1_000.0, 0.0),
        (3_000.0, 6.0),
        (12_000.0, -3.0),
    ] {
        assert_abs_diff_eq!(measured_db(LaptopResponse, freq_hz), db, epsilon = 0.5);
    }
    // Digital filters fall faster than their analogue models close to 24 kHz.
    assert!(measured_db(LaptopResponse, 20_000.0) < -20.0);
}

#[test]
fn the_filters_start_anew_on_every_run_and_keep_the_length() {
    let mut channel = Channel::new(SEED).then(LaptopResponse);
    let input = tone(1_000.0, 0.5, 500);
    let first = channel.run(&input);
    assert_eq!(channel.run(&input), first);
    assert_eq!(channel.run(&[]), []);
    assert_eq!(channel.run(&[0.0; 9]), [0.0; 9]);
}

#[test]
fn impossible_settings_and_broken_samples_stay_visible() {
    let run = |filter: &Biquad, input: &[f32]| Channel::new(SEED).then(filter.clone()).run(input);
    let all = |freq_hz, q, gain_db| {
        [
            Biquad::HighPass { freq_hz, q },
            Biquad::LowPass { freq_hz, q },
            Biquad::Peaking {
                freq_hz,
                q,
                gain_db,
            },
        ]
    };
    for bad in [0.0, -1.0, f64::NAN] {
        for filter in all(bad, 1.0, 0.0).iter().chain(&all(1_000.0, bad, 0.0)) {
            assert!(run(filter, &[0.0; 3]).iter().all(|y| y.is_nan()));
        }
    }
    for freq_hz in [24_000.0, f64::INFINITY] {
        for filter in all(freq_hz, 1.0, 0.0) {
            assert!(run(&filter, &[0.0; 3]).iter().all(|y| y.is_nan()));
        }
    }
    for gain_db in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e9] {
        let [_, _, peaking] = all(1_000.0, 1.0, gain_db);
        assert!(run(&peaking, &[0.0; 3]).iter().all(|y| y.is_nan()));
    }

    for filter in all(1_000.0, 1.0, 6.0) {
        for broken in [f32::NAN, f32::INFINITY] {
            let output = run(&filter, &[0.5, broken, 0.5, 0.0, 0.0]);
            assert!(output[0].is_finite());
            assert!(output[1..].iter().all(|y| !y.is_finite()), "{output:?}");
        }
    }
}

/// Like the test of the same kind for the other stages: CI compares the bits on every system.
#[test]
fn the_response_has_the_same_bits_on_every_system() {
    let input: Vec<f32> = (0..20_000_u32)
        .map(|n| (n * 37 % 101) as f32 / 128.0 - 0.39)
        .collect();
    let output = Channel::new(SEED).then(LaptopResponse).run(&input);
    assert_eq!(fingerprint(&output), 10_323_972_362_474_458_968);
}
