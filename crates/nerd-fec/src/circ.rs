//! CIRC-lite: the body of a message as two interleaved Reed-Solomon codes, as the Air Book defines it
//! (sections 5.2 and 7.3).
//!
//! The sender applies the outer code C2, the interleaver, the inner code C1 and the transmission
//! order. The receiver goes back the same way. When C1 cannot repair a codeword, all of its bytes
//! become erasures for C2. [`decode`] also uses what the demodulator knows. The ideas are explained in
//! `docs/learn/12-erasures-and-interleaving.md`, part 2.
//!
//! ```
//! use nerd_fec::circ;
//!
//! let body = [7; 48];
//! let mut air = circ::encode(&body)?;
//! assert_eq!(air.len(), circ::program_area_len(body.len())?);
//!
//! // A burst: with two codewords, any 4 bytes in a row can be repaired.
//! air[10..14].fill(0xFF);
//! let decoded = circ::decode(&air, &vec![0; air.len()], body.len())?;
//! assert_eq!(decoded.body, body);
//! assert_eq!(decoded.stats.c1_corrected, 4);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! **A decoded body is still untrusted.** Anyone can send a valid one, and heavy damage can be
//! "repaired" into a body that was never sent; see [`rs`](crate::rs).

use alloc::vec::Vec;
use core::cmp::Reverse;
use core::error::Error;
use core::fmt;
use core::iter::repeat_n;

use crate::interleave::{deinterleave, from_air_order, interleave, to_air_order};
use crate::rs::ReedSolomon;

/// The longest body of the `audible` profile, in bytes (Air Book, section 4).
pub const MAX_BODY_LEN: usize = 560;

/// C2, the outer code, is RS(28,24).
const C2_LEN: usize = 28;
const C2_DATA_LEN: usize = 24;
const C2_PARITY_LEN: usize = C2_LEN - C2_DATA_LEN;

/// C1, the inner code, is RS(32,28).
const C1_LEN: usize = 32;
const C1_DATA_LEN: usize = 28;
const C1_PARITY_LEN: usize = C1_LEN - C1_DATA_LEN;

/// How many doubtful bytes of a C1 codeword become erasures, in one try to decode the body.
#[derive(Clone, Copy)]
struct Marks {
    /// The limit if C1 has enough parity to erase all doubtful bytes of the codeword.
    few_doubts: usize,
    /// The limit if there are more doubtful bytes than that.
    many_doubts: usize,
}

/// The tries that use the doubts, the most trustworthy first.
///
/// Half of the parity for marks leaves the other half to find one more error, and C1 still notices
/// most of its failures. With marks for all of the parity C1 accepts every word, so C2 is not told
/// about a wrong guess. The second try therefore leaves codewords with many doubtful bytes to C2, and
/// only the last one guesses there, too.
const TRIES_WITH_DOUBTS: [Marks; 3] = [
    Marks {
        few_doubts: C1_PARITY_LEN / 2,
        many_doubts: C1_PARITY_LEN / 2,
    },
    Marks {
        few_doubts: C1_PARITY_LEN,
        many_doubts: 0,
    },
    Marks {
        few_doubts: C1_PARITY_LEN,
        many_doubts: C1_PARITY_LEN,
    },
];

/// The number of bytes on the air for a body of `body_len` bytes: 32 for every 24 bytes begun.
///
/// # Errors
///
/// [`BodyTooLong`] if `body_len` is more than [`MAX_BODY_LEN`].
pub fn program_area_len(body_len: usize) -> Result<usize, BodyTooLong> {
    if body_len > MAX_BODY_LEN {
        return Err(BodyTooLong { len: body_len });
    }
    Ok(body_len.div_ceil(C2_DATA_LEN) * C1_LEN)
}

/// The program area for `body`: [`program_area_len`] bytes, in the order in which they are sent.
///
/// # Errors
///
/// [`BodyTooLong`] if `body` has more than [`MAX_BODY_LEN`] bytes.
pub fn encode(body: &[u8]) -> Result<Vec<u8>, BodyTooLong> {
    let codewords = program_area_len(body.len())? / C1_LEN;
    let mut padded = body.to_vec();
    padded.resize(codewords * C2_DATA_LEN, 0);

    let outer = encode_words(&c2(), C2_DATA_LEN, &padded);
    let inner = encode_words(&c1(), C1_DATA_LEN, &interleave(&outer, C2_LEN));
    Ok(to_air_order(&inner, C1_LEN))
}

