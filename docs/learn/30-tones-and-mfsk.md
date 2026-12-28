# 30: Tones and MFSK

The error-correcting codes of chapters 10 to 12 end with a list of bytes. This chapter turns those bytes
into sound. The code is in [`modulate.rs`](../../crates/nerd-modem/src/modulate.rs), its numbers are in
[`profile.rs`](../../crates/nerd-modem/src/profile.rs), and the
[Air Book, sections 1 and 2](../spec/air-book.md#1-signal), defines both. The numbers are provisional
until [#34](https://github.com/kash-talel/nerd/issues/34) has measured which ones work best.

You need to know what a **sample** is and what **decibels** are
([chapter 20](20-the-channel.md#decibels)).

## A tone

A pure tone is a sine wave. Its **frequency** `f` is the number of waves per second, in hertz (Hz), and
its **amplitude** is the height of a wave. A computer stores 48,000 samples per second, so sample `n`
is taken at the time `t = n / 48000`:

```
x(n) = amplitude · sin(2π · f · n / 48000)
```

One full turn of the sine is 2π, and `f · t` counts how many turns have passed.

## A piano with 64 keys

**FSK** (frequency-shift keying) sends data by choosing which frequency to play. The **M** in **MFSK**
stands for "multiple": there are more than two frequencies to choose from.

nerd. has a piano with four groups of 16 keys. The groups are called **sub-bands**:

| Sub-band | Lowest key | Highest key |
|--:|--:|--:|
| 0 | 1600 Hz | 2350 Hz |
| 1 | 2400 Hz | 3150 Hz |
| 2 | 3200 Hz | 3950 Hz |
| 3 | 4000 Hz | 4750 Hz |

Neighbouring keys are 50 Hz apart. Every 50 ms, nerd. presses **one key in each group**, all four at the
same time. That chord is a **symbol**. One key out of 16 says 4 bits (2⁴ = 16), so a symbol carries
4 · 4 = 16 bits, or two bytes:

```
bytes            6E        64
half bytes     6    E    6    4
sub-band       0    1    2    3
key            4   11    4    7       (see "Gray code" below)
frequency   1800 2950 3400 4350  Hz
```

20 symbols per second with two bytes each make 40 bytes per second. That is very slow for a network, but
fast enough for a password.

## Four tones, one speaker

The four waves are added up, sample by sample. A sample must stay between -1 and 1, or it is
[clipped](20-the-channel.md#clipping), and clipping creates new, wrong frequencies. The worst case is
that all four waves are at their highest point in the same sample. So each tone gets a quarter of the
allowed peak: 0.8 / 4 = 0.2. Then no combination of keys can ever be too loud. The rest, from 0.8 to 1,
is left as a margin.

## Clicks, and how a ramp removes them

Cut a sine wave off in the middle, and the speaker has to jump. You hear a **click**. A click has no
pitch, because it contains a little of *every* frequency. That energy lands on other keys and outside our
part of the spectrum. The effect is called **spectral splatter**.

The cure is to turn the volume up and down smoothly. The first and the last 4 ms of each tone
(192 samples) are multiplied by a **raised-cosine ramp**: a piece of a cosine wave, moved up so that it
goes from 0 to 1 without a corner at either end.

```
volume
 1 |      _______________________________
   |    /                                 \
   |   |                                   |
 0 |_/                                       \_________
   +--------------------------------------------------> time
     4 ms          32 ms               4 ms   10 ms silence
```

### What a symbol looks like

A **spectrum** shows how strong each frequency is. This is the symbol from above (bytes `6E 64`). Each
row of `#` is 10 dB, a factor of 10 in power, below the one above it:

```
With ramps
   0 dB |          #                      #        #                  #
 -10 dB |          #                      #        #                  #
 -20 dB |         ###                    ###      ###                ###
 -30 dB |       #######                #######  #######            #######
 -40 dB |     ###########            ####################        ###########
 -50 dB |    #############          ######################      #############
 -60 dB |## ##################  ###########################    ############### ##
        +----+---------+---------+---------+---------+---------+---------+-------
            1500      2000      2500      3000      3500      4000      4500  Hz

Without ramps
   0 dB |          #                      #        #                  #
 -10 dB |          #                      #        #                  #
 -20 dB |        ####                   ####      ###                ####
 -30 dB |##############            ##########   #########          ###########
 -40 dB |###############    ################## ##############    #################
 -50 dB |################ #################################### ###################
 -60 dB |#########################################################################
        +----+---------+---------+---------+---------+---------+---------+-------
            1500      2000      2500      3000      3500      4000      4500  Hz
```

The four keys at 1800, 2950, 3400 and 4350 Hz stand out in both. Without ramps, the valleys between them
fill up, and the energy runs off both ends of the picture.

A test measures how much of a symbol's energy lies outside 1500 to 5000 Hz, the range that nerd. uses,
for 300 random symbols:

| | Best symbol | Middle symbol | Worst symbol |
|---|--:|--:|--:|
| With ramps | -74 dB | -59 dB | -31 dB |
| Without ramps | -23 dB | -22 dB | -19 dB |

The limit in the test is **-30 dB**: at most a thousandth of the energy may be outside. The worst symbols
are those with the lowest key, 1600 Hz, which is close to the edge.

Ramps have a price. They make the tone shorter in effect, and a shorter tone has a less exact pitch: a
little of it, about -19 dB, shows up 25 or 50 Hz away. That is far too weak to be mistaken for the key
itself.

## Gray code: make the likely mistake cheap

The most likely mistake of a receiver is to hear a key's direct neighbour. With ordinary counting, that
can be expensive. Key 7 would mean `0111` and key 8 `1000`: one key off, and all four bits are wrong.

A **Gray code** orders the 16 half bytes so that neighbours differ in **exactly one bit**:

```
key         0    1    2    3    4    5    6    7    8    9   10   11   12   13   14   15
half byte 0000 0001 0011 0010 0110 0111 0101 0100 1100 1101 1111 1110 1010 1011 1001 1000
```

Key `i` means `i XOR (i >> 1)`. The sender needs the opposite direction, from half byte to key. That is
why the half byte `E` (`1110`) is key 11 in the example.

A near miss now costs one bit instead of up to four. Reed-Solomon counts wrong *bytes*, so it does not
see the difference. Anything that counts wrong bits does, such as a measurement of how good a link is.

## Alternating grids: step out of the way of the echo

In a room, a symbol still rings while the next one plays ([chapter 20, part 2](20-the-channel.md#part-2-echo)).
Two things help:

- **The guard.** After 40 ms of tone come 10 ms of silence, in which the first and strongest reflections
  arrive.
- **Two grids.** Every second symbol (numbers 1, 3, 5, …) uses keys that are all 25 Hz higher, as if a
  second piano stood next to the first, tuned a little higher.

```
symbol 0 (even)   1600      1650      1700      1750
symbol 1 (odd)         1625      1675      1725      1775
symbol 2 (even)   1600      1650      1700      1750
```

The echo of symbol 0 rings at 1650 Hz, say. While symbol 1 plays, the receiver listens at 1625, 1675,
1725 Hz and so on, and the old tone falls between those keys.

Why 25 Hz? A receiver that listens to a steady tone for 40 ms can tell frequencies apart that are
1 / 0.040 s = 25 Hz from each other. At exactly that distance, the tone fits one more full wave into the
40 ms, and the measurement of the other key adds up to zero. So 25 Hz is the smallest shift that gets the
echo out of the way.

Because of the two grids, the number of a symbol matters. `render` counts from 0, so it must be given a
whole message, or a part that starts at an even number.

## In the code

```rust
let symbols = symbols_from_bytes(&[0x6E, 0x64]);        // keys 4, 11, 4, 7
let samples = render(&symbols, &Profile::AUDIBLE);      // 2,400 samples = 50 ms
```

Both functions only calculate: they open no device and play nothing. The tests check that

- the worked example of the Air Book gives the same keys and frequencies, and an FFT (a program that
  computes a spectrum) finds exactly those four in the sound;
- the same is true for random symbols, also with added noise;
- no combination of keys exceeds the peak;
- the ramps keep the energy in the band.

## Check yourself

1. Why does each tone have amplitude 0.2 and not 0.8?
2. Which frequency does key 3 of sub-band 1 have in symbol 5?
3. A receiver hears key 8 instead of key 7. How many bits are wrong?

<details>
<summary>Answers</summary>

1. Four tones sound at once. If their highest points meet, the sum is 4 · 0.2 = 0.8, the allowed peak.
2. 2400 + 3 · 50 + 25 = 2575 Hz. Symbol 5 is odd, so it uses the higher grid.
3. One. Key 7 means `0100` and key 8 means `1100`.

</details>
