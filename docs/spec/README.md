# Specs

| Document | Defines | Status |
|---|---|---|
| [`air-book.md`](air-book.md) | Everything on the air: signal, tones, lead-in, header, error correction, lead-out, receiver rules | Normative; values marked (P) are provisional until #34 |
| [`protocol.md`](protocol.md) | What the body bytes mean: keys, encryption, payloads | Draft; rewritten by #8 |
| [`handoff-v1.md`](handoff-v1.md) | How a received secret is handed to another program | Draft |

## Which one wins

- **The Air Book wins for anything on the air**: every byte outside the body, how the body is
  encoded, its maximum length, and when a receiver accepts it.
- `protocol.md` wins for the content of the body and for all cryptography.
- `handoff-v1.md` applies only after a payload has been decrypted, and overrides neither.
- The specs win over the code. A conflict between two specs is a bug: fix the losing document in
  the same PR that finds it.
