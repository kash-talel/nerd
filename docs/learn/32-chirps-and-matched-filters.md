# 32: Chirps and matched filters

[Chapter 31](31-goertzel.md) reads a symbol once it knows where the symbol starts. But a microphone just
delivers samples, 48,000 per second, most of them noise. This chapter finds the one sample where a message
begins. The code is in [`sync.rs`](../../crates/nerd-modem/src/sync.rs).

## A sound that is easy to find

Every message starts with a **chirp**: a tone that slides from 1500 Hz up to 5000 Hz in 200 ms, then 50 ms of
silence. Why not a click, or a steady tone?

- A **click** has a sharp position in time, but it is over at once, so it carries little energy. And every
  key on a keyboard clicks.
- A **steady tone** can be long and carry a lot of energy, but it looks the same from one wave to the next.
  You hear that it is there, not when it started. And fans, fridges and whistles make steady tones.
- A **chirp** is long *and* every moment of it is different. Few things in a room slide through exactly
  these pitches at exactly this speed.

At the end of a message there is a chirp in the other direction. It is there for people and displays; the
receiver does not need it.

## Slide, multiply, add up

The receiver knows exactly what the chirp looks like. So it lays a copy of it over the recording, multiplies
the samples that lie on each other, and adds up the products. Then it moves the copy one sample further and
does the same again. This is **cross-correlation**. Using the known signal itself as the thing to compare
with is called a **matched filter**: in white noise, no other filter makes the signal stand out more.

### By hand

The pattern is `1, 1, -1, 1`, and the recording is `0, 1, 1, -1, 1, 0, 0`:

| Position | Products | Sum |
|--:|---|--:|
| 0 | 0·1 + 1·1 + 1·(-1) + (-1)·1 | -1 |
| **1** | 1·1 + 1·1 + (-1)·(-1) + 1·1 | **4** |
| 2 | 1·1 + (-1)·1 + 1·(-1) + 0·1 | -1 |
| 3 | (-1)·1 + 1·1 + 0·(-1) + 0·1 | 0 |

Where the two match, every product is positive and the sum spikes. Everywhere else, plus and minus cancel.

### Why it works in loud noise

At the right position, 9,600 products pull in the same direction. The products with noise point up and down
at random and mostly cancel. In power, the chirp gains a factor of 9,600 over white noise, which is 39.8 dB.
So a chirp that is 40 times weaker than the noise (-16 dB SNR), which you would hardly hear, still ends up
24 dB above it. (The envelope below costs 3 dB of that.)

## Doing it fast with FFTs

Done directly, each position costs 9,600 multiplications: 460 million for each second of sound. There is a
shortcut. Sliding, multiplying and adding up is the same as multiplying two **spectra**, one frequency at a
time. So:

1. Turn a block of the recording into its spectrum (FFT).
2. Multiply it with the prepared spectrum of the chirp.
3. Turn the product back (inverse FFT). The result has the sums of all positions at once.

A block is 32,768 samples. Near its end, the chirp would stick out, so those positions are left to the next
block, which overlaps this one. That is called **overlap-save**. Ten minutes of sound take a few seconds.
As the blocks have a fixed size, a longer recording needs more time but not more memory.

### The envelope

The sum itself wiggles: one step to the side, the waves of copy and recording no longer meet peak on peak,
and a few steps later they do again. A speaker that shifts the waves a little can make the wrong wiggle the
highest one. The code therefore looks at the **envelope**, the smooth curve over the wiggles. Leaving out the
negative frequencies in step 2 gives it for free. It is the same trick as the sine *and* cosine of chapter 31.

It has a price. The envelope catches the noise of both the sine and the cosine, so the noise has twice the
power, while the peak stays as it is. That is 3 dB less: the chirp at -16 dB SNR ends up about 21 dB above the
floor, not 24.

## Is it a chirp?

The highest sum of a recording is always somewhere, also when there is no chirp. And a sum of 5 means nothing
by itself: turn up the volume and it becomes 50. So the peak is compared with its surroundings:

