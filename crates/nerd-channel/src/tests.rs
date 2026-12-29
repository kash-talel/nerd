//! Tests of the stages. Signals are sines at the air's peak level and silences of exact zeros.

use std::f64::consts::TAU;

use approx::assert_abs_diff_eq;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;

use crate::stages::active_power;
use crate::{Awgn, Channel, Clip, Gain, Mix, Offset, SAMPLE_RATE, Stage};

const SEED: u64 = 21;
/// Ten seconds at 48 000 samples per second.
const LONG: usize = 480_000;

fn sine(len: usize) -> Vec<f32> {
    (0..len)
        .map(|n| 0.8 * libm::sinf(n as f32 * std::f32::consts::TAU * 2_000.0 / 48_000.0 + 0.3))
        .collect()
}

fn mean_square(samples: impl ExactSizeIterator<Item = f64>) -> f64 {
    let len = samples.len() as f64;
    samples.map(|x| x * x).sum::<f64>() / len
}

/// A sine that starts at zero.
pub(crate) fn tone(freq_hz: f64, amplitude: f64, len: usize) -> Vec<f32> {
    (0..len)
        .map(|n| (amplitude * libm::sin(TAU * freq_hz * n as f64 / SAMPLE_RATE)) as f32)
        .collect()
}

/// The amplitude and the phase of the part of `samples` that has this frequency. Exact for a tone
/// with a whole number of periods.
pub(crate) fn phasor(samples: &[f32], freq_hz: f64) -> (f64, f64) {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, &x) in samples.iter().enumerate() {
        let (sin, cos) = (TAU * freq_hz * n as f64 / SAMPLE_RATE).sin_cos();
        re += f64::from(x) * sin;
        im += f64::from(x) * cos;
    }
    (2.0 * re.hypot(im) / samples.len() as f64, im.atan2(re))
}

/// The SNR of `output` against the clean `input` it was made from, over the samples in `active`.
fn measured_snr_db(input: &[f32], output: &[f32], active: std::ops::Range<usize>) -> f64 {
    let signal = mean_square(input[active].iter().map(|&x| f64::from(x)));
    // The noise is the same everywhere, so all of it is measured.
    let noise = mean_square(
        output
            .iter()
            .zip(input)
            .map(|(&y, &x)| f64::from(y) - f64::from(x)),
    );
    10.0 * (signal / noise).log10()
}

#[test]
fn awgn_reaches_the_target_snr() {
    let input = sine(LONG);
    for snr_db in [-10.0, 0.0, 12.0, 30.0] {
        let output = Channel::new(SEED).then(Awgn { snr_db }).run(&input);
        assert_abs_diff_eq!(
            measured_snr_db(&input, &output, 0..LONG),
            snr_db,
            epsilon = 0.5
        );
    }
}

#[test]
fn awgn_measures_the_signal_without_its_silences() {
    // Half of this is silence, which would read as 3 dB less power if it counted. It has a lead, a
    // 10 ms guard in the middle of the signal, and a tail.
    let mut input = vec![0.0; LONG / 2];
    input.extend(sine(LONG / 2));
    input.extend(vec![0.0; 480]);
    input.extend(sine(LONG / 2));
    input.extend(vec![0.0; LONG / 2]);
    assert_abs_diff_eq!(active_power(&input).unwrap_or(0.0), 0.32, epsilon = 0.001);

    let output = Channel::new(SEED).then(Awgn { snr_db: 10.0 }).run(&input);
    let first = LONG / 2..LONG;
    assert_abs_diff_eq!(measured_snr_db(&input, &output, first), 10.0, epsilon = 0.5);
}

#[test]
fn zero_crossings_count_and_a_quiet_tail_does_not() {
    // Every 3rd sample is zero, as where a tone crosses zero: single quiet samples are not silence.
    let sound: Vec<f32> = (0..4_800).map(|n| [0.0, 0.5, -0.5][n % 3]).collect();
    let expected = 0.25 * 2.0 / 3.0;
    assert_abs_diff_eq!(
        active_power(&sound).unwrap_or(0.0),
        expected,
        epsilon = 1e-9
    );

    // 66 dB below the peak, as at the end of an echo: silence, though not zero.
    let mut with_tail = sound;
    with_tail.extend(vec![0.000_25; 4_800]);
    assert_abs_diff_eq!(
        active_power(&with_tail).unwrap_or(0.0),
        expected,
        epsilon = 1e-9
    );
}

