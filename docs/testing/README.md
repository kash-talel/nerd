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

## Loopback suite

[`crates/nerd-modem/tests/loopback.rs`](../../crates/nerd-modem/tests/loopback.rs) runs the whole modem
against the channel presets: random body, frame, sound, channel, `Receiver`, body. Every row of its
tables names a preset, its noise and clock drift, a body length and the least share of the seeded trials
that must succeed. It has two tiers:

```sh
cargo test -p nerd-modem --test loopback                 # fast: 8 trials a row, part of every test run
cargo test -p nerd-modem --test loopback -- --ignored    # slow: 50 trials a row, some minutes
```

Run the slow tier after a change to the modem, the error correction or the channel simulator; CI does
not. A failing row prints each failed seed with a command that runs it alone and shows what the
receiver reported. In a POSIX shell:

```sh
NERD_LOOPBACK_TRIAL=office,20,20,48,3 cargo test -p nerd-modem --test loopback one_trial -- --nocapture
```

In PowerShell, set `$env:NERD_LOOPBACK_TRIAL = 'office,20,20,48,3'` first, and remove it afterwards.

The minima are regression floors, measured on this receiver. Do not lower one to make a change pass
without saying why in the pull request.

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
  `rand_chacha` stays in `[dev-dependencies]` of any crate that handles secrets. `nerd-channel`
  handles none and uses it as a dependency; other crates have it only as a development dependency.

## Floats

- Never compare computed floats with `==`. Use `approx`: `assert_abs_diff_eq!` with `epsilon` for
  values near zero, `assert_relative_eq!` with `max_relative` for values of any size.
- Always write the tolerance, and pick it from what the number means (a tenth of a sample, 0.1 dB),
  not by loosening it until the test passes.
- `sin`, `ln`, `powf` and similar may differ in the last bits between operating systems. A seed fixes
  the random input, not these results, so never snapshot raw floats or compare them bit for bit.
- The exception is the channel simulator. `nerd-channel` computes with `libm`, and rounds away the
  error of its FFT, so a seed gives the same bits on every system. Five tests hold it to fingerprints.
  A test signal that has to be bit-identical is made with `libm` or without such functions too.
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

## Fuzzing (`cargo-fuzz`)

Everything that parses bytes from the air or a file has a fuzz target (rule U10 of the
[security model](../spec/security-model.md)). The targets are in `fuzz/fuzz_targets/`, a workspace of
its own that `cargo test --workspace` does not see:

| Target | Input | Checks |
|---|---|---|
| `rs_decode` | n, k, a received word | the result is a codeword close enough to the word, or the word is unchanged; (n − k) / 2 errors are always repaired |
| `rs_erasures` | n, k, an erasure list, a word | the same with marks, 2·errors + marks ≤ n − k, and bad lists are rejected; damage within that limit is always repaired |
| `circ_decode` | body length, received bytes, doubts | a body of that length or an error; doubts never cost a body; a burst of 2 bytes per C1 codeword is always repaired |
| `frame` | 8 header bytes, received bytes, confidences | a header is accepted exactly if all its fields are valid, and never asks for more than the cap; a body of the length in the header or an error; a low confidence never costs a body |
| `wav_read` | a WAV file | at most 1 s of samples or an error; accepted samples survive writing and reading again bit for bit |
| `demodulate` | where a symbol starts, samples of any value | four half bytes for each symbol, confidences within their range; an error if the samples end too early |
| `detect` | how much silence comes first, samples of any value | a chirp that is found lies inside the recording and reaches the threshold |
| `receiver_audio` | the length of the pieces, samples of any value, alone and on top of a message | the pieces do not change the events; no header claims more than the cap; a body has the claimed length |

The byte layout of each codec input is in [`fuzz/src/lib.rs`](../../fuzz/src/lib.rs).

`cargo-fuzz` needs a nightly toolchain and a C++ compiler. It does not build with the Windows GNU
toolchain: on Windows, use WSL or a Linux container. Install the versions that CI uses (the `fuzz` job
in [`ci.yml`](../../.github/workflows/ci.yml)):

```sh
rustup toolchain install nightly-2026-12-01
cargo install cargo-fuzz --locked --version 0.13.2
```

Then, from the root of the repository:

```sh
# Valid codewords to start from, written to fuzz/corpus/ (ignored by git).
cargo +nightly-2026-12-01 run --manifest-path fuzz/Cargo.toml --example seed_corpus
# One target for 60 seconds. Without -max_total_time it runs until it finds a crash.
cargo +nightly-2026-12-01 fuzz run rs_decode -- -max_total_time=60 -timeout=10
```

CI runs every target for 60 s on each pull request and push to `main`, and keeps the corpus between
runs. A branch can read the corpus of `main`, not that of another branch.

### From a crash to a regression test

A crash, a failed check or an input that takes longer than `-timeout` is written to
`fuzz/artifacts/<target>/`. In CI, download the `fuzz-crashes` artifact of the failed run.

1. Run the input again: `cargo +nightly-2026-12-01 fuzz run <target> <file>`. The panic message and
   the stack trace say which check failed.
2. Make it smaller: `cargo +nightly-2026-12-01 fuzz tmin <target> <file>`.
3. Print its bytes with `od -An -v -tx1 <file>` and split them as the layout in `fuzz/src/lib.rs`
   says. Each target also tries a second form of its input (a word cut or filled to n bytes, a cleaned
   erasure list, a body length in range), so take the values of the call that failed.
4. Write a test in the decoder's crate, next to the code that failed, with those values. It must fail
   before the fix and pass after it. `cargo test --workspace` then runs it everywhere, without nightly.
5. Fix the decoder, not the target, unless the target's check itself is wrong.

## Shared helpers

There is no `nerd-testkit` crate yet: seeding a generator takes one line, so nothing is worth sharing.
Helpers used by one crate go in a `#[cfg(test)]` module of that crate. Add `crates/nerd-testkit`
(`publish = false`, used only from `[dev-dependencies]`) when a second crate needs the same helper.
