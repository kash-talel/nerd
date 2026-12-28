//! Round trips through the simulated channel, and input that no sender makes.

use nerd_channel::{Awgn, Channel, Gain, RoomEcho};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

use super::*;
use crate::modulate::{render, symbols_from_bytes};

const AUDIBLE: Profile = Profile::AUDIBLE;
const CLEAN_SEED: u64 = 311;
const NOISE_SEED: u64 = 312;
const CONFIDENCE_SEED: u64 = 313;
const TIMING_SEED: u64 = 314;
/// Each seed is another kitchen.
const KITCHEN_SEEDS: std::ops::RangeInclusive<u64> = 1..=4;

fn random_bytes(seed: u64, symbols: usize) -> Vec<u8> {
    let mut bytes = vec![0; 2 * symbols];
    ChaCha8Rng::seed_from_u64(seed).fill_bytes(&mut bytes);
    bytes
}

fn sound(bytes: &[u8], profile: &Profile) -> Vec<f32> {
    render(&symbols_from_bytes(bytes), profile)
}

/// Demodulates as many symbols as `bytes` has, back to back from sample `first` on.
fn listen(heard: &[f32], first: usize, bytes: &[u8], profile: &Profile) -> Vec<SoftSymbol> {
    let starts: Vec<usize> = (0..bytes.len() / 2)
        .map(|s| first + s * profile.symbol_len())
        .collect();
    demodulate(heard, &starts, profile).unwrap()
}

/// A recording with noise that is stronger than the sound. It is 20 dB quieter than what was sent, so
/// that the noise stays within [-1, 1]. At full volume it would be clipped, which costs symbols too.
fn in_noise(seed: u64, snr_db: f64, sent: &[f32]) -> Vec<f32> {
    let heard = Channel::new(seed)
        .then(Gain { db: -20.0 })
        .then(Awgn { snr_db })
        .run(sent);
    assert!(heard.iter().all(|x| x.abs() < 1.0));
    heard
}

/// How many symbols have at least one wrong half byte.
fn symbol_errors(symbols: &[SoftSymbol], bytes: &[u8]) -> usize {
    assert_eq!(symbols.len(), bytes.len() / 2);
    symbols
        .iter()
        .zip(bytes.chunks(2))
        .filter(|(symbol, sent)| symbol.bytes() != **sent)
        .count()
}

#[test]
fn clean_round_trip_of_10_000_symbols() {
    let bytes = random_bytes(CLEAN_SEED, 10_000);
    let symbols = listen(&sound(&bytes, &AUDIBLE), 0, &bytes, &AUDIBLE);
    assert_eq!(symbol_errors(&symbols, &bytes), 0);
    let lowest = symbols
        .iter()
        .flat_map(|symbol| symbol.confidence)
        .fold(MAX_CONFIDENCE, f64::min);
    assert!(lowest > 10.0, "{lowest}");
}

/// At -12 dB SNR, the power of the right tone is E = 240 / 10^1.2 = 15.1 times that of the noise on
/// any other. A wrong tone is louder with probability exp(-E / 2) / 2, and there are 15 in each of 4
/// sub-bands, so at most 1.6 % of the symbols are wrong. The rest up to 2 % is for chance and for what
/// neighbouring tones leak into each other.
#[test]
fn few_symbol_errors_at_minus_12_db() {
    let bytes = random_bytes(NOISE_SEED, 4_000);
    let heard = in_noise(NOISE_SEED, -12.0, &sound(&bytes, &AUDIBLE));
    let errors = symbol_errors(&listen(&heard, 0, &bytes, &AUDIBLE), &bytes);
    println!("{errors} of 4000 symbols are wrong");
    // Not zero, or the test would say nothing about the noise.
    assert!((1..=80).contains(&errors), "{errors}");
}

#[test]
fn no_symbol_errors_at_minus_6_db() {
    let bytes = random_bytes(NOISE_SEED, 1_000);
    let heard = in_noise(NOISE_SEED, -6.0, &sound(&bytes, &AUDIBLE));
    assert_eq!(
        symbol_errors(&listen(&heard, 0, &bytes, &AUDIBLE), &bytes),
        0
    );
}

#[test]
fn wrong_half_bytes_have_a_lower_confidence() {
    let bytes = random_bytes(CONFIDENCE_SEED, 2_000);
    let heard = in_noise(CONFIDENCE_SEED, -15.0, &sound(&bytes, &AUDIBLE));
    let (mut right, mut wrong) = (Vec::new(), Vec::new());
    for (symbol, sent) in listen(&heard, 0, &bytes, &AUDIBLE)
        .iter()
        .zip(bytes.chunks(2))
    {
        let sent = [sent[0] >> 4, sent[0] & 0x0F, sent[1] >> 4, sent[1] & 0x0F];
        for ((nibble, sent), confidence) in symbol.nibbles.iter().zip(sent).zip(symbol.confidence) {
            if *nibble == sent {
                right.push(confidence);
            } else {
                wrong.push(confidence);
            }
        }
    }
    assert!(wrong.len() >= 300, "{}", wrong.len());

    let median = |values: &mut Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    };
    let (median_right, median_wrong) = (median(&mut right), median(&mut wrong));
    // Of all pairs of a right and a wrong half byte, the share in which the right one is more certain.
    // It would be one half if the confidence said nothing.
    let ordered: usize = wrong
        .iter()
        .map(|w| right.len() - right.partition_point(|r| r <= w))
        .sum();
    let share = ordered as f64 / (right.len() * wrong.len()) as f64;
    println!(
        "{} right, median {median_right:.2}; {} wrong, median {median_wrong:.2}; share {share:.3}",
        right.len(),
        wrong.len()
    );
    assert!(median_right > 1.5 * median_wrong);
    assert!(share > 0.8, "{share}");
}

