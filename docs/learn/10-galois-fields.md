# 10: GF(256), arithmetic that stays inside a byte

The next chapter repairs damaged bytes by solving equations. To solve equations you must add,
subtract, multiply and divide. This chapter builds those four operations for bytes. The code is
[`crates/nerd-fec/src/gf.rs`](../../crates/nerd-fec/src/gf.rs); the rules it follows are in the
[Air Book, section 5.1](../spec/air-book.md#51-reed-solomon-convention).

You need to know binary, hexadecimal and XOR (`^`: two equal bits give 0, two different bits give 1).

## Why ordinary arithmetic does not work

A byte holds 0 to 255.

- 200 + 100 = 300 does not fit.
- 7 / 2 = 3.5 is not a byte.
- Wrapping around at 256, as processors do, fixes the size but breaks division: 2 · 128 = 256 wraps
  to 0. Two non-zero numbers gave zero, so nothing can undo "multiply by 2".

We want new rules under which every result is a byte again, and every multiplication by a non-zero
byte can be undone. A set of values with such rules, where the usual laws like
`a · (b + c) = a·b + a·c` still hold, is called a **field**. A field with a limited number of values
is a **finite field**, or **Galois field** after Évariste Galois. Ours has 256 = 2⁸ values, hence the
name GF(256) or GF(2⁸).

The results will look strange as numbers. That is fine: Reed-Solomon needs only the laws.

## Adding is XOR

```
  0x07   0000 0111
+ 0x03   0000 0011
= 0x04   0000 0100
```

Each bit is added on its own and nothing is carried to the next bit. Two consequences:

- The result is always a byte.
- `a + a = 0` for every `a`. So adding the same value twice undoes it, and **subtracting is the same
  as adding**.

## Multiplying

Read a byte as a list of powers of x, one for each 1 bit. The letter x stands for no number; it only
keeps the bit positions apart.

| Byte | Bits | As powers of x |
|---|---|---|
| `0x03` | `0000 0011` | x + 1 |
| `0x07` | `0000 0111` | x² + x + 1 |
| `0x80` | `1000 0000` | x⁷ |

Now multiply as in school, but add with XOR, so equal terms cancel:

```
0x07 · 0x03 = (x² + x + 1)(x + 1)
            = x³ + x² + x
                 + x² + x + 1
            = x³ + 1              the two x² cancel, and so do the two x
            = 0x09
```

### Staying inside the byte

`0x80 · 0x02` = x⁷ · x = x⁸, which needs a ninth bit. We bring it back with a fixed rule: whenever
bit 8 appears, XOR with the **field polynomial**

```
0x11D = 1 0001 1101 = x⁸ + x⁴ + x³ + x² + 1
```

This always clears bit 8, since `0x11D` has that bit set too:

```
0x80 · 0x02 = 0x100
0x100 XOR 0x11D = 0x01D        so 0x80 · 0x02 = 0x1D
```

It works like hours on a clock: 15:00 is 3 o'clock because we subtract 12. Here we "subtract" `0x11D`.

`0x11D` cannot be written as a product of two smaller polynomials, just as a prime number is not a
product of smaller numbers. That is what makes division possible. With a polynomial that does split,
its two factors would multiply to zero, which is the same problem as 2 · 128 above. Several
polynomials would do; CDs and QR codes use this one. Sender and receiver must use the same one.

### By hand

Multiplying by `0x02` is easy: shift left by one, and XOR with `0x11D` if bit 8 appears. Any other
multiplication is a few of those, added up. For example `a · 0x05 = a · 0x04 + a · 0x01`. This is
called **Russian peasant multiplication**. It is slow but easy to trust, so our tests use it to check
the fast method on all 65 536 pairs.

## The fast way: powers of α

Start at 1 and keep multiplying by 2. In this field, 2 is called **α** (alpha):

| i | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | … | 254 | 255 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| αⁱ | 1 | 2 | 4 | 8 | 16 | 32 | 64 | 128 | 29 | 58 | … | 142 | 1 |

The list visits **every** non-zero byte exactly once and is back at 1 after 255 steps. An element that
does this is a **generator**. (Not every element is one, and α = 2 is one because of the choice of
`0x11D`.)

So every non-zero byte is αⁱ for exactly one i from 0 to 254. That i is its **logarithm**. Multiplying
powers means adding exponents:

```
αⁱ · αʲ = αⁱ⁺ʲ          a · b = exp[log a + log b]
```

`exp` is the table above and `log` is the same table read backwards. For `0x07 · 0x03`:

```
log 7 = 198,  log 3 = 25,  198 + 25 = 223,  exp[223] = 9
```

The answer is 9, as before, but with three table lookups and one addition instead of a loop.

If the sum reaches 255 or more, it wraps around, because the list repeats. The code avoids that step
by storing the list twice in a row: the largest possible sum is 254 + 254 = 508, still inside the
510 entries.

**Zero is special.** No power of α is 0, so zero has no logarithm. The code handles it first:
anything times 0 is 0.

## Dividing

Division subtracts exponents: `a / b = exp[log a − log b]`. The code adds 255 first so that the
result is never negative.

The **inverse** of `a` is the byte that gives 1 when multiplied by `a`. Every non-zero byte has one.
For example the inverse of 2 is `0x8E` (142, the entry just before the list returns to 1):

```
0x8E · 0x02 = 0x11C,   0x11C XOR 0x11D = 0x01
```

Dividing by zero is impossible in every field: `0 · b` is always 0, so no byte `b` can give 1.

## In the code

```rust
use nerd_fec::gf::Gf256;

let a = Gf256::new(0x07);
let b = Gf256::new(0x03);

assert_eq!(a + b, Gf256::new(0x04));
assert_eq!(a * b, Gf256::new(0x09));
assert_eq!((a * b).checked_div(b), Some(a));
assert_eq!(a.checked_div(Gf256::ZERO), None);
```

- **A type of its own.** `Gf256` wraps a byte, so nobody can use ordinary `+` on a field element by
  mistake: `Gf256 + u8` does not compile.
- **No `/` operator.** Received bytes are untrusted, and a sound must never crash the program. A `/`
  would have to panic on zero. `checked_div` and `inv` return `None` instead, so the caller has to
  decide what a zero means.
- **The compiler builds the tables.** They are computed by a `const fn` during compilation. There is
  no start-up work and no list of 256 magic numbers to mistype.
- **Not for cryptography.** How long a table lookup takes can depend on the value looked up. That is
  harmless here, because these bytes are played over a speaker anyway, but it would leak a key.

## Check yourself

**1. What is `0x53 + 0x53`? And `0x53 − 0x53`?**
Both are 0. Adding and subtracting are the same operation.

**2. Why not calculate modulo 256?**
Even numbers have no inverse there, so half of all divisions fail.

**3. Why not calculate modulo a prime number, such as 257 or 251?**
That does give a field. But 257 has a value, 256, that does not fit in a byte, and 251 leaves the bytes
251 to 255 without a meaning. A field with exactly 256 values needs the polynomial construction.

**4. Why are there 255 exponents and not 256?**
There are 256 bytes, but zero is not a power of α.

Next: [chapter 11](11-reed-solomon.md), where these operations protect a message against wrong bytes.
