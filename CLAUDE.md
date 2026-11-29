# nerd. — instructions for Claude

nerd. sends small encrypted payloads (passwords, TOTP codes, keys, signed commands) between
air-gapped machines over sound: speaker → air → microphone. Rust 2024, CLI + ratatui TUI.
Disc 02 of the portfolio after `shush` (Disc 01).

## Rules
- **Spec first.** `docs/spec/protocol.md` defines the frame format, crypto, FEC and sync.
  Code follows the spec. A format or crypto change is a spec change in the same PR.
- **Everything from the microphone is untrusted input.** No panics (`unwrap`, `expect` and
  `panic!` are denied by lints), bounded allocations, lengths checked before use.
- **No unsafe code** (`unsafe_code = "forbid"`).
- **Never play audio or open the microphone in an automated run.** Tests use the simulated
  channel and the recorded vectors; over-the-air tests are manual.
- **Covert mode is for side-channel research and defence.** Pair it with detection in
  `nerd scan`; do not add features whose only use is hiding exfiltration from the owner of a machine.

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
