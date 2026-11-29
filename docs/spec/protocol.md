# nerd. protocol (draft, version 0)

Status: **draft**. Nothing here is implemented. Every open question below must be decided
(and this file reviewed) before the code it governs is written.

## Goals
- Move a small payload (≤ 1 KiB after encryption) from a sender to one intended receiver over
  sound, with no other link between the machines.
- Confidentiality and integrity against anyone who can hear, record or play sound in the room.
- Survive echo, background noise and dropped audio frames.

Non-goals: hiding that a transfer happened (covert mode lowers audibility, it is not stealth),
large transfers, streaming.

## Layers (sender side; the receiver runs them in reverse)
1. **Payload**: type (password, TOTP, key, command, raw) + label + bytes.
2. **Encryption**: XChaCha20-Poly1305, 24-byte random nonce. Associated data = the frame header.
3. **Framing**: header (magic, `PROTOCOL_VERSION`, mode, flags, length, 24-byte nonce) + ciphertext + tag.
   The nonce travels in the header, so it is covered by the associated data; the length field
   counts ciphertext + tag only.
4. **FEC**: Reed-Solomon over the framed bytes, interleaved so a burst error spreads out.
5. **Modulation**: FSK/MFSK symbols; audible band ~1.2–4.8 kHz, near-ultrasonic ~18.5–20.5 kHz.
6. **Sync**: a preamble (chirp or Barker sequence) so the receiver finds the frame start.
Audio runs at 48 kHz (20.5 kHz is too close to the 22.05 kHz limit of 44.1 kHz).

## Open questions
1. **Key agreement**: pre-shared key, or X25519 with keys exchanged by QR code? How does a sender
   target one receiver in a room of several?
2. **Replay**: a recording can be played again later. Counter, timestamp window, or a one-time
   receiver challenge?
3. **Header authentication**: confirm every header field is in the AEAD associated data, and
   that the length field is checked before any allocation.
4. **FEC parameters**: data/parity split and interleaving depth, chosen from loopback results.
5. **Modulation**: tone count, symbol length and guard time for each mode.
6. **Error behaviour**: what the receiver reports on a failed tag check (never partial plaintext).

## Test obligations
Loopback over a simulated channel, recorded `.wav` test vectors, fuzzing of the frame parser and
FEC decoder, property tests of the round trip. See `.claude/project-rules.md`.