#[test]
fn alternating_grids_help_in_a_kitchen() {
    let single_grid = Profile {
        odd_offset_hz: 0.0,
        ..AUDIBLE
    };
    let errors = |profile: &Profile| -> usize {
        KITCHEN_SEEDS
            .map(|seed| {
                let bytes = random_bytes(seed, 400);
                let heard = Channel::new(seed)
                    .then(RoomEcho::kitchen())
                    .run(&sound(&bytes, profile));
                symbol_errors(&listen(&heard, 0, &bytes, profile), &bytes)
            })
            .sum()
    };
    let (alternating, single) = (errors(&AUDIBLE), errors(&single_grid));
    println!("wrong of 1600: {alternating} with two grids, {single} with one");
    assert!(2 * alternating < single, "{alternating} and {single}");
}

#[test]
fn starts_may_be_2_ms_off() {
    let bytes = random_bytes(TIMING_SEED, 200);
    let heard = [vec![0.0; 1_000], sound(&bytes, &AUDIBLE)].concat();
    for first in [904, 1_000, 1_096] {
        let symbols = listen(&heard, first, &bytes, &AUDIBLE);
        assert_eq!(symbol_errors(&symbols, &bytes), 0, "{first}");
    }
}

#[test]
fn sound_in_the_guard_changes_nothing() {
    let bytes = random_bytes(TIMING_SEED, 4);
    let quiet = sound(&bytes, &AUDIBLE);
    let mut noisy = quiet.clone();
    for symbol in noisy.chunks_mut(AUDIBLE.symbol_len()) {
        symbol[AUDIBLE.tone_len..].fill(1.0);
    }
    assert_eq!(
        listen(&noisy, 0, &bytes, &AUDIBLE),
        listen(&quiet, 0, &bytes, &AUDIBLE)
    );
}

#[test]
fn audio_that_ends_early_is_an_error() {
    let samples = sound(&[0x6E, 0x64, 0x01, 0x01], &AUDIBLE);
    let last_guard = 2_400 + 1_920;
    assert!(demodulate(&samples[..last_guard], &[0, 2_400], &AUDIBLE).is_ok());
    assert_eq!(
        demodulate(&samples[..last_guard - 1], &[0, 2_400], &AUDIBLE),
        Err(AudioTooShort { symbol: 1 })
    );
    for start in [samples.len(), usize::MAX - 5, usize::MAX] {
        assert_eq!(
            demodulate(&samples, &[start], &AUDIBLE),
            Err(AudioTooShort { symbol: 0 })
        );
    }
    assert_eq!(demodulate(&[], &[], &AUDIBLE), Ok(Vec::new()));
}

#[test]
fn silence_is_a_guess() {
    let symbols = demodulate(&[0.0; 1_920], &[0], &AUDIBLE).unwrap();
    assert_eq!(symbols[0].confidence, [1.0; SUB_BANDS]);
}

#[test]
fn choose_reports_the_ratio_to_the_second_loudest() {
    let mut powers = [1.0; 16];
    powers[3] = 4.0;
    powers[9] = 12.0;
    assert_eq!(choose(powers), (9, 3.0));
    powers.reverse();
    assert_eq!(choose(powers), (6, 3.0));

    assert_eq!(choose([5.0; 16]), (0, 1.0));
    let mut alone = [0.0; 16];
    alone[15] = f64::MIN_POSITIVE;
    assert_eq!(choose(alone), (15, MAX_CONFIDENCE));
}

#[test]
fn samples_are_cleaned_first() {
    let sent = sound(&[0x6E, 0x64], &AUDIBLE);
    let with = |bad: f32| {
        let mut samples = sent.clone();
        samples[500..520].fill(bad);
        demodulate(&samples, &[0], &AUDIBLE).unwrap()[0]
    };
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(with(bad), with(0.0));
    }
    assert_eq!(with(f32::MAX), with(1.0));
    assert_eq!(with(f32::MIN), with(-1.0));
    assert_eq!(with(0.0).bytes(), [0x6E, 0x64]);

    // Nothing but values that no microphone should deliver.
    for bad in [f32::NAN, f32::INFINITY, f32::MAX, f32::MIN] {
        let symbols = demodulate(&[bad; 4_320], &[0, 2_400], &AUDIBLE).unwrap();
        for symbol in symbols {
            assert!(symbol.nibbles.iter().all(|&nibble| nibble < 16));
            assert!(
                symbol
                    .confidence
                    .iter()
                    .all(|confidence| (1.0..=MAX_CONFIDENCE).contains(confidence))
            );
        }
    }
}

#[test]
fn unusual_profiles_do_not_panic() {
    for (sample_rate, tone_len, ramp_len) in [(48_000, 0, 192), (0, 300, 192), (48_000, 1, 0)] {
        let profile = Profile {
            sample_rate,
            tone_len,
            ramp_len,
            ..AUDIBLE
        };
        let symbols = demodulate(&[0.5; 300], &[0, 0], &profile).unwrap();
        assert!(
            symbols
                .iter()
                .all(|s| s.confidence.iter().all(|&c| c >= 1.0))
        );
    }
}
