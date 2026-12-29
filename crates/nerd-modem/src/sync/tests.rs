//! The chirps against the formula of the Air Book, and finding them in noise, rooms and other sounds.

use std::f64::consts::PI;

use approx::assert_abs_diff_eq;
use nerd_channel::{Awgn, Bursts, Channel, Gain, Offset, presets};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

use super::*;
use crate::modulate;
use crate::modulate::symbols_from_bytes;

const AUDIBLE: Profile = Profile::AUDIBLE;
const CHIRP_LEN: usize = 9_600;
const BODY_SEED: u64 = 281;
const HISS_SEED: u64 = 282;
const BURST_SEED: u64 = 283;
const SPEECH_SEED: u64 = 284;
const PROPTEST_SEED: u64 = 0x6E65_7264;

/// Ten minutes.
const LONG: usize = 600 * 48_000;

/// How far off the start may be under the presets `office` and `echoey_kitchen`, in samples.
const ROOM_TOLERANCE: f64 = 2.0;

fn detect(samples: &[f32]) -> Option<SyncPoint> {
    Detector::new(&AUDIBLE).detect(samples)
}

fn chirp() -> Vec<f32> {
    render(&AUDIBLE.lead_in, &AUDIBLE)
}

/// A whole message, except that its bytes are random.
fn message(seed: u64, symbols: usize) -> Vec<f32> {
    let mut bytes = vec![0; 2 * symbols];
    ChaCha8Rng::seed_from_u64(seed).fill_bytes(&mut bytes);
    [
        lead_in(&AUDIBLE),
        modulate::render(&symbols_from_bytes(&bytes), &AUDIBLE),
        lead_out(&AUDIBLE),
    ]
    .concat()
}

/// How far `found` is from the true start, in samples.
fn error(found: SyncPoint, start: f64) -> f64 {
    found.sample_index as f64 + found.fractional_offset - start
}

/// Uniform in [0, 1).
fn uniform(rng: &mut ChaCha8Rng) -> f64 {
    f64::from(rng.next_u32()) / 4_294_967_296.0
}

#[test]
fn chirps_follow_the_formula() {
    // Written with the literal numbers of the Air Book, not with the profile.
    let check = |samples: &[f32], len: usize, f0: f64, f1: f64, seconds: f64| {
        for (n, &x) in samples[..len].iter().enumerate() {
            let edge = n.min(len - 1 - n);
            let gain = if edge < 192 {
                0.5 * (1.0 - (PI * (edge as f64 + 0.5) / 192.0).cos())
            } else {
                1.0
            };
            let t = n as f64 / 48_000.0;
            let phase = 2.0 * PI * (f0 * t + (f1 - f0) * t * t / (2.0 * seconds));
            assert_abs_diff_eq!(f64::from(x), gain * 0.8 * phase.sin(), epsilon = 1e-6);
            assert!(x.abs() <= 0.8);
        }
    };
    let start = lead_in(&AUDIBLE);
    assert_eq!(start.len(), 12_000);
    check(&start, 9_600, 1_500.0, 5_000.0, 0.2);
    assert!(start[9_600..].iter().all(|&x| x == 0.0));
    let end = lead_out(&AUDIBLE);
    assert_eq!(end.len(), 4_800);
    check(&end, 4_800, 5_000.0, 1_500.0, 0.1);
}

proptest! {
    // Each case searches up to 2.5 s of sound, so fewer than the usual 256.
    #![proptest_config(ProptestConfig {
        cases: 64,
        rng_seed: RngSeed::Fixed(PROPTEST_SEED),
        ..ProptestConfig::default()
    })]

    /// The offsets go beyond the end of the first block that the search looks at.
    #[test]
    fn finds_a_clean_chirp_at_any_offset(offset in 0_usize..100_000, after in 0_usize..20_000) {
        let samples = [vec![0.0; offset], chirp(), vec![0.0; after]].concat();
        let found = detect(&samples).unwrap();
        prop_assert_eq!(found.sample_index, offset);
        prop_assert!(found.fractional_offset.abs() < 0.05);
    }
}

#[test]
fn finds_the_start_between_two_samples() {
    for late in [-0.4, -0.25, 0.1, 0.3, 0.45] {
        // The formula of the chirp at moments between the samples. The ramps hide its edges.
        let samples: Vec<f32> = (0..20_000)
            .map(|n| {
                let n = f64::from(n) - 5_000.0 - late;
                if !(0.0..=9_599.0).contains(&n) {
                    return 0.0;
                }
                let t = n / 48_000.0;
                let edge = n.min(9_599.0 - n);
                let gain = 0.5 * (1.0 - (PI * (edge + 0.5).min(192.0) / 192.0).cos());
                (gain * 0.8 * (TAU * (1_500.0 * t + 8_750.0 * t * t)).sin()) as f32
            })
            .collect();
        let found = detect(&samples).unwrap();
        assert_eq!(found.sample_index, 5_000);
        assert_abs_diff_eq!(found.fractional_offset, late, epsilon = 0.05);
    }
}

