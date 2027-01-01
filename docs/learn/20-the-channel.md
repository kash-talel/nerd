# 20: The channel simulator

Playing a message through real speakers is slow, a little different every time, and impossible on a
build server. So nerd. is tested against a simulated room: code that takes the samples the sender
made and damages them the way the real world would. The code is in
[`crates/nerd-channel`](../../crates/nerd-channel/src/lib.rs).

- **[Part 1](#part-1-noise-loudness-and-the-start)**: noise, loudness, clipping, an unknown start and
  other sounds.
- **[Part 2](#part-2-echo)**: the echo of a room.
- **[Part 3](#part-3-speakers-microphones-and-clocks)**: uneven loudness across pitches, and clocks that
  disagree.
- **[Part 4](#part-4-helpful-software-and-sudden-noises)**: automatic gain control, noise suppression,
  sudden noises and ready-made rooms.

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
with only hiss is the friendliest one, so passing it shows little about a real room. Part 2 adds echo and
part 3 clock drift. Part 4 adds sudden noises and the operating
system's processing.

# Part 2: echo

## Clap once

Clap in an empty bathroom and record it. The recording holds more than one clap:

```
loudness
  |#
  |#
  |#   #  #
  |# . #. #:#::.:..
  |#.:.#::#:#:::::::::.:...:. . .  .
  +------------------------------------> time
   |   |                |
   |   |                the tail: thousands of reflections, too many to tell apart
   |   early reflections: one bounce off a wall, the table, the ceiling
   the direct sound
```

- The **direct sound** takes the straight line from the speaker to the microphone and comes first.
- **Early reflections** bounce once or twice. A detour of 3.4 m arrives 10 ms later, because sound
  travels about 340 m per second.
- The **tail** is everything that bounced many times. It sounds like hiss that fades away.

This recording is the room's **impulse response**. An *impulse* is the shortest possible sound: a
single sample of 1 with zeros around it. As long as nothing moves, the impulse response describes the
echo between that speaker and that microphone completely.

## From a clap to any sound

Why does one clap say everything? Because a sound is a list of samples, and each sample is a tiny clap
of its own loudness. Every one of them starts its own copy of the echo, and the copies add up. Take
the sound `1, 2` in a room with the response `1, 0, 0.5` (direct sound, silence, one reflection at
half the size):

```
echo of the sample 1:    1   0   0.5
echo of the sample 2:        2   0    1
                         ----------------
recorded:                1   2   0.5  1
```

This "one scaled copy per sample, all added" is called **convolution**. The recording is the sound
convolved with the impulse response. It is longer than the sound, because the room rings on after the
sound stops. `RoomEcho` keeps this ringing, so its output is longer than its input.

Mind the order with noise. An `Awgn` after `RoomEcho` counts the ringing as part of the wanted sound.
The ringing is quieter, so it pulls the average power down and the noise comes out too quiet. A short
beep in the bathroom at `snr_db: 10.0` really gets several dB more than 10 while it plays.

## RT60: how long a room rings

**RT60** is the time the echo takes to fall by 60 dB, to a millionth of its power. Soft furniture
swallows sound at each bounce; tiles send nearly all of it back.

| Preset | RT60 | Direct sound against echo | Early reflections |
|---|--:|--:|--:|
| `RoomEcho::dry()` | 0.15 s | +10 dB | 3 |
| `RoomEcho::living_room()` | 0.4 s | +5 dB | 5 |
| `RoomEcho::kitchen()` | 0.7 s | +2 dB | 7 |
| `RoomEcho::bathroom()` | 1.2 s | 0 dB | 8 |

The third column is `direct_to_reverb_db`: the energy of the direct sound against the energy of all
the rest. At 0 dB they are equal. It falls when you move the microphone away from the speaker, since
the direct sound gets weaker while the echo fills the whole room evenly. The values are plausible
choices, not measurements of particular rooms.

For a modem, echo means that a tone is still sounding when the next one starts. In the living room, the
echo falls by 60 dB in 400 ms, so in a pause of 10 ms it falls by only 1.5 dB. A pause alone does not
remove an echo; the [big picture](00-big-picture.md) shows what nerd. does besides.

## Making up a room

`RoomEcho` does not copy a real room. It makes up a response with the right properties:

1. The first sample is the direct sound, so the echo does not delay the message.
2. Early reflections are single samples at random moments between 1 and 30 ms.
3. The tail is bell-curve noise (part 1), multiplied by a curve that falls by 60 dB over the RT60.
4. All of it is scaled so that its **energy**, the sum of the squared samples, is 1. This is called
   **normalising**. A noise-like sound then comes out about as loud as it went in, so a test of echo
   is not a test of loudness by accident. A single steady tone can still get louder or quieter,
   because its reflections may add up or cancel, as in a real room.

Another seed gives another room with the same settings.

### Checking the RT60

The tail is noise, so single samples jump up and down and show no clean decay. Manfred Schroeder's
trick is to ask, at each moment, **how much energy is still to come**. That is a sum over the rest of
the response, computed from the end backwards. It is smooth and can only fall. In dB it is close to a
straight line, and its slope gives the RT60. The test fits the line between 5 and 35 dB below the start
of the tail and extends it to 60 dB, as is usual for real rooms, where the last part of the decay
drowns in noise.

## Doing it fast

Convolution as written above multiplies every sample of the sound by every sample of the response. Ten
seconds of sound in the bathroom take 480,000 × 57,600 multiplications: 28 billion.

There is a shortcut. Any sound can be written as a sum of steady waves of different pitches. This list
of waves is its **spectrum**, and the **fast Fourier transform** (FFT) computes it quickly. A room
cannot change the pitch of a steady wave. It can only make it louder or quieter and shift it in time.
So in the spectrum, the whole echo is **one multiplication per pitch**:

```
sound    -- FFT --> spectrum --+
                               x --> spectrum -- inverse FFT --> sound with echo
response -- FFT --> spectrum --+
```

Convolution in time is multiplication in frequency. For the bathroom this is hundreds of times less
work. The FFT comes from the [`rustfft`](https://docs.rs/rustfft) crate.

### Overlap-add

The sound is not transformed in one piece but cut into blocks. Each block goes through the picture
above, and its result is longer than the block, because the echo rings on into the time of the next
blocks. Where results overlap, they are **added**.

One trap: an FFT treats its input as a loop, so an echo that runs over the end comes back at the start,
before the sound that caused it. Zeros after each block leave room for its echo.

### The same bits, again

`rustfft` uses the fastest instructions each processor has, so its last digits differ between
computers. Part 1 promised identical bits. The way out is to round the sound and the response to
**whole numbers** first (steps of a few millionths of the peak). Sums and products of whole numbers are
whole numbers, so the exact answer is one too. The FFT gives something like 41.998 or 42.003, and
rounding gives 42 on every computer. For the noise and tones we measured, the error was below a
hundredth. The worst input we could build for the longest echo gave an error below a fifth, still
safely under the half that would round to the wrong number.

## What this echo leaves out

- **Pitch**: real walls swallow high pitches faster than low ones. Here all fade alike.
- **Movement**: nobody walks around and nobody turns the laptop. The response is fixed for a whole run.
- **Loudspeakers and microphones**: they change the sound too. That is [part 3](#part-3-speakers-microphones-and-clocks).

# Part 3: speakers, microphones and clocks

## Not every pitch arrives equally loud

A laptop's speaker is the size of a coin. Low notes need a lot of air to move, so below about 400 Hz
it plays almost nothing. Many microphones, and the software behind them, drop the highest pitches,
often above 16 kHz. In between, the speaker and its case **resonate**: like a wine glass, they answer
some pitches more loudly than others.

The gain at each pitch is called the **frequency response**. Something that changes it is a **filter**:

| Filter | What it does | Stage |
|---|---|---|
| High-pass | lets high pitches pass, removes low ones | `Biquad::HighPass` |
| Low-pass | lets low pitches pass, removes high ones | `Biquad::LowPass` |
| Peaking | lifts or lowers the pitches around one frequency | `Biquad::Peaking` |

`LaptopResponse` puts three of them in a row:

```
gain
 +6 dB |                     _
       |                    / \
  0 dB |          _________/   \_________
 -3 dB |        /                        \
       |      /                            \
       +------|-------------|-------------|-----> pitch
            400 Hz       3000 Hz        12 kHz
         high-pass     peaking        low-pass
```

The values are plausible choices, not measurements of one laptop. The low-pass starts at 12 kHz, lower
than on many machines, to be on the strict side.

nerd.'s audible tones lie between 1600 and 4775 Hz, away from both ends. The bump sits in the middle of
them, so a tone near 3000 Hz arrives up to twice as large as others. A receiver that compares the
loudness of tones must cope with that.

## How a biquad works

A filter needs memory. Take the average of each sample and the one before it:

```
input     1   1   1   1         slow: stays      1   1   1
input     1  -1   1  -1         fast: vanishes   0   0   0
```

That is already a simple low-pass: slow changes survive the average and fast ones cancel. A **biquad**
extends the idea. Each output is a weighted sum of five numbers: the current input, the last two inputs
and the last two **outputs**.

```
y[n] = b0·x[n] + b1·x[n-1] + b2·x[n-2] - a1·y[n-1] - a2·y[n-2]
```

Using its own past outputs lets a biquad *ring* like a real resonance, with only five
multiplications per sample. The kind of filter lies entirely in the five weights. The formulas for
them come from Robert Bristow-Johnson's
[Audio EQ Cookbook](https://www.w3.org/TR/audio-eq-cookbook/), which most audio software uses.

Two settings shape a filter:

- **`freq_hz`**: the corner of a high-pass or low-pass, or the middle of a bump.
- **`q`** (quality): how sharp it is. For a bump, a higher `q` is narrower. For a high-pass or low-pass,
  0.707 gives the flattest curve, with -3 dB (half the power) at the corner. More gives a peak there.

A filter does not cut like a knife. Well past the corner, each doubling (or halving) of the frequency
takes away another 12 dB. At 200 Hz, one halving below the corner of 400 Hz, a quarter of the amplitude
still gets through `LaptopResponse`.

### Checking a filter

The test sends a steady tone through the filter, waits until the filter has settled, and compares the
size of the tone before and after. It does so at 14 pitches from 50 Hz to 23 kHz and compares each gain
with the one the design promises.

## Two clocks that disagree

"48,000 samples per second" is a promise made by a tiny crystal in each sound card, and no two crystals
are the same. The difference is counted in **ppm**, parts per million: at 100 ppm, one card makes
1,000,100 samples while the other makes 1,000,000.

Say the sender's clock is 100 ppm fast. It plays everything slightly too quickly, so the receiver hears:

- **a higher pitch**: 1000 Hz arrives as 1000.1 Hz. The tones are 50 Hz apart, so this is harmless.
- **a shorter message**: over 20 seconds, the end comes 2 ms early, about 98 samples.

The second effect matters more. The receiver finds the start of a message once and counts samples from
there, so its idea of where each tone begins slides away from the truth. nerd. leaves 10 ms of silence
after each tone and keeps messages below 21 seconds, so a slip of 2 ms stays inside the gap.

`ClockDrift { ppm: 100.0 }` models the fast sender, and a negative number a slow one.

## Reading between the samples

To play a sound 100 ppm faster, the simulator needs its value at the moments 0, 1.0001, 2.0002, 3.0003
and so on. This is **resampling**. But samples exist only at whole numbers, so the values between them
must be computed.

A straight line between neighbours is the obvious idea, and a poor one: it cuts the tops off fast waves.
A smooth curve through 4 neighbours (**cubic interpolation**) is better, but its error grows quickly
with the pitch.

There is an exact answer. If a sound has no pitches above half the sample rate, its samples determine
everything between them. Each sample stands for one wave of this shape, called a **sinc**:

```
            1 at its own sample
            _
           / \
          /   \
   _     /     \     _
 _/ \_  /       \  _/ \_
      \/         \/          0 at every other sample
```

Scale one sinc by each sample, add them all, and the original curve appears. The catch is that a sinc
never ends, so the exact answer needs every sample there is. The simulator uses the 32 nearest on each
side and fades the sinc out smoothly towards its ends. The fade is called a **window** (here a *Blackman
window*); without it, the sudden cut would add errors of its own.

The largest error, as a share of the tone's size:

| Tone | Cubic, 4 samples | Windowed sinc, 64 samples |
|--:|--:|--:|
| 4775 Hz | 0.44% (-47 dB) | below 0.001% (-100 dB) |
| 10,000 Hz | 6% (-24 dB) | below 0.001% (-100 dB) |
| 20,000 Hz | useless | below 0.013% (-78 dB) |

The windowed sinc is slower, but a test of the receiver should fail because of the drift, not because
the simulator added noise of its own.

## What this part leaves out

- **Distortion**: a small speaker played loudly adds new pitches. `Clip` is the only stage that does.
- **Direction**: a laptop turned away sounds duller. The response is the same for every position.
- **A wandering clock**: crystals drift a little as they warm up. Here `ppm` is fixed for the whole run.

# Part 4: helpful software and sudden noises

## The computer between the microphone and the program

A program does not get what the microphone heard. The operating system, or a driver from the maker of
the laptop, works on the samples first. It does this for video calls, where the goal is a pleasant
voice. A modem wants the sound as it was, and these helpers are the biggest real-world enemy of
acoustic modems.

The simulator has a simple model of the two that matter most.

## Automatic gain control

**Gain** is how much the signal is multiplied (part 1). **Automatic gain control** (AGC) changes it
while you record: it turns a loud voice down and a quiet one up, so that both come out about equally
loud.

`Agc { attack_ms, release_ms, target_db }` does this:

1. It measures how loud the input is right now, over about 5 ms.
2. It works out the gain that would bring this to `target_db`, at most +30 dB.
3. It moves the real gain **towards** that value, not all at once. Going down takes `attack_ms`, going
   up takes `release_ms`. Each is the time to cover 63% of the way, the usual measure for something
   that approaches its goal ever more slowly.

`target_db` counts from the largest sample value, 1: -18 dB means an average amplitude of about an
eighth of it.

Now watch a message arrive after a quiet moment:

```
what arrives   ....................##########....................##########
gain           ___---~~~~~~~~~~~~~~\__________----~~~~~~~~~~~~~~~\_________
what is heard  ..::::;;;;;;;;;;;;;;@#########..::::;;;;;;;;;;;;;;@#########
```

In the quiet, the gain creeps up and the room's hiss grows with it. When the first tone comes, the
gain is still high, so the tone's start is far too loud until the attack catches up. This breathing
is called **pumping**. A receiver must not rely on a message keeping one loudness from start to end.

## Noise suppression

A fan, a fridge and a hissing microphone have something in common: they **stay the same**. Speech
never does. So a noise suppressor looks for whatever has not changed for a while and turns it down.

A long whistle has not changed for a while either. To a suppressor, a modem that holds one tone for
seconds is a fan. This is why nerd.'s tones last 40 ms and hop between pitches.

`NoiseSuppressor { after_ms, attenuation_db }` works like this:

1. It cuts the sound into overlapping pieces of 1024 samples (21 ms).
2. It takes the spectrum of each piece (part 2): how much power every pitch has. Doing this piece by
   piece is called the **short-time Fourier transform** (STFT).
3. For every pitch it remembers the **smallest** power seen in the last `after_ms`.
4. A pitch that is now at most 9 dB above that smallest value has never been much quieter in all that
   time. It is steady, and gets turned down by `attenuation_db`.
5. The pieces are turned back into sound and added up.

With `after_ms: 500.0` and `attenuation_db: 20.0`:

| Sound | Result |
|---|---|
| a 2 s tone | the first half second passes, the rest is 20 dB down (a tenth of the amplitude) |
| a 50 ms tone | passes: half a second ago there was silence |
| tones hopping between four pitches | pass |
| steady hiss | most of it is turned down by more than 10 dB |

### What the model does not do

Real suppressors are secret, differ between systems, and are often neural networks. This one only has
the property that hurts a modem most. It switches each pitch at once, sees nothing finer than about
47 Hz and 21 ms, and is slow to notice a pause: it takes a tone repeated after 50 ms or less for one
that never stopped, and lets it pass untouched only after pauses of about 100 ms. Passing
this test is not a promise about a real laptop. Turn such processing off where you can.

## Sudden noises

A keyboard click, a cup on a table and a slammed door are short and loud. `Bursts { rate_hz,
duration_ms, level_db }` adds short blasts of hiss that start at once and fade by 20 dB:

```
  |#          |#
  |##:        |##:                    |##:
  +-------------------------------------------> time
```

The seed picks the moments. The signal is cut into as many equal slots as there are bursts and each
slot gets one, so ten seconds at 2 Hz have twenty clicks, spread out. The level does not follow the
signal: a door is just as loud when the message is quiet.

A burst wipes out the tones that play at the same time, but not the others. Error correction repairs
such holes ([part 12](12-erasures-and-interleaving.md)).

## Ready-made rooms

A test rarely wants to choose every number. The module `presets` has whole channels, each a function
of the seed:

```rust
let heard = presets::office(7).run(&sound);
```

| Preset | What it stands for | Stages beyond an unknown start |
|---|---|---|
| `quiet_desk` | devices close together in a quiet room | short echo, hiss at 30 dB SNR |
| `office` | furnished office, somebody typing | clock drift 20 ppm, echo, hiss at 20 dB, clicks |
| `cafe` | loud public room | drift 40 ppm, echo, hiss at 10 dB, cups (no voices) |
| `echoey_kitchen` | hard surfaces | long echo, hiss at 25 dB, doors and pans |
| `laptop_to_laptop_1m` | the normal use | drift 100 ppm, laptop speaker and microphone, echo, hiss at 25 dB |
| `hostile` | everything at once | all of the above in harsh form, AGC and noise suppression |

The order of the stages is the order the sound meets them: sender's clock, speaker and microphone,
room, noise, then the recording machine's processing. Each preset ends by clipping at 1, the largest
sample a recording can hold. None of these presets is a measurement of a real
place. `hostile` is there to see how the receiver fails, not to promise that it succeeds.

A test may also ask how much worse a situation can get before messages are lost. `presets::ADJUSTABLE`
gives each preset with its usual [`Conditions`](../../crates/nerd-channel/src/presets.rs), the SNR of
the hiss and the clock drift, and takes others. The [loopback
suite](../testing/README.md#loopback-suite) sends random messages through the whole modem that way.
