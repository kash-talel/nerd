# Project rules for the /issue agents (nerd.)

The `issue-worker` and `pr-reviewer` agents read this file first. It adds to the kit's rules and
never relaxes them.

## Testing
Most testing needs no audio hardware and must run in CI:
- **Loopback**: encode → simulated channel (noise, echo, clipping, dropped frames, clock drift) →
  decode. Every modulation or FEC change needs a loopback test at several SNRs.
- **Test vectors**: checked-in `.wav` files under `tests/vectors/` must always decode to the same
  bytes. Never regenerate a vector to make a test pass; a changed vector is a protocol change.
- **Fuzzing**: the frame parser and the FEC decoder have `cargo-fuzz` targets under `fuzz/`.
  Anything that parses bytes from the air gets a fuzz target.
- **Property tests** (`proptest`): any payload makes the full round trip.
- **TUI**: ratatui `TestBackend` + `insta` snapshots. Never drive a real terminal.
Never play sound through the owner's speakers or open their microphone in an unattended run.
Real over-the-air tests are manual only.

## Pre-approved
None.

## Specs
`docs/spec/protocol.md` (frame format, crypto, FEC, sync) and `docs/spec/handoff-v1.md` (how a
received secret is handed to another program, e.g. shush). The spec comes first: a change to the
format or the crypto starts as a spec change in the same PR.

## Skills
None installed yet. Name Rust, DSP or ratatui skills that would have helped on the `SKILLS:` line.

## Labels
`crypto`, `protocol`, `fec`, `dsp`, `tui`, `handoff`, `testing`.

## Environment
Plain `cargo` commands. `cargo` lives in `%USERPROFILE%\.cargo\bin`; verify.ps1 adds it to PATH
through `.claude/scripts/env.ps1` (dot-source that first if a shell cannot find `cargo`).

## Review checklist
- **Untrusted input**: everything decoded from audio is attacker-controlled (anyone in the room
  can play sound). No panic, unbounded allocation or slow path on any input; lengths are checked
  before use.
- **Crypto**: XChaCha20-Poly1305 nonces are random and never reused; every header field that
  changes meaning is authenticated (AEAD associated data); replay is handled as the spec says.
- **Secrets**: keys and decrypted payloads are zeroized and never printed, logged or shown in the
  TUI unless the user asked for that payload.
- **Compatibility**: test vectors still decode; a format change bumps `PROTOCOL_VERSION`.