#[test]
fn volume_and_polarity_do_not_matter() {
    for factor in [1.25, -0.8, 0.01, -0.000_1] {
        let samples: Vec<f32> = message(BODY_SEED, 4).iter().map(|x| factor * x).collect();
        assert_eq!(detect(&samples).unwrap().sample_index, 0, "{factor}");
    }
}

#[test]
fn finds_the_start_in_rooms() {
    // `office` stretches the time before the chirp too.
    for (name, preset, ppm) in [
        ("office", presets::office as presets::Preset, 20.0),
        ("echoey_kitchen", presets::echoey_kitchen, 0.0),
    ] {
        let mut worst = 0.0_f64;
        for seed in 0..60 {
            // The first stage of a preset draws the silence, so this draws the same one.
            let leading = Channel::new(seed)
                .then(Offset {
                    leading_silence: 0..=48_000,
                    trailing_silence: 0..=0,
                })
                .run(&[1.0])
                .len()
                - 1;
            let start = leading as f64 / (1.0 + ppm / 1e6);
            let found = detect(&preset(seed).run(&message(seed, 16))).unwrap();
            worst = worst.max((found.sample_index as f64 - start).abs());
        }
        println!("{name}: at most {worst:.2} samples off");
        assert!(worst <= ROOM_TOLERANCE, "{name}: {worst}");
    }
}

/// The chirp's energy is 9600 times its power (39.8 dB), but the envelope doubles the power of the noise
/// (3 dB) and not the peak. So at -16 dB SNR the peak stands about 20.8 dB above the floor, 2.8 dB above
/// the threshold.
#[test]
fn finds_99_percent_at_minus_16_db() {
    let detector = Detector::new(&AUDIBLE);
    let mut found = 0;
    for seed in 0..1_000 {
        // Quieter first, so that the noise stays within [-1, 1].
        let heard = Channel::new(seed)
            .then(Offset {
                leading_silence: 12_000..=12_000,
                trailing_silence: 6_000..=6_000,
            })
            .then(Gain { db: -20.0 })
            .then(Awgn { snr_db: -16.0 })
            .run(&chirp());
        if let Some(point) = detector.detect(&heard) {
            assert!(error(point, 12_000.0).abs() < 4.0, "{seed}: {point:?}");
            found += 1;
        }
    }
    println!("{found} of 1000");
    assert!(found >= 990, "{found}");
}

#[test]
fn no_false_alarm_in_10_minutes_of_hiss() {
    let mut rng = ChaCha8Rng::seed_from_u64(HISS_SEED);
    // The sum of four uniform values is close to a normal distribution.
    let hiss: Vec<f32> = (0..LONG)
        .map(|_| (0..4).map(|_| uniform(&mut rng) - 0.5).sum::<f64>() as f32 * 0.3)
        .collect();
    assert_eq!(detect(&hiss), None);
}

#[test]
fn no_false_alarm_in_10_minutes_of_bursts() {
    // Clicks, keys, cups and doors, in digital silence: without hiss, only they make the floor.
    let bursts = [
        (10.0, 3.0),
        (4.0, 15.0),
        (1.0, 40.0),
        (0.3, 150.0),
        (3.0, 1.0),
    ]
    .into_iter()
    .fold(vec![0.0; LONG / 5], |before, (rate_hz, duration_ms)| {
        let next = Channel::new(BURST_SEED)
            .then(Bursts {
                rate_hz,
                duration_ms,
                level_db: -10.0,
            })
            .run(&vec![0.0; LONG / 5]);
        assert_eq!(
            detect(&next),
            None,
            "{rate_hz} per second, {duration_ms} ms"
        );
        before.iter().zip(next).map(|(a, b)| a + b).collect()
    });
    assert_eq!(detect(&bursts), None);
}

/// Something with the features of speech that could fool the search: a buzz with many overtones, whose
/// pitch slides, shaped by four resonances that slide too; hisses; pauses; syllables of 0.1 to 0.3 s.
fn speech_like(seed: u64, len: usize) -> Vec<f32> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut samples = Vec::with_capacity(len);
    let (mut pitch, mut turn) = (150.0, 0.0);
    let mut resonances = [500.0, 1_500.0, 2_500.0, 3_500.0];
    let mut state = [[0.0; 2]; 4];
    while samples.len() < len {
        let syllable = 4_800 + rng.next_u32() % 9_600;
        // Of 8 syllables, 5 are voiced, 2 are hisses and 1 is a pause.
        let kind = rng.next_u32() % 8;
        let level = 0.05 + 0.3 * uniform(&mut rng);
        let next_pitch = 90.0 + 260.0 * uniform(&mut rng);
        let next_resonances = [
            (250.0, 600.0),
            (900.0, 1_500.0),
            (2_200.0, 900.0),
            (3_300.0, 1_000.0),
        ]
        .map(|(lowest, range)| lowest + range * uniform(&mut rng));
        for n in 0..syllable {
            let done = f64::from(n) / f64::from(syllable);
            let slide = |from: f64, to: f64| from + (to - from) * done;
            turn += slide(pitch, next_pitch) / 48_000.0;
            let pulse = if turn >= 1.0 { 1.0 } else { 0.0 };
            turn -= pulse;
            let source = match kind {
                0..5 => pulse,
                5 | 6 => 0.15 * (uniform(&mut rng) - 0.5),
                _ => 0.0,
            };
            let mut sum = 0.0;
            for (i, [last, before]) in state.iter_mut().enumerate() {
                let decay = (-PI * (60.0 + 40.0 * i as f64) / 48_000.0).exp();
                let hz = slide(resonances[i], next_resonances[i]);
                let new = 20.0 * (1.0 - decay) * source
                    + 2.0 * decay * (TAU * hz / 48_000.0).cos() * *last
                    - decay * decay * *before;
                (*before, *last) = (*last, new);
                sum += new;
            }
            samples.push((level * (PI * done).sin() * sum) as f32);
        }
        (pitch, resonances) = (next_pitch, next_resonances);
    }
    samples.truncate(len);
    samples
}

