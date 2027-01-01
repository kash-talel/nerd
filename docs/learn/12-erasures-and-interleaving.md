# 12: Erasures and interleaving

[Chapter 11](11-reed-solomon.md) ended with a decoder that finds wrong bytes on its own. This chapter
is about making its work easier.

- **[Part 1](#part-1-erasures)** is about erasures: what the decoder gains when somebody tells it which
  bytes are bad.
- **[Part 2](#part-2-interleaving)** is about interleaving: how the order of the bytes turns one long
  noise into small damage in many places, and how two codes work together.
- **[Erasures in practice](#erasures-in-practice)** joins them with the receiver's ear and measures the
  gain.

The code for part 1 is `decode_with_erasures` in [`rs.rs`](../../crates/nerd-fec/src/rs.rs). Part 2 is
in [`interleave.rs`](../../crates/nerd-fec/src/interleave.rs) and
[`circ.rs`](../../crates/nerd-fec/src/circ.rs). As in chapter 11, every `+` and `·` is the GF(256) kind, so `+` is XOR.

# Part 1: erasures

## Errors and erasures

Two people read a printed page to you. The first misreads a word and does not notice. The second stops
and says "there is a coffee stain on this word". Both lost one word, but the second loss is easier to
fix: you already know where to look.

- An **error** is a wrong byte that nobody knows about. Its position and its value are both missing.
- An **erasure** is a byte that somebody has marked as unreliable. Only its value is missing.

Who marks bytes in nerd.?

- **The inner code.** The body is protected twice, by an outer code C2 and an inner code C1. When C1
  cannot repair one of its codewords, it marks all of its data bytes for C2. The CD does the same with
  its two codes, which have the same names.
- **The part that listens to the tones** (the demodulator), later. When two pitches are almost equally
  loud, it can say "probably this one, but I am not sure".

## The price of a repair

From chapter 11: each parity byte gives the receiver one equation. An error has two unknowns, *where*
and *what*, so it costs two parity bytes. An erasure has one unknown, so it costs one. With e errors
and f erasures, the repair works whenever

```
2·e + f ≤ n − k
```

For RS(28,24) and RS(32,28), which have 4 parity bytes:

| Erasures f | Errors e that can be repaired as well |
|---:|---:|
| 0 | 2 |
| 1 | 1 |
| 2 | 1 |
| 3 | 0 |
| 4 | 0 |

So these codes repair 2 bytes without help, and 4 when the positions are known. An odd number of
erasures wastes one parity byte: one equation is left over, and that is not enough for an error.

A marked byte costs its parity byte even if it turns out to be right. So marks should be used only
where there is real doubt.

## An example by hand

This is the word of chapter 11 with one more wrong byte. RS(7,3) has 4 parity bytes:

```
position p     6  5  4  3  2  1  0
sent          01 02 03 8B F3 8E F6
received      01 07 03 89 F3 8F F6
error            05    02    01
marked            ?           ?
```

Three errors would cost 6 parity bytes. The decoder of chapter 11 has only 4 and reports
`Uncorrectable`. Now suppose that the bytes at positions 5 and 1 are marked. Then there are 2 erasures
and 1 error, which cost 2 + 2 = 4. That just fits.

### Step 1: syndromes

Nothing changes here. Put the roots 01, 02, 04 and 08 into the received word:

```
S0 = 06    S1 = B2    S2 = 3D    S3 = C2
```

### Step 2: the erasure locator

In chapter 11 the hard part was finding Λ(x), the polynomial whose roots point at the wrong bytes. For
the marked bytes we can simply write such a polynomial down, because we know the positions. It is
called the **erasure locator** Γ(x) (the Greek letter gamma). The locators of positions 5 and 1 are
α⁵ = 20 and α¹ = 02:

```
Γ(x) = (1 + 20·x)(1 + 02·x) = 1 + 22·x + 40·x²
```

### Step 3: make the syndromes forget the erasures

The syndromes are a mix of all three wrong bytes. We want to know what they would say about the
unmarked error alone.

Γ(x) makes that possible. Chapter 11 showed that the syndromes of two errors follow a rule: each one can
be predicted from the two before it, and the λ values are the coefficients of the rule. If only the
marked bytes were wrong, Γ would be that rule, and this sum would always be 0:

```
Si + 22·S(i−1) + 40·S(i−2)
```

So whatever this sum gives now does not come from the marked bytes. It comes from the other error. The
results are the **Forney syndromes**:

```
T0 = S2 + 22·S1 + 40·S0  =  3D + BA + 9D  =  1A
T1 = S3 + 22·S2 + 40·S1  =  C2 + 89 + 9B  =  D0
```

The rule needs two earlier syndromes, so 4 syndromes give only 2 results. This is the price of the 2
erasures: **each one uses up one syndrome.**

### Step 4: find the errors

T0 and T1 behave exactly like the syndromes of a word that contains only the unmarked error. So
Berlekamp-Massey from chapter 11 can read them without any change. For one error, each value is the
one before times the locator X:

```
D0 / 1A = 08 = α³        so the error is at position 3        ✓
Λ(x) = 1 + 08·x
```

### Step 5: repair everything together

From here on it does not matter who found a position. Multiply the two locators, and the result has a
root for each of the three bytes. It is called Ψ(x) (psi):

```
Ψ(x) = Γ(x) · Λ(x) = (1 + 22·x + 40·x²)(1 + 08·x) = 1 + 2A·x + 4D·x² + 3A·x³
```

The rest is chapter 11 again, with Ψ in place of Λ and with the original syndromes S. The Chien search
finds the roots, and Forney's formula gives the sizes. The evaluator is S(x) · Ψ(x) without the powers
from x⁴ up:

```
Ω(x) = 06 + 4E·x + CD·x²
```

The size is Ω(x) divided by the odd powers of Ψ(x), here 2A·x + 3A·x³:

| p | x = 1/αᵖ | Ω(x) | 2A·x + 3A·x³ | Size |
|---:|---|---|---|---|
| 5 | 6C | 06 + 30 + 04 = 32 | 9E + 36 = A8 | 32 / A8 = **05** |
| 3 | AD | 06 + C0 + 40 = 86 | 42 + 01 = 43 | 86 / 43 = **02** |
| 1 | 8E | 06 + 27 + 74 = 55 | 15 + 40 = 55 | 55 / 55 = **01** |

XOR the sizes onto the three bytes, and the word is `01 02 03 8B F3 8E F6` again. ✓

If a marked byte was right all along, its size comes out as 00, and XOR with 00 changes nothing.

## The danger: using up all parity bytes

Reed-Solomon parity does two jobs. It repairs, and what is left over *checks* the repair. Erasures can
use up all of it.

With f = n − k marks, the other k bytes are enough to compute the marked ones, whatever those k bytes
are. There is always exactly one codeword that fits. So the decoder **always succeeds**, even on random
noise. If one of the unmarked bytes was wrong, the result is wrong too, and nothing shows it.

This has two consequences:

- **Success is not proof.** This was already true in chapter 11, and it is even more true here. Only the
  encryption layer decides whether a message is genuine.
- **More than n − k marks are useless**, because there are more unknowns than equations. The code
  refuses such a list. C2 then ignores the marks and tries to decode the bytes as they were received
  ([Air Book, section 7.3](../spec/air-book.md#73-body)): perhaps only a few of the marked bytes are
  really wrong.

## In the code

```rust
use nerd_fec::rs::ReedSolomon;

let rs = ReedSolomon::new(7, 3)?;
let mut word = [0x01, 0x07, 0x03, 0x89, 0xF3, 0x8F, 0xF6];
let corrected = rs.decode_with_erasures(&mut word, &[1, 5])?;
assert_eq!(word[..3], [1, 2, 3]);
assert_eq!((corrected.errors, corrected.erasures), (1, 2));
```

- **Erasures are given as indices from the start of the word**, not as positions p. Index 1 is position
  5 here, and index 5 is position 1.
- **There is only one decoder.** `decode` calls `decode_with_erasures` with an empty list. Then Γ(x) = 1,
  the Forney syndromes are the ordinary ones, and every step is that of chapter 11.
- **A bad list is an error, never a panic.** An index outside the word, the same index twice, or more
  than n − k marks are refused, also when the word needs no repair. As before, the word is unchanged
  after an error.
- **An "error" at a marked position is refused.** With too much damage, Λ(x) can point at a byte that
  Γ(x) already covers. Ψ(x) then has the same root twice, the search finds fewer different roots than
  the degree, and the decoder reports `Uncorrectable`.
- **How we know it is right.** For several codes, the tests try every pair (e, f) that fits the formula,
  at random positions. For codes with one data byte there are only 256 codewords, so a test compares the
  decoder with a search through all of them, also when there is too much damage.

## Check yourself

**1. The header code RS(32,8) has 24 parity bytes. 10 bytes are marked. How many errors can it repair
as well?**
24 − 10 = 14 are left, so 7.

**2. RS(5,3) receives `01 00 03 04 04`, and the second byte is marked. How do you repair it with a single
XOR sum?**
One root of g(x) is 1, so the XOR of all bytes of a codeword is 0. The other bytes give
01 + 03 + 04 + 04 = 02, so the marked byte is 02.

**3. Why not mark every byte that is slightly doubtful?**
Every mark costs one parity byte, also when the byte is right. In RS(32,28), 3 unnecessary marks leave
nothing to repair even one real error.

**4. RS(28,24) succeeds with 4 erasures. What do we know about the 24 data bytes?**
Only that they are the ones that fit the unmarked bytes. There was no parity left to notice an error in
those.

# Part 2: interleaving

## Bursts

A door slams. For 100 ms the microphone hears nothing else. Damage like this, many bytes in a row, is
called a **burst**.

nerd. sends one symbol of 2 bytes every 50 ms. A noise of 100 ms rarely starts exactly at the start of
a symbol, so it can touch 3 symbols, which is 6 bytes. RS(32,28) repairs 2 wrong bytes. If codewords
were sent one after the other, all 6 could be in the same codeword, and that codeword would be lost.
Its neighbours would have parity bytes left over that nobody needs.

So the problem is not that there is too much damage. It is badly distributed.

## The idea

Three friends each write you a letter, and one page of the pile will get lost. If each letter is on
its own page, one letter is gone. If every page has some lines of each letter, every letter has a small
gap that you can guess.

**Interleaving** does this with codewords. Write them as the rows of a table, and send the table column
by column:

```
write rows      a b c d              send columns     aA bB cC dD
                A B C D
```

Bytes that are neighbours on the air now belong to different codewords. The receiver puts them back
into the table, and a burst becomes a few wrong bytes in every row. No byte is added, so this is free.
The price is waiting: the first row is complete only when the last column has arrived.

The number of rows is called the **depth**. The deeper the table, the longer the burst it can take. In
nerd. the depth is N, the number of codewords in the message.

## Two codes

The CD has two Reed-Solomon codes with an interleaver between them, and calls this CIRC. nerd. has a
smaller version, "CIRC-lite". With N = ceil(L / 24) for a body of L bytes, the sender does this:

| Step | What happens | Bytes afterwards |
|---|---|---:|
| Pad | Add zeros up to a multiple of 24 | 24·N |
| **C2**, the outer code | Every 24 bytes become a codeword of RS(28,24) | 28·N |
| **Interleaver** | Write the N codewords as rows, read columns | 28·N |
| **C1**, the inner code | Every 28 bytes become a codeword of RS(32,28) | 32·N |
| **Transmission order** | Write those N codewords as rows, read columns | 32·N |

There are two shuffles, and they have different jobs:

- **The transmission order** protects C1 against bursts. Every second column is read from bottom to top.
  This does not change the strength against bursts. It makes every codeword use the high and the low
  tones equally.
- **The interleaver** protects C2 against failures of C1. Bytes that were together in one C1 codeword
  belong to many different C2 codewords.

The receiver does everything in the opposite order. C1 comes first and repairs the small damage. When
it fails on a codeword, it does not know which bytes are wrong, but it knows that something is. So it
**marks all 28 data bytes as erasures**. The interleaver spreads the marks, and C2 gets a few in each
codeword. From part 1 we know that marked bytes cost only half as much to repair.

## A burst by hand

This is the example with N = 2 from the [Air Book](../spec/air-book.md#interleaving-with-n--2). The
bytes on the air start like this, and the four in brackets are hit by a burst:

```
A       00 0E [26 18 01 0F] 27 19 02 10 …
```

Back in the table of C1 codewords:

```
Y[0]    00 [18] [01] 19  02 …
Y[1]    0E [26] [0F] 27  10 …
```

Each codeword has 2 wrong bytes, and C1 repairs both.

## The burst capacity

How long can a burst be if it must be repaired *for certain*, wherever it starts?

- One column has N bytes, one from each C1 codeword.
- A burst of 2·N bytes covers two columns. If it starts in the middle of a column, it covers the end of
  that column, the whole next one, and the start of the third. The first and third are read in the same
  direction, so the two parts belong to different codewords. It is 2 bytes per codeword again.
- C1 repairs (n − k) / 2 = (32 − 28) / 2 = 2 bytes per codeword.

So the capacity is

```
B = (n − k) / 2 · N = 2·N bytes = N symbols
```

A noise that starts inside a symbol also damages the rest of that symbol. So the noise itself may last
one symbol less, (N − 1) · 50 ms:

| Message | N | Burst capacity B | Noise that is always repaired |
|---|---:|---:|---:|
| Shortest possible | 1 | 2 bytes | none |
| M1 (48 bytes) | 2 | 4 bytes | 50 ms |
| 49 to 72 bytes | 3 | 6 bytes | 100 ms |
| 145 to 168 bytes | 7 | 14 bytes | 300 ms |
| Longest (560 bytes) | 24 | 48 bytes | 1.15 s |

Our door slam of 100 ms is safe from N = 3 on. In a shorter message it needs some luck: the slam must
not make too many bytes wrong.

This calculation uses C1 alone and assumes that the rest of the message arrived intact. C2 often
repairs longer bursts, but that depends on where they are.

## What C2 adds

One failed C1 codeword puts 28 marks into N different C2 codewords, so each gets at most ceil(28 / N).
C2 has 4 parity bytes and can fill in 4 erasures:

| N | Marks in one C2 codeword | Can C2 replace a whole C1 codeword? |
|---:|---:|---|
| 2 | 14 | no |
| 6 | 5 | no |
| 7 | 4 | yes |
| 14 | 2 | yes |
| 24 | 2 | yes |

With more than 4 marks, C2 ignores them and looks for errors in the bytes as they arrived. That is
often enough: C1 also fails when only 3 of its bytes are wrong, and those 3 are now spread over
different C2 codewords.

### Random errors

Bursts are not the only damage. In a noisy room, single bytes are wrong here and there. We simulated
100 000 bodies for each line, in which every byte was wrong with the same probability:

| Wrong bytes | N | C1 gave up at least once | Body lost in the end |
|---:|---:|---:|---:|
| 1 % | 1 | 0.4 % | 0.3 % |
| 1 % | 2 | 0.8 % | 0.1 % |
| 1 % | 7 | 2.8 % | 0.006 % |
| 1 % | 24 | 9.2 % | none |
| 3 % | 1 | 7.2 % | 5.2 % |
| 3 % | 2 | 13 % | 3.3 % |
| 3 % | 7 | 40 % | 2.3 % |
| 3 % | 24 | 82 % | 2.3 % |

The documented rate is **1 % wrong bytes, for bodies of 145 bytes or more (N ≥ 7)**: fewer than 1 body
in 10 000 is lost. The third column shows roughly what would happen without C2. A long message has many
codewords, so it is likely that C1 fails somewhere, and C2 repairs almost all of these cases.

## In the code: both codes together

```rust
use nerd_fec::circ;

let body = [7; 48];
let mut air = circ::encode(&body)?;
air[10..14].fill(0xFF);                              // a burst
let doubt = vec![0; air.len()];                      // no hints from the demodulator
let decoded = circ::decode(&air, &doubt, body.len())?;
assert_eq!(decoded.body, body);
assert_eq!(decoded.stats.c1_corrected, 4);
```

- **The length is checked first.** The length of the body comes from the header, and anyone can send a
  header. `decode` refuses more than 560 before it reserves any memory.
- **All or nothing.** If one C2 codeword fails, no byte of the body comes out, only the statistics. The
  padding must be zero, too: anything else means that a repair went wrong or the sender is not nerd.
- **The statistics** say how many bytes C1 repaired, how many codewords it gave up on, and how many
  bytes C2 repaired. They show how close a transfer was to failing.
- **Doubts** are the hints of the demodulator, one number per byte, where 0 means "sure". The decoder
  first tries without them. If that fails, or may be wrong
  ([a second opinion](#a-second-opinion-for-short-bodies)), it erases the most doubtful bytes in each
  codeword that C1 cannot repair: first 2, then 4. With 2 erasures C1 can still repair one error that nobody doubted, and it
  still notices most of its failures. With 4 it accepts everything. So a codeword with more than 4
  doubtful bytes is first left to C2, and gets 4 erasures only in the very last try.
- **How we know it is right.** A test calculates the burst capacity from the parameters of C1. For every
  N it tries every burst length up to the capacity, and the longest burst at every possible start. Other
  tests make the round trip for all lengths from 0 to 560, destroy every single C1 codeword for N ≥ 7,
  and feed random bytes with random doubts to the decoder.

## Check yourself: interleaving

**1. Does interleaving reduce the number of wrong bytes?**
No. It only distributes them, so that no codeword gets more than it can repair.

**2. A body has 100 bytes. What is its burst capacity?**
N = ceil(100 / 24) = 5, so 10 bytes, or 5 symbols.

**3. Why does C1 mark all 28 bytes, although probably only a few are wrong?**
It failed, so it does not know which ones. Marking all of them is cheap for C2 if they are spread over
many codewords.

**4. Why do long messages survive longer bursts than short ones?**
The depth of the table is the number of codewords. With more rows, neighbours on the air are further
apart in the message.

**5. C1 is given 3 wrong bytes and finds a different codeword that fits. What happens?**
This is the miscorrection of chapter 11. C1 reports success and marks nothing, so C2 has to find the
wrong bytes without help. If it cannot, the body is refused, or the encryption layer rejects it.

# Erasures in practice

So far somebody simply *told* the decoder which bytes are bad. In a real transfer that is the
demodulator. For every half byte it reports a **confidence**: how many times more power the loudest tone
had than the second loudest ([chapter 31](31-goertzel.md#soft-decisions-how-sure-are-we)). 1 is a pure
guess.

## From confidence to doubt

A byte is two half bytes from two neighbouring sub-bands. If one half is wrong, the byte is wrong. So
the less certain half decides:

| Half bytes | Lower one | Doubt |
|---|---:|---|
| 40 and 25 | 25 | 0: trusted |
| 40 and 2 | 2 | 128: doubtful |
| 1 and 1000 | 1 | 255: as doubtful as it gets |

Below a **threshold** of 3 the byte is doubtful, and the doubt grows as the confidence falls. The order
matters, because C1 can use at most 4 marks in a codeword. If more bytes are doubtful, the worst ones
come first. The code is `doubts` in [`frame.rs`](../../crates/nerd-modem/src/frame.rs). What the decoder does
with the doubts is described [above](#in-the-code-both-codes-together).

## Choosing the threshold

With a low threshold, wrong bytes stay unmarked. With a high one, many good bytes are marked too. We did
not guess, but sent 1000 messages through each of three simulated channels, and decoded the same
recordings with every threshold:

- **Noise:** white noise at -13 dB SNR, bodies of 142 bytes.
- **Noisy laptops:** the preset `laptop_to_laptop_1m` with extra noise at -10 dB, bodies of 142 bytes.
- **Laptops:** the same preset as it is, bodies of 48 bytes, like an M1.

Bodies that arrived, of 1000:

| Threshold | Noise | Noisy laptops | Laptops |
|---:|---:|---:|---:|
| none (errors only) | 499 | 397 | 995 |
| 1.1 | 560 | 426 | 995 |
| 1.2 | 596 | 458 | 995 |
| 1.5 | 612 | 494 | 999 |
| 2 | 611 | 497 | 1000 |
| **3** | **610** | **494** | **1000** |
| 5 | 612 | 494 | 1000 |
| 7 | 615 | 493 | 1000 |
| 10 | 614 | 494 | 1000 |
| 30 | 615 | 493 | 1000 |
| 100 | 565 | 488 | 1000 |

The curve rises quickly and is then flat: from 2 to 30 the differences are only luck. It is flat because the
decoder sorts the doubts. Marking too many bytes does little harm if the worst ones are used first. We
took 3, which is on the flat part and far below 13, the lowest confidence without any noise. So in a clean
recording no byte is doubted, and the result is the same as without this step.

## What it gains, and what it costs

At the same noise, **about 110 more of 1000 bodies arrive in white noise, and about 100 more between noisy
laptops**. In the normal use the 5 lost messages of 1000 become none. But it is no miracle: in white noise
at -14 dB, 1 dB more noise than in the table, no body arrived with or without erasures.

The price is the one from part 1: marks use up the parity that checks the repair. In the noisy channels
11 to 13 of the 1000 bodies came out *wrong* with threshold 3, compared with 1 to 4 for errors only. The extra
ones would have been lost anyway, and the encryption layer rejects them. That is one more reason why a
decoded body is never trusted.

To repeat the measurement (it takes some minutes):

```sh
cargo test -p nerd-modem erasures_in_practice -- --ignored --nocapture
```

## A second opinion for short bodies

In a body of fewer than 7 codewords, one failed C1 codeword puts more than 4 marks into a C2 codeword,
and C2 has to ignore them. It then looks for up to 2 errors in each of its codewords, without knowing
that a codeword of C1 was lost. With more than 2 wrong bytes, it can find a body that was never sent,
and report success.

We saw this between two simulated laptops: C1 gave up on a codeword with 3 wrong bytes, and C2
delivered a body with 5 wrong bytes. It is rare: we saw it 2 times in 24 000 simulated transfers of 48
and 84 bytes. The demodulator had doubted all 3 wrong bytes of the lost codeword, so a
try with erasures repairs them in C1.

So in this case the decoder does not stop at the first body. It also makes the tries with erasures,
encodes every body it gets as the sender would have done, and counts the bytes that differ from what
arrived. The body with the fewest differences wins. The body that was really sent differs only in the
bytes that the channel damaged. A wrong one also differs wherever its own bytes and parity differ from
the true ones, so it is further away. Here it was 5 differences against 16.

The steps without erasures can also give no body at all, and then the first try that gives one can be
the wrong one for the same reason: it had too many marks for C2, too. So the rule does not depend on where
the first body comes from. If C2 had to ignore marks on the way to it, the later tries are made and
compared with it.

This makes a wrong body rarer, not impossible: the demodulator can be sure of a wrong byte, and then no
try finds the true body. The encryption layer still has the last word.

## Check yourself: erasures in practice

**1. The half bytes of a byte have the confidences 1.3 and 500. Is the byte doubtful?**
Yes. The lower one counts, and 1.3 is below 3.

**2. Why not mark every byte whose confidence is not perfect?**
C1 has room for 4 marks per codeword. Each mark on a good byte takes the place of a bad one, or of the
parity that would have found an error.

**3. Somebody plays a loud wrong tone. Does the confidence help?**
No. The wrong tone is clearly the loudest, so the confidence is high. Such a byte is an ordinary
error, and it costs two parity bytes.