/// Recovers a body of `body_len` bytes from the bytes that arrived.
///
/// `doubt` says for each byte of `air` how unsure the demodulator was: 0 for a byte that it trusts,
/// and a higher number for a byte that is more likely to be wrong. The steps of the Air Book come
/// first and do not look at it. If they fail, a few tries follow that erase the most doubtful bytes in
/// codewords that C1 cannot repair by itself, with more and more erasures, until one of them gives a
/// valid body.
///
/// A body can be valid and wrong, above all if C2 had to ignore the marks of C1, which happens in
/// short bodies. If that was so for the first valid body, from the steps or from a try, the tries go
/// on, and of all the bodies the one that was sent with the fewest bytes different from `air` counts.
/// On a tie, that is the one found first.
///
/// The work and the memory are bounded by [`MAX_BODY_LEN`], whatever the arguments are.
///
/// # Errors
///
/// - [`DecodeError::BodyTooLong`] if `body_len` is more than [`MAX_BODY_LEN`].
/// - [`DecodeError::WrongLength`] unless `air` and `doubt` have [`program_area_len`] entries each.
/// - [`DecodeError::Uncorrectable`] if there is too much damage. No part of the body is returned then.
pub fn decode(air: &[u8], doubt: &[u8], body_len: usize) -> Result<Decoded, DecodeError> {
    let expected = program_area_len(body_len).map_err(DecodeError::BodyTooLong)?;
    for actual in [air.len(), doubt.len()] {
        if actual != expected {
            return Err(DecodeError::WrongLength { expected, actual });
        }
    }
    let words = from_air_order(air, C1_LEN);
    let doubt = from_air_order(doubt, C1_LEN);
    let no_marks = Marks {
        few_doubts: 0,
        many_doubts: 0,
    };
    // These are exactly the steps of the Air Book.
    // `compare` says whether C2 had to ignore marks on the way to the first body.
    let (mut best, mut compare) = decode_words(words.clone(), &doubt, no_marks, body_len);
    if doubt.iter().all(|&d| d == 0) {
        return best;
    }
    // C2 did not hear from C1 that a codeword was lost, so it may have "repaired" the body into
    // another one. Such a body is further from what arrived than the one that was sent.
    for marks in TRIES_WITH_DOUBTS {
        if best.is_ok() && !compare {
            break;
        }
        let (next, marks_ignored) = decode_words(words.clone(), &doubt, marks, body_len);
        if best.is_err() {
            compare = marks_ignored;
        }
        best = match (best, next) {
            (Ok(best), Ok(next)) if distance(&next, air) < distance(&best, air) => Ok(next),
            (Ok(best), _) => Ok(best),
            (Err(_), next) => next,
        };
    }
    best
}

/// The number of bytes in which `air` differs from the program area that sends this body.
fn distance(decoded: &Decoded, air: &[u8]) -> usize {
    encode(&decoded.body).map_or(usize::MAX, |sent| {
        sent.iter()
            .zip(air)
            .filter(|(sent, got)| sent != got)
            .count()
    })
}