#[test]
fn no_false_alarm_in_10_minutes_of_speech_like_sound() {
    let speech = speech_like(SPEECH_SEED, LONG);
    let loudest = speech.iter().fold(0.0_f32, |max, x| max.max(x.abs()));
    assert!((0.1..=2.0).contains(&loudest), "{loudest}");
    assert_eq!(detect(&speech), None);
}

/// The receiver searches on after the chirp of a message that failed.
#[test]
fn the_rest_of_a_message_is_not_a_chirp() {
    // The longest message, then one tone combination over and over.
    let same = [
        modulate::render(&symbols_from_bytes(&[0; 100]), &AUDIBLE),
        lead_out(&AUDIBLE),
    ]
    .concat();
    assert_eq!(detect(&message(BODY_SEED, 400)[CHIRP_LEN..]), None);
    assert_eq!(detect(&same), None);

    // The next message is found.
    let first = message(BODY_SEED, 16);
    let both = [first.clone(), message(BODY_SEED + 1, 16)].concat();
    assert_eq!(detect(&both).unwrap().sample_index, 0);
    assert_eq!(
        detect(&both[CHIRP_LEN..]).unwrap().sample_index,
        first.len() - CHIRP_LEN
    );
}

#[test]
fn part_of_a_chirp_is_not_one() {
    let detector = Detector::new(&AUDIBLE);
    let silence = vec![0.0; CHIRP_LEN];
    for missing in (1..100).chain((100..CHIRP_LEN).step_by(97)) {
        let end_missing = [&silence, &chirp()[..CHIRP_LEN - missing]].concat();
        let start_missing = [&chirp()[missing..], &silence].concat();
        assert_eq!(detector.detect(&end_missing), None, "{missing}");
        assert_eq!(detector.detect(&start_missing), None, "{missing}");
    }
    assert_eq!(detector.detect(&chirp()).unwrap().sample_index, 0);
}

#[test]
fn nothing_is_found_in_nothing() {
    for len in [0, 1, CHIRP_LEN - 1, CHIRP_LEN, 200_000] {
        assert_eq!(detect(&vec![0.0; len]), None, "{len}");
        assert_eq!(detect(&vec![1.0; len]), None, "{len}");
    }
}

#[test]
fn samples_are_cleaned_first() {
    let with = |bad: f32| {
        let mut samples = [vec![0.0; 3_000], message(BODY_SEED, 4)].concat();
        samples[5_000..5_020].fill(bad);
        samples[1_000] = bad;
        detect(&samples)
    };
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(with(bad), with(0.0));
    }
    assert_eq!(with(f32::MAX), with(1.0));
    assert_eq!(with(f32::MIN), with(-1.0));
    assert_eq!(with(0.0).unwrap().sample_index, 3_000);
    for bad in [f32::NAN, f32::INFINITY, f32::MAX, f32::MIN] {
        assert_eq!(detect(&[bad; 30_000]), None);
    }
}

#[test]
fn unusual_profiles_do_not_panic() {
    for (sample_rate, len, ramp_len) in [
        (48_000, 0, 192),
        (48_000, 1, 192),
        (48_000, 10, 0),
        (0, 300, 192),
    ] {
        let profile = Profile {
            sample_rate,
            ramp_len,
            lead_in: Chirp {
                len,
                ..AUDIBLE.lead_in
            },
            ..AUDIBLE
        };
        let detector = Detector::new(&profile);
        for samples in [&[][..], &[0.5; 1], &[0.5; 2_000]] {
            if let Some(point) = detector.detect(samples) {
                assert!(point.sample_index + len <= samples.len());
            }
        }
    }
}

#[test]
fn parabola_top_is_near_the_higher_neighbour() {
    assert_abs_diff_eq!(parabola_top(1.0, 2.0, 1.0), 0.0, epsilon = 1e-12);
    // 5 - (x - 0.25)^2 at -1, 0 and 1.
    assert_abs_diff_eq!(parabola_top(3.4375, 4.9375, 4.4375), 0.25, epsilon = 1e-12);
    assert_abs_diff_eq!(parabola_top(2.0, 2.0, 1.0), -0.5, epsilon = 1e-12);
    assert_abs_diff_eq!(parabola_top(2.0, 2.0, 2.0), 0.0, epsilon = 1e-12);
}
