# Project rules for the /issue agents (nerd.)

The `issue-worker` and `pr-reviewer` agents read this file first. It adds to the kit's rules and
never relaxes them.

## Rules
- **Dependencies:** "If an issue lists 'Depends on' issues and any of them is still open, stop at
  once with STATUS: BLOCKED naming them."
- **Teaching:** "Every implementation issue that names a docs/learn chapter must add or update it in
  the same PR; write it for a reader with no DSP or crypto background."

## Testing
Most testing needs no audio hardware and must run in CI:
- **Loopback**: encode → simulated channel (noise, echo, clipping, dropped frames, clock drift) →
  decode. Every modulation or FEC change needs a loopback test at several SNRs.
- **Test vectors**: checked-in `.wav` files under `vectors/` must always decode to the same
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
All in `docs/spec/`; `docs/spec/README.md` says which one wins:
- `air-book.md`: everything on the air (signal, tones, header, error correction, receiver rules).
- `protocol.md`: identities, the key file, pairing, transfers, payload records, all cryptography.
- `security-model.md`: attackers, residual risks, and the rules for untrusted input (U1-U10) and
  secrets (S1-S12).

The spec comes first: a change to the air format, the protocol or the crypto starts as a spec change
in the same PR. `handoff-v1.md` is a draft, deferred to after v1 (#61).

## Skills
None installed yet. Name Rust, DSP or ratatui skills that would have helped on the `SKILLS:` line.

## Labels
`crypto`, `protocol`, `fec`, `dsp`, `memory-hygiene`, `testing`, `audio`, `cli`, `tui`, `handoff`.

## Environment
Plain `cargo` commands. `cargo` lives in `%USERPROFILE%\.cargo\bin`; verify.ps1 adds it to PATH
through `.claude/scripts/env.ps1` (dot-source that first if a shell cannot find `cargo`).

## Review checklist
The worker and the reviewer check every PR against rules U1-U10 (untrusted input, section 5 of
`docs/spec/security-model.md`) and S1-S12 (secrets, section 6), and **name a broken rule by its
number** (for example "breaks U3"). Read the rules there; the items below do not replace them.
- **Untrusted input (U1-U10)**: audio, WAV files, the key file and everything decoded from them are
  attacker-controlled (anyone in the room can play sound). Decrypted records and names too.
- **Secrets (S1-S12)**: keys, passphrases, pairing codes and record contents.
- **Noise KK transfer** (`protocol.md` section 5): the receiver speaks first; both users name the
  peer; the prologue is built from the device's own header values; every M1 gets a new Noise state;
  the sender answers exactly one M1 per armed session and repeats the same bytes, never a new
  message; replay and reflection end as section 5.3 says.
- **SPAKE2 pairing** (`protocol.md` section 4): the window, attempt and time limits of 4.3; the
  initiator evaluates one P2 per run; every failure gives the same error; no key is stored before the
  user confirms both fingerprints.
- **Key file** (`protocol.md` section 3): a new random nonce at every save, the whole header as
  associated data, Argon2id parameters checked before it runs.
- **Crates and known-answer tests** (`protocol.md` section 10): exact pins, required erasing
  features, no home-made cryptography.
- **Compatibility**: test vectors in `vectors/` still decode; a format change follows the versioning
  rules of `air-book.md` and `protocol.md` section 11.
