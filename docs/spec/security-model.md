# nerd. security model

Status: **normative**. This document says who nerd. defends against, what it does not defend
against, and which rules the code must follow because of that. The mechanisms are defined in
[`protocol.md`](protocol.md) and [`air-book.md`](air-book.md); this document adds no bytes and no
cryptography.

Nothing here is implemented yet. "Prevented" below means: prevented by the design, once the code
follows these documents.

**MUST**, **SHOULD** and **MAY** have their RFC 2119 meaning. Paragraphs marked *Note* explain and
do not add rules.

## 1. Two facts behind everything

- **The microphone is an attack surface.** Anyone who can play a sound near the machine can send it
  bytes.
- **Sound is broadcast.** Everyone in earshot gets every message, and may keep it forever.
  **Loudness is not secrecy**: a quiet transfer, or one above most people's hearing, can be recorded
  by a better or closer microphone.

## 2. What we protect

| Asset | Where it is | Wanted |
|---|---|---|
| Record: the secret and its label, username and other fields | in memory on both devices, encrypted in M2 | confidential, unaltered, from the named peer |
| Identity private key | encrypted key file; in memory while in use | confidential |
| Peer list: names and public keys | encrypted key file; in memory while in use | confidential, and changed only by the user |
| Passphrase | the user's head; in memory briefly | confidential |
| Pairing code | responder's screen, for one window of at most 2 minutes | unknown to others until the window closes |
| The machine that listens | — | sound can never crash it, exhaust it or run code on it |

We trust the operating system, the hardware, the user's screen and keyboard, and the nerd. binary
itself. nerd. does not store received records.

## 3. Attackers

Attackers are described by what they can do. One person can be several of them at once.

- **Prevented**: the attack does not work.
- **Detected**: it can happen, but nerd. or the user notices before harm is done.
- **Not prevented**: it works. Section 4 says what remains.

| Attacker | Can | Confidentiality and authenticity of a transfer | What else they can do |
|---|---|---|---|
| **Passive listener** | record all sound, forever | **Prevented**: Noise KK encrypts the record; SPAKE2 lets nobody test pairing codes on a recording | Learning that a transfer happened, when, and how long it was: **not prevented** |
| **Active injector** | play any sound, including old recordings | **Prevented**: only the paired devices' static keys make a valid M1 or M2, and a fresh ephemeral key makes old recordings useless. Guessing a pairing code: about 1 in 14 million per window | Malformed input: **prevented** by section 5. Using up a session or a pairing attempt: **not prevented** |
| **Relay** | forward sound live, both ways, to a far-away place | **Prevented**: the relay carries ciphertext it cannot read or change | Making two paired devices complete a transfer although they are far apart: **not prevented, not detected** |
| **Jammer** | make noise | **Prevented**: noise cannot reveal a record or change it unnoticed | Stopping transfers and pairing: **not prevented**. **Detected** by the receiver ("transfer failed"). The sender notices only if no request arrives; it cannot tell that its answer was jammed |
| **Thief** | take a device or a copy of its key file, later | Reading old recordings: **prevented** by forward secrecy, with the limits in 3.5 | Opening the key file: **not prevented** if the passphrase can be guessed; Argon2id only makes each guess expensive. With the key: impersonating the device, **not prevented** until its peers remove it |
| **Local malware** | run code as the user while nerd. is used | **Not prevented** | **Not prevented** and not detected |

### 3.1 Passive listener

