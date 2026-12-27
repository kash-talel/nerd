//! Tests of the room echo.

use approx::{assert_abs_diff_eq, assert_relative_eq};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

use super::{
    EARLY_DELAYS, INPUT_BITS, RESPONSE_BITS, SAMPLE_RATE, convolve, convolve_whole, energy,
};
use crate::tests::fingerprint;
use crate::{Channel, RoomEcho};

const SEED: u64 = 22;

fn presets() -> [RoomEcho; 4] {
    [
        RoomEcho::dry(),
        RoomEcho::living_room(),
        RoomEcho::kitchen(),
        RoomEcho::bathroom(),
    ]
}

fn response(echo: &RoomEcho, seed: u64) -> Vec<f64> {
    echo.impulse_response(&mut ChaCha8Rng::seed_from_u64(seed))
}

/// Uniform values in [-1, 1).
fn random_signal(seed: u64, len: usize) -> Vec<f32> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    (0..len)
        .map(|_| rng.next_u32() as i32 as f32 / 2_147_483_648.0)
        .collect()
}

/// Whole numbers in [-limit, limit).
fn random_whole(seed: u64, len: usize, limit: f64) -> Vec<f64> {
    random_signal(seed, len)
        .iter()
        .map(|&x| (f64::from(x) * limit).round())
        .collect()
}

/// Output sample `n` by the definition of convolution, in integers.
fn direct_whole(input: &[f64], response: &[f64], n: usize) -> i64 {
    let first = n.saturating_sub(response.len() - 1);
    (first..=n.min(input.len() - 1))
        .map(|k| input[k] as i64 * response[n - k] as i64)
        .sum()
}

/// RT60 from the Schroeder curve: the energy still to come at each moment, in dB. A line is fitted
/// between 5 and 35 dB below the start and extended to 60 dB, as ISO 3382 does for its T30.
///
/// The curve starts after the early reflections: they and the direct sound are a step in it, not
/// part of the steady decay.
fn schroeder_rt60(response: &[f64]) -> f64 {
    let late = &response[*EARLY_DELAYS.end() as usize + 1..];
    let mut to_come = 0.0;
    let mut curve: Vec<f64> = late
        .iter()
        .rev()
        .map(|h| {
            to_come += h * h;
            to_come
        })
        .collect();
    curve.reverse();
    let points: Vec<(f64, f64)> = curve
        .iter()
        .enumerate()
        .map(|(n, e)| (n as f64 / SAMPLE_RATE, 10.0 * (e / curve[0]).log10()))
        .filter(|(_, db)| (-35.0..=-5.0).contains(db))
        .collect();

    let count = points.len() as f64;
    let mean_t = points.iter().map(|p| p.0).sum::<f64>() / count;
    let mean_db = points.iter().map(|p| p.1).sum::<f64>() / count;
    let covariance: f64 = points
        .iter()
        .map(|p| (p.0 - mean_t) * (p.1 - mean_db))
        .sum();
    let variance: f64 = points.iter().map(|p| (p.0 - mean_t).powi(2)).sum();
    -60.0 * variance / covariance
}

#[test]
fn the_energy_decays_with_the_requested_rt60() {
    let others = [0.25, 2.5].map(|rt60_s| RoomEcho {
        rt60_s,
        ..RoomEcho::living_room()
    });
    for echo in presets().iter().chain(&others) {
        for seed in 0..5 {
            let measured = schroeder_rt60(&response(echo, seed));
            assert_relative_eq!(measured, echo.rt60_s, max_relative = 0.1);
        }
    }
}

#[test]
fn the_response_has_energy_1_and_the_requested_direct_part() {
    for echo in presets() {
        let h = response(&echo, SEED);
        assert_abs_diff_eq!(energy(&h), 1.0, epsilon = 1e-9);
        let ratio_db = 10.0 * (h[0] * h[0] / energy(&h[1..])).log10();
        assert_abs_diff_eq!(ratio_db, echo.direct_to_reverb_db, epsilon = 1e-6);
    }
}

#[test]
fn early_reflections_stand_out_of_the_tail() {
    let count = |early_reflections| {
        let echo = RoomEcho {
            early_reflections,
            ..RoomEcho::kitchen()
        };
        let h = response(&echo, SEED);
        // Many times the size of the tail around them.
        let limit = 6.0 * (energy(&h[1_441..4_800]) / 3_359.0).sqrt();
        let loud: Vec<usize> = (1..h.len()).filter(|&n| h[n].abs() > limit).collect();
        assert!(loud.iter().all(|&n| EARLY_DELAYS.contains(&(n as u32))));
        loud.len()
    };
    assert_eq!([count(0), count(1), count(6)], [0, 1, 6]);
}

#[test]
fn fft_convolution_equals_direct_convolution() {
    // Lengths on both sides of a power of two, one block and many blocks, and either one longer.
    for (input_len, response_len) in [
        (1, 1),
        (1, 9),
        (9, 1),
        (7, 8),
        (100, 100),
        (1_000, 17),
        (129, 128),
        (17, 1_000),
        (2_049, 64),
    ] {
        let input = random_signal(SEED, input_len);
        let mut h: Vec<f64> = random_signal(SEED + 1, response_len)
            .iter()
            .map(|&x| f64::from(x))
            .collect();
        let norm = energy(&h).sqrt();
        h.iter_mut().for_each(|x| *x /= norm);

        let output = convolve(&input, &h);
        assert_eq!(output.len(), input_len + response_len - 1);
        for (n, &y) in output.iter().enumerate() {
            let direct: f64 = (0..input_len)
                .filter(|&k| (0..response_len).contains(&(n.wrapping_sub(k))))
                .map(|k| f64::from(input[k]) * h[n - k])
                .sum();
            // 100 dB below the input's peak.
            assert_abs_diff_eq!(f64::from(y), direct, epsilon = 1e-5);
        }
    }
}

