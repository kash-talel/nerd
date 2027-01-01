# 33: Framing

[Chapter 32](32-chirps-and-matched-filters.md) finds where a message starts, and
[chapter 31](31-goertzel.md) turns its sound into bytes. This chapter gives those bytes a meaning: which
message is this, how long is it, and can we believe that? The code is in
[`frame.rs`](../../crates/nerd-modem/src/frame.rs).

It is also the first place where nerd. reads something that an attacker may have written. Anyone in the room
can play a sound, so every byte here is a claim, not a fact.

## The layout

```
| lead-in | header block | program area      | lead-out |
| chirp   | 16 symbols   | 0 to 384 symbols  | chirp    |
```

The names come from the CD, which has a lead-in, a program area and a lead-out too. The **body**, the
encrypted message, is in the program area. The **header** in front of it says how to read it:

| Bytes | Field | In the example | Meaning |
|---|---|---|---|
| 0, 1 | magic | `6E 64` | "nd": this is nerd. |
| 2 | version | `01` | version 1 of the air format |
| 3 | profile | `01` | the profile `audible` |
| 4 | kind | `01` | M1, the first message of a transfer |
| 5 | flags | `00` | reserved, must be zero |
| 6, 7 | length | `00 0A` | the body has 10 bytes |

The lead-out is only there for people and displays. The receiver knows from the length where the message ends,
so a noise at the end cannot cost a message.

## Why the header has its own code

The two codes of the body ([chapter 12](12-erasures-and-interleaving.md)) work on a shuffled table, and the
number of its rows depends on the length of the body. So the receiver must know the length *before* it can
repair the body, and the length must be protected in some other way.

The header therefore gets a code for itself: RS(32,8), 8 bytes of data and 24 of parity.

| Code | Data | Parity | Wrong bytes it repairs |
|---|--:|--:|--:|
| C1, for the body | 28 | 4 | 2 of 32 |
| Header | 8 | 24 | **12 of 32** |

That much parity would make a long body four times as long. For 8 bytes it costs 0.6 seconds, and it is
well spent: if the header is lost, everything after it is lost too, however well it arrived.

## A length is a claim

Think of a receiver that does this:

```rust
let length = read_length(header);     // the sender says 65,535
let buffer = vec![0; length];         // fine, here you are
wait_for(length);                     // about 36 minutes of sound
```

Nothing here is a crash, but a stranger with a phone has decided how much memory the program uses and how long
it listens. With a 4-byte length it would be 4 gigabytes. Many real security holes started like this.