```
floor         = average power of the 100 ms before and after, without the nearest 1 ms
peak to floor = 10 · log10(power at the peak / floor)
```

It counts as a chirp if it is the highest point within 1 ms and at least **18 dB** (63 times) above the floor.
The volume cancels out. In digital silence the floor would be zero, and anything would stand out; so the floor
is never taken as lower than the rounding noise of a 16-bit recording.

### Choosing the threshold

A threshold that is too high misses messages. One that is too low sees chirps in the noise: a **false
alarm**. We measured both sides. First, the highest value in sounds without a chirp:

| Sound | Highest peak to floor |
|---|--:|
| 10 minutes of hiss | 11.7 dB |
| 10 minutes each of five kinds of clicks and bangs | 14.4 dB |
| An hour of an artificial voice with sliding pitch | 15.0 dB |
| The tones of a message | 11.8 dB |

The voice comes closest, because a voice slides too. Then, how many of 1,000 chirps in white noise are found
with the threshold at 18 dB:

| SNR | Found |
|--:|--:|
| -15 dB | 1,000 |
| **-16 dB** | **1,000** |
| -17 dB | 998 |
| -18 dB | 871 |
| -19 dB | 398 |

So **-16 dB is the documented minimum**. A lower threshold would find still weaker chirps, but to no use: the
tones after them already start to fail at -12 dB. In the simulated rooms, even in the worst one, the
chirp stood at least 28 dB above its floor.

A false alarm is no disaster. The receiver tries to read a header, fails, and searches on. The same happens
when somebody plays a chirp on purpose, which anyone can. Finding a chirp proves nothing about who sent it.

## Between two samples

The sound does not arrive exactly on a sample. The highest point and its two neighbours tell more: draw the
parabola through the three, and take its top. For the heights 3, 5 and 4:

```
offset = (after - before) / (2 · (2 · middle - before - after))
       = (4 - 3) / (2 · (10 - 3 - 4)) = 1/6 of a sample later
```

On a clean recording this is right to a twentieth of a sample.

## How exact is it?

| Recording | Error of the start |
|---|--:|
| Clean, any offset | 0 samples |
| `echoey_kitchen`, 60 rooms | 0 samples |
| `office`, 60 rooms | about 1 sample |

The promise that the tests check for both rooms is **±2 samples**, or 0.04 ms. Chapter 31 can live with 2 ms.

Echoes do little harm. Each reflection makes a peak of its own, but a chirp's peak is so narrow, about half a
millisecond, that they stand apart, and the direct sound is the strongest.

## In the code

```rust
let recording = [vec![0.0; 1_234], lead_in(&Profile::AUDIBLE)].concat();
let detector = Detector::new(&Profile::AUDIBLE);   // make it once, use it often
let start = detector.detect(&recording);           // Option<SyncPoint>
```

A `SyncPoint` has the `sample_index` of the first sample of the chirp, the `fractional_offset` and
`peak_to_floor_db`. The first symbol of the header starts 12,000 samples after the chirp does. Only chirps
that are completely inside the recording are found. A chirp that has only half arrived is found when the
search runs again with the rest. For a live stream, the `Receiver` of [chapter 33](33-framing.md#listening-to-a-stream)
takes care of that.

## Check yourself

1. Why is a steady tone a bad start signal, although it can be as loud and long as a chirp?
2. Somebody turns the microphone up, and all samples double. What happens to the peak, to the floor and to
   the peak to floor value?
3. What gets worse if the threshold is lowered to 12 dB?

<details>
<summary>Answers</summary>

1. Shifted by one wave, it looks the same. The sum is high at many positions, and none of them stands out.
2. The power of both grows by a factor of four. Their ratio stays the same.
3. Voices and bangs, which reach 14 to 15 dB, would be taken for chirps, and the receiver would keep
   trying to read headers that are not there.

</details>