/// The promise of identical bits rests on this: the FFT's error never reaches one half, even for the
/// longest response, at full level, for a tone, whose energy sits in one place of the spectrum, and
/// for the input that gives the largest output of all: the signs of the reversed response.
#[test]
fn convolution_of_whole_numbers_is_exact() {
    let full = libm::ldexp(1.0, INPUT_BITS);
    let tone: Vec<f64> = (0..150_000)
        .map(|n| (full * libm::sin(f64::from(n) * std::f64::consts::TAU / 24.0)).round())
        .collect();
    let longest = RoomEcho {
        rt60_s: 10.0,
        direct_to_reverb_db: f64::NEG_INFINITY,
        ..RoomEcho::bathroom()
    };
    for echo in [RoomEcho::dry(), RoomEcho::bathroom(), longest] {
        let h: Vec<f64> = response(&echo, SEED)
            .iter()
            .map(|x| (x * libm::ldexp(1.0, RESPONSE_BITS)).round())
            .collect();
        let largest = h.iter().rev().map(|x| full.copysign(*x)).collect();
        for input in [
            largest,
            random_whole(SEED, 150_000, full),
            vec![full; 150_000],
            tone.clone(),
        ] {
            let output = convolve_whole(&input, &h);
            // A direct sum for every sample would take minutes.
            let step = output.len() / 50;
            // The largest output of the first input is at the end of the response.
            let peak = h.len() - 1;
            for n in (0..output.len()).step_by(step).chain([peak]) {
                assert_eq!(output[n] as i64, direct_whole(&input, &h, n), "sample {n}");
            }
        }
    }
}

#[test]
fn a_click_comes_back_as_the_impulse_response() {
    let echo = RoomEcho::living_room();
    let mut channel_rng = ChaCha8Rng::seed_from_u64(SEED);
    channel_rng.set_stream(1);
    let expected = echo.impulse_response(&mut channel_rng);

    let output = Channel::new(SEED).then(echo).run(&[0.5]);
    assert_eq!(output.len(), expected.len());
    for (&y, h) in output.iter().zip(&expected) {
        assert_abs_diff_eq!(f64::from(y), 0.5 * h, epsilon = 1e-6);
    }
}

#[test]
fn an_input_of_any_level_keeps_its_echo() {
    let input = random_signal(SEED, 2_000);
    let run = |factor: f32| {
        let scaled: Vec<f32> = input.iter().map(|x| x * factor).collect();
        Channel::new(SEED).then(RoomEcho::dry()).run(&scaled)
    };
    let normal = run(1.0);
    // Powers of two, so that scaling is exact.
    for factor in [2.0_f32.powi(-60), 2.0_f32.powi(60)] {
        let expected: Vec<f32> = normal.iter().map(|y| y * factor).collect();
        assert_eq!(run(factor), expected);
    }
}

#[test]
fn inputs_without_sound_and_broken_inputs() {
    let run = |input: &[f32]| Channel::new(SEED).then(RoomEcho::dry()).run(input);
    // 0.15 s are 7200 samples.
    assert_eq!(run(&[]), []);
    assert_eq!(run(&[0.0; 10]), [0.0; 7_209]);
    for broken in [f32::NAN, f32::INFINITY] {
        let output = run(&[0.5, broken, 0.5]);
        assert_eq!(output.len(), 7_202);
        assert!(output.iter().all(|y| y.is_nan()));
    }
}

#[test]
fn extreme_settings_give_no_echo_or_a_finite_one() {
    let input = random_signal(SEED, 100);
    let with = |rt60_s, direct_to_reverb_db| {
        let echo = RoomEcho {
            rt60_s,
            direct_to_reverb_db,
            early_reflections: 4,
        };
        Channel::new(SEED).then(echo).run(&input)
    };
    for rt60_s in [0.0, -1.0, f64::NAN, f64::NEG_INFINITY, 1e-5] {
        assert_eq!(with(rt60_s, 0.0), input);
    }
    // Shorter than the delay of the first reflection, down to two samples.
    for rt60_s in [2.0 / SAMPLE_RATE, 0.000_5, 0.005] {
        assert!(with(rt60_s, 0.0).iter().all(|y| y.is_finite()));
    }
    // Direct sound alone, and none at all.
    let direct = with(0.1, f64::INFINITY);
    for (n, &y) in direct.iter().enumerate() {
        let expected = input.get(n).copied().unwrap_or(0.0);
        assert_abs_diff_eq!(y, expected, epsilon = 1e-5);
    }
    let reverb = with(0.1, f64::NEG_INFINITY);
    assert_abs_diff_eq!(reverb[0], 0.0, epsilon = 1e-9);
    assert!(reverb.iter().all(|y| y.is_finite()));

    let longest = RoomEcho {
        rt60_s: f64::INFINITY,
        ..RoomEcho::dry()
    };
    assert_eq!(response(&longest, SEED).len(), 480_000);
}

/// Like the test of the same kind for the other stages: CI compares the bits on every system.
#[test]
fn the_same_seed_gives_the_same_echo_on_every_system() {
    let input: Vec<f32> = (0..20_000_u32)
        .map(|n| (n * 37 % 101) as f32 / 128.0 - 0.39)
        .collect();
    let mut channel = Channel::new(SEED).then(RoomEcho::living_room());
    let output = channel.run(&input);
    assert_eq!(fingerprint(&output), 10_924_314_690_046_950_434);
    assert_eq!(channel.run(&input), output);
    let other_room = Channel::new(SEED + 1)
        .then(RoomEcho::living_room())
        .run(&input);
    assert_ne!(other_room, output);
}