/// Steps 2 to 6 of the Air Book, section 7.3. `words` holds the C1 codewords one after the other, and
/// `doubt` belongs to them byte by byte. The second value says whether C2 had to ignore marks.
fn decode_words(
    mut words: Vec<u8>,
    doubt: &[u8],
    marks: Marks,
    body_len: usize,
) -> (Result<Decoded, DecodeError>, bool) {
    let mut stats = Stats::default();
    let mut marks_ignored = false;

    let inner_code = c1();
    let mut interleaved = Vec::with_capacity(words.len());
    let mut erased = Vec::with_capacity(words.len());
    for (word, doubt) in words
        .chunks_exact_mut(C1_LEN)
        .zip(doubt.chunks_exact(C1_LEN))
    {
        let result = inner_code
            .decode(word)
            .or_else(|_| inner_code.decode_with_erasures(word, &most_doubtful(doubt, marks)));
        match result {
            Ok(corrected) => stats.c1_corrected += corrected.errors + corrected.erasures,
            Err(_) => stats.c1_failed += 1,
        }
        // After a failure the word is as it was received.
        interleaved.extend(word.iter().take(C1_DATA_LEN));
        erased.extend(repeat_n(result.is_err(), C1_DATA_LEN));
    }

    let outer_code = c2();
    let mut outer = deinterleave(&interleaved, C2_LEN);
    let erased = deinterleave(&erased, C2_LEN);
    let mut body = Vec::with_capacity(outer.len());
    let mut all_decoded = true;
    for (word, erased) in outer
        .chunks_exact_mut(C2_LEN)
        .zip(erased.chunks_exact(C2_LEN))
    {
        let mut erasures: Vec<usize> = (0..).zip(erased).filter(|e| *e.1).map(|e| e.0).collect();
        // More marks than C2 can use. Perhaps only a few of the marked bytes are really wrong.
        if erasures.len() > C2_PARITY_LEN {
            erasures.clear();
            marks_ignored = true;
        }
        match outer_code.decode_with_erasures(word, &erasures) {
            Ok(corrected) => stats.c2_corrected += corrected.errors + corrected.erasures,
            Err(_) => all_decoded = false,
        }
        body.extend(word.iter().take(C2_DATA_LEN));
    }

    let padding_is_zero = body.iter().skip(body_len).all(|&byte| byte == 0);
    if !all_decoded || !padding_is_zero {
        return (Err(DecodeError::Uncorrectable(stats)), marks_ignored);
    }
    body.truncate(body_len);
    (Ok(Decoded { body, stats }), marks_ignored)
}

/// The indices of the bytes with the highest doubt: as many as `marks` allows, and none with doubt 0.
fn most_doubtful(doubt: &[u8], marks: Marks) -> Vec<usize> {
    let mut indices: Vec<(usize, u8)> = (0..)
        .zip(doubt.iter().copied())
        .filter(|&(_, d)| d > 0)
        .collect();
    indices.sort_by_key(|&(_, d)| Reverse(d));
    indices.truncate(if indices.len() > C1_PARITY_LEN {
        marks.many_doubts
    } else {
        marks.few_doubts
    });
    indices.into_iter().map(|(index, _)| index).collect()
}

fn c1() -> ReedSolomon {
    ReedSolomon::with_valid_parameters(C1_LEN, C1_DATA_LEN)
}

fn c2() -> ReedSolomon {
    ReedSolomon::with_valid_parameters(C2_LEN, C2_DATA_LEN)
}

/// Cuts `data` into pieces of `data_len` bytes and returns their codewords one after the other.
fn encode_words(code: &ReedSolomon, data_len: usize, data: &[u8]) -> Vec<u8> {
    data.chunks_exact(data_len)
        .flat_map(|piece| code.encode_valid_length(piece))
        .collect()
}

/// A body that was recovered, and how much repair it took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// The body. It is untrusted; see the [module](self) text.
    pub body: Vec<u8>,
    /// What the two codes did.
    pub stats: Stats,
}

/// How much the two codes had to repair. If the doubts were used, these are the numbers of the try that
/// gave the body, or of the last try if none did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// The number of bytes that C1 changed.
    pub c1_corrected: usize,
    /// The number of C1 codewords that C1 could not repair and left to C2.
    pub c1_failed: usize,
    /// The number of bytes that C2 changed.
    pub c2_corrected: usize,
}

/// [`encode`] or [`program_area_len`] was called for a body of more than [`MAX_BODY_LEN`] bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyTooLong {
    /// The length that was given.
    pub len: usize,
}

impl fmt::Display for BodyTooLong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a body has at most {MAX_BODY_LEN} bytes, got {}",
            self.len
        )
    }
}

impl Error for BodyTooLong {}

