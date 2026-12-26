# 11: Reed-Solomon, repairing wrong bytes

A door slams while a message plays, and a few bytes arrive wrong. The receiver cannot ask which ones.
Reed-Solomon adds a few extra bytes before sending, and with them the receiver can find the wrong
bytes and repair them.

- **[Part 1](#part-1-the-sender)** is the sender's side: computing the extra bytes.
- **[Part 2](#part-2-the-receiver)** is the receiver's side: finding the wrong bytes and repairing
  them.

The code is [`poly.rs`](../../crates/nerd-fec/src/poly.rs) and
[`rs.rs`](../../crates/nerd-fec/src/rs.rs) in `crates/nerd-fec/src`; the rules it follows are in the
[Air Book, section 5.1](../spec/air-book.md#51-reed-solomon-convention). You need
[chapter 10](10-galois-fields.md): every `+` and `·` below is the GF(256) kind, so `+` is XOR and
minus is the same as plus.

# Part 1: the sender

## The idea: make every valid message pass a test

Suppose sender and receiver agree that only multiples of 7 are ever sent. If 51 arrives, something
went wrong, because 51 is not a multiple of 7.

Reed-Solomon does the same with a whole block of bytes. The sender adds bytes chosen so that the block
is a "multiple" of a fixed value both sides know. Damage almost always breaks that property, and *how*
it is broken tells the receiver what to repair.

Some names:

- The k bytes to protect are the **data**.
- The extra bytes are the **parity**.
- Data and parity together are the **codeword**, n bytes long. So there are n − k parity bytes.
- **RS(n,k)** is the code with those lengths. nerd. uses RS(32,8) for the header, and RS(28,24) and
  RS(32,28) for the body.

## A block of bytes is a polynomial

To talk about multiples of a block, we must be able to multiply and divide blocks. Polynomials give us
that. Use the bytes as coefficients, first byte at the highest power:

```
01 02 03   means   1·x² + 2·x + 3
```

Chapter 10 did something similar with the *bits* of one byte. Here each coefficient is a whole byte,
and this time we will also put values in for x.

**Evaluating** means putting in a value for x. Computing every power of x separately is wasteful.
**Horner's rule** needs one multiplication and one addition per byte: start with 0, and for each
coefficient multiply by x and add the coefficient. For `01 02 03` at x = 2:

```
0 · 2 + 1 = 1
1 · 2 + 2 = 0        2 + 2 = 0, because + is XOR
0 · 2 + 3 = 3        so the value at 2 is 3
```

A **root** is a value of x where the polynomial is 0. Roots and factors belong together: a polynomial
is a multiple of (x − 2) exactly when 2 is a root of it.

## The generator polynomial

The fixed value that every codeword must be a multiple of is the **generator polynomial**. It has one
factor for each parity byte, and its roots are the first powers of α = 2:

```
g(x) = (x − α⁰)(x − α¹) … (x − α^(n−k−1))
```

Take RS(5,3): 3 data bytes and 2 parity bytes. The roots are α⁰ = 1 and α¹ = 2:

```
g(x) = (x + 1)(x + 2) = x² + (1 + 2)·x + 1·2 = x² + 3x + 2
```

So a block of 5 bytes is a codeword exactly when its value is 0 at x = 1 **and** at x = 2. Those are
the tests that the receiver will run.

## Computing the parity

We want a codeword that *starts with the data, unchanged*. A code that does this is called
**systematic**. It is convenient: if nothing was damaged, the receiver just reads the data.

With ordinary numbers: make a multiple of 7 that starts with the digits 12 and has one digit more.
Leave room, 120. The remainder of 120 / 7 is 1. Subtract it: 119 = 7 · 17. But that changed the
leading digits. In GF(256) this cannot happen, because nothing is ever borrowed or carried between
positions. The recipe is the same:

1. Leave room: append n − k zero bytes to the data. This multiplies the polynomial by x^(n−k).
2. Divide by g(x) and keep the **remainder**. It always fits in n − k bytes.
3. Subtract the remainder. The last n − k bytes are zero, and subtracting is XOR, so this simply
   writes the remainder into the free places.

What is left has remainder 0, so it is a multiple of g(x): a codeword.

### By hand

The data is `01 02 03`, and g(x) is `01 03 02`. This is school long division. In each step, multiply
g(x) by the first byte that is left, and XOR it underneath so that this byte disappears:

```
01 02 03 00 00
01 03 02             1 · g
   01 01 00 00
   01 03 02          1 · g
      02 02 00
      02 06 04       2 · g
         04 04       remainder
```

The codeword is `01 02 03 04 04`. Run both tests with Horner's rule:

```
at 1:   1,  1 + 2 = 3,    3 + 3 = 0,    0 + 4 = 4,    4 + 4 = 0       ✓
at 2:   1,  2 + 2 = 0,    0 + 3 = 3,    6 + 4 = 2,    4 + 4 = 0       ✓
```

## What the parity buys

**RS(n,k) repairs up to (n − k) / 2 wrong bytes, wherever they are** (rounded down).

Why half? For each wrong byte the receiver has to find out two things: *where* it is and *what* it
should have been. Each parity byte provides one test, so each repair uses up two of them.

A first taste of part 2: the codeword above has 2 parity bytes, so it survives one wrong byte. Let the
second byte arrive as `07` instead of `02`. The tests now give:

```
01 07 03 04 04       at 1:  0x05        at 2:  0x28
```

The value at 1 is just the damage: 02 XOR 07 = 05. The value at 2 is the damage times 2 to the power
of its position. `0x28 / 0x05` = 8 = α³, so the damage is at x³, the second byte. Now the receiver
knows where and what, and XORs `05` back out.

With several wrong bytes the tests give sums of such values. Taking those apart is the work of part 2.

| Code | Used for | Parity bytes | Repairs |
|---|---|---:|---:|
| RS(32,8) | header | 24 | 12 |
| RS(28,24) | body, outer code C2 | 4 | 2 |
| RS(32,28) | body, inner code C1 | 4 | 2 |

The header gets so much because without it nothing else can be read. The two body codes look weak;
[chapter 12](12-erasures-and-interleaving.md) shows how they help each other.

**Limits:**

- With more wrong bytes than that, the repair can fail, or in rare cases produce a different, wrong
  codeword.
- Parity is not a signature. Anyone can compute it for any data, so it says nothing about who sent
  the message. That is the job of the encryption layer.

## In the code

```rust
use nerd_fec::rs::ReedSolomon;

let rs = ReedSolomon::new(5, 3)?;
assert_eq!(rs.encode(&[1, 2, 3])?, [1, 2, 3, 4, 4]);
```

- **`ReedSolomon::new` checks the lengths and computes g(x) once.** It accepts 0 < k < n ≤ 255. The
  limit of 255 comes from the field: each position in the codeword needs its own power of α, and
  there are only 255.
- **`encode` never pads.** Data of the wrong length is an error. Only the caller knows how the
  receiver will tell padding from data.
- **g(x) always starts with 1**, so the division never has to divide a byte. That is why the code
  stores g(x) without its first coefficient.
- **How we know it is right.** The tests check that random codewords are 0 at every root, compare
  them with an independent Reed-Solomon crate, and reproduce the examples printed in the
  [Air Book, section 9](../spec/air-book.md#9-worked-example).

The independent crate must follow the same conventions. Other Reed-Solomon codes use another field
polynomial, or start the roots at α¹ instead of α⁰. They repair just as well, but their parity bytes
are different, and the two cannot understand each other.

## Check yourself

**1. How many wrong bytes can RS(255,223) repair?**
There are 32 parity bytes, so 16.

**2. What is the parity of data that is all zeros?**
All zeros: zero divided by anything leaves remainder 0. So a block of only zeros is a valid codeword.

**3. With one parity byte, g(x) = x + 1. What is that byte?**
The XOR of all data bytes, because the value at x = 1 is the XOR of all bytes and it must be 0. This
can show that one byte is wrong, but not which one.

**4. Why is the data sent unchanged instead of multiplying it by g(x)?**
Multiplying also gives a multiple of g(x), and it repairs just as many bytes. But then the receiver
would have to divide to get the data back, even when nothing was damaged.

# Part 2: the receiver

The receiver has n bytes and does not know which of them are wrong. It works in four steps, each named
after the people who found it:

| Step | Question it answers |
|---|---|
| Syndromes | Is anything wrong? |
| Berlekamp-Massey | How many bytes are wrong, and which equation describes their positions? |
| Chien search | Which positions solve that equation? |
| Forney | What was added to each wrong byte? |

One example runs through all four. RS(7,3) has 4 parity bytes, so it repairs 2 wrong bytes. The data
`01 02 03` becomes the codeword below, and two bytes are damaged on the way:

```
position p     6  5  4  3  2  1  0        the byte at position p belongs to x^p
sent          01 02 03 8B F3 8E F6
received      01 07 03 8B F3 8F F6
error            05          01
```

The receiver sees only the middle line. All numbers from here on are hexadecimal bytes, and the
exponents are ordinary numbers.

## Step 1: syndromes

A codeword is 0 at every root of g(x). So put each root into the received word, with Horner's rule.
The results are the **syndromes**, named after the medical word for a set of symptoms:

```
at α⁰ = 01:   S0 = 04
at α¹ = 02:   S1 = A2
at α² = 04:   S2 = BD
at α³ = 08:   S3 = B6
```

If all of them were 0, the word would be a codeword and the receiver would be finished. Here something
is wrong.

What do these numbers contain? The received word is the codeword plus the errors, and the codeword
contributes 0. So **the syndromes depend only on the errors**, not on the message. An error of size e
at position p contributes e · (αⁱ)ᵖ to Si. Write X = αᵖ, the **locator** of the error, and this is
e · Xⁱ. In our example the locators are α⁵ = 20 and α¹ = 02:

```
S0 = 05       + 01             = 04
S1 = 05 · 20  + 01 · 02        = A2
S2 = 05 · 20² + 01 · 02²       = BD
S3 = 05 · 20³ + 01 · 02³       = B6
```

The receiver knows only the right-hand column. It has 4 equations and 4 unknowns: two locators and two
sizes. The unknown locators have exponents, so ordinary equation solving does not work. The next two
steps find the locators first. After that, the sizes are easy.

## Step 2: Berlekamp-Massey

### One error first

With a single error, S0 = e, S1 = e·X, S2 = e·X² and so on. Each syndrome is the one before it times
X. The whole list follows from one rule, "multiply by X", and the rule gives away the position.

With two errors there is still a rule, but it needs the last *two* syndromes:

```
Si = λ1 · S(i−1) + λ2 · S(i−2)        with λ1 = X1 + X2 and λ2 = X1 · X2
```

With t errors it needs the last t. The numbers λ are the coefficients of the **error locator
polynomial**:

```
Λ(x) = 1 + λ1·x + λ2·x² + … = (1 − X1·x)(1 − X2·x) …
```

The right-hand form shows why it is useful: Λ(x) is 0 exactly when x is 1/X for one of the errors. Its
**roots point at the wrong positions**.

### Finding the rule

**Berlekamp-Massey** finds the shortest rule that produces the list of syndromes. It starts with the
simplest rule, "every syndrome is 0", and reads the list from left to right:

1. Use the current rule to predict the next syndrome.
2. If the prediction is right, keep the rule.
3. If it is wrong, the difference is the **discrepancy** d. Repair the rule by adding a correction,
   scaled by d. The correction is made from an older rule, in such a way that the syndromes already
   read are still predicted correctly.
4. If the old rule was too short to be repaired at the same length, make it longer. This means that
   there is one more error than assumed so far, or several more.

For our syndromes 04, A2, BD, B6:

| Read | Rule before | Prediction | d | Errors assumed after | Rule after |
|---|---|---|---|---:|---|
| S0 = 04 | 1 | 00 | 04 | 1 | 1 + 04·x |
| S1 = A2 | 1 + 04·x | 04 · 04 = 10 | B2 | 1 | 1 + A6·x |
| S2 = BD | 1 + A6·x | A6 · A2 = D1 | 6C | 2 | 1 + A6·x + 1B·x² |
| S3 = B6 | 1 + A6·x + 1B·x² | A6 · BD + 1B · A2 = 1F | A9 | 2 | 1 + 22·x + 40·x² |

After S1 the rule is "multiply by A6", which is what a single error would look like. S2 does not fit,
so there must be two errors. S3 then fixes the final values.

The result is Λ(x) = 1 + 22·x + 40·x². Compare it with the locators, which the receiver does not know
yet: 20 + 02 = 22 and 20 · 02 = 40. ✓

Two errors need 4 syndromes: this is "each repair uses up two parity bytes" from part 1. If the rule
assumes more than (n − k) / 2 errors, there were not enough syndromes to be sure of it, and the decoder
gives up.

## Step 3: Chien search

Now find the roots of Λ(x). For ordinary quadratic equations there is a formula, but here the simple
way is good enough: there are only n positions, so **try every one**. For each position p, compute
Λ(x) at x = 1/αᵖ:

| p | x = 1/αᵖ | 22·x | 40·x² | Λ(x) = 1 + 22·x + 40·x² |
|---:|---|---|---|---|
| 0 | 01 | 22 | 40 | 63 |
| **1** | 8E | 11 | 10 | **00** |
| 2 | 47 | 86 | 04 | 83 |
| 3 | AD | 43 | 01 | 43 |
| 4 | D8 | AF | 47 | E9 |
| **5** | 6C | D9 | D8 | **00** |
| 6 | 36 | E2 | 36 | D5 |

The wrong bytes are at positions 1 and 5. ✓

Robert Chien's contribution is a shortcut for hardware: going from one row to the next multiplies the
22·x column by 1/α and the 40·x² column by 1/α², so a circuit needs only multiplications by constants.
Our code uses Horner's rule for each row, which takes the same number of multiplications.

**This step is also an alarm.** Two errors must give two roots. If Λ(x) has fewer roots among the n
positions than its degree, no set of errors that we could repair explains the syndromes. Then more
bytes are wrong than the code can handle, and the decoder reports `Uncorrectable`.

## Step 4: Forney

The positions are known, so the syndromes are now ordinary equations for the sizes. **Forney's
formula** solves them directly. It needs one more polynomial, the **error evaluator** Ω(x). Write the
syndromes as a polynomial S(x) = S0 + S1·x + S2·x² + S3·x³, multiply by Λ(x), and keep only the powers
below x^(n−k):

```
constant:   S0                        = 04
x:          S1 + 22·S0 = A2 + 88      = 2A
x²:         S2 + 22·S1 + 40·S0        = BD + A0 + 1D = 00
x³:         S3 + 22·S2 + 40·S1        = B6 + 59 + EF = 00

Ω(x) = 04 + 2A·x
```

The zeros are no accident: they are the rule from step 2, "the prediction is right".

The size of the error that belongs to the root x is then

```
        Ω(x)
e  =  ─────────        Λ′(x) is the derivative of Λ(x)
      x · Λ′(x)
```

The derivative is easier here than in school. The derivative of λ·x² is λ·x + λ·x, and adding a value
to itself gives 0. So all even powers vanish, and x · Λ′(x) is just **Λ(x) with only its odd powers**.
In our example that is 22·x, a column we already have in the table above.

```
p = 5, x = 6C:   Ω = 04 + 2A · 6C = 04 + 9E = 9A      22 · 6C = D9      9A / D9 = 05
p = 1, x = 8E:   Ω = 04 + 2A · 8E = 04 + 15 = 11      22 · 8E = 11      11 / 11 = 01
```

XOR `05` onto the byte at position 5 and `01` onto the byte at position 1:

```
received      01 07 03 8B F3 8F F6
error            05          01
repaired      01 02 03 8B F3 8E F6        ✓
```

The first three bytes are the data.

## When too many bytes are wrong

Picture all codewords as points, where the distance between two words is the number of bytes in which
they differ. Any two codewords are at least n − k + 1 apart. Around each one is a circle of radius
(n − k) / 2, and the circles never overlap. The decoder moves a word to the centre of the circle it is
in.

With more errors than the radius, there are two possibilities:

- **The word is outside all circles.** The decoder reports `Uncorrectable`.
- **The word is inside the circle of another codeword.** The decoder repairs it into *that* one and
  reports success. This is a **miscorrection**. Everything the decoder can check is in order, so it
  cannot notice.

For example, a codeword of RS(32,28) can differ from another in only 5 bytes. If noise changes 3 of
those 5 into the bytes of the other codeword, then the wrong codeword is 2 errors away and the right
one 3.

This is why nothing in nerd. trusts a repaired message. The encryption layer adds a 16-byte tag that
only the two devices can compute (AEAD, "authenticated encryption"). If even one bit of the message is
different, the tag does not fit and the message is thrown away. Reed-Solomon makes the message
*likely* to arrive; the tag decides whether it *did*.

## In the code: decoding

```rust
use nerd_fec::rs::ReedSolomon;

let rs = ReedSolomon::new(7, 3)?;
let mut word = [0x01, 0x07, 0x03, 0x8B, 0xF3, 0x8F, 0xF6];
assert_eq!(rs.decode(&mut word)?.errors, 2);
assert_eq!(word[..3], [1, 2, 3]);
```

- **All or nothing.** `decode` computes every repair before it changes the first byte. After an error,
  the word is as it was.
- **Anyone in the room can choose these bytes**, by playing sound. So no input may cause a panic or
  much work: every loop is bounded by n or n − k, which are at most 255.
- **It is fast enough.** An RS(32,28) word with 2 errors takes about 1 µs in a release build on a
  desktop PC, and about 12 µs without optimisation. One symbol lasts 50 ms, and such a word arrives
  only every 16 symbols. A test checks that it stays below 5 ms.
- **How we know it is right.** For codes with two parity bytes, the tests try all 65 536 possible lists
  of syndromes. For all lengths, they damage random codewords, both within and beyond the capacity,
  and compare the results with the independent crate. The example above is a test too.

## Check yourself: decoding

**1. The syndromes are 05, 0A, 14, 28. How many errors are there, and where?**
Each is the one before times 02. So there is one error, its size is 05, and its locator is 02 = α¹:
position 1, the second byte from the end.

**2. Why do the syndromes not depend on the message?**
The received word is codeword plus errors. Evaluating a sum gives the sum of the values, and a codeword
gives 0 at every root of g(x).

**3. S0 is 0 but S1 is not. Can there be exactly one error?**
No. With one error S0 is its size, which is not 0. There are at least two, and their sizes cancel each
other out in S0.

**4. Can the decoder check its own result by computing the syndromes again?**
That would only show that the result is *a* codeword. After a miscorrection the syndromes are also 0.
