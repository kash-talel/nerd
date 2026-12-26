//! Sample tests for the conventions in `docs/testing/README.md`: a seeded RNG, a property test, a
//! float comparison and a snapshot. Copy their shape; they test nothing on the air.

use approx::assert_abs_diff_eq;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

const SNAPSHOT_SEED: u64 = 14;
const PROPTEST_SEED: u64 = 0x6E65_7264;

fn seeded_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    ChaCha8Rng::seed_from_u64(seed).fill_bytes(&mut bytes);
    bytes
}

#[test]
fn seeded_bytes_snapshot() {
    let lines: Vec<String> = seeded_bytes(SNAPSHOT_SEED, 64)
        .chunks(16)
        .map(|line| line.iter().map(|b| format!("{b:02x}")).collect())
        .collect();
    insta::assert_snapshot!(lines.join("\n"));
}

#[test]
fn float_comparison_states_its_tolerance() {
    let sum: f64 = std::iter::repeat_n(0.1, 10).sum();
    assert_abs_diff_eq!(sum, 1.0, epsilon = 1e-12);
}

proptest! {
    // Only the seed is fixed here. `PROPTEST_*` variables still override every field.
    #![proptest_config(ProptestConfig {
        rng_seed: RngSeed::Fixed(PROPTEST_SEED),
        ..ProptestConfig::default()
    })]

    #[test]
    fn a_seed_fixes_the_stream(seed: u64, len in 0_usize..256, extra in 0_usize..256) {
        // A shorter read is a prefix of a longer one from the same seed.
        let long = seeded_bytes(seed, len + extra);
        let short = seeded_bytes(seed, len);
        prop_assert_eq!(&long[..len], &short[..]);
    }
}
