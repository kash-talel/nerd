# The Air Book (air version 1)

Status: **normative, with provisional values**. This is nerd.'s equivalent of the Compact Disc's
*Red Book*: it defines how bytes become sound and back. What the body bytes mean (pairing,
encryption, payload records) is defined in [`protocol.md`](protocol.md).

**MUST**, **SHOULD** and **MAY** have their RFC 2119 meaning. Paragraphs marked *Note* explain and
do not add rules. **(P)** marks a **provisional** value: the measurements in
[#34](https://github.com/kash-talel/nerd/issues/34) may change it before it is frozen. Every value
computed from a (P) value (sample positions, airtimes, the worked example) is provisional too.

Conventions: `0x` numbers are hexadecimal; indices start at 0; multi-byte integers are
big-endian; the *high nibble* of a byte is its upper 4 bits; `div` and `mod` are integer division
and remainder; `ceil` rounds up.

## Message layout

One message is these parts, back to back:

| Part | Content | Duration | Samples |
|---|---|---:|---:|
| Lead-in | up-chirp | 200 ms (P) | 9 600 |
| | silence | 50 ms (P) | 2 400 |
| Header block | 32 bytes = 16 symbols | 800 ms (P) | 38 400 |
| Program area | 32·N bytes = 16·N symbols | N × 800 ms (P) | N × 38 400 |
| Lead-out | down-chirp | 100 ms (P) | 4 800 |

N is the number of codewords the body needs (section 5). Sample 0 is the first sample of the
up-chirp, so header symbol 0 starts at sample 12 000 (P).

## 1. Signal

- Mono, **48 000 samples per second**, each sample an `f32` in [-1, 1].
- Peak level: no sample may exceed **0.8** (P) in absolute value. Each of the four simultaneous
  tones has amplitude 0.8 / 4 = **0.2** (P), so their sum cannot exceed the peak in any phase.
  Chirps have amplitude **0.8** (P).
- Every tone and every chirp starts and ends with a raised-cosine ramp of R = **192 samples**
  (4 ms) (P). The ramps are **inside** the stated duration. For a sound of `len` samples, the gain is

  ```
  g(n) = ½ · (1 − cos(π · (n + ½) / R))      for n < R
  g(n) = g(len − 1 − n)                      for n ≥ len − R
  g(n) = 1                                   otherwise
  ```

*Note:* without ramps, a tone that starts or stops abruptly clicks and splatters energy over other
frequencies.

## 2. Profile `audible`

Profile id `0x01`.

| Parameter | Value |
|---|---|
| Sub-bands | 4 (P), all sounding at once |
| Tones per sub-band | 16 (P), one sounding at a time (4 bits) |
| Tone spacing | 50 Hz (P) |
| Sub-band b lowest tone (even grid) | 1600 + 800·b Hz (P): 1600, 2400, 3200, 4000 |
| Odd-symbol offset | +25 Hz (P) |
| Tone length | 40 ms = 1 920 samples (P) |
| Guard after each tone (silence) | 10 ms = 480 samples (P) |
| Symbol length | 50 ms = 2 400 samples (P) |
| Symbol content | 2 bytes |
| Maximum body length | 560 bytes (P), see section 4 |

Symbols are numbered from s = 0 at the first header symbol. The numbering **continues** through
the program area, whose first symbol is always s = 16. The frequency of tone index `i` (0..15) in
sub-band `b` (0..3) of symbol `s` is

```
f(s, b, i) = 1600 + 800·b + 50·i + 25·(s mod 2)   Hz
```

All tones lie between 1600 and 4775 Hz. With `n` counted from the start of the symbol, the
symbol's samples are

```
x(n) = g(n) · Σ over b of 0.2 · sin(2π · f(s, b, i_b) · n / 48000)    0 ≤ n < 1920
x(n) = 0                                                             1920 ≤ n < 2400
```

*Note:* a 40 ms tone measured over its full length has nulls every 25 Hz, so every tone of both
grids falls on a null of every other. The ramps make this approximate: a neighbour 25 Hz or 50 Hz
away leaks in at about −19 dB. The alternating grid puts the echo of the previous symbol between
the current symbol's bins.

### Bytes to symbols

Symbol `s` carries two consecutive bytes, `B0` then `B1`, one nibble per sub-band:

| Sub-band 0 | Sub-band 1 | Sub-band 2 | Sub-band 3 |
|---|---|---|---|
| high nibble of B0 | low nibble of B0 | high nibble of B1 | low nibble of B1 |

### Nibbles to tones (Gray code)

Tone index `i` carries the nibble `i XOR (i >> 1)`. The sender uses the inverse:

| Nibble | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | A | B | C | D | E | F |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| Tone index | 0 | 1 | 3 | 2 | 7 | 6 | 4 | 5 | 15 | 14 | 12 | 13 | 8 | 9 | 11 | 10 |

*Note:* neighbouring tones differ in exactly one bit, so a slip to the next tone flips one bit.

## 3. Lead-in

A linear up-chirp from **1500 Hz to 5000 Hz** in **200 ms** (P), then **50 ms** of silence (P).
A chirp from `f0` to `f1` lasting `T` seconds, with t = n / 48000, is

```
x(n) = g(n) · 0.8 · sin(2π · (f0·t + (f1 − f0)·t² / (2T)))
```

The chirp gives the receiver the start of the message and its symbol timing.

## 4. Header block

Eight data bytes:

| Offset | Size | Field | Value |
|---:|---:|---|---|
| 0 | 2 | magic | `0x6E 0x64` ("nd") |
| 2 | 1 | `air_version` | `0x01` |
| 3 | 1 | profile id | `0x01` = `audible`; all others unassigned |
| 4 | 1 | message kind | table below |
| 5 | 1 | flags | `0x00`; all bits reserved |
| 6 | 2 | body length L | u16, big-endian, 0 to the profile's maximum |

| Kind | Message (defined in `protocol.md`) |
|---:|---|
| `0x01` | M1, transfer message 1 |
| `0x02` | M2, transfer message 2 |
| `0x11` | P1, pairing message 1 |
| `0x12` | P2, pairing message 2 |
| `0x13` | P3, pairing message 3 |

All other kinds are unassigned.

The eight bytes are encoded with **RS(32,8)** (P), see section 5.1, which corrects up to 12 wrong
bytes. The 32 codeword bytes are sent in order as symbols 0 to 15. The header is not interleaved.

**Maximum body length**: 560 bytes (P). It is the largest message in
[`protocol.md`](protocol.md#8-message-sizes): an M2 with a 512-byte payload record, a 32-byte
ephemeral key and a 16-byte tag. L = 0 is valid on the air: the program area is then empty.
`protocol.md` decides which lengths each message kind accepts.

*Note:* the header is not encrypted, and Reed-Solomon is not authentication. Anyone can play a
valid header.

## 5. Program area (CIRC-lite)

As on a CD, two Reed-Solomon codes work together: body → outer code **C2** → interleaver → inner
code **C1** → transmission order.

### 5.1 Reed-Solomon convention

C1, C2 and the header code share one convention:

- Field GF(2⁸) with polynomial `0x11D` (x⁸ + x⁴ + x³ + x² + 1) and generator α = `0x02`.
- Generator polynomial of RS(n,k): g(x) = (x − α⁰)(x − α¹) … (x − α^(n−k−1)).
- Systematic: the k data bytes come first, unchanged, then the n − k parity bytes.
- The first byte is the coefficient of the highest power, x^(n−1). Parity is the remainder of
  data(x) · x^(n−k) divided by g(x).

RS(n,k) corrects `e` errors and `f` erasures whenever 2e + f ≤ n − k.

### 5.2 Encoding

1. **Pad.** N = ceil(L / 24). Append `0x00` bytes until the body is 24·N bytes long. If L is a
   non-zero multiple of 24, nothing is appended. If L = 0, then N = 0 and the program area is empty.
2. **C2, RS(28,24)** (P). Padded bytes 24·r to 24·r + 23 are the data of codeword X[r], for r in
   0..N−1. X[r][c] is its byte c, for c in 0..27.
3. **Interleave** (P). Write the C2 codewords as the rows of an N × 28 matrix and read it column by
   column: I[c·N + r] = X[r][c].
4. **C1, RS(32,28)** (P). Interleaved bytes 28·j to 28·j + 27 are the data of codeword Y[j], for j
   in 0..N−1. Y[j][c] is its byte c, for c in 0..31.
5. **Transmission order** (P). Send byte 0 of every C1 codeword, then byte 1 of every codeword, and
   so on. Even columns go through the codewords upwards, odd columns downwards. The program area is
   A[0] … A[32·N − 1], where

   ```
   A[c·N + k] = Y[j][c]     j = k            if c is even
                            j = N − 1 − k    if c is odd         k in 0..N−1
   ```

6. **Symbols.** Bytes A[2q] and A[2q + 1] are carried by symbol 16 + q. The program area is always
   an even number of bytes, so no symbol is half empty.

*Notes:*

- **Bursts.** Any 2·N consecutive bytes of A contain at most 2 bytes of each C1 codeword, which C1
  corrects for certain. So a burst that damages at most N consecutive symbols is always repaired if
  the rest arrived intact. A noise of N × 50 ms that starts in the middle of a symbol touches N + 1
  symbols, so the guaranteed noise length is one symbol less. Sent one codeword after the other,
  only 2 bytes would be guaranteed, whatever N is.
- **Sub-bands.** The up-and-down order gives each C1 codeword 16 bytes in sub-bands 0–1 and 16 in
  sub-bands 2–3, for every N, so a weak part of the spectrum does not fall on one codeword.
- **What C2 adds.** One failed C1 codeword erases at most ceil(28 / N) bytes of each C2 codeword.
  C2 can always restore that when N ≥ 7 (bodies of 145 bytes or more). In shorter messages C2
  cannot replace a whole failed C1 codeword. It then ignores the marks (section 7.3, step 4) and
  succeeds only if each C2 codeword holds at most 2 wrong bytes.
- **N = 1.** The interleaver changes nothing, and X[0] is already a multiple of C1's generator, so
  the four C1 parity bytes are always `0x00`. Such a body is only as strong as one RS(28,24)
  codeword. The v1 messages are all longer than 24 bytes.
- **No scrambler.** Padding and other repeated bytes produce repeated tones. Real bodies are nearly
  all ciphertext or keys, which already look random.

## 6. Lead-out

A linear down-chirp from **5000 Hz to 1500 Hz** in **100 ms** (P), using the formula of section 3.
It starts right after the guard of the last symbol.

The lead-out only marks the end for listeners and displays. A receiver MUST NOT need it to accept a
body, and MUST NOT treat it as evidence that the body is correct.

## 7. Receiver rules

Everything the microphone delivers is untrusted: anyone in the room can play sound.

### 7.1 Robustness

- No input may cause a panic, unbounded memory use or unbounded work per sample. This includes NaN
  and infinite samples, which are replaced by 0.0, and finite samples outside [-1, 1], which are
  clamped to that range, both before any other processing.
- Memory for audio and symbols is bounded by the longest message of the profile.

### 7.2 Header

After a lead-in, the receiver demodulates symbols 0 to 15, decodes RS(32,8), and then checks in
this order. The first failing check rejects the message:

| # | Check | Failure |
|---:|---|---|
| 1 | RS(32,8) decodes | `HeaderUncorrectable` |
| 2 | magic is `0x6E 0x64` | `BadMagic` |
| 3 | `air_version` is one this receiver implements | `UnsupportedVersion` |
| 4 | profile id is the profile it is listening with | `UnknownProfile` |
| 5 | message kind is assigned | `UnknownKind` |
| 6 | flags are `0x00` | `ReservedFlags` |
| 7 | L ≤ the profile's maximum body length | `LengthOverCap` |

Check 7 MUST pass **before** any allocation, loop bound or waiting time is derived from L. For
`audible`, an accepted header leads to at most 24 codewords, 768 bytes and 384 symbols (P).

### 7.3 Body

1. Collect exactly 16·N symbols and undo the transmission order.
2. Decode each C1 codeword. If it fails, keep its 28 data bytes as received and mark them all as
   erasures.
3. Undo the interleaver, bytes and erasure marks together.
4. Decode each C2 codeword with its erasures. If it has more than 4 (n − k) erasures, ignore the
   marks and decode it for errors only, using the data bytes as they were received.
5. Check that all 24·N − L padding bytes are `0x00`.
6. Output the first L bytes.

The receiver MAY also mark bytes as erasures for C1 or the header code when the demodulator was not
confident. It MAY decode more strongly than these steps, but not less. In particular, if step 4
ignored marks, the body that the steps give may be a wrong one. A receiver that then finds another
body by marking bytes MAY output that one instead, if encoding it gives a program area that differs
from the received one in fewer bytes.

*Note:* with f = n − k erasures, Reed-Solomon always finds *some* codeword, so success then proves
nothing.

The body has failed (`BodyUncorrectable`) if any of these is true:

- the audio ends before all 16·N symbols have arrived;
- any C2 codeword cannot be decoded;
- any padding byte is not `0x00`.

### 7.4 Output

- A body is delivered whole or not at all. On failure the receiver MUST NOT output, log or display
  any body bytes, not even from codewords that decoded.
- An error names the failure and carries no decoded bytes.
- A delivered body is still **untrusted**: Reed-Solomon can "correct" to the wrong codeword, and
  anyone can send a valid message. Only the authentication in `protocol.md` makes it trusted.
- After a message or a failure, the receiver goes back to searching for a lead-in. After a header
  or body failure it SHOULD search again from just after the chirp of the failed message, so that a
  false detection, a forged header or an aborted message does not hide a real message. Each new
  search starts later than the one before, so the work stays bounded.

*Note:* timing comes from the lead-in only. Over the longest message (20.35 s), clocks that differ
by 100 ppm drift about 2 ms apart, a fifth of the guard.

## 8. Versioning

- This document defines `air_version` = **1**.
- Any change to this document that changes the sound sent for the same input, or which sounds a
  receiver must accept, bumps `air_version` and needs new test vectors. Existing vectors are never
  regenerated. The only exceptions are the two below.
- **Exception until the freeze:** version 1 is not released. Until #34 freezes the values, (P)
  values may change without a bump. The same change must update the worked example and the airtime
  table, and replace any test vector it makes invalid. Vectors made before the freeze are
  provisional too.
- Magic, `air_version` and their positions stay the same in every later version that keeps this
  header code, so old receivers can report `UnsupportedVersion`.
- **Exception for new ids:** assigning a profile id or a message kind changes no existing message
  and needs no bump. Receivers that do not know the new id answer `UnknownProfile` or `UnknownKind`.

## 9. Worked example

The 10-byte body `hello nerd`, sent as kind `0x01`. The example shows the encoding only: a real M1
is longer.

**Header.** Data `6E 64 01 01 01 00 00 0A`, RS(32,8) codeword:

```
6E 64 01 01 01 00 00 0A 40 87 B3 07 D8 69 A1 5F
EE 88 DB CE 51 83 29 FE 05 40 4C 8F 19 2F F6 0D
```

**Body.** L = 10, so N = ceil(10 / 24) = 1 and 14 zero bytes are appended.

```
body      68 65 6C 6C 6F 20 6E 65 72 64
padded    68 65 6C 6C 6F 20 6E 65 72 64 00 00 00 00 00 00 00 00 00 00 00 00 00 00
C2 X[0]   (padded) 4D 19 BA B1
I         the same 28 bytes (N = 1)
C1 Y[0]   (X[0]) 00 00 00 00
A         the same 32 bytes (N = 1)
```

**Symbols.** Start times count from the first sample of the lead-in. Each symbol is 40 ms of tone
and 10 ms of guard. Nibbles, tones and frequencies are listed for sub-bands 0 to 3.

| s | Start (ms) | Bytes | Nibbles | Tone indices | Frequencies (Hz) |
|--:|--:|---|---|---|---|
| 0 | 250 | 6E 64 | 6 E 6 4 | 4, 11, 4, 7 | 1800, 2950, 3400, 4350 |
| 1 | 300 | 01 01 | 0 1 0 1 | 0, 1, 0, 1 | 1625, 2475, 3225, 4075 |
| 2 | 350 | 01 00 | 0 1 0 0 | 0, 1, 0, 0 | 1600, 2450, 3200, 4000 |
| 3 | 400 | 00 0A | 0 0 0 A | 0, 0, 0, 12 | 1625, 2425, 3225, 4625 |
| 4 | 450 | 40 87 | 4 0 8 7 | 7, 0, 15, 5 | 1950, 2400, 3950, 4250 |
| 5 | 500 | B3 07 | B 3 0 7 | 13, 2, 0, 5 | 2275, 2525, 3225, 4275 |
| 6 | 550 | D8 69 | D 8 6 9 | 9, 15, 4, 14 | 2050, 3150, 3400, 4700 |
| 7 | 600 | A1 5F | A 1 5 F | 12, 1, 6, 10 | 2225, 2475, 3525, 4525 |
| 8 | 650 | EE 88 | E E 8 8 | 11, 11, 15, 15 | 2150, 2950, 3950, 4750 |
| 9 | 700 | DB CE | D B C E | 9, 13, 8, 11 | 2075, 3075, 3625, 4575 |
| 10 | 750 | 51 83 | 5 1 8 3 | 6, 1, 15, 2 | 1900, 2450, 3950, 4100 |
| 11 | 800 | 29 FE | 2 9 F E | 3, 14, 10, 11 | 1775, 3125, 3725, 4575 |
| 12 | 850 | 05 40 | 0 5 4 0 | 0, 6, 7, 0 | 1600, 2700, 3550, 4000 |
| 13 | 900 | 4C 8F | 4 C 8 F | 7, 8, 15, 10 | 1975, 2825, 3975, 4525 |
| 14 | 950 | 19 2F | 1 9 2 F | 1, 14, 3, 10 | 1650, 3100, 3350, 4500 |
| 15 | 1000 | F6 0D | F 6 0 D | 10, 4, 0, 9 | 2125, 2625, 3225, 4475 |
| 16 | 1050 | 68 65 | 6 8 6 5 | 4, 15, 4, 6 | 1800, 3150, 3400, 4300 |
| 17 | 1100 | 6C 6C | 6 C 6 C | 4, 8, 4, 8 | 1825, 2825, 3425, 4425 |
| 18 | 1150 | 6F 20 | 6 F 2 0 | 4, 10, 3, 0 | 1800, 2900, 3350, 4000 |
| 19 | 1200 | 6E 65 | 6 E 6 5 | 4, 11, 4, 6 | 1825, 2975, 3425, 4325 |
| 20 | 1250 | 72 64 | 7 2 6 4 | 5, 3, 4, 7 | 1850, 2550, 3400, 4350 |
| 21 | 1300 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1625, 2425, 3225, 4025 |
| 22 | 1350 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1600, 2400, 3200, 4000 |
| 23 | 1400 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1625, 2425, 3225, 4025 |
| 24 | 1450 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1600, 2400, 3200, 4000 |
| 25 | 1500 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1625, 2425, 3225, 4025 |
| 26 | 1550 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1600, 2400, 3200, 4000 |
| 27 | 1600 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1625, 2425, 3225, 4025 |
| 28 | 1650 | 4D 19 | 4 D 1 9 | 7, 9, 1, 14 | 1950, 2850, 3250, 4700 |
| 29 | 1700 | BA B1 | B A B 1 | 13, 12, 13, 1 | 2275, 3025, 3875, 4075 |
| 30 | 1750 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1600, 2400, 3200, 4000 |
| 31 | 1800 | 00 00 | 0 0 0 0 | 0, 0, 0, 0 | 1625, 2425, 3225, 4025 |

**Timing.**

| Part | Start (ms) | End (ms) |
|---|--:|--:|
| Up-chirp | 0 | 200 |
| Silence | 200 | 250 |
| Header, symbols 0–15 | 250 | 1050 |
| Program area, symbols 16–31 | 1050 | 1850 |
| Lead-out | 1850 | 1950 |

The total is 1.95 s (93 600 samples), as in the airtime table.

### Interleaving with N = 2

With N = 1 both reorderings do nothing, so this second example shows them. The body is the 48 bytes
`00 01 … 2F`, with no padding.

```
X[0]  00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F 10 11 12 13 14 15 16 17 69 05 FB 97
X[1]  18 19 1A 1B 1C 1D 1E 1F 20 21 22 23 24 25 26 27 28 29 2A 2B 2C 2D 2E 2F 1D 6A E2 95

Y[0]  00 18 01 19 02 1A 03 1B 04 1C 05 1D 06 1E 07 1F 08 20 09 21 0A 22 0B 23 0C 24 0D 25 BA E4 C9 97
Y[1]  0E 26 0F 27 10 28 11 29 12 2A 13 2B 14 2C 15 2D 16 2E 17 2F 69 1D 05 6A FB E2 97 95 27 6A FB B6

A     00 0E 26 18 01 0F 27 19 02 10 28 1A 03 11 29 1B
      04 12 2A 1C 05 13 2B 1D 06 14 2C 1E 07 15 2D 1F
      08 16 2E 20 09 17 2F 21 0A 69 1D 22 0B 05 6A 23
      0C FB E2 24 0D 97 95 25 BA 27 6A E4 C9 FB B6 97
```

A starts with column 0 upwards (`00` from Y[0], `0E` from Y[1]), then column 1 downwards (`26` from
Y[1], `18` from Y[0]).

## 10. Airtime

Airtime = 250 ms lead-in + 800 ms header + N × 800 ms program area + 100 ms lead-out, with
N = ceil(L / 24). All values are provisional.

| Body L (bytes) | N | Program area (bytes) | Body symbols | Lead-in (s) | Header (s) | Body (s) | Lead-out (s) | **Total (s)** |
|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| 10 (worked example) | 1 | 32 | 16 | 0.25 | 0.80 | 0.80 | 0.10 | **1.95** |
| 32 | 2 | 64 | 32 | 0.25 | 0.80 | 1.60 | 0.10 | **2.75** |
| 64 | 3 | 96 | 48 | 0.25 | 0.80 | 2.40 | 0.10 | **3.55** |
| 128 | 6 | 192 | 96 | 0.25 | 0.80 | 4.80 | 0.10 | **5.95** |
| 256 | 11 | 352 | 176 | 0.25 | 0.80 | 8.80 | 0.10 | **9.95** |
| 512 | 22 | 704 | 352 | 0.25 | 0.80 | 17.60 | 0.10 | **18.75** |
| 560 (maximum) | 24 | 768 | 384 | 0.25 | 0.80 | 19.20 | 0.10 | **20.35** |

Airtime grows in steps of 24 body bytes: every body from 25 to 48 bytes takes 2.75 s.

The messages of [`protocol.md`](protocol.md#8-message-sizes):

| Message | Body L (bytes) | N | **Total (s)** |
|---|--:|--:|--:|
| M1 | 48 | 2 | **2.75** |
| M2, 20-byte TOTP secret, label `GitHub` | 84 | 4 | **4.35** |
| M2, smallest to largest | 59 to 560 | 3 to 24 | **3.55 to 20.35** |
| P1 | 33 | 2 | **2.75** |
| P2, device name of 1 to 32 bytes | 82 to 113 | 4 to 5 | **4.35 to 5.15** |
| P3, device name of 1 to 32 bytes | 65 to 96 | 3 to 4 | **3.55 to 4.35** |
