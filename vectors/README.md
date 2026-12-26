# Test vectors

Recorded sound that every later build must decode to the same bytes. The list is
[`manifest.toml`](manifest.toml). No vectors exist yet; the first arrive with the code that can
decode them.

## The rule

**A vector is never regenerated to make a test pass. Changing one is a protocol change.** If a vector
stops decoding, the code is wrong until a spec change says otherwise.

Which changes may replace a vector is defined by
[Air Book section 8](../docs/spec/air-book.md#8-versioning) and
[protocol section 11](../docs/spec/protocol.md#11-versioning). In short: after release, existing
vectors are never regenerated, and a format change adds new ones. Until #34 freezes the provisional
(P) values, the spec change that alters a value also replaces the vectors it makes invalid, in the
same pull request.

## Manifest

`schema_version` is `1`. Each WAV file has exactly one `[[vector]]` entry.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `file` | string | yes | WAV file name, relative to `vectors/`, unique |
| `air_version` | integer | yes | the `air_version` of the header |
| `kind` | integer | yes | message kind byte of the header ([Air Book section 4](../docs/spec/air-book.md#4-header-block)), for example `0x02` |
| `expected_body_hex` | string | one of these two | the body the receiver delivers, as lower-case hex |
| `expected_record` | string | one of these two | the payload record ([protocol section 6](../docs/spec/protocol.md#6-payload-record)) obtained by decrypting the body, as lower-case hex |
| `keys` | string | with `expected_record` | name of a **test-only** key set |
| `source` | string | yes | `"synthetic"` (written by the encoder or simulator) or `"recorded"` (through a speaker and microphone) |
| `notes` | string | yes | how the file was made: command, seed, channel settings or hardware |

An entry has exactly one of `expected_body_hex` and `expected_record`.

Example (no such file exists):

```toml
[[vector]]
file = "v1-m1-clean.wav"
air_version = 1
kind = 0x01
expected_body_hex = "68656c6c6f206e657264"
source = "synthetic"
notes = "encoder output, no channel effects"
```

## Keys and secrets

Everything here is public. Key sets and records hold only made-up or published test values, never a
key or secret that was used for anything real (rule S12 of the
[security model](../docs/spec/security-model.md)). The change that adds the first vector with
`expected_record` also defines where its key set is stored and what it contains.

A `recorded` file also captures the room. Check that it holds no voices or other private sound before
you commit it.
