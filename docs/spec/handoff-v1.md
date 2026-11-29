# Handoff format v1 (draft)

Status: **draft**. How nerd hands a received secret to another program on the receiving
machine, first of all the `shush` password manager. The two projects share this document,
never code.

## Rules
- A handed-off secret came in over open air. The receiving program treats it as **untrusted
  input**: it shows what arrived (type, label, sender ID, time) and saves nothing until the user
  confirms. No silent auto-save.
- The handoff never contains the nerd session key or any other key material.

## Shape (to be finalised)
| Field | Meaning |
|---|---|
| `v` | handoff format version (`1`) |
| `type` | `password` \| `totp` \| `key` \| `note` |
| `label` | sender-supplied name, plain text, length-limited |
| `payload` | the secret |
| `sender` | sender key fingerprint, when key agreement identifies one |
| `received` | UTC timestamp on the receiver |

## Transport (open)
1. An encrypted handoff file the user imports into shush (simplest; reuses shush's import path).
2. A local named pipe, like shush's browser bridge.
To be decided when nerd can actually receive a payload.