/// [`decode`] could not give a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The body length is over the limit.
    BodyTooLong(BodyTooLong),
    /// The number of received bytes, or of doubts, does not belong to this body length.
    WrongLength {
        /// The number of bytes on the air for this body length.
        expected: usize,
        /// The number that was given.
        actual: usize,
    },
    /// A C2 codeword has too much damage, or the padding after the body is not zero.
    Uncorrectable(Stats),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BodyTooLong(error) => error.fmt(f),
            Self::WrongLength { expected, actual } => write!(
                f,
                "a body of this length needs {expected} received bytes and as many doubts, got {actual}"
            ),
            Self::Uncorrectable(_) => f.write_str("too much damage to recover the body"),
        }
    }
}

impl Error for DecodeError {}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;
    use core::ops::Range;

    use proptest::collection::vec as vec_of;
    use proptest::prelude::*;
    use proptest::test_runner::RngSeed;

    use super::*;

    const PROPTEST_SEED: u64 = 0x4349_5243;

    /// The most codewords that a program area can have.
    const MAX_CODEWORDS: usize = MAX_BODY_LEN.div_ceil(C2_DATA_LEN);

    /// Bytes without a pattern that could hide a mistake in the order.
    fn body(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * i / 7 + 31 * i) as u8).collect()
    }

    fn trusted(air: &[u8]) -> Vec<u8> {
        vec![0; air.len()]
    }

    /// A burst that is repaired wherever it is, for a body with `codewords` codewords. Neighbouring
    /// columns give one byte to each C1 codeword, and C1 can repair (n − k) / 2 of them.
    fn burst_capacity(codewords: usize) -> usize {
        C1_PARITY_LEN / 2 * codewords
    }

    /// Changes every byte in `range`, by different values.
    fn add_burst(air: &mut [u8], range: Range<usize>) {
        for (byte, error) in air[range].iter_mut().zip((1..=255_u8).cycle()) {
            *byte ^= error;
        }
    }

    /// The place on the air of byte `index` in C1 codeword `word`.
    fn on_air(codewords: usize, word: usize, index: usize) -> usize {
        let row = if index % 2 == 0 {
            word
        } else {
            codewords - 1 - word
        };
        index * codewords + row
    }

    /// Decodes without doubts and compares the result with `expected`.
    #[track_caller]
    fn assert_repaired(air: &[u8], expected: &[u8]) -> Stats {
        let decoded = decode(air, &trusted(air), expected.len()).unwrap();
        assert_eq!(decoded.body, expected);
        decoded.stats
    }

    #[test]
    fn air_book_examples() {
        let mut hello = b"hello nerd".to_vec();
        hello.resize(24, 0);
        hello.extend([0x4D, 0x19, 0xBA, 0xB1, 0, 0, 0, 0]);
        assert_eq!(encode(b"hello nerd").unwrap(), hello);

        let body: Vec<u8> = (0x00..0x30).collect();
        #[rustfmt::skip]
        let air = [
            0x00, 0x0E, 0x26, 0x18, 0x01, 0x0F, 0x27, 0x19, 0x02, 0x10, 0x28, 0x1A, 0x03, 0x11, 0x29, 0x1B,
            0x04, 0x12, 0x2A, 0x1C, 0x05, 0x13, 0x2B, 0x1D, 0x06, 0x14, 0x2C, 0x1E, 0x07, 0x15, 0x2D, 0x1F,
            0x08, 0x16, 0x2E, 0x20, 0x09, 0x17, 0x2F, 0x21, 0x0A, 0x69, 0x1D, 0x22, 0x0B, 0x05, 0x6A, 0x23,
            0x0C, 0xFB, 0xE2, 0x24, 0x0D, 0x97, 0x95, 0x25, 0xBA, 0x27, 0x6A, 0xE4, 0xC9, 0xFB, 0xB6, 0x97,
        ];
        assert_eq!(encode(&body).unwrap(), air);
        assert_eq!(assert_repaired(&air, &body), Stats::default());
    }

    #[test]
    fn every_length_makes_the_round_trip() {
        for len in 0..=MAX_BODY_LEN {
            let body = body(len);
            let air = encode(&body).unwrap();
            assert_eq!(air.len(), len.div_ceil(24) * 32);
            assert_eq!(assert_repaired(&air, &body), Stats::default());
        }
        assert_eq!(program_area_len(MAX_BODY_LEN), Ok(768));
    }

    #[test]
    fn wrong_lengths_are_rejected() {
        for len in [MAX_BODY_LEN + 1, usize::MAX] {
            assert_eq!(program_area_len(len), Err(BodyTooLong { len }));
            let error = DecodeError::BodyTooLong(BodyTooLong { len });
            assert_eq!(decode(&[], &[], len), Err(error));
        }
        let len = MAX_BODY_LEN + 1;
        assert_eq!(encode(&body(len)), Err(BodyTooLong { len }));

        for (air_len, doubt_len, actual) in [
            (63, 64, 63),
            (65, 64, 65),
            (32, 32, 32),
            (0, 0, 0),
            (64, 63, 63),
            (64, 0, 0),
        ] {
            assert_eq!(
                decode(&vec![0; air_len], &vec![0; doubt_len], 48),
                Err(DecodeError::WrongLength {
                    expected: 64,
                    actual
                })
            );
        }
        assert!(decode(&[0; 32], &[0; 32], 0).is_err());
    }

    #[test]
    fn errors_say_what_is_wrong() {
        let too_long = BodyTooLong { len: 561 };
        assert_eq!(
            too_long.to_string(),
            "a body has at most 560 bytes, got 561"
        );
        assert_eq!(
            DecodeError::BodyTooLong(too_long).to_string(),
            too_long.to_string()
        );
        let wrong_length = DecodeError::WrongLength {
            expected: 64,
            actual: 63,
        };
        assert_eq!(
            wrong_length.to_string(),
            "a body of this length needs 64 received bytes and as many doubts, got 63"
        );
        assert_eq!(
            DecodeError::Uncorrectable(Stats::default()).to_string(),
            "too much damage to recover the body"
        );
    }

    #[test]
    fn padding_that_is_not_zero_is_rejected() {
        let air = encode(&[1; 24]).unwrap();
        for len in 1..24 {
            assert_eq!(
                decode(&air, &trusted(&air), len),
                Err(DecodeError::Uncorrectable(Stats::default()))
            );
        }
    }

    #[test]
    fn every_burst_up_to_the_capacity_is_repaired() {
        for codewords in 1..=MAX_CODEWORDS {
            let body = body((codewords * C2_DATA_LEN).min(MAX_BODY_LEN));
            let sent = encode(&body).unwrap();
            for burst in 1..=burst_capacity(codewords) {
                let last_start = sent.len() - burst;
                // A shorter burst is part of a longer one, so only the longest has to start at every
                // byte. The others start at 9 places from the first to the last.
                let step = if burst == burst_capacity(codewords) {
                    1
                } else {
                    (last_start / 8).max(1)
                };
                for start in (0..last_start).step_by(step).chain([last_start]) {
                    let mut air = sent.clone();
                    add_burst(&mut air, start..start + burst);
                    let stats = assert_repaired(&air, &body);
                    // C1 does it alone.
                    let expected = Stats {
                        c1_corrected: burst,
                        ..Stats::default()
                    };
                    assert_eq!(stats, expected, "{burst} bytes from {start}");
                }
            }
        }
    }

    #[test]
    fn one_byte_more_than_the_capacity_can_be_too_much() {
        let mut air = encode(&body(24)).unwrap();
        add_burst(&mut air, 0..burst_capacity(1) + 1);
        assert_ne!(
            decode(&air, &trusted(&air), 24).map(|d| d.body),
            Ok(body(24))
        );
    }

    /// From 7 codewords on, the erasures of one failed C1 codeword always fit into C2.
    #[test]
    fn c2_restores_a_failed_c1_codeword() {
        for codewords in C2_LEN.div_ceil(C2_PARITY_LEN)..=MAX_CODEWORDS {
            let body = body((codewords * C2_DATA_LEN).min(MAX_BODY_LEN));
            let sent = encode(&body).unwrap();
            for word in 0..codewords {
                let mut air = sent.clone();
                for index in 0..C1_LEN {
                    air[on_air(codewords, word, index)] ^= 0x55 + index as u8;
                }
                let stats = assert_repaired(&air, &body);
                let expected = Stats {
                    c1_corrected: 0,
                    c1_failed: 1,
                    c2_corrected: C1_DATA_LEN,
                };
                assert_eq!(stats, expected, "codeword {word} of {codewords}");
            }
        }
    }

    /// In a short body a failed C1 codeword erases more bytes than C2 can fill in. C2 then has to
    /// look at the bytes as they were received.
    #[test]
    fn too_many_erasures_are_ignored() {
        let body = body(48);
        let mut air = encode(&body).unwrap();
        for index in 0..4 {
            air[on_air(2, 0, index)] ^= 0x10 + index as u8;
        }
        let expected = Stats {
            c1_corrected: 0,
            c1_failed: 1,
            c2_corrected: 4,
        };
        assert_eq!(assert_repaired(&air, &body), expected);
    }

    #[test]
    fn doubts_repair_what_the_codes_cannot() {
        let body = body(24);
        let mut air = encode(&body).unwrap();
        let mut doubt = trusted(&air);
        for index in [3, 8, 15, 22] {
            air[index] ^= 0x31;
            doubt[index] = 200;
        }
        // Less doubtful bytes that are right must not take the place of the wrong ones.
        for index in [0, 1, 9, 31] {
            doubt[index] = 199;
        }
        let without = decode(&air, &trusted(&air), 24);
        let failed = Stats {
            c1_failed: 1,
            ..Stats::default()
        };
        assert_eq!(without, Err(DecodeError::Uncorrectable(failed)));

        let decoded = decode(&air, &doubt, 24).unwrap();
        assert_eq!(decoded.body, body);
        assert_eq!(
            decoded.stats,
            Stats {
                c1_corrected: 4,
                ..Stats::default()
            }
        );
    }

    /// A doubt about a byte that is right must not use up the parity for an error without a doubt.
    #[test]
    fn a_needless_doubt_does_not_lose_the_body() {
        let body = body(48);
        let mut air = encode(&body).unwrap();
        let mut doubt = trusted(&air);
        for (index, d) in [(2, 200), (4, 200), (6, 0)] {
            air[on_air(2, 0, index)] ^= 0x31;
            doubt[on_air(2, 0, index)] = d;
        }
        for index in [11, 13] {
            doubt[on_air(2, 0, index)] = 1;
        }
        // Without doubts, C2 finds the three errors if they are spread over both of its codewords.
        // These three are all in the same one.
        assert!(decode(&air, &trusted(&air), 48).is_err());
        assert_eq!(decode(&air, &doubt, 48).unwrap().body, body);
    }

    /// C1 must not hide from C2 that a codeword with too many doubtful bytes is lost.
    #[test]
    fn doubts_about_destroyed_codewords_do_not_lose_the_body() {
        let body = body(336);
        let mut air = encode(&body).unwrap();
        let mut doubt = trusted(&air);
        for (word, wrong, d) in [(0, 4, 200), (1, C1_DATA_LEN, 150), (2, C1_DATA_LEN, 150)] {
            for index in 0..wrong {
                air[on_air(14, word, index)] ^= 0x55 + index as u8;
                doubt[on_air(14, word, index)] = d;
            }
        }
        assert!(decode(&air, &trusted(&air), 336).is_err());
        let decoded = decode(&air, &doubt, 336).unwrap();
        assert_eq!(decoded.body, body);
        assert_eq!(decoded.stats.c1_failed, 2);
    }

    /// The damage of a trial of the loopback suite between two laptops. Without the doubts, C1 gives
    /// up on one codeword, C2 has to ignore its marks and "repairs" the body into another one.
    #[test]
    fn doubts_replace_a_wrong_body_of_the_air_book_steps() {
        let body = body(84);
        let mut air = encode(&body).unwrap();
        let mut doubt = trusted(&air);
        for (index, error, d) in [
            (8, 0x0F, 252),
            (40, 0x0A, 237),
            (72, 0x02, 187),
            (60, 0x08, 206),
            (84, 0x0C, 217),
            // Doubted although they are right.
            (12, 0, 8),
            (124, 0, 3),
            (127, 0, 60),
        ] {
            air[index] ^= error;
            doubt[index] = d;
        }
        let without = decode(&air, &trusted(&air), 84).unwrap();
        assert_ne!(without.body, body);

        let with = decode(&air, &doubt, 84).unwrap();
        assert_eq!(with.body, body);
        assert_eq!(
            with.stats,
            Stats {
                c1_corrected: 5,
                ..Stats::default()
            }
        );
        assert!(distance(&with, &air) < distance(&without, &air));
    }

    /// Here the steps of the Air Book give no body. The first try that gives one ignored marks and
    /// gives a wrong one, so the later tries have to be compared with it.
    #[test]
    fn doubts_replace_a_wrong_body_of_an_earlier_try() {
        let body = body(84);
        let mut air = encode(&body).unwrap();
        let mut doubt = trusted(&air);
        for (index, error, d) in [
            (40, 0xF7, 79),
            (57, 0xE6, 143),
            (73, 0x2B, 161),
            (105, 0x50, 250),
            (107, 0x11, 5),
            (111, 0x0F, 174),
            (113, 0x8A, 122),
            (119, 0xAD, 200),
            // Doubted although it is right.
            (84, 0, 191),
        ] {
            air[index] ^= error;
            doubt[index] = d;
        }
        assert!(decode(&air, &trusted(&air), 84).is_err());
        let (first, marks_ignored) = decode_words(
            from_air_order(&air, C1_LEN),
            &from_air_order(&doubt, C1_LEN),
            TRIES_WITH_DOUBTS[0],
            84,
        );
        assert!(marks_ignored);
        let first = first.unwrap();
        assert_ne!(first.body, body);

        let with = decode(&air, &doubt, 84).unwrap();
        assert_eq!(with.body, body);
        assert!(distance(&with, &air) < distance(&first, &air));
    }

    /// Bytes from the air that are close to a codeword or far from all of them, with any doubts.
    fn received() -> impl Strategy<Value = (usize, Vec<u8>, Vec<u8>)> {
        (0..=MAX_BODY_LEN).prop_flat_map(|len| {
            let air = encode(&body(len)).unwrap();
            let n = air.len();
            let error = prop_oneof![9 => Just(0_u8), 1 => any::<u8>()];
            let damaged = vec_of(error, n)
                .prop_map(move |errors| air.iter().zip(errors).map(|(byte, e)| byte ^ e).collect());
            let received = prop_oneof![3 => damaged, 1 => vec_of(any::<u8>(), n)];
            let doubt = vec_of(prop_oneof![3 => Just(0), 1 => any::<u8>()], n);
            (Just(len), received, doubt)
        })
    }

    /// One byte in 100 is wrong. The learn chapter has the measured share of bodies that survive it.
    const BYTE_ERROR_PERCENT: u32 = 1;

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: RngSeed::Fixed(PROPTEST_SEED),
            ..ProptestConfig::default()
        })]

        #[test]
        fn any_body_makes_the_round_trip(body in vec_of(any::<u8>(), 0..=MAX_BODY_LEN)) {
            let air = encode(&body).unwrap();
            prop_assert_eq!(decode(&air, &trusted(&air), body.len()).unwrap().body, body);
        }

        #[test]
        fn random_errors_at_the_documented_rate_are_repaired(
            body in vec_of(any::<u8>(), 145..=MAX_BODY_LEN),
            errors in vec_of((0_u32..100, 1..=255_u8), MAX_CODEWORDS * C1_LEN),
        ) {
            let mut air = encode(&body).unwrap();
            for (byte, (percent, error)) in air.iter_mut().zip(errors) {
                if percent < BYTE_ERROR_PERCENT {
                    *byte ^= error;
                }
            }
            prop_assert_eq!(decode(&air, &trusted(&air), body.len()).unwrap().body, body);
        }

        #[test]
        fn any_input_is_handled_and_doubts_only_bring_a_nearer_body(
            (len, air, doubt) in received(),
        ) {
            let without = decode(&air, &trusted(&air), len);
            let with = decode(&air, &doubt, len);
            if let Ok(decoded) = &with {
                prop_assert_eq!(decoded.body.len(), len);
            }
            if let Ok(without) = without {
                prop_assert!(with.is_ok());
                if let Ok(with) = with {
                    prop_assert!(
                        with == without || distance(&with, &air) < distance(&without, &air)
                    );
                }
            }
        }
    }
}
