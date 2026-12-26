# nerd. protocol (draft, version 0)

Status: **draft**. Nothing here is implemented. Every open question below must be decided
(and this file reviewed) before the code it governs is written.

## Goals
- Move a small payload from a sender to one intended receiver over sound, with no other link
  between the machines. After encryption it must fit in one Air Book body.
- Confidentiality and integrity against anyone who can hear, record or play sound in the room.
- Survive echo, background noise and dropped audio frames.

Non-goals: hiding that a transfer happened (covert mode lowers audibility, it is not stealth),
large transfers, streaming.

## On the air
[`air-book.md`](air-book.md) defines how bytes become sound and back. It takes a message kind and a
body of bytes, and delivers a whole body on the other side or nothing. This document defines what
is inside the body. On any conflict about what is on the air, the Air Book wins.

## Layers (sender side; the receiver runs them in reverse)
1. **Payload**: type (password, TOTP, key, command, raw) + label + bytes.
2. **Encryption**: XChaCha20-Poly1305, 24-byte random nonce. The nonce travels in the body, before
   the ciphertext and tag. Associated data = the 8 data bytes of the Air Book header, in order.
3. **Air Book**: the result is the body of one message.

## Open questions
1. **Key agreement**: pre-shared key, or X25519 with keys exchanged by QR code? How does a sender
   target one receiver in a room of several?
2. **Replay**: a recording can be played again later. Counter, timestamp window, or a one-time
   receiver challenge?
3. **Header authentication**: confirm that every Air Book header field that changes meaning is
   authenticated.
4. **Error behaviour**: what the receiver reports on a failed tag check (never partial plaintext).

## Test obligations
Loopback over a simulated channel, recorded `.wav` test vectors, fuzzing of the frame parser and
FEC decoder, property tests of the round trip. See `.claude/project-rules.md`.
