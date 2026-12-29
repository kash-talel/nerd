# Handoff format v1 (draft)

Status: **draft, deferred to [#61](https://github.com/kash-talel/nerd/issues/61)** (after v1).
Nothing here is implemented in v1. How nerd hands a received secret to another program on the receiving
machine, first of all the `shush` password manager. The two projects share this document,
never code.

## Rules
- A handed-off secret came in over open air. The receiving program treats it as **untrusted
  input**: it shows what arrived (type, label, sender fingerprint, time) and saves nothing until the user
  confirms. No silent auto-save.
- The handoff never contains a nerd private key, session key or any other key material.

## Shape (to be finalised)
| Field | Meaning |
|---|---|
| `v` | handoff format version (`1`) |
| `type` | `login` \| `totp` \| `note` \| `key` \| `raw`: the type names of the [payload record](protocol.md#6-payload-record), which defines them |
| `label` | the record's label: sender-supplied plain text, at most 64 bytes |
| `payload` | the record's secret and its other fields (username, or the TOTP settings); encoding to be decided in #61 |
| `sender` | fingerprint of the paired peer that sent it |
| `received` | UTC timestamp on the receiver |

## Transport (open)
1. An encrypted handoff file the user imports into shush (simplest; reuses shush's import path).
2. A local named pipe, like shush's browser bridge.
To be decided in #61.
