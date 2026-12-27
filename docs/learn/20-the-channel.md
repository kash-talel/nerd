# 20: The channel simulator

Playing a message through real speakers is slow, a little different every time, and impossible on a
build server. So nerd. is tested against a simulated room: code that takes the samples the sender
made and damages them the way the real world would. The code is in
[`crates/nerd-channel`](../../crates/nerd-channel/src/lib.rs).

- **[Part 1](#part-1-noise-loudness-and-the-start)**: noise, loudness, clipping, an unknown start and
  other sounds.
- Parts on echo, clock drift and "helpful" audio processing arrive with their stages.

You need to know that sound is stored as a list of **samples**, 48,000 per second, each a number
between -1 and 1 ([big picture, glossary](00-big-picture.md#glossary)).

# Part 1: noise, loudness and the start

## A pipeline of stages

Each kind of damage is a **stage**: samples go in, changed samples come out. A test lines stages up
and gives the line a **seed**:

```rust
let heard = Channel::new(7)
    .then(Offset { leading_silence: 0..=48_000, trailing_silence: 4_800..=4_800 })
    .then(Gain { db: -12.0 })
    .then(Awgn { snr_db: 20.0 })
    .run(&sound);
```

The stages use random numbers, but not unpredictable ones. They come from a generator that produces
the same list every time it starts from the same seed. A test that fails therefore fails again, with
the same noise on the same sample.

## Decibels

Sound strengths differ by factors of thousands or millions, so they are compared by **multiplication**,
not by difference. A **decibel** (dB) count says how many times stronger one **power** is than another,
on a logarithmic scale:

```
dB = 10 · log10(power A / power B)
```

| dB | Power | Amplitude (size of the samples) |
|--:|--:|--:|
| +20 | 100 times | 10 times |
| +10 | 10 times | about 3.2 times |
| +3 | about 2 times | about 1.4 times |
| 0 | the same | the same |
| -10 | a tenth | about 0.32 times |

**Power** is the average of the squared samples. Squaring is why amplitude grows half as fast on this
scale: samples twice as large carry four times the power. For amplitudes the formula is therefore
`20 · log10(a / b)`. The `Gain { db }` stage uses it: -20 dB divides every sample by 10, as when the
microphone is farther from the speaker.

## Signal-to-noise ratio

**SNR** is the power of the wanted sound divided by the power of the noise, in dB.

- 20 dB: the signal has 100 times the power of the noise. A quiet room.
- 0 dB: the two are equally strong.
- -10 dB: the noise has 10 times the power of the signal.

## AWGN: the simplest noise

**Additive white Gaussian noise** is the model of plain hiss:

- **Additive**: a random value is added to every sample.
- **White**: each value is independent of the one before, which spreads the noise evenly over all
  pitches.
- **Gaussian**: the values follow the bell curve. Most are small and a few are large. About 68% lie
  within one **standard deviation** of zero and 99.7% within three.

The generator gives numbers spread evenly between 0 and 1. The **Box-Muller transform** turns two of
them into two bell-curve numbers: the first picks a distance from zero, the second a direction, like
a dart thrown at a target.

To hit a target SNR, `Awgn { snr_db }` works backwards:

1. Measure the signal's power.
2. Divide it by `10^(snr_db / 10)` to get the power the noise must have.
3. The standard deviation of the noise is the square root of that. Scale the bell-curve numbers by it
   and add them.

### Silence does not count

Take one second of tone at 10 dB SNR and put nine seconds of silence around it. If the average ran
over all ten seconds, the measured power would be ten times lower, the noise ten times weaker, and
the tone would sit at 20 dB instead. The test would look much harder than it was.

So the power is measured **over the non-silent part**. Silence means at least 1 ms (48 samples) in a
row that are all 60 dB or more below the loudest sample. One sample near zero is not silence: a tone
passes through zero all the time. The noise is still added everywhere, because a real room hisses
during the pauses too.

This means `snr_db` is the ratio **while a sound is playing**, the pauses inside a message left out.
An input with no sound at all has no power to compare with, so it comes out unchanged.

## Clipping

A microphone or amplifier has a largest value it can handle. Anything above it is cut off flat:

```
before   0.2  0.7  0.9  0.7  0.2
after    0.2  0.6  0.6  0.6  0.2      Clip { level: 0.6 }
```

A smooth tone with flat tops is no longer one tone. It now contains **new frequencies**, mostly at
odd multiples of the original: clipping a 2000 Hz tone adds some 6000 Hz and 10,000 Hz. With several
tones at once it also creates sums and differences of them, which can land where the receiver is
listening for another tone. This is why the air format limits its peak level.

## An unknown start

A receiver never knows when a message begins. A test signal that starts at sample 0 would hide a
receiver that assumes it. `Offset` puts silence before and after the signal, each with a length drawn
from a range you give, so the message starts somewhere new for every seed.

Stage order matters: `Offset` before `Awgn` gives silence full of hiss, as in a real recording.
`Offset` after `Awgn` gives perfectly silent edges.

## Other sounds

`Mix { signal }` adds a second list of samples on top: speech, a keyboard, another device sending.
Sound adds in the air just like this, sample by sample.

## The same bits on every computer

Logarithms, sines and powers are computed by approximation, and the math libraries of Windows, Linux
and macOS can differ in the last digit. A receiver close to failing could then pass on one system and
fail on another. The simulator uses [`libm`](https://docs.rs/libm), one implementation written in
Rust that travels with the program, so a seed gives the same bits everywhere. A test compares a
fingerprint of the output with a fixed number on all three systems.

## What this model leaves out

Real noise is rarely white: fans hum low, voices come and go, and a door slams all at once. A channel
with only hiss is the friendliest one, so passing it shows little about a real room. Echo, clock drift
and noise suppression are the next parts.
