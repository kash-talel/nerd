# Security policy

nerd. moves passwords and keys over a medium that everyone in the room can hear. Security reports are
welcome and taken seriously.

## Supported versions

nerd. has no release yet, and nothing is ready for real secrets. Only the latest commit on `main`
receives fixes.

## Reporting a vulnerability

**Please do not open a public issue for a vulnerability.** Use GitHub's
[private vulnerability reporting](https://github.com/kash-talel/nerd/security/advisories/new)
instead. Include:

- what an attacker can do, and what they need (in earshot, able to play sound, a copy of the key
  file, code running on the machine…),
- steps, a proof of concept, or a WAV file that shows the problem, against the latest `main`,
- the commit you tested and your operating system.

Use made-up secrets and test keys only. A recording of a real transfer or pairing is sensitive: do
not send one.

If GitHub does not offer you the private form, open a public issue that says only that you want to
report a vulnerability, **with no details**, and wait for a private channel.

You will get an acknowledgement, and a fix or a documented decision, before anything is disclosed.

## Scope

In scope:

- the protocol and its cryptography ([`docs/spec/protocol.md`](docs/spec/protocol.md)), including
  mistakes in the specification itself,
- everything that decodes sound or a WAV file ([`docs/spec/air-book.md`](docs/spec/air-book.md)):
  crashes, hangs and unbounded memory use count,
- the key file, and how secrets are handled in memory, in the terminal, on the clipboard and on disk,
- any case where nerd. breaks a rule or a "prevented" claim of the
  [security model](docs/spec/security-model.md).

Not new findings: the [residual risks](docs/spec/security-model.md#4-residual-risks) the security
model already states, such as jamming, relaying sound to another place, seeing that a transfer
happened, and malware on the user's machine. Ideas to reduce them are very welcome as normal issues.

Problems in a dependency belong to that project first. Please report them here too if nerd. is
affected.
