# nerd. protocol (version 1)

Status: **normative**. This document defines what the body bytes of an Air Book message mean:
identities, the key file, pairing, transfers, payload records and all cryptography. Nothing here is
implemented yet; code follows this document. `PROTOCOL_VERSION` in the code becomes `1` when the
transfer and pairing handshakes are implemented.

**MUST**, **SHOULD** and **MAY** have their RFC 2119 meaning. Paragraphs marked *Note* explain and
do not add rules. **(P)** marks a provisional timing value that
[#41](https://github.com/kash-talel/nerd/issues/41) may tune.

Conventions: `0x` numbers are hexadecimal; `‖` joins byte strings; quoted strings are ASCII bytes
without a terminator; multi-byte integers are big-endian; `BLAKE2s-256(m)` is unkeyed BLAKE2s with a
32-byte output, and `BLAKE2s-256(key = k, m)` is its built-in keyed mode (RFC 7693).

## 1. Goals and threat model

- Move one small secret between two of the user's own machines over sound, with no other link.
- Keep it confidential and unaltered against anyone who can hear, record or play sound in the room.

Everyone in the room hears every message and can replay it. We assume **every transfer is recorded
forever**, so all secrecy and authenticity come from the cryptography below, never from distance
or loudness. The attackers and the remaining risks are described in full in
[`security-model.md`](security-model.md).

Non-goals: hiding that a transfer happened, large transfers, streaming, one-way sending
([#62](https://github.com/kash-talel/nerd/issues/62)), preventing jamming or live relaying of the
sound to another room, and resistance to a future quantum computer (X25519 and SPAKE2 have none).

[`air-book.md`](air-book.md) defines how a message kind and a body become sound and back. It wins on
anything on the air.

| Kind | Message | Body |
|---:|---|---|
| `0x01` | M1 | transfer request, receiver → sender (section 5) |
| `0x02` | M2 | transfer answer, sender → receiver (section 5) |
| `0x11` | P1 | pairing, initiator → responder (section 4) |
| `0x12` | P2 | pairing, responder → initiator (section 4) |
| `0x13` | P3 | pairing, initiator → responder (section 4) |

## 2. Identity

- Each device has one **X25519 static key pair**. The private key is 32 bytes from the operating
  system's random generator, clamped as in RFC 7748 when it is used. It is used only for Noise KK.
- **Fingerprint** = the first 10 bytes of `BLAKE2s-256("nerd-fp-v1" ‖ public)`, written in RFC 4648
  Base32 (uppercase, no padding) as 4 groups of 4 characters joined by `-`.
- **Names** (a device's own name, and the local name of a peer) are 1 to 32 bytes of *plain text*.

**Plain text** in this document means valid UTF-8 with no control characters (U+0000–U+001F,
U+007F–U+009F), no line or paragraph separators (U+2028, U+2029) and no bidirectional controls
(U+061C, U+200E, U+200F, U+202A–U+202E, U+2066–U+2069). A decoder MUST reject other text, never
repair it.

A **name** also has no space (U+0020) at its start or end, and none of these invisible characters:
U+00AD, U+200B–U+200D, U+2060–U+2064, U+FEFF.

*Note:* names and labels come from another machine and are shown in a terminal. Escape sequences or
reversed text could otherwise fake what the user sees. Different letters can still look alike, so the
fingerprint, not the name, identifies a device.

Example (test values, never a real key): the private key `11` × 32 has the public key
`7b4e909bbe7ffe44c465a220037d608ee35897d31ef972f07f74892cb0f73f13` and the fingerprint
`RE64-Q6XI-JYEY-GZ7V`.

## 3. Identity key file

### 3.1 Location

The file is `identity.nerdkey`, in the directory named by `NERD_HOME` if that variable is set and
not empty (it MUST be an absolute path), otherwise in the per-user configuration directory:

| System | Directory |
|---|---|
| Windows | `%LOCALAPPDATA%\nerd` |
| macOS | `~/Library/Application Support/nerd` |
| Linux | `$XDG_CONFIG_HOME/nerd`, or `~/.config/nerd` |

*Note:* `%LOCALAPPDATA%` and not `%APPDATA%`, because the latter can roam to a server.

### 3.2 Format (version 1)

| Offset | Size | Field | Value |
|---:|---:|---|---|
| 0 | 8 | magic | `4E 45 52 44 4B 45 59 00` (`NERDKEY` and a zero byte) |
| 8 | 1 | file version | `0x01` |
| 9 | 4 | Argon2id memory `m`, in KiB | default 65 536 (64 MiB) |
| 13 | 4 | Argon2id passes `t` | default 3 |
| 17 | 4 | Argon2id lanes `p` | default 4 |
| 21 | 32 | salt | random |
| 53 | 24 | nonce | random |
| 77 | n + 16 | ciphertext and tag | to the end of the file |

- **Key**: Argon2id version 0x13 over the passphrase and salt, 32-byte output, no secret and no
  associated data. The passphrase is its exact UTF-8 bytes, 1 to 1024 of them, not normalised.
- **Encryption**: XChaCha20-Poly1305. The associated data is **the whole 77-byte header**, so a
  changed parameter breaks decryption instead of weakening it.
- A new salt is made when the file is created and at every passphrase change. A new random nonce is
  made at **every** save.
- A reader MUST accept only 65 536 ≤ m ≤ 1 048 576, 3 ≤ t ≤ 16 and 1 ≤ p ≤ 16, and MUST check this
  before it runs Argon2id. The lower bounds stop a downgrade, the upper bounds a denial of service.

### 3.3 Encrypted payload

| Size | Field |
|---:|---|
| 32 | static private key |
| 8 | creation time, u64, Unix seconds |
| 1 + 1..32 | device name: length, then bytes |
| 1 | number of peers, 0 to 64 |
| per peer: 1 + 1..32 | local name: length, then bytes |
| 32 | peer's static public key |
| 8 | pairing time, u64, Unix seconds |

- Peers are sorted by name, comparing bytes, in strictly ascending order, so names are unique. A
  public key appears at most once. There are no bytes after the last peer. A reader rejects any
  file that breaks these rules.
- Fingerprints are computed, never stored, so they cannot disagree with the key.
- The payload is 43 to 4 746 bytes, so the file is **136 to 4 839 bytes**. A reader MUST refuse any
  other size before it reads the whole file or runs Argon2id.

### 3.4 Saving

A save writes a new temporary file in the same directory (created exclusively, readable by the
user only: mode 0600 on Unix), flushes it to disk, then renames it over the old file; on Unix the
directory is flushed too. An interrupted save leaves the old file intact. A change to the file MUST
hold an exclusive lock from reading to renaming, so that two nerd processes cannot undo each
other's change (for example, bring back a removed peer). The lock is taken on a separate, empty file
`identity.nerdkey.lock` in the same directory, which is never renamed, replaced or deleted. The key
file is opened only after the lock is held.

*Note:* a lock on the key file itself would stay with the old file after a rename, and a second
process could then save an outdated peer list.

### 3.5 Errors

The reader distinguishes: not a key file (magic), unsupported version, parameters out of range,
wrong size, and **wrong passphrase or damaged file**. The last one is a single error, because a
failed tag cannot tell those two apart. No error contains decrypted bytes.

## 4. Pairing

Pairing gives two devices each other's static public key. It uses SPAKE2 in the Ed25519 group: both
sides prove they know the same short code, and each guess at the code needs a live attempt.

### 4.1 Code

- One digit (0–9) and two words from a fixed 2048-word list, joined by `-`: `7-amber-violin`. Each
  part is drawn uniformly from the operating system's random generator. The code is new for every
  window.
- That is 10 × 2048² = 41 943 040 codes, about **25.3 bits**.
- The word list is part of this protocol: 2048 distinct words of 3 to 8 letters `a`–`z`.
  [#40](https://github.com/kash-talel/nerd/issues/40) commits it with its licence and adds its
  SHA-256 hash here.
- Typed input is normalised before use: ASCII letters to lowercase, spaces around the code removed,
  and each run of spaces, `-` or `_` replaced by one `-`. If the result is not a digit and two words
  from the list, it is refused before any sound is played.
- The SPAKE2 password is the normalised code as ASCII bytes.

*Note:* with a plain hash of the code, a recording would allow all 42 million codes to be tried
offline in seconds. With SPAKE2 a recording allows none.

### 4.2 Roles and messages

The **responder** opens a window and shows the code. The **initiator** types it and speaks first.
The initiator is SPAKE2 side A with identity `"nerd-pair-v1/initiator"`; the responder is side B with
identity `"nerd-pair-v1/responder"`. `S_A` and `S_B` are the 33-byte SPAKE2 messages: a side byte
(`0x41` for A, `0x42` for B) and a 32-byte group element.

```
P1  initiator → responder   S_A
P2  responder → initiator   S_B ‖ C_B
P3  initiator → responder   C_A ‖ mac
```

Both sides get the 32-byte SPAKE2 key `K` and compute:

```
T1    = BLAKE2s-256("nerd-pair-v1" ‖ air_version ‖ profile id ‖ S_A ‖ S_B)
k_B   = BLAKE2s-256(key = K, "nerd-pair-v1/p2-aead" ‖ T1)
k_A   = BLAKE2s-256(key = K, "nerd-pair-v1/p3-aead" ‖ T1)
k_mac = BLAKE2s-256(key = K, "nerd-pair-v1/p3-mac"  ‖ T1)

C_B   = ChaCha20-Poly1305(k_B, nonce = 12 zero bytes, no associated data, static_B ‖ name_B)
C_A   = ChaCha20-Poly1305(k_A, nonce = 12 zero bytes, no associated data, static_A ‖ name_A)
T2    = BLAKE2s-256(T1 ‖ BLAKE2s-256(C_B) ‖ BLAKE2s-256(C_A))
mac   = first 16 bytes of BLAKE2s-256(key = k_mac, T2)
```

`static` is the 32-byte public key and `name` the device's own name (the rest of the plaintext).
`air_version` and `profile id` are the header bytes the device itself is using.

*Note:* the fixed nonce is safe because each key encrypts exactly one plaintext. The key labels bind
the message kind, and T1 binds the version, the profile and both SPAKE2 messages. The tag of C_B
confirms the key to the initiator; `mac` confirms it to the responder, over the whole exchange.

### 4.3 Rules

1. **Window.** The responder listens for at most **2 minutes**. The window closes on success, after
   **3 failed attempts**, at the time limit, or when the user cancels. A closed window's code is
   never accepted again.
2. **An attempt is counted when the responder starts to send a new P2**, and it is failed unless a
   valid P3 follows. P2 already tells its hearer whether a guess was right, so an attacker who stays
   silent after P2 has still used an attempt. At most 3 different P2 messages exist per window.
3. A P1 that has the wrong length, the wrong side byte or an invalid group element is ignored and
   not counted. While the responder waits for P3, the identical P1 gets the
   identical P2 (section 7). A different valid P1 ends the pending attempt as failed, and the
   responder stops repeating its P2. The new P1 starts the next attempt, or closes the window if that
   was the third. So a user who mistyped the code can try again at once.
4. **The initiator evaluates exactly one P2 per run.** If it is invalid, the run fails. A new run
   needs a new action by the user; the program MUST NOT retry by itself.
5. The responder checks `mac` in constant time and decrypts C_A. Any failure ends the attempt.
6. Each side rejects a static key that equals its own, or whose X25519 result with its own private
   key is all zeros. A key it has already paired is reported as the existing peer.
7. After success **both screens show both fingerprints**, initiator first. A device stores the
   other's key only after its user confirms that the two screens match.
   The received name is only a suggestion for the local name. If another peer already has it, the
   user MUST choose a different one; a peer is never replaced silently. A device that already has
   64 peers refuses to start pairing, before any sound is played.
8. A wrong code, a changed message and a third party's message all give the same error: "pairing
   failed: wrong code or interference". It does not say which check failed.

*Note:* an attacker gets at most 3 guesses from the responder in one window, a chance of about 1 in
14 million, and one more for each run the user starts on the initiator. An attacker can also burn
the 3 attempts to block pairing; that is denial of service, and jamming would do the same.

## 5. Transfer

The transfer is `Noise_KK_25519_ChaChaPoly_BLAKE2s` (Noise specification, revision 34). **The
receiver of the secret is the Noise initiator**, so it speaks first.

```
-> s, <- s        known from pairing
M1  receiver → sender   -> e, es, ss    empty payload
M2  sender → receiver   <- e, ee, se    payload = one payload record (section 6)
```

Prologue = `"nerd/v1" ‖ air_version ‖ profile id ‖ message kind`, where the message kind is `0x01`,
the kind that opens the exchange. For the `audible` profile it is
`6E 65 72 64 2F 76 31 01 01 01`. Each side builds it from the header values it uses itself. The
handshake fails if they differ, so a downgrade or a message replayed in another profile is useless.

### 5.1 Rules

1. **Both users name the peer**: the receiver with `--from`, the sender with `--to`. A device
   never searches its peer list for a key that fits.
2. The sender **arms** one session for one peer and one record, and waits for M1 for at most
   **2 minutes** (P).
3. The receiver creates a fresh ephemeral key for every session, sends M1 and waits for M2.
4. **The sender answers exactly one M1 per armed session.** On the first valid M1 it runs the
   handshake once, erases its ephemeral key and the record, and keeps only the finished M2 bytes.
   After that it ignores every M1 that is not byte-identical to the answered one (see section 7).
5. An invalid M1 is not answered and does not use up the session. Every M1 is processed with a
   **new** Noise state; a state in which any step failed MUST be dropped.
6. An invalid M2 ends the receiver's session. So does a valid M2 whose payload is not a valid
   record.
7. The two Noise transport keys that KK produces after M2 are not used, and are erased.
8. Each side ignores messages of a kind or length it does not expect at that point, and its own
   messages.
9. The sender gets no confirmation. It MUST report "sent", never "delivered".

*Note:* the header's `flags` byte is not in the prologue. The Air Book rejects any value except
`0x00`; a future flag that changes meaning needs a new prologue and so a new protocol version. The
header length needs no extra protection: a wrong length changes the bytes the tag covers.

### 5.2 What each step gives

| Step | Gives |
|---|---|
| `ss` in M1 | the sender knows M1 was made by the paired receiver (but see the first limit below) |
| `es` in M1 | only the paired sender can continue the handshake, so the receiver knows who made M2 |
| fresh `e` in M1 | every M2 fits only one receiver session, so old recordings are useless |
| `ee` in M2 | forward secrecy: the ephemeral keys are gone, so static keys stolen later do not open a recording |
| `se` in M2 | only the paired receiver can read M2, even if M1 was forged |

**Limits.** These follow from two-message KK and are accepted:

- Someone who **already has the sender's private key** can forge an M1 that looks like it came from
  the receiver. They cannot read the answer, unless they later also steal the receiver's key. So
  forward secrecy is complete against listeners, but not against this active attacker.
- Someone who has a device's private key can take that device's place towards its peers, as receiver
  and as sender. They cannot send forged records *to* that device, because `es` needs the sender's
  key. After a theft, the affected device MUST create a **new identity key
  pair**, and every peer removes the old key before pairing again. Pairing again with the old key
  would only restore the thief's access.

### 5.3 Replay analysis

| Attack | Result |
|---|---|
| **Replayed M1**, to an armed sender | It is authentic, so the sender answers it and the session is used up. The M2 is encrypted to an ephemeral key that no longer exists: nobody can read it. The real receiver gets nothing and reports "failed". Denial of service only. |
| **Replayed M1**, no armed sender | Ignored. |
| **Replayed M2**, in a new session | The receiver's ephemeral key is new, so the tag fails: "failed", no plaintext. |
| **Replayed M2**, in the same session | The first copy already ended the session. Ignored. |
| **Reflected M1**, played back to the device that made it | A waiting receiver ignores kind `0x01`. Relabelled as M2, it is shorter than any M2. If that device is armed as a sender to the same peer, the static keys are in the opposite roles, so the tag fails. |
| **Reflected M2** | An armed sender ignores kind `0x02`. Relabelled as M1, it has the wrong length. |
| **Replayed or reflected P1, P2, P3** | Each window has a new code and each run new SPAKE2 values. A replayed P1 costs the responder one attempt and tells the attacker nothing. A replayed P2 or P3 fails its tag. A reflected message has the wrong kind or side byte. |
| **Third party in the room**, listening | Learns that a transfer or pairing happened, when, which profile, and each message's exact length, which gives the record's length ([#65](https://github.com/kash-talel/nerd/issues/65) may hide it). Learns no names, keys, types or labels. |
| **Third party in the room**, playing | Has neither static key, so cannot make a valid M1 or M2. Can jam, use up a session or a pairing attempt, or relay sound live to another place; none of these reveals the secret. |

## 6. Payload record

A record is a sequence of fields: **tag** (1 byte), **length** (u16), **value**. The whole
encoded record is at most **512 bytes**.

| Tag | Field | Value | In types |
|---:|---|---|---|
| `0x01` | type | 1 byte, below | all, required |
| `0x02` | label | 0 to 64 bytes of plain text | all, required (may be empty) |
| `0x10` | secret | at least 1 byte | all, required |
| `0x11` | username | plain text, at least 1 byte | `login`, optional |
| `0x12` | issuer | plain text, at least 1 byte | `totp`, optional |
| `0x13` | digits | 1 byte: 7 or 8. Absent means 6 | `totp`, optional |
| `0x14` | period | u16 seconds, not 0 or 30. Absent means 30 | `totp`, optional |
| `0x15` | algorithm | 1 byte: `0x02` SHA-256, `0x03` SHA-512. Absent means SHA-1 | `totp`, optional |

| Type | Name | Secret is |
|---:|---|---|
| `0x01` | `login` | the password, UTF-8 |
| `0x02` | `totp` | the shared secret as raw bytes, not Base32 |
| `0x03` | `note` | the text, UTF-8 |
| `0x04` | `key` | key bytes |
| `0x05` | `raw` | any bytes |

**One record has exactly one encoding.** A decoder MUST reject the record if:

- it is longer than 512 bytes, or a length runs past its end, or bytes are left over;
- tags are not in strictly ascending order (so no field appears twice);
- a tag or a type is unknown, a required field is missing, or a field does not belong to the type;
- a value breaks its rule above, including a default value that is written out.

The smallest record is 11 bytes. With an empty label the secret can be up to 502 bytes.
A program that shows a secret of any type MUST NOT send its control characters to a terminal. It shows
`key` and `raw` secrets in a printable encoding such as hexadecimal.

Example, a `totp` record with the label `GitHub` and the 20-byte secret `12345678901234567890`
(RFC 6238), 36 bytes:

```
01 00 01 02
02 00 06 47 69 74 48 75 62
10 00 14 31 32 33 34 35 36 37 38 39 30 31 32 33 34 35 36 37 38 39 30
```

## 7. Lost messages and timing

Only one device speaks at a time. A lost message is recovered by sending **the same bytes again**,
never by computing a new message, so a repeat gives an attacker nothing new.

| Rule | Value |
|---|---|
| Pause before answering, from the end of the message heard | 0.3 to 1 s (P) |
| Receiver: repeat M1 if no M2 header arrives after its M1 | after 23 s (P), at most 3 sends |
| Sender: after M2, listen for the identical M1 and repeat M2 | for 48 s (P) after each M2, at most 3 sends |
| Initiator: repeat P1 if no P2 header arrives after its P1 | after 8 s (P), at most 3 sends |
| Responder: repeat P2 if it hears the identical P1, or if no P1 or P3 header arrives | after 6 s (P), at most 3 sends |
| Initiator: after P3, listen for the identical P2 and repeat P3 | for 16 s (P) after each P3, at most 3 sends |

- Times count from the end of the device's own message. Once a header of the expected kind is
  accepted, the device waits for that body. A body that fails error correction counts as lost, and
  the repeat may start at once.
- A repeated P2 is the same attempt, not a new one.
- After its last send, a device still waits the full time in the table. Only a device that is still
  **waiting for an answer** (receiver, initiator before P2, responder) then reports a failure.
- The sender after M2 and the initiator after P3 expect no answer, so running out of sends or time is
  not a failure for them. The sender reports "sent" and the initiator shows the fingerprints as soon as
  the first M2 or P3 is sent, and they keep listening for repeats.
- Those two listening times cover all the repeats the other side may still make. After an M2, the
  receiver's third M1 header can end 46 s later; after a P3, the responder's third P2 header can end
  14.4 s later.
- The waits are longer than the longest possible answer (M2: 1 + 20.35 s; P2: 1 + 5.15 s), so a
  device does not speak over an answer whose header it missed.

*Note:* arm the sender first. A receiver that starts earlier waits a full repeat interval.

## 8. Message sizes

R is the record length and n the length of the device name in the message. Airtimes come from the
[Air Book table](air-book.md#10-airtime) and are provisional like it.

| Message | Parts | Body L (bytes) | N | Airtime (s) |
|---|---|---:|---:|---:|
| M1 | 32 `e` + 16 tag | **48** | 2 | 2.75 |
| M2 | 32 `e` + R + 16 tag | **48 + R** (59 to 560) | 3 to 24 | 3.55 to 20.35 |
| M2, 20-byte TOTP secret, label `GitHub` | 32 + 36 + 16 | **84** | 4 | 4.35 |
| M2, 20-byte TOTP secret, 64-byte label | 32 + 94 + 16 | **142** | 6 | 5.95 |
| P1 | 33 `S_A` | **33** | 2 | 2.75 |
| P2 | 33 `S_B` + 32 key + n + 16 tag | **81 + n** (82 to 113) | 4 to 5 | 4.35 to 5.15 |
| P3 | 32 key + n + 16 tag + 16 mac | **64 + n** (65 to 96) | 3 to 4 | 3.55 to 4.35 |

A receiver MUST check the body length against this table before any cryptography.

**Maximum body length for the Air Book: 560 bytes** = 32 + 512 + 16, an M2 with the largest record.

M1 and the TOTP example take 7.1 s of sound; pairing with 6-byte names takes 10.65 s.

## 9. Errors and secrets in memory

- On any handshake, tag or record failure, the receiver reports **"transfer failed"** and nothing
  else. It never outputs, logs or shows decrypted bytes, not even partly, nor which check failed.
- Nothing is sent over the air to report an error.
- Detailed reasons MAY exist in test builds only, and never contain secret bytes.
- A failure of the random generator is a failure of the operation; there is no fallback.
- Private keys, ephemeral keys, `K` and the keys made from it, passphrases, pairing codes and record
  secrets are erased from memory after use and have no readable debug output.

*Note:* the pinned `snow` and `spake2` do not erase their internal state when it is dropped. Our own
buffers are erased, but copies inside these crates can stay in freed memory until it is reused. This
weakens forward secrecy against someone who can read the process's memory. See
[#66](https://github.com/kash-talel/nerd/issues/66).

## 10. Crates

Each crate is pinned exactly (`=x.y.z`) when the code that needs it is added, and `Cargo.lock` is
committed. An upgrade is a reviewed change, and all known-answer tests must still pass.

| Crate | Version | Used for |
|---|---|---|
| `snow` | `=0.10.3` | Noise KK. Default features off; only X25519, ChaCha20-Poly1305, BLAKE2s, `getrandom`, `std` |
| `spake2` | `=0.5.0-pre.0` | pairing |
| `argon2` | `=0.6.0` | key file |
| `chacha20poly1305` | `=0.11.0` | key file (XChaCha20-Poly1305), pairing (ChaCha20-Poly1305) |
| `x25519-dalek` | `=3.0.0` | key generation, checking a peer's key |
| `blake2` | `=0.11.0` | fingerprints, pairing keys |
| `zeroize` | `=1.9.2` | erasing secrets |
| `secrecy` | `=0.10.3` | secret types |

- **Erasing features.** `argon2`, `chacha20poly1305` and `blake2` MUST be built with their `zeroize`
  feature, which is off by default. Even then `argon2` does not erase its working memory: nerd passes
  its own memory blocks (`hash_password_into_with_memory`) and erases them.
- **`snow` 0.10.2 or later is required**: earlier 0.10 versions have RUSTSEC-2026-0626 (a failed
  message damages the handshake state). 0.10.3 needs Rust 1.87, so the change that adds it raises
  `rust-version`.
- **`spake2` is a pre-release on purpose.** The last stable version, 0.4.0, needs
  `curve25519-dalek` 4, which has RUSTSEC-2026-0620 with no fix in the 4.x line. 0.5.0-pre.0 has the
  same algorithm and works with the fixed 5.1.0. Replace it with 0.5.0 when that is released.
- The `spake2` crate predates RFC 9382 and is not compatible with it. nerd's pairing is defined by
  this crate's output, which the known-answer tests fix.
- Neither `snow` nor `spake2` has had an independent audit. The release notes say so.

**Known-answer tests required before any release:** BLAKE2s (RFC 7693), X25519 (RFC 7748),
ChaCha20-Poly1305 (RFC 8439), Argon2id (RFC 9106), XChaCha20-Poly1305 (published draft vectors),
Noise KK with fixed keys (including nerd's prologue), SPAKE2 with fixed randomness, the complete P1,
P2 and P3 for fixed inputs, a complete key file, and the examples in sections 2 and 6.

## 11. Versioning

- This document defines protocol version **1**, named in the Noise prologue, the pairing labels and
  the pairing identities.
- Any change to message contents, the record format or the cryptography needs a new version string in
  all three places, a new `PROTOCOL_VERSION` and new test vectors. Old vectors are never
  regenerated. Until the first release, version 1 itself may still change.
- The key file has its own version byte.

## 12. The draft's open questions

| Question | Answer |
|---|---|
| Key agreement, and choosing one receiver among several | Pairing with SPAKE2 (section 4), then Noise KK between two named peers (section 5) |
| Replay | The receiver speaks first with a fresh ephemeral key (section 5.3). No counters or clocks |
| Header authentication | Version, profile and kind are in the prologue and in the pairing keys; flags must be zero; length is covered by the tag (section 5.1) |
| Error behaviour | One opaque failure, no plaintext (section 9) |

Moved to later issues: the word list (#40), final timing values (#41),
one-way sending (#62), handing a record to another program (#61).

## Test obligations

Loopback over a simulated channel, recorded `.wav` test vectors, fuzzing of every parser that takes
bytes from the air, property tests of the round trip. See `.claude/project-rules.md`.
