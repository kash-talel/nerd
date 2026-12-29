# The big picture

nerd. moves one small secret from one computer to another using only a speaker and a microphone.
This page follows that secret the whole way. The exact rules are in the
[specs](../spec/README.md); nothing on this page is implemented yet, and numbers that the specs call
provisional may change.

## Before the path starts

- The two devices were **paired** once: each stored the other's public key, after the users compared
  short fingerprints on both screens.
- The **receiver speaks first**. It plays a short request (M1) with a fresh one-time key. The sender
  answers with M2, which carries the secret.

M1 and M2 both travel the path below. The diagram follows M2.

## The path

```mermaid
flowchart TB
    subgraph sender["Sender"]
        R1["Record"] -->|1| NE["Noise: encrypt"]
        NE -->|2| FR["Frame: add header"]
        FR -->|3| CI["CIRC-lite: add repair bytes, reorder"]
        CI -->|4| MF["MFSK: bytes to tones"]
        MF -->|5| SP["Speaker"]
    end
    SP -->|6| RO(("Room"))
    RO -->|7| MIC["Microphone"]
    subgraph receiver["Receiver"]
        MIC -->|8| CH["Chirp search"]
        CH -->|9| GO["Goertzel: tones to bytes"]
        GO -->|10| ER["Erasures: mark doubtful bytes"]
        ER -->|11| RS["Reed-Solomon: repair"]
        RS -->|12| ND["Noise: check and decrypt"]
        ND -->|13| R2["Record"]
    end
```

## Arrow by arrow

| # | Goes in | Comes out | What can go wrong in a real room | What fixes it |
|--:|---|---|---|---|
| 1 | The **record**: type, label, secret and a few optional fields, at most 512 bytes | The record encrypted and sealed with a tag, plus the sender's one-time public key: 48 bytes more than the record | Everyone in earshot records it and keeps it forever | **Noise KK**: without a device key, the recording cannot be read |
| 2 | The encrypted **body** | An 8-byte header (who speaks this format, which message, how long) and the body | A receiver that trusts a forged length could run out of memory | **Framing**: the length is checked against a fixed maximum before it is used |
| 3 | Header and body | The header with 24 repair bytes; the body with repair bytes added twice and its byte order shuffled | Later noise will damage bytes, often many in a row | **Reed-Solomon** repair bytes and the **interleaver** are added here, before the damage |
| 4 | Coded bytes | 48,000 numbers per second describing the sound: a rising **chirp**, then 2 bytes every 50 ms as four tones, then a falling chirp | Tones that start or stop abruptly click and spill into other pitches | **MFSK synthesis** fades each tone in and out |
| 5 | Numbers in memory | Air pressure waves | The speaker plays some pitches weakly, or distorts when too loud | A limited peak level, only middle pitches (1500 to 5000 Hz), and four separate pitch ranges |
| 6 | The clean sound | Sound bouncing around the room | **Echo** smears each tone into the next | A 10 ms silence after each tone, and every second symbol shifted by 25 Hz so an echo lands between the pitches now being measured |
| 7 | Sound mixed with echo, speech, fans, keyboard and door noise | Recorded samples | Noise drowns tones; the system's "noise suppression" or automatic volume control alters them; the two computers' clocks run at slightly different speeds | **Reed-Solomon** repairs damaged bytes. Turn audio "enhancements" off. Messages are short enough that the clock difference stays small |
| 8 | A continuous stream of samples | The exact sample where a message starts | Noise hides the start, or someone plays a fake one | **Chirp search** (a matched filter) finds the sweep even in noise; after a failed message the receiver keeps searching |
| 9 | Samples of one symbol at a time | The strongest pitch in each of the four ranges, so 2 bytes, and how clear the winner was | A weak or noisy pitch makes the wrong tone win | **Gray code** makes a slip to the next pitch cost only 1 bit; Reed-Solomon repairs the byte |
| 10 | Bytes and how clear each one was | The same bytes, some marked "probably wrong" | Too many marks waste repair power; a wrong byte may look clear | An **erasure** mark halves the repair cost of a bad byte; unmarked errors are still found |
| 11 | The received bytes and marks | The exact body the sender encoded, or a failure | A long loud noise destroys more than the code can repair; rarely, the code "repairs" to the wrong bytes | **CIRC-lite**: the inner code repairs small damage and marks what it cannot, the outer code repairs that. The next layer catches wrong repairs |
| 12 | The body (48 bytes plus the record) | The record, or "transfer failed" | A replayed, forged or altered message | **Noise KK**: the tag fails for anything not made by the paired device for this session |
| 13 | The decrypted record | A checked record on the receiver | A paired but hostile or buggy sender sends a malformed record or terminal control characters | **Record rules**: strict decoding, and control characters never reach the terminal |

Details worth knowing:

- The header has its own strong code (8 data bytes, 24 repair bytes) and is not shuffled, because the
  receiver needs the length before it can undo the shuffle. It is not encrypted.
- The receiver may mark erasures from how unclear a tone was (arrow 10). It must, in any case, pass
  the inner code's failures to the outer code as erasures, which happens inside arrow 11.
- **Lost message:** if Reed-Solomon fails, the devices send the same bytes again, at most 3 times in
  total. If all fail, the user sees the failure and starts over.
