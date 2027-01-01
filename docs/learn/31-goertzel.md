# 31: Goertzel

[Chapter 30](30-tones-and-mfsk.md) pressed four piano keys at a time. This chapter is the ear at the other
end: it takes the recorded samples of one symbol, finds out which four keys were pressed, and says how
sure it is. The code is in [`goertzel.rs`](../../crates/nerd-modem/src/goertzel.rs) and
[`demodulate.rs`](../../crates/nerd-modem/src/demodulate.rs). *Where* a symbol starts is the subject of
chapter 32; here we are told.

## Is this pitch in there?

Take a recording and a sine wave of the pitch you are looking for. Multiply them sample by sample and add
up the products.

- If the recording contains that pitch, the two waves rise and fall together. Plus times plus and minus
  times minus are both positive, so the sum grows and grows.
- If it does not, positive and negative products cancel, and the sum stays near zero.

There is one catch: if the recorded wave is a quarter turn ahead, its peaks meet the zeros of ours and the
sum is zero, although the pitch is right. So do it twice, with a sine and with a cosine, which is a sine
moved by a quarter turn. What one of them misses, the other one finds. The **power** is

```
power = (sum with the sine)² + (sum with the cosine)²
```

It does not depend on where in its turn the wave was. An FFT computes exactly this for many evenly spaced
pitches at once.

## The two-line loop

The direct way needs a sine and a cosine for each sample. The **Goertzel algorithm** (Gerald Goertzel,
1958) gets the same power with a single cosine, calculated once:

```
c = 2 · cos(2π · frequency / 48000)

for each sample x:
    new = x + c · last - before
    before = last,  last = new

power = last² + before² - c · last · before
```

Think of a swing. Without any input, `new = c · last - before` swings on forever at exactly the pitch that
`c` stands for. Each sample is a small push. Pushes in the rhythm of the swing add up; pushes in another
rhythm speed it up now and slow it down later. At the end, the last two positions tell how much it
swings.

### By hand

The samples `0, 1, 0, -1` are one full wave in four samples, a quarter of the sample rate. For that
frequency, `c = 2 · cos(90°) = 0`:

| x | new = x + 0 · last - before |
|--:|--:|
| 0 | 0 |
| 1 | 1 |
| 0 | 0 |
| -1 | -1 - 1 = -2 |

The power is (-2)² + 0² - 0 = **4**. Now look for half the sample rate in the same samples, with
`c = 2 · cos(180°) = -2`:

| x | new = x - 2 · last - before |
|--:|--:|
| 0 | 0 |
| 1 | 1 |
| 0 | 0 - 2 - 0 = -2 |
| -1 | -1 + 4 - 1 = 2 |

The power is 2² + (-2)² - (-2) · 2 · (-2) = 4 + 4 - 8 = **0**. That pitch is not there.

### Why not an FFT?

An FFT measures all 961 pitches from 0 to 24,000 Hz in steps of 25 Hz. We need 64 of them: 16 keys in each
of 4 sub-bands, on the grid of this symbol. Goertzel measures just those. It is not a matter of speed: a
good FFT shares so much work between its pitches that it needs about as few steps for all of them. But
Goertzel needs no library, works for any pitch and any number of samples, and fits on a whiteboard. For
50 ms of sound it does 64 · 1920 = 122,880 rounds of the loop, which is nothing for a computer.

## Which samples to listen to

A symbol is 1,920 samples of tone and 480 of silence, the guard. Only the tone part is measured. In the
guard there is nothing to hear but echo.

### The window

The loop above lets every sample count the same. That is called a **rectangular window**. Other windows
multiply the samples by a weight first, usually less at the edges than in the middle. The choice has two
sides:

- Weights that fade out slowly keep strong tones from **leaking** into the measurement of far away keys.
- But they throw away sound, and they make the ear less sharp for keys that are close.

nerd. uses the shape of the sender's own volume: the 4 ms ramps at both ends and 1 in between. The reason is
simple. While the sender is quiet, a sample is mostly noise, so it should count little. This is called a
**matched filter**, and it can be proven that no other window finds a tone in white noise more reliably.

We compared three windows. The first two columns say how much of a key leaks into a neighbour, the last two
how many symbols were wrong:

| Window | Leak at 25 Hz | Leak at 50 Hz | Noise, -13 dB SNR | Echo of four kitchens |
|---|--:|--:|--:|--:|
| Rectangular | -19 dB | -20 dB | 7.7 % | 2.7 % |
| **The sender's ramps** | -17 dB | -18 dB | **4.5 %** | **2.0 %** |
| Hann (fades over the whole block) | -6 dB | -54 dB | 15.9 % | 3.3 % |

