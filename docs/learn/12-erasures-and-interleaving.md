# 12: Erasures and interleaving

[Chapter 11](11-reed-solomon.md) ended with a decoder that finds wrong bytes on its own. This chapter
is about making its work easier.

- **[Part 1](#part-1-erasures)** is about erasures: what the decoder gains when somebody tells it which
  bytes are bad.
- **Part 2** (not written yet, [#19](https://github.com/kash-talel/nerd/issues/19)) is about
  interleaving: how the order of the bytes turns one long noise into small damage in many places.

The code for part 1 is `decode_with_erasures` in [`rs.rs`](../../crates/nerd-fec/src/rs.rs). As in
chapter 11, every `+` and `·` is the GF(256) kind, so `+` is XOR.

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