- **What nothing fixes:** someone can always jam the sound, or carry it live to another place. See
  the [residual risks](../spec/security-model.md#4-residual-risks).

A transfer of a 20-byte one-time-password secret takes about 7 seconds of sound: M1 is 2.75 s and
M2 is 4.35 s.

## Glossary

**Sound and measurement**

- **Sample**: one number giving the sound pressure at one instant.
- **Sample rate**: how many samples are taken each second. nerd. uses 48,000.
- **Hz** (hertz): times per second; for sound it measures pitch, called frequency. A **tone** is a
  sound of a single frequency.
- **Nyquist**: the highest frequency that samples can represent, which is half the sample rate, so
  24,000 Hz here.
- **dB** (decibel): a way of comparing two strengths on a scale of multiplications. Adding 10 dB
  means 10 times the power.
- **SNR** (signal-to-noise ratio): how much stronger the wanted sound is than the noise, in dB. Higher
  is better.
- **Window**: a short slice of samples that is measured as one piece. Fading its edges in and out
  reduces false readings at other frequencies.
- **FFT** (fast Fourier transform): a fast method that reports how strong each of many evenly spaced
  frequencies is in a window.
- **Bin**: one of those measured frequencies. A longer window gives bins that are closer together; 40
  milliseconds gives one every 25 Hz.

**Finding the message**

- **Chirp**: a tone whose frequency sweeps steadily up or down.
- **Correlation**: a score for how alike two stretches of samples are, made by multiplying them
  sample by sample and adding the results. Sliding a known chirp along a recording and scoring each
  position shows where the chirp is.
- **Impulse response**: what a microphone records after a single very short click: the click followed
  by its echoes. It describes what the room, speaker and microphone do to any sound.
- **RT60**: how many seconds the echoes in a room take to fade by 60 dB, which is to a millionth of
  their power.

**Sending bytes**

- **Symbol**: one unit of sound that carries data. In nerd. it lasts 50 milliseconds and carries 2
  bytes.
- **Parity**: extra bytes calculated from the data and sent with it, so that damage can be found and
  repaired.
- **Codeword**: a block of data bytes together with its parity bytes.
- **Syndrome**: numbers the receiver calculates from a received codeword. They are all zero if it is a
  valid codeword, and otherwise hold clues about which bytes are wrong.
- **Erasure**: a byte that the receiver knows may be wrong, so the position is known and only the value
  must be recovered.
- **Interleaving**: sending bytes of different codewords in turn, so that one burst of noise damages a
  little of each instead of destroying one.

**Cryptography**

- **AEAD** (authenticated encryption with associated data): encryption that hides a message and also
  detects any change to it, or to other information checked along with it. The detection value it adds
  is called a tag.
- **Ephemeral key**: a key made for one exchange and erased right after it.
- **Forward secrecy**: the property that stealing a device's permanent key later does not let anyone
  read transfers recorded earlier.
- **PAKE** (password-authenticated key exchange): a way for two devices that share a short code to
  agree on a strong key, where listening to the exchange gives no way to test guesses at the code.
  nerd. uses one called SPAKE2.

## Interview questions

**1. Why encrypt before adding error correction?**
The receiver can only decrypt the exact bytes that were encrypted; one wrong bit makes the tag fail.
So error correction wraps the ciphertext, repairs it first, and only then is it decrypted.

**2. If Reed-Solomon repairs errors, why is it not enough to trust the data?**
It protects against accidents, not people. Anyone can compute valid parity bytes, and heavy damage
can be "repaired" into wrong data. Only the tag proves who made a message and that it is unchanged.

**3. Why not ultrasonic?**
Many speakers, microphones and audio drivers handle very high frequencies badly or filter them out,
so it is less reliable. It is not secret either, since a suitable microphone records it. An
experimental profile is planned separately ([#59](https://github.com/kash-talel/nerd/issues/59)).

**4. Why write your own Reed-Solomon but not your own cryptography?**
A bug in Reed-Solomon shows up as a failed transfer, can be tested against known damage, and the tag
still rejects wrong bytes. A cryptography bug usually passes every ordinary test while leaking the
secret, so nerd. uses existing libraries. The code must still be fuzzed, because it parses untrusted
input.

**5. Why does the receiver speak first?**
Its request carries a fresh ephemeral key, and the answer is locked to that key. An old recording of
an answer therefore fails in every new session, with no clocks or counters.

**6. How can a 25-bit pairing code be safe?**
SPAKE2 gives a listener nothing to test guesses against, so each guess needs a live attempt, and a
pairing window allows only 3. With a plain hash of the code, all 42 million codes could be tried
offline.

**7. What do two codes and an interleaver give you over one code?**
A noise burst damages bytes in a row. Shuffling spreads them over several codewords, and when the
inner code gives up on one, the outer code is told where the damage is and can often repair it.

**8. Why Goertzel rather than an FFT?**
The receiver only needs the strength of 64 known frequencies per symbol. Goertzel computes exactly
those, one at a time, and is short enough to write and check by hand.

**9. Does "it only works in the same room" hold?**
No. Sound can be carried live over a phone call. The attacker cannot read or change the secret, but
a successful transfer is no proof that the two devices are near each other.

**10. What does an attacker in the room still get?**
The fact that a transfer happened, when, and how long each message was, which reveals the length of
the record. They can also block it with noise.
