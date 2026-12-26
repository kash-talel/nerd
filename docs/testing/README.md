# Testing conventions

How to write tests for nerd. The goal is that a test gives the same result on every run and on
Windows, Linux and macOS. What has to be tested (loopback, vectors, fuzzing, property tests, TUI
snapshots) is listed in the "Testing" section of [`project-rules.md`](../../.claude/project-rules.md).

[`crates/nerd-channel/src/conventions.rs`](../../crates/nerd-channel/src/conventions.rs) has a
working example of each pattern below.

```sh
cargo test --workspace
```

## Tests never open audio devices

No test plays a sound or opens a microphone. Signal tests go through the channel simulator
(`nerd-channel`) or the WAV files in [`vectors/`](../../vectors/README.md). CI sets
`NERD_NO_DEVICES=1`, and device code must refuse to open a device when it is set. Over-the-air tests
are manual.

## Seeded randomness

Every random input in a test comes from `ChaCha8Rng` with a fixed seed:

```rust
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

const NOISE_SEED: u64 = 14;

let mut rng = ChaCha8Rng::seed_from_u64(NOISE_SEED);
```

- Put the seed in a named constant, or in the test name (`decodes_at_12_db_seed_7`), so a failure
  names the input that caused it.
- Never seed from the clock, the operating system or a thread-local generator (`rand::random`,
  `rand::rng`).
- Draw fixed-width integers (`u32`, `u64`, bytes), not `usize`, whose width differs between targets.
- A seeded generator is for tests only. Keys, nonces and codes in the program come from the
  operating system alone (rule S12 of the [security model](../spec/security-model.md)), so
  `rand_chacha` stays in `[dev-dependencies]` of any crate that handles secrets.

## Floats

- Never compare computed floats with `==`. Use `approx`: `assert_abs_diff_eq!` with `epsilon` for
  values near zero, `assert_relative_eq!` with `max_relative` for values of any size.
- Always write the tolerance, and pick it from what the number means (a tenth of a sample, 0.1 dB),
  not by loosening it until the test passes.
- `sin`, `ln`, `powf` and similar may differ in the last bits between operating systems. A seed fixes
  the random input, not these results, so never snapshot raw floats or compare them bit for bit.
- Round before a snapshot (`format!("{x:.3}")`) only if the value is nowhere near a rounding
  boundary; otherwise assert it with a tolerance instead.

## Property tests (`proptest`)

By default `proptest` picks a new random seed on every run. Fix it:

```rust
proptest! {
    #![proptest_config(ProptestConfig {
        rng_seed: RngSeed::Fixed(PROPTEST_SEED),
        ..ProptestConfig::default()
    })]

    #[test]
    fn round_trip(payload in proptest::collection::vec(any::<u8>(), 0..=560)) {
        // ...
    }
}
```

- **Case count:** CI runs the default, 256 cases per property.
- **Override:** `PROPTEST_CASES=10000 cargo test --workspace` runs a longer search. Write `cases` only
  when a property is too slow for 256, and say why.
- The `PROPTEST_*` variables win over the values in the code, `cases` and `with_cases` included. A
  long search therefore also lifts the limit of a slow property: name the test you want to run.
- With a fixed seed, more cases is how you search further. To try other inputs, set
  `PROPTEST_RNG_SEED` to another number for one run. CI sets no `PROPTEST_*` variable.
- When a property fails, `proptest` saves the case under `proptest-regressions/` (for a file in a
  `tests/` folder: next to it, as `<name>.proptest-regressions`). Commit that file with the fix, so
  the case is tried again on every run.

## Snapshots (`insta`)

`insta::assert_snapshot!` compares a value with the committed `.snap` file in the `snapshots/` folder
next to the test.

1. Run the tests. A new or changed snapshot fails the test and writes a `.snap.new` file.
2. Review it: `cargo insta review` shows each difference and asks to accept or reject it. Install
   the tool once with `cargo install cargo-insta --locked`.
3. Commit the `.snap` file with the code. `.snap.new` files are ignored by git.

[`.cargo/config.toml`](../../.cargo/config.toml) sets `INSTA_WORKSPACE_ROOT`, so a test binary built
in another worktree still reads the snapshots of the checkout it runs in. Keep it.

Accept a snapshot only after reading it: it is the expected result from then on. A snapshot must not
contain times, paths, addresses, `HashMap` iteration order or raw floats. It must never contain a
real secret, only made-up or published test values. TUI snapshots render with ratatui's
`TestBackend`, never a real terminal.

## Shared helpers

There is no `nerd-testkit` crate yet: seeding a generator takes one line, so nothing is worth sharing.
Helpers used by one crate go in a `#[cfg(test)]` module of that crate. Add `crates/nerd-testkit`
(`publish = false`, used only from `[dev-dependencies]`) when a second crate needs the same helper.
