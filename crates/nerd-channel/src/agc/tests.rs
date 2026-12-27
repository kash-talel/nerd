//! Tests of the automatic gain control.

use approx::assert_abs_diff_eq;

use super::Agc;
use crate::Channel;
use crate::tests::tone;

const SEED: u64 = 24;
/// One second at 48 000 samples per second.
const SECOND: usize = 48_000;

fn agc(attack_ms: f64, release_ms: f64, target_db: f64) -> Agc {
    Agc {
        attack_ms,
        release_ms,
        target_db,
    }
}

fn heard(stage: Agc, input: &[f32]) -> Vec<f32> {
    Channel::new(SEED).then(stage).run(input)
}

/// The RMS level of a 2000 Hz tone with this amplitude.
fn level_db(amplitude: f64) -> f64 {
    20.0 * (amplitude / 2.0_f64.sqrt()).log10()
}

fn rms_db(samples: &[f32]) -> f64 {
    let squares = samples.iter().map(|&x| f64::from(x).powi(2));
    10.0 * (squares.sum::<f64>() / samples.len() as f64).log10()
}

/// The gain over 10 ms that start at `at`.
fn gain_db(input: &[f32], output: &[f32], at: usize) -> f64 {
    rms_db(&output[at..at + 480]) - rms_db(&input[at..at + 480])
}

#[test]
fn the_gain_moves_toward_the_target_from_both_sides() {
    for amplitude in [0.05, 0.8] {
        let input = tone(2_000.0, amplitude, 3 * SECOND);
        let out = heard(agc(100.0, 100.0, -18.0), &input);
        assert_eq!(out.len(), input.len());
        assert_abs_diff_eq!(rms_db(&out[2 * SECOND..]), -18.0, epsilon = 0.3);
        // On the way there, each step is closer than the one before.
        let wanted = -18.0 - level_db(amplitude);
        let off = |at| (gain_db(&input, &out, at) - wanted).abs();
        assert!(off(0) > off(4_800) && off(4_800) > off(9_600));
    }
}

#[test]
fn attack_and_release_are_the_times_to_cover_63_percent() {
    // A loud second turns the gain down, a quiet one turns it up again.
    let mut input = tone(2_000.0, 0.8, SECOND);
    input.extend(tone(2_000.0, 0.08, SECOND));
    let out = heard(agc(50.0, 200.0, -18.0), &input);
    let loud = -18.0 - level_db(0.8);
    let quiet = -18.0 - level_db(0.08);
    // 50 ms after the start and 200 ms after the step, measured over the 10 ms around them.
    assert_abs_diff_eq!(gain_db(&input, &out, 2_160), loud * 0.632, epsilon = 0.6);
    // The 5 ms level detector takes about 10 ms to see the step.
    assert_abs_diff_eq!(
        gain_db(&input, &out, SECOND + 9_600 + 240),
        loud + (quiet - loud) * 0.632,
        epsilon = 1.0
    );
}

#[test]
fn a_pause_lifts_the_noise_but_by_30_db_at_most() {
    // Speech-loud, then faint hiss-like sound: the gain creeps up to its limit.
    let mut input = tone(2_000.0, 0.8, SECOND);
    input.extend(tone(2_000.0, 0.000_1, 2 * SECOND));
    let out = heard(agc(5.0, 200.0, -18.0), &input);
    assert_abs_diff_eq!(gain_db(&input, &out, 3 * SECOND - 480), 30.0, epsilon = 0.1);
    // Silence stays silence, whatever the gain.
    assert_eq!(heard(agc(5.0, 200.0, -18.0), &[0.0; 100]), [0.0; 100]);
}

#[test]
fn extreme_and_broken_settings() {
    let input = tone(2_000.0, 0.5, 4_800);
    let instant = heard(agc(0.0, 0.0, -18.0), &input);
    assert!(instant.iter().all(|x| x.is_finite()));
    let slow = heard(agc(f64::INFINITY, f64::INFINITY, -18.0), &input);
    assert_eq!(slow, input);
    for stage in [
        agc(-1.0, 1.0, -18.0),
        agc(1.0, f64::NAN, -18.0),
        agc(1.0, 1.0, f64::INFINITY),
        agc(1.0, 1.0, f64::NAN),
    ] {
        assert!(heard(stage, &input).iter().all(|x| x.is_nan()));
    }
    for broken in [f32::NAN, f32::INFINITY] {
        let out = heard(agc(5.0, 5.0, -18.0), &[0.5, broken, 0.5, 0.5]);
        assert!(out[0].is_finite());
        assert!(out[1..].iter().all(|x| !x.is_finite()));
    }
}
