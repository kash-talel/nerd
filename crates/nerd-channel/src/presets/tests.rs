//! Tests of the presets.

use super::{ALL, hostile};
use crate::tests::{fingerprint, tone};

const SEED: u64 = 24;

#[test]
fn every_preset_is_deterministic_per_seed() {
    let input = tone(2_000.0, 0.5, 24_000);
    for (name, preset) in ALL {
        let mut channel = preset(SEED);
        let out = channel.run(&input);
        assert!(out.iter().all(|x| x.is_finite()), "{name}");
        assert_eq!(out, channel.run(&input), "{name} run again");
        assert_eq!(out, preset(SEED).run(&input), "{name} built again");
        assert_ne!(out, preset(SEED + 1).run(&input), "{name} other seed");
    }
}

#[test]
fn no_preset_exceeds_full_scale() {
    // The quiet input makes the gain control of `hostile` turn up before a burst arrives.
    for amplitude in [0.02, 0.9] {
        let input = tone(2_000.0, amplitude, 48_000);
        for (name, preset) in ALL {
            for seed in 0..2 {
                let out = preset(seed).run(&input);
                assert!(out.iter().all(|x| x.abs() <= 1.0), "{name}, seed {seed}");
            }
        }
    }
}

#[test]
fn every_preset_leaves_an_empty_input_without_nan() {
    for (name, preset) in ALL {
        assert!(
            preset(SEED).run(&[]).iter().all(|x| x.is_finite()),
            "{name}"
        );
    }
}

/// The hardest preset holds the new stages, so CI compares their bits across the three systems.
#[test]
fn the_hostile_preset_gives_the_same_bits_on_every_system() {
    let input: Vec<f32> = (0..96_000_u32)
        .map(|n| (n * 37 % 101) as f32 / 128.0 - 0.39)
        .collect();
    let out = hostile(SEED).run(&input);
    assert_eq!(
        fingerprint(&out),
        16_580_419_960_587_184_324,
        "length {}",
        out.len()
    );
}