#[test]
fn awgn_noise_is_gaussian() {
    // With signal power 1 and 0 dB, the noise has a standard deviation of 1.
    let input = vec![1.0; LONG];
    let output = Channel::new(SEED).then(Awgn { snr_db: 0.0 }).run(&input);
    let noise: Vec<f64> = output.iter().map(|&y| f64::from(y) - 1.0).collect();
    let share = |limit: f64| noise.iter().filter(|z| z.abs() < limit).count() as f64 / LONG as f64;

    assert_abs_diff_eq!(noise.iter().sum::<f64>() / LONG as f64, 0.0, epsilon = 0.01);
    assert_abs_diff_eq!(share(1.0), 0.6827, epsilon = 0.005);
    assert_abs_diff_eq!(share(2.0), 0.9545, epsilon = 0.005);
    assert_abs_diff_eq!(share(3.0), 0.9973, epsilon = 0.001);
}

#[test]
fn awgn_leaves_an_input_without_sound_alone() {
    for input in [Vec::new(), vec![0.0; 1_000]] {
        let output = Channel::new(SEED).then(Awgn { snr_db: 10.0 }).run(&input);
        assert_eq!(output, input);
    }
}

#[test]
fn awgn_keeps_an_odd_length() {
    for len in [1, 2, 3, 101] {
        let output = Channel::new(SEED)
            .then(Awgn { snr_db: 10.0 })
            .run(&sine(len));
        assert_eq!(output.len(), len);
    }
}

#[test]
fn gain_is_in_amplitude_decibels() {
    let output = Channel::new(SEED)
        .then(Gain { db: -20.0 })
        .run(&[0.5, -0.8, 0.0]);
    for (y, expected) in output.iter().zip([0.05, -0.08, 0.0]) {
        assert_abs_diff_eq!(*y, expected, epsilon = 1e-7);
    }
}

#[test]
fn clip_flattens_the_peaks_only() {
    let input = [0.9, -0.9, 0.25, -0.25, 0.5];
    let clipped = |level| Channel::new(SEED).then(Clip { level }).run(&input);
    assert_eq!(clipped(0.5), [0.5, -0.5, 0.25, -0.25, 0.5]);
    for level in [0.0, -1.0, f32::NAN] {
        assert_eq!(clipped(level), [0.0; 5]);
    }
    let broken = Channel::new(SEED)
        .then(Clip { level: 0.5 })
        .run(&[f32::NAN]);
    assert!(broken[0].is_nan());
}

#[test]
fn offset_draws_both_silences_from_their_ranges() {
    let input = [0.5; 3];
    let mut leads = [false; 4];
    let mut tails = [false; 3];
    for seed in 0..200 {
        let output = Channel::new(seed)
            .then(Offset {
                leading_silence: 2..=5,
                trailing_silence: 0..=2,
            })
            .run(&input);
        let lead = output.iter().take_while(|&&x| x == 0.0).count();
        let tail = output.iter().rev().take_while(|&&x| x == 0.0).count();
        assert_eq!(output.len(), lead + input.len() + tail);
        assert_eq!(output[lead..lead + input.len()], input);
        leads[lead - 2] = true;
        tails[tail] = true;
    }
    assert_eq!((leads, tails), ([true; 4], [true; 3]));
}

#[test]
fn offset_takes_the_start_of_a_reversed_range_and_the_widest_range() {
    let mut rng = ChaCha8Rng::seed_from_u64(SEED);
    #[allow(clippy::reversed_empty_ranges)]
    let mut reversed = Offset {
        leading_silence: 3..=1,
        trailing_silence: 0..=0,
    };
    assert_eq!(reversed.process(&[1.0], &mut rng), [0.0, 0.0, 0.0, 1.0]);
    // The number of choices, 2^32, does not fit in a u32.
    assert!(crate::stages::draw(&(0..=u32::MAX), &mut rng) > 0);
}

