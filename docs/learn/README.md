# Learn nerd.

This is the teaching track: how every layer of nerd. works, for a reader who knows some security and
no signal processing. It explains; the [specs](../spec/README.md) decide. Where the two differ, the
spec is right.

## Reading order

Read [00, the big picture](00-big-picture.md) first. It has the whole path on one page, a glossary
and interview questions. Then read the chapters by number.

A chapter is added by the issue that builds its part, so most of them do not exist yet. File names
below become links when the chapter lands.

### 10: GF(256) ([`10-galois-fields.md`](10-galois-fields.md), [#15](https://github.com/kash-talel/nerd/issues/15))

Reed-Solomon does arithmetic on bytes, and ordinary arithmetic does not stay inside a byte. GF(256)
is a set of rules for adding, multiplying and dividing the 256 byte values so that every result is
again a byte and every division by a non-zero byte works.

### 11: Reed-Solomon ([`11-reed-solomon.md`](11-reed-solomon.md), [#16](https://github.com/kash-talel/nerd/issues/16), [#17](https://github.com/kash-talel/nerd/issues/17))

How a few extra bytes let the receiver find and repair wrong ones. Part 1 covers how the sender
computes the extra bytes; part 2 covers how the receiver locates the wrong bytes and fixes them.

### 12: Erasures and interleaving ([`12-erasures-and-interleaving.md`](12-erasures-and-interleaving.md), [#18](https://github.com/kash-talel/nerd/issues/18), [#19](https://github.com/kash-talel/nerd/issues/19), [#31](https://github.com/kash-talel/nerd/issues/31))

Knowing *where* a byte is bad makes it twice as cheap to repair. Sending bytes in a shuffled order
turns one long noise burst into small damage in many places, which the two Reed-Solomon codes can
repair together.

### 20: The channel simulator ([`20-the-channel.md`](20-the-channel.md), [#21](https://github.com/kash-talel/nerd/issues/21), [#22](https://github.com/kash-talel/nerd/issues/22), [#23](https://github.com/kash-talel/nerd/issues/23), [#24](https://github.com/kash-talel/nerd/issues/24))

What a room, a speaker and a microphone do to a sound: noise, echo, uneven loudness across pitches,
clocks that disagree and software that "cleans up" the recording. The simulator does the same things
in code, so tests never need to play audio.

### 30: Tones and MFSK ([`30-tones-and-mfsk.md`](30-tones-and-mfsk.md), [#26](https://github.com/kash-talel/nerd/issues/26))

How bytes become sound: each group of 4 bits picks one of 16 pitches, and four such pitches play at
once.

### 31: Goertzel ([`31-goertzel.md`](31-goertzel.md), [#27](https://github.com/kash-talel/nerd/issues/27))

How the receiver measures how strong one particular pitch is, without computing all the others, and
how it turns those measurements back into bytes and a level of doubt about each one.

### 32: Chirps and matched filters ([`32-chirps-and-matched-filters.md`](32-chirps-and-matched-filters.md), [#28](https://github.com/kash-talel/nerd/issues/28))

How the receiver finds where a message starts in a noisy recording, by comparing the recording with
a copy of a known rising sweep.

### 33: Framing ([`33-framing.md`](33-framing.md), [#29](https://github.com/kash-talel/nerd/issues/29), [#30](https://github.com/kash-talel/nerd/issues/30))

The fixed layout of a message: lead-in, header, body and lead-out, how to read a length that an
attacker may have chosen, and how to receive from a stream that arrives in pieces.

### 34: Measuring with FER curves (`34-measuring.md`, [#33](https://github.com/kash-talel/nerd/issues/33))

FER (frame error rate) is the share of messages that fail. Plotting it against the level of noise
shows whether a change made the link better or only looked like it did.

### 40: Keys at rest (`40-keys-at-rest.md`, [#37](https://github.com/kash-talel/nerd/issues/37))

How the device's own key is stored in a file that is useless without the passphrase, and why
guessing the passphrase is made slow and memory-hungry on purpose.

### 41: Noise KK (`41-noise-kk.md`, [#39](https://github.com/kash-talel/nerd/issues/39))

The two-message handshake that encrypts a transfer between devices that already know each other.

### 42: Pairing with SPAKE2 (`42-pairing-with-spake2.md`, [#40](https://github.com/kash-talel/nerd/issues/40))

How two devices that have never met use a short typed code to exchange keys, so that a recording of
the exchange does not let anyone test guesses at the code.

### 50: Measuring your room (`50-measuring-your-room.md`, [#49](https://github.com/kash-talel/nerd/issues/49))

How to test a real speaker and microphone pair and read the recommended settings.

### 60: Reading a waterfall (`60-reading-a-waterfall.md`, [#52](https://github.com/kash-talel/nerd/issues/52))

A waterfall is a scrolling picture of which pitches are loud over time. This chapter shows what
tones, chirps, echo and noise look like in it.
