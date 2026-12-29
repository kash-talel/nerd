# nerd. — instructions for Claude

nerd. is an acoustic modem that hands small secrets (passwords, TOTP secrets, keys, notes) between
a user's own offline machines over sound: speaker → air → microphone. It uses MFSK, hand-written
Reed-Solomon, Noise KK for transfers and SPAKE2 for pairing. Rust 2024, a Cargo workspace with one
crate per layer under `crates/` (the conversion is #12), CLI + ratatui TUI.
Disc 02 of the portfolio after `shush` (Disc 01).

## Rules
- **Spec first.** `docs/spec/air-book.md` defines everything on the air, `docs/spec/protocol.md` the
  body bytes and all cryptography, `docs/spec/security-model.md` the rules for untrusted input
  (U1-U10) and secrets (S1-S12). Code follows the specs. A format or crypto change is a spec change
  in the same PR.
- **Everything from the microphone is untrusted input.** No panics (`unwrap`, `expect` and
  `panic!` are denied by lints), bounded allocations, lengths checked before use.
- **No unsafe code** (`unsafe_code = "forbid"`).
- **Never play audio or open the microphone in an automated run.** Tests use the simulated
  channel and the recorded vectors; over-the-air tests are manual.
- **The near-ultrasonic profile is experimental and post-v1.** Do not add features whose only use is
  hiding a transfer from the owner of a machine.

## Workflow
This repo uses the `claude-setup` kit (`.claude/kit.lock` records the version). Kit files in
`.claude/scripts`, `.claude/agents`, `.claude/skills/issue` and `.claude/commands` are
managed by the kit's `sync.ps1`: change them in the kit, not here. nerd's own settings are
`.claude/project.json` and `.claude/project-rules.md`.

- `/issue` picks, routes and runs one GitHub issue (see `.claude/skills/issue/SKILL.md`).
- Outside `/issue`: branch, verify with `.claude/scripts/verify.ps1`, open a PR, and merge only
  through `.claude/scripts/merge-pr.ps1` (it waits for CI and stops sensitive diffs for the
  `pr-reviewer`); never `gh pr merge --admin`.

## Find a skill before new work
Before a new kind of task, run `/find-skills`, vet candidates (provenance, security audit, Rust
2024 compatibility, signal density) and install the vetted match. Unattended `/issue` workers
never install skills; they name suggestions on their `SKILLS:` line.