Hann looks tempting because of its -54 dB. But 25 Hz away is where the echo of the previous symbol rings, and
there it is the worst of the three.

## From powers to half bytes

For each sub-band, the receiver measures its 16 keys and takes the loudest. The number of the symbol says on
which grid: even symbols on the lower one, odd symbols 25 Hz higher. Key `i` means the half byte
`i XOR (i >> 1)`, the Gray code of chapter 30. Four half bytes make two bytes.

This works far below the point where you would still hear the tones clearly. Noise is spread over all pitches,
while each tone puts its whole power into one, and a measurement at one pitch ignores the rest of the noise.

## Soft decisions: how sure are we?

"Key 7 was the loudest" is a **hard decision**. It hides whether key 7 won clearly or by a hair. A **soft
decision** keeps that information. nerd. uses the simplest measure there is:

```
confidence = power of the loudest key / power of the second loudest
```

| Heard | Confidence |
|---|--:|
| No noise, middle value | 63 |
| No noise, lowest value | 13 |
| Two keys about equally loud, or silence | 1 |

Even without noise it is not infinite, because of the leak into the neighbours. The code limits it to a
million, so that it is always an ordinary number.

Is it any good? At -15 dB SNR, where 9 % of the half bytes are wrong, the middle confidence is 2.6 for the right
ones and 1.2 for the wrong ones. Take a right and a wrong half byte at random, and in 91 % of the cases the
right one has the higher confidence. If the confidence were useless, it would be 50 %.

That is what the error correction needs. A byte that is known to be doubtful can be marked as an **erasure**,
which costs half as much to repair as an error in an unknown place
([chapter 12](12-erasures-and-interleaving.md)). That chapter also
[measures the gain](12-erasures-and-interleaving.md#erasures-in-practice).

The confidence is a hint and no proof. Somebody who plays a louder tone into the room gets a high confidence
for it. Only the cryptography decides whether to trust a message.

## How well it works

**Noise.** Let `E` be the power of the right key divided by the average power of the noise at any other key.
In white noise, a given wrong key is louder than the right one with probability `½ · e^(-E/2)`. For the
sound of nerd., `E` is 240 times the SNR (as a factor, not in dB). At -12 dB that is 240 · 0.063 = 15.1.
With 15 wrong keys in each of 4 sub-bands:

```
wrong symbols ≤ 4 · 15 · ½ · e^(-15.1 / 2) = 1.6 %
```

The test counts 58 wrong symbols of 4,000, or 1.5 %, and allows 2 %. At -6 dB it finds none in 1,000.

That test makes the recording quieter first. At such an SNR the noise is stronger than the sound, and at full
volume it would not fit between -1 and 1. The recording would be [clipped](20-the-channel.md#clipping), and that
costs more symbols.

**Echo.** With the echo of four kitchens, no noise at all, and two grids or only one:

| | Wrong symbols of 1,600 |
|---|--:|
| One grid for all symbols | 109 |
| Two alternating grids | 30 |

With one grid, the old tone rings at a key that the receiver is measuring now. With two, it rings between the
keys. Not all echo errors go away: the echo also makes some tones of the *current* symbol weaker, when a
reflection arrives half a wave late and cancels them. Those are left to Reed-Solomon.

**Timing.** The start may be 2 ms off in either direction without a single error in the test. The guard
gives that freedom.

## In the code

```rust
let samples = render(&symbols_from_bytes(b"nerd"), &Profile::AUDIBLE);
let symbols = demodulate(&samples, &[0, 2_400], &Profile::AUDIBLE)?;
symbols[1].bytes();        // *b"rd"
symbols[1].confidence;     // four numbers, one per sub-band
```

The samples come from outside, so they can be anything, even "not a number". `demodulate` first replaces NaN
and infinity by 0 and limits the rest to -1 to 1. One infinite sample would otherwise spoil every sum
it is part of. If the recording ends before a symbol does, the result is an error and not a guess.

## Check yourself

1. Why is the recording compared with a sine *and* a cosine?
2. A sub-band has the powers 40 (key 2), 10 (key 3) and less for all others. What are the half byte and the
   confidence?
3. Why does the receiver need the number of the symbol?

<details>
<summary>Answers</summary>

1. If the recorded wave is a quarter turn away from the sine, that sum is zero although the pitch is there.
   The cosine finds it then.
2. Key 2 means `2 XOR 1 = 3`, or `0011`. The confidence is 40 / 10 = 4.
3. Odd symbols are 25 Hz higher. On the wrong grid, it would measure exactly between the keys.

</details>
