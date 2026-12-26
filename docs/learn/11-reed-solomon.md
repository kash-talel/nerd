# 11: Reed-Solomon, repairing wrong bytes

A door slams while a message plays, and a few bytes arrive wrong. The receiver cannot ask which ones.
Reed-Solomon adds a few extra bytes before sending, and with them the receiver can find the wrong
bytes and repair them.

- **Part 1** (this page) is the sender's side: computing the extra bytes.
- **Part 2**, the receiver's side, comes with
  [#17](https://github.com/kash-talel/nerd/issues/17).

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
chapter 12 (not written yet) will show how they help each other.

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