- A recording of a transfer gives M1 and M2. Reading the record needs the devices' keys
  ([protocol 5.2](protocol.md#52-what-each-step-gives)).
- A recording of a pairing gives no way to try codes offline
  ([protocol 4.1](protocol.md#41-code)). Learning the code after the window has closed does not help
  either. Overhearing or seeing the code **during** the window makes the listener an active attacker
  with the right code: see 3.2.
- They do learn the time, the profile, the kind of each message and its exact length. The length of
  M2 gives the length of the record
  ([#65](https://github.com/kash-talel/nerd/issues/65)); the lengths of P2 and P3 give the length of
  each device's name.

### 3.2 Active injector

- Replay and reflection are analysed in [protocol 5.3](protocol.md#53-replay-analysis). The worst
  result is a failed transfer.
- One pairing window allows at most 3 guesses at the responder, and each run the user starts allows
  1 at the initiator ([protocol 4.3](protocol.md#43-rules)).
- An attacker who has the right code in time can place themselves between the two devices. This is
  **detected** only by the user: the two screens then show different fingerprints. A user who
  confirms without comparing them pairs with the attacker.
- Anything the microphone hears reaches the decoders. The rules in section 5 exist for this attacker.

### 3.3 Relay

- "It only works in the room" is **false**. A phone call between two rooms can carry a whole
  transfer. nerd. does not measure distance, and its timeouts are seconds long, so they are no
  proof of closeness.
- A relay needs both ends to take part: the sender's user has armed a transfer to that peer, and the
  real receiver, or someone with its unlocked key, has asked for it. So the relay alone gains nothing, but a
  **stolen, unlocked receiver can be used from anywhere**.
- Therefore no text, screen or document of nerd. may present a successful transfer as proof that the
  peer is nearby.

### 3.4 Jammer

- Any loud enough noise stops a transfer. A jammed M2 also uses up the sender's session, so the user
  must arm a new one.
- The receiver reports a failure. A sender that heard no valid M1 reports that no request arrived,
  never "sent". Once it has sent M2 it reports "sent", because it cannot know more
  ([protocol 5.1](protocol.md#51-rules), rule 9).

### 3.5 Thief

- **With the key file only**, the thief can guess passphrases offline, without limit. A strong
  passphrase is the only protection. The file does not reveal keys or
  names, but it is not padded, so its size shows roughly how many peers there are.
- **An old copy counts too.** Changing the passphrase or removing a peer does not change backups or
  old disk blocks. An old copy still opens with its old passphrase, and shows its old peer list.
- **With a device's private key**, the thief can act as that device towards its peers, as receiver
  and as sender. The owner MUST be told to have every peer remove the key; the device gets a new
  identity ([protocol 5.2](protocol.md#52-what-each-step-gives), limits).
- **Old recordings stay closed**: they need ephemeral keys that were erased. Three limits:
  - A thief who had the *sender's* key **before** a transfer can forge its M1. The answer can be
    read if they later also steal the receiver's key.
  - `snow` and `spake2` leave copies of ephemeral keys and of the pairing code in freed memory
    ([#66](https://github.com/kash-talel/nerd/issues/66)). Someone who reads the memory of the
    running process, or a crash dump, swap or hibernation file made from it, may find them.
  - With the *sender's* key, a thief can test whether a recorded M1 was meant for that device, and
    from which peer it came. That is metadata, not the record.
- **Whoever can write to the key file's directory** can delete the file or put back an older copy
  that opens with the current passphrase, which brings back a removed peer. nerd. does not detect this.

### 3.6 Local malware

- Code that runs as the user can read the keyboard, the screen, the clipboard and nerd.'s memory,
  and can replace the nerd. binary. No rule in this document stops it.
- The rules in section 6 make **accidental** leaks rare (logs, shell history, crash reports,
  clipboard history). They are not a defence against malware.

### 3.7 A paired peer

A peer is trusted to send a record, not to be harmless. Its records and its device name go through
every rule in section 5, and nothing acts on a received record without the user. A malicious peer
can always send a wrong secret.

## 4. Residual risks

These are accepted for v1 and are stated to users in plain words.

1. **Relaying is not prevented**, and not detected.
2. **Jamming is not prevented.** Neither is using up a session or a pairing window.
3. **Metadata leaks**: that a transfer or a pairing happened, when, and how long it was, which gives
   the record's length or the length of the device names. The key file's size hints at the number of
   peers.
4. **Loudness is not secrecy.** No profile hides a transfer.
5. **A weak passphrase** gives the key file to whoever has a copy of it.
6. **A stolen, unlocked identity key** works until every peer has removed it. There is no revocation
   message.
7. **Users can skip the fingerprint comparison.** Nothing else catches an attacker who saw the
   pairing code in time.
8. **Memory is not fully erased**: inside `snow` and `spake2` (#66), in swap and hibernation files,
   and in the terminal's own copy of what it showed.
9. **`snow` and `spake2` have had no independent audit.**
10. **No post-quantum protection.** A recording made today could be opened by a future quantum
    computer.
11. **Malware on either device** wins.
12. **An older key file can be put back** by whoever can write to its directory, which can bring back
    a removed peer. They can also delete the file. nerd. does not detect either.

## 5. Rules for untrusted input

**Untrusted** means: samples from the microphone; every WAV file; every byte, symbol, length and
text decoded from them, also after error correction; and the key file. A decrypted record or
name is authentic but still untrusted.

A pull request that touches such data MUST follow every rule here. The reviewer checks it against the
last column and names the broken rule by its number.

| # | Rule | How to check a pull request |
|---|---|---|
| **U1** | **No panic on any input.** | No `unwrap`, `expect`, `panic!`, `assert!`, `unreachable!` or `todo!` that input can reach, and no `#[allow]` of the panic lints outside tests. Indexing, slicing, division and arithmetic on input-derived values use the checked forms (`get`, `checked_*`), or a check just before proves them safe. The lints enabled in `Cargo.toml` do **not** find these. |
| **U2** | **Samples are cleaned first.** NaN and infinity become 0.0, other values are clamped to [-1, 1]. | One function does it, at the entry of the receiver, for the microphone and WAV files alike. A test feeds NaN, infinity and huge values. |
| **U3** | **Every allocation has a cap** that is a constant or comes from the profile. | No `with_capacity`, `resize`, `collect` or growing buffer sized by an unchecked value. The header's L is used only after check 7 of the [Air Book](air-book.md#72-header). Queues between threads are bounded. The length declared in a WAV file's header is checked against the cap before anything is allocated from it. Caps: table below. |
| **U4** | **Work is bounded**: at most a constant amount per sample block of a given size, whatever the samples are. | Every loop ends at a constant or at a length already checked. No recursion on input. The new search after a failure starts later than the one before ([Air Book 7.4](air-book.md#74-output)). |
| **U5** | **Cheap checks come before cryptography.** | Message kind and body length are checked against [protocol 8](protocol.md#8-message-sizes) before any key operation; the key file's size and Argon2id parameters before Argon2id runs. |
| **U6** | **All or nothing.** | Body bytes leave the air decoder only when the whole body is accepted. Decrypted bytes leave the crypto code only when the tag or `mac` is valid. No partial or "best effort" output, not even for debugging. |
| **U7** | **Errors carry no content.** | Error types hold no body, plaintext or key bytes, and no text from the message. Air errors may name the failure and carry numbers (kind, length, counts, levels). A failed transfer says only "transfer failed", a failed pairing only the message of [protocol 4.3](protocol.md#43-rules), rule 8. |
| **U8** | **Reject, never repair.** | An unknown, duplicate, out-of-order, left-over or non-canonical element is an error. Labels, usernames and issuers are checked as *plain text*, and names as names ([protocol 2](protocol.md#2-identity)), before anything shows or stores them. A record's secret may contain control characters such as line breaks; S8 covers showing it. |
| **U9** | **Bad input gets no answer.** | No failure is reported over the air. The only sounds that input can cause are the answers and repeats of [protocol 7](protocol.md#7-lost-messages-and-timing), with at most 3 sends of a message. An invalid M1 or P1 changes no session state. |
| **U10** | **Every decoder is fuzzed.** | A new or changed function that takes samples, a WAV file, symbols, body bytes, a message or a record is covered by a fuzz target in the CI smoke job (harness: [#20](https://github.com/kash-talel/nerd/issues/20)). If the harness does not exist yet, the pull request names the issue that adds the target. Every crash found becomes a regression test. The key-file decoder SHOULD have a target too. |

Caps for the `audible` profile. They are copied for convenience; the linked documents win.

| Data | Cap | From |
|---|---|---|
| Audio kept for one message | 20.35 s = 976 800 samples (P) | [Air Book 10](air-book.md#10-airtime) |
| Program area | 24 codewords, 768 bytes, 384 symbols (P) | [Air Book 7.2](air-book.md#72-header) |
| Body | 560 bytes | [protocol 8](protocol.md#8-message-sizes) |
| Record; label in it | 512 bytes; 64 bytes | [protocol 6](protocol.md#6-payload-record) |
| Name | 32 bytes | [protocol 2](protocol.md#2-identity) |
| Key file | 4 839 bytes, 64 peers | [protocol 3.3](protocol.md#33-encrypted-payload) |
| Argon2id memory | 1 GiB | [protocol 3.2](protocol.md#32-format-version-1) |
| Length of a WAV file | 120 s by default | [#25](https://github.com/kash-talel/nerd/issues/25) |

## 6. Rules for secrets

A **secret** is any of: private and ephemeral keys, the SPAKE2 key and every key made from it, the
passphrase and the key made from it, the pairing code, the decrypted key-file payload as a buffer, and
a record's encoded bytes, secret, username and issuer. Peer names, public keys and fingerprints taken
out of the payload are not secrets in this sense.

| # | Rule | How to check a pull request |
|---|---|---|
| **S1** | **Secrets live in erasing types** (`zeroize`, `secrecy`) from the moment they exist. | No secret in a plain `String`, `Vec<u8>` or array that is dropped without being erased, including temporary values and function results. Buffers get their full capacity at the start, because growing one leaves an unerased copy. |
| **S2** | **Secrets are erased as soon as they are no longer needed.** | Each secret has a visible end of life: for example, the sender erases the record once M2 is built. Crates use the erasing features required by [protocol 10](protocol.md#10-crates). The only known exceptions are the inner states of `snow` and `spake2` (#66). |
| **S3** | **No readable `Debug`, `Display` or serialisation.** | A type that contains a secret does not derive `Debug` or `Serialize`; its `Debug` prints a fixed placeholder. A test formats it and looks for the secret's bytes. |
| **S4** | **No secret in logs, errors, panic messages or `--json` output**, at any log level. | Every new log, error or JSON field is a count, level, state or type, or one of: label, peer name, public key, fingerprint. Those four are not secrets but are still private (section 2): they appear only in what a command shows its user (terminal or `--json`), never in a log or crash report. |
| **S5** | **Only the key file reaches the disk**, encrypted. | No secret in a temporary, state, configuration, cache or crash file. In WAV file mode, only the messages' sound is written, never keys or session state. |
| **S6** | **Secrets are never command-line arguments.** Other programs and the shell history can see those. | Record secrets come from a prompt or standard input, passphrases from a prompt. Exception: a pairing code MAY be an argument, because it is worthless once its window closes. Until then another program on that machine can read it, so the code can also be typed at a prompt, and the help text says why that is safer. `NERD_PASSPHRASE` is for tests, and its help text says it is unsafe for real use. |
| **S7** | **Prompts do not echo.** | Passphrase and record-secret prompts show nothing, not even the length, and the terminal's echo is restored on exit, error and panic. The pairing code MAY echo. A passphrase prompt never falls back to an echoing read. |
| **S8** | **Showing a secret takes an explicit action**, each time. | Default output has the record's type and label and the peer, nothing else of the record. The TUI shows a mask of fixed width until the user reveals the secret; for a `totp` record it MAY show the current one-time code, never the shared secret. Control characters never reach the terminal ([protocol 6](protocol.md#6-payload-record)). |
| **S9** | **The TUI shows secrets only on the alternate screen**, so they do not stay in the scrollback. | The terminal is restored on exit, error **and panic**. Hiding, timing out and quitting overwrite the secret's cells before the alternate screen is left. Snapshot tests use made-up secrets and check that the masked state has no secret bytes. |
| **S10** | **The clipboard is used only on request, and cleared.** | Cleared after 30 seconds, or earlier on exit, error, panic or a handled interrupt such as Ctrl-C, but only if it still holds nerd.'s value. A command that copies does not exit before it has cleared. Where the system allows it, the value is kept out of clipboard history and cloud sync; where it does not, the documentation says so. |
| **S11** | **Tags and codes are compared in constant time.** | No `==` on a tag, `mac`, key or other secret. |
| **S12** | **Randomness comes only from the operating system**, and its failure stops the operation. | No other generator and no fallback for keys, salts, nonces or codes. Fixed randomness for tests cannot be reached from the released binary. Tests and vectors contain only made-up or published test secrets. |

*Note:* S10 cannot help if nerd. is killed, or if another program has already copied the clipboard.

## 7. When not to use nerd.

nerd. is for one small secret between **two of your own computers that share no network**, each with a
speaker and a microphone. Something else is better when:

| Situation | Better |
|---|---|
| A phone is involved | **A QR code.** It is faster, needs no pairing, and only a camera that sees the screen can read it. It is usually not encrypted, so check who can see the screen. |
| Both machines are on the same network and use shush | **shush LAN sync**, once it is complete. It is faster, both sides confirm, and nothing is broadcast to the room. |
| You need to move files, or many secrets | An encrypted USB drive. A record holds at most 502 bytes of secret. |
| Transfers must be proof that the peer is close | A cable or a USB drive. Sound can be relayed (3.3). |
| Nobody may know that a transfer happened | Not nerd. Everyone in earshot can tell (3.1). |
| Someone may want to block you | A cable or a USB drive. Sound can be jammed (3.4). |
| One of the machines may have malware | Neither nerd. nor anything else that shows the secret on that machine (3.6). |
| The rules for the machine forbid sound, microphones or links to other machines | Not nerd. An air gap often exists by policy: ask its owner first. |

## 8. Changes

A change to the protocol, the air format or the handling of secrets that alters a row in section 3, a
risk in section 4 or a rule MUST update this document in the same pull request. Rule numbers are never
reused.
