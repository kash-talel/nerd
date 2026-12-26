# Specs

| Document | Defines | Status |
|---|---|---|
| [`air-book.md`](air-book.md) | Everything on the air: signal, tones, lead-in, header, error correction, lead-out, receiver rules | Normative; values marked (P) are provisional until #34 |
| [`protocol.md`](protocol.md) | What the body bytes mean: identities, pairing, transfers, payload records, all cryptography | Normative; timings marked (P) are provisional until #41 |
| [`security-model.md`](security-model.md) | Attackers, residual risks, and the rules for untrusted input (U1–U10) and secrets (S1–S12) that pull requests are checked against | Normative |
| [`handoff-v1.md`](handoff-v1.md) | How a received secret is handed to another program | Draft; deferred to #61 (after v1) |

## Which one wins

- **The Air Book wins for anything on the air**: every byte outside the body, how the body is
  encoded, its maximum length, and when a receiver accepts it.
- `protocol.md` wins for the content of the body and for all cryptography.
- `security-model.md` wins for how the code treats untrusted input and secrets. It defines no bytes
  and no cryptography; where it repeats a value from the two documents above, they win.
- `handoff-v1.md` applies only after a payload has been decrypted, and overrides none
  of them.
- The specs win over the code. A conflict between two specs is a bug: fix the losing document in
  the same PR that finds it.