#[test]
fn mix_adds_and_keeps_the_input_length() {
    let mixed = |signal: Vec<f32>| {
        Channel::new(SEED)
            .then(Mix { signal })
            .run(&[0.5, 0.25, 0.125])
    };
    assert_eq!(mixed(vec![0.25]), [0.75, 0.25, 0.125]);
    assert_eq!(mixed(vec![-0.5; 9]), [0.0, -0.25, -0.375]);
}

#[test]
fn stages_run_in_the_order_they_were_added() {
    let gain_then_clip = Channel::new(SEED)
        .then(Gain { db: 20.0 })
        .then(Clip { level: 1.0 })
        .run(&[0.5]);
    assert_eq!(gain_then_clip, [1.0]);
    assert_eq!(Channel::new(SEED).run(&[0.5]), [0.5]);
}

#[test]
fn a_stage_does_not_share_random_numbers_with_a_payload_of_the_same_seed() {
    let offset = Offset {
        leading_silence: 0..=1_000_000,
        trailing_silence: 0..=0,
    };
    let from_payload_stream = offset
        .clone()
        .process(&[], &mut ChaCha8Rng::seed_from_u64(SEED));
    let from_channel = Channel::new(SEED).then(offset).run(&[]);
    assert_ne!(from_channel.len(), from_payload_stream.len());
}

#[test]
fn a_stage_draws_from_its_own_stream() {
    let input = sine(64);
    let noisy = |first: Box<dyn Stage>| {
        let mut channel = Channel::new(SEED);
        channel.stages.push(first);
        channel.then(Awgn { snr_db: 0.0 }).run(&input)
    };
    // Both first stages pass the signal on as it is, but only the offset draws random numbers.
    let after_offset = noisy(Box::new(Offset {
        leading_silence: 0..=0,
        trailing_silence: 0..=0,
    }));
    assert_eq!(after_offset, noisy(Box::new(Gain { db: 0.0 })));

    // Two stages of one kind do not draw the same noise.
    let once = Channel::new(SEED).then(Awgn { snr_db: 0.0 }).run(&[1.0; 2]);
    let twice = Channel::new(SEED)
        .then(Awgn { snr_db: 0.0 })
        .then(Awgn { snr_db: 0.0 })
        .run(&[1.0; 2]);
    let first = [once[0] - 1.0, once[1] - 1.0];
    let second = [twice[0] - once[0], twice[1] - once[1]];
    // With one stream for both, the second noise would be the first one scaled.
    assert!((second[0] * first[1] - second[1] * first[0]).abs() > 1e-3);
}

/// FNV-1a over the bits of every sample: any difference in any bit changes it.
pub(crate) fn fingerprint(samples: &[f32]) -> u64 {
    samples
        .iter()
        .flat_map(|x| x.to_bits().to_le_bytes())
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Every stage, on an input made without any float function that differs between systems.
fn every_stage(seed: u64) -> Channel {
    let other: Vec<f32> = (0..1_000).map(|n| (n % 41) as f32 / 256.0).collect();
    Channel::new(seed)
        .then(Offset {
            leading_silence: 0..=2_000,
            trailing_silence: 0..=2_000,
        })
        .then(Gain { db: -3.7 })
        .then(Mix { signal: other })
        .then(Awgn { snr_db: 6.3 })
        .then(Clip { level: 0.45 })
}

/// The one place where floats are compared bit for bit: CI runs it on Windows, Linux and macOS
/// against the same number. It changes only when a stage changes what it computes.
#[test]
fn the_same_seed_gives_the_same_bits_on_every_system() {
    let input: Vec<f32> = (0..20_000_u32)
        .map(|n| (n * 37 % 101) as f32 / 128.0 - 0.39)
        .collect();
    let output = every_stage(SEED).run(&input);
    assert_eq!(
        fingerprint(&output),
        3_960_185_126_577_912_452,
        "length {}",
        output.len()
    );

    // Running the same channel again, or building it again, starts over.
    let mut channel = every_stage(SEED);
    assert_eq!(channel.run(&input), output);
    assert_eq!(channel.run(&input), output);
    assert_ne!(every_stage(SEED + 1).run(&input), output);
}
