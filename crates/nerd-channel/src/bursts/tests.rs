//! Tests of the bursts.

use approx::assert_abs_diff_eq;

use super::Bursts;
use crate::Channel;

const SEED: u64 = 24;
/// Twenty seconds at 48 000 samples per second.
const LEN: usize = 960_000;

fn bursts(rate_hz: f64, duration_ms: f64, level_db: f64) -> Bursts {
    Bursts {
        rate_hz,
        duration_ms,
        level_db,
    }
}

fn heard(seed: u64, stage: Bursts, input: &[f32]) -> Vec<f32> {
    Channel::new(seed).then(stage).run(input)
}

/// Where each run of sound in a silent input starts and how long it is.
fn runs(samples: &[f32]) -> Vec<(usize, usize)> {
    let mut start = 0;
    let mut found = Vec::new();
    for run in samples.chunk_by(|&a, &b| (a == 0.0) == (b == 0.0)) {
        if run[0] != 0.0 {
            found.push((start, run.len()));
        }
        start += run.len();
    }
    found
}

#[test]
fn the_number_of_bursts_matches_the_rate() {
    for (rate_hz, count) in [(0.5, 10), (2.0, 40), (10.0, 200)] {
        let found = runs(&heard(SEED, bursts(rate_hz, 20.0, -6.0), &vec![0.0; LEN]));
        assert_eq!(found.len(), count, "at {rate_hz} Hz");
        assert!(found.iter().all(|&(_, len)| len == 960));
    }
}

#[test]
fn a_fraction_of_a_burst_appears_in_that_share_of_the_seeds() {
    // A quarter of a burst is expected in half a second.
    let with_burst = (0..400)
        .filter(|&seed| {
            let out = heard(seed, bursts(0.5, 1.0, 0.0), &[0.0; 24_000]);
            !runs(&out).is_empty()
        })
        .count();
    assert!((70..=130).contains(&with_burst), "{with_burst} of 400");
}

#[test]
fn a_burst_starts_at_its_level_and_fades_by_20_db() {
    let found = heard(SEED, bursts(20.0, 40.0, -12.0), &vec![0.0; LEN]);
    let runs = runs(&found);
    let rms = |from: usize| {
        let squares = runs
            .iter()
            .flat_map(|&(start, _)| &found[start + from..start + from + 96])
            .map(|&x| f64::from(x).powi(2));
        (squares.sum::<f64>() / (96 * runs.len()) as f64).sqrt()
    };
    let db = |x: f64| 20.0 * x.log10();
    // The first and the last 2 ms of 40: 0.5 dB and 19.5 dB down on average.
    assert_abs_diff_eq!(db(rms(0)), -12.5, epsilon = 0.3);
    assert_abs_diff_eq!(db(rms(1_920 - 96)), -31.5, epsilon = 0.3);
}

#[test]
fn bursts_are_added_to_the_signal_and_their_places_follow_the_seed() {
    let input = vec![0.25; LEN];
    let stage = bursts(1.0, 10.0, -6.0);
    let out = heard(SEED, stage.clone(), &input);
    let changed = out.iter().zip(&input).filter(|(y, x)| y != x).count();
    assert_eq!((out.len(), changed), (LEN, 20 * 480));
    assert_eq!(out, heard(SEED, stage.clone(), &input));
    assert_ne!(out, heard(SEED + 1, stage, &input));
}

#[test]
fn a_burst_longer_than_its_slot_still_starts_at_a_random_place() {
    let starts: std::collections::BTreeSet<_> = (0..5)
        .map(|seed| runs(&heard(seed, bursts(1.0, 1_500.0, 0.0), &[0.0; 48_000]))[0].0)
        .collect();
    assert_eq!(starts.len(), 5, "{starts:?}");
}

#[test]
fn extreme_and_broken_settings() {
    let input = [0.25; 4_800];
    for stage in [
        bursts(0.0, 10.0, 0.0),
        bursts(-1.0, 10.0, 0.0),
        bursts(10.0, 0.0, 0.0),
        bursts(10.0, -1.0, 0.0),
        bursts(10.0, 10.0, f64::NEG_INFINITY),
    ] {
        assert_eq!(heard(SEED, stage, &input), input);
    }
    for stage in [
        bursts(f64::NAN, 10.0, 0.0),
        bursts(1.0, f64::NAN, 0.0),
        bursts(1.0, 10.0, f64::NAN),
    ] {
        assert!(heard(SEED, stage, &input).iter().all(|x| x.is_nan()));
    }
    let huge = bursts(f64::INFINITY, f64::INFINITY, 0.0);
    for len in [0, 1, 4_800] {
        let out = heard(SEED, huge.clone(), &input[..len]);
        assert_eq!(out.len(), len);
        assert!(out.iter().all(|x| x.is_finite()));
    }
}