The rule is: **check the length against a fixed cap before using it for anything**. "Anything" is not only
memory. It is also how often a loop runs and how long the receiver waits. The cap is 560 bytes, the longest
message that the [protocol](../spec/protocol.md#8-message-sizes) has. So an accepted header never leads to
more than 384 symbols, or 19.2 seconds.

The code makes the rule hard to break. `decode_header` returns a `Header` only if all checks passed, and there
is no other way to get one. `decode_body` wants a `Header`. A length that was not checked has no way into it.

## Seven checks in a fixed order

1. Can the code repair the header?
2. Is the magic right?
3. Is it a version that we know?
4. Is it the profile that we listen with?
5. Is the kind known?
6. Are the flags zero?
7. Is the length at most 560?

The first check that fails ends the message and names the error. The order matters. If the magic is wrong, this
is not our header, and its "version" is just some byte. If the version is new, the bytes after it may have
got another meaning. So "unsupported version" is the honest answer there, and "unknown kind" would be a guess.

The flags have no use today. A receiver that ignored them would throw away a warning: a future sender may set
one to say "read this differently". So a flag that we do not know is an error.

### What is the magic good for?

The chirp search can be fooled, by a noise or on purpose, and then the receiver reads a "header" from
whatever sound comes next. Is the code not enough to notice that? For random bytes it is. Only about one in
370 billion billion random blocks is close enough to a codeword to be "repaired" into one.

But sound is not always random. In **silence** no tone is louder than the others, and the demodulator answers
with 0 for every half byte. That gives 32 zero bytes. Reed-Solomon has no objection: all zeros *is* a valid
codeword, the one for 8 zero bytes. A chirp followed by silence passes the first check without a single
repair. The magic stops it, and there is a test for exactly that.

The magic is not a password. It is public, and keeps out accidents, not attackers.

## All or nothing

The body can fail in three ways: the sound ends too early, there is too much damage, or the zeros that fill the
last block are not zeros. In each case the caller gets the error `BodyUncorrectable` and nothing else: no "first
half", and no bytes in the error. Such bytes would be tempting to print or log, and nobody has checked them.

Before it gives up, `decode_body` tries again with the least certain bytes marked as erasures
([chapter 12](12-erasures-and-interleaving.md#erasures-in-practice)). The header does not need that: in the
tests with more and more noise, bodies were lost long before headers.

And if everything passes? Then the message arrived as *somebody* sent it. Reed-Solomon repairs damage; it does
not know who is speaking. That is the job of the encryption, in chapters 41 and 42.

## Listening to a stream

So far we had a whole recording. A sound card delivers pieces instead, 480 samples now and 1,024 the next
time, and a chirp may be cut in two. The `Receiver` in
[`receiver.rs`](../../crates/nerd-modem/src/receiver.rs) collects the pieces. It is always in one of three
**states**, and each waits for a certain amount of sound:

| State | Waits for | Then |
|---|---|---|
| searching | a full block for the chirp search | chirp found: header |
| header | the next symbol, 16 times | all checks passed: body. If not: searching |
| body | the next symbol, as often as the header says | searching |

**The pieces must not matter.** If the receiver looked at the sound whenever a piece arrives, the same message
could be found on one computer and missed on another. So it ignores where pieces end, and acts only when the
amount it waits for is there. A test cuts the same sound in many random ways and compares everything that
the receiver reports.

**It can go back.** Somebody plays a chirp and a header that promises 560 bytes, and then nothing. Your
friend's real message starts one second later. A receiver that forgets what it heard would listen to the
false message for 19 seconds and miss the real one. So it keeps the sound since the chirp, and after a
failure it searches that sound again, from just after the false chirp.

**It never needs more memory.** The longest message has a fixed length, so what must be kept has one too:
20 seconds, or 3.9 MB. All of it is set aside at the start. After ten minutes of noise it is still the same.

## In the code

```rust
let symbols = encode_frame(Kind::M1, &Profile::AUDIBLE, b"hello nerd")?;
let samples = sound(&symbols, &Profile::AUDIBLE);        // with both chirps: 1.95 seconds

// `heard` holds the demodulated symbols after the chirp.
let header = decode_header(&heard[..HEADER_SYMBOLS], &Profile::AUDIBLE)?;
let area = &heard[HEADER_SYMBOLS..][..header.body_symbols()];
let body = decode_body(&header, area)?;

// Or all of it at once, for a stream:
let mut receiver = Receiver::new(&Profile::AUDIBLE);
for event in receiver.push(&samples) { /* Locked, HeaderDecoded, Progress, Frame, Failed, ... */ }
```

How we know it is right: the tests compare the bytes with the worked example of the
[Air Book](../spec/air-book.md#9-worked-example), send every kind with every length from 0 to 560, and try every
length that the two bytes can claim. A fuzz target feeds arbitrary symbols to both decoders.

## Check yourself

1. Why is the header not simply put in front of the body, with both in the same code?
2. A header claims 561 bytes, one too many. Why not just read the first 560?
3. An attacker plays a perfect header with length 560 and then nothing. What does it cost the receiver?

<details>
<summary>Answers</summary>

1. The receiver needs the length to undo the shuffling of the body. If the length were inside, it would need
   the length to read the length.
2. No honest sender makes such a message, so there is nothing to rescue. Guessing what was meant is how two
   programs come to read the same message differently.
3. Up to 19.2 seconds of listening and a small, fixed amount of memory. Then the body fails, and the receiver
   goes back to searching for a chirp, starting just after the false one. It is a nuisance, but whoever can
   play sounds could simply play noise as well.

</details>
