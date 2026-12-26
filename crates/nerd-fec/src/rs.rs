//! Reed-Solomon codes, as the Air Book (section 5.1) defines them.
//!
//! RS(n,k) turns k data bytes into a codeword of n bytes: the data unchanged, then n − k parity
//! bytes. The first byte is the coefficient of the highest power, xⁿ⁻¹. Parity is the remainder of
//! data(x) · xⁿ⁻ᵏ divided by the generator polynomial g(x) = (x − α⁰)(x − α¹) … (x − αⁿ⁻ᵏ⁻¹). The
//! ideas are explained in `docs/learn/11-reed-solomon.md`.
//!
//! ```
//! use nerd_fec::rs::ReedSolomon;
//!
//! let rs = ReedSolomon::new(5, 3)?;
//! let mut word = rs.encode(&[1, 2, 3])?;
//! assert_eq!(word, [1, 2, 3, 4, 4]);
//!
//! word[1] = 7;
//! assert_eq!(rs.decode(&mut word)?.errors, 1);
//! assert_eq!(word, [1, 2, 3, 4, 4]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Parity protects against accidents, not against people: anyone can compute it.
//!
//! **A decoded word is not proven right.** A word with more than (n − k) / 2 wrong bytes can lie
//! close to a codeword that was never sent. [`ReedSolomon::decode`] then "repairs" it into that one
//! and reports success, and no Reed-Solomon decoder can tell the difference. The authenticated
//! encryption of the layers above (`docs/spec/protocol.md`) rejects such a message, so treat the
//! output of this module as untrusted.

use alloc::vec;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;
use core::iter::repeat_n;

use crate::gf::Gf256;
use crate::poly;

/// The longest codeword. Each position needs its own power of α, and there are 255 of them.
const MAX_CODEWORD_LEN: usize = 255;

/// One Reed-Solomon code, RS(n,k), with its generator polynomial computed in advance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReedSolomon {
    /// k, the number of data bytes.
    data_len: usize,
    /// g(x) without its first coefficient, which is always 1. Its length is n − k.
    generator_tail: Vec<Gf256>,
}

impl ReedSolomon {
    /// The code with `n` bytes per codeword, `k` of which are data.
    ///
    /// # Errors
    ///
    /// [`InvalidParameters`] unless 0 < `k` < `n` ≤ 255.
    pub fn new(n: usize, k: usize) -> Result<Self, InvalidParameters> {
        if k == 0 || k >= n || n > MAX_CODEWORD_LEN {
            return Err(InvalidParameters { n, k });
        }
        let mut generator = vec![Gf256::ONE];
        let mut root = Gf256::ONE; // α⁰
        for _ in k..n {
            // x − root is x + root in this field.
            generator = poly::mul(&generator, &[Gf256::ONE, root]);
            root *= Gf256::ALPHA;
        }
        Ok(Self {
            data_len: k,
            generator_tail: generator.split_off(1),
        })
    }

    /// The codeword for `data`: `data` itself, followed by the n − k parity bytes.
    ///
    /// # Errors
    ///
    /// [`WrongDataLength`] unless `data` is exactly k bytes long. Shorter data is not padded here,
    /// because the receiver must know what was added: the caller pads.
    pub fn encode(&self, data: &[u8]) -> Result<Vec<u8>, WrongDataLength> {
        if data.len() != self.data_len {
            return Err(WrongDataLength {
                expected: self.data_len,
                actual: data.len(),
            });
        }
        // data(x) · xⁿ⁻ᵏ: the data, then a zero in place of each parity byte.
        let mut work: Vec<Gf256> = data
            .iter()
            .map(|&byte| Gf256::new(byte))
            .chain(repeat_n(Gf256::ZERO, self.generator_tail.len()))
            .collect();
        poly::divide_in_place(&mut work, &self.generator_tail);
        // The division left the quotient where the data was; only the remainder is needed.
        let parity = work.iter().skip(self.data_len).map(|c| c.value());
        Ok(data.iter().copied().chain(parity).collect())
    }

    /// Repairs `received` in place if at most (n − k) / 2 of its bytes are wrong, wherever they are.
    ///
    /// After `Ok`, `received` is a codeword: its first k bytes are the data. If more bytes were
    /// wrong it can be a different codeword than the one sent; see the [module](self) text. After an
    /// error, `received` is unchanged.
    ///
    /// The work is bounded by n and k, whatever the bytes are: at most a small multiple of n · (n − k)
    /// multiplications.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::WrongLength`] unless `received` is exactly n bytes long.
    /// - [`DecodeError::Uncorrectable`] if no codeword is within (n − k) / 2 bytes of `received`.
    pub fn decode(&self, received: &mut [u8]) -> Result<Corrected, DecodeError> {
        let expected = self.data_len + self.generator_tail.len();
        if received.len() != expected {
            return Err(DecodeError::WrongLength {
                expected,
                actual: received.len(),
            });
        }
        let syndromes = self.syndromes(received);
        if syndromes.iter().all(|&s| s == Gf256::ZERO) {
            return Ok(Corrected { errors: 0 });
        }
        let locator = error_locator(&syndromes).ok_or(DecodeError::Uncorrectable)?;
        let errors = locate_errors(&locator, received.len());
        // With fewer roots than its degree, the locator does not describe a set of positions in this
        // word. With all of them, the repair below gives a codeword: Λ then reproduces every
        // syndrome, so the errors that Forney's formula computes from it have exactly these
        // syndromes, and taking them out leaves only zeros.
        if errors.len() != locator.len() - 1 {
            return Err(DecodeError::Uncorrectable);
        }
        let sizes = error_sizes(&syndromes, &locator, &errors).ok_or(DecodeError::Uncorrectable)?;
        // Nothing can fail from here on, so an error never leaves a half-repaired word.
        for (error, size) in errors.iter().zip(sizes) {
            if let Some(byte) = received.get_mut(error.index) {
                *byte ^= size.value();
            }
        }
        Ok(Corrected {
            errors: errors.len(),
        })
    }

    /// The received word evaluated at each root of the generator: S₀ at α⁰, S₁ at α¹, and so on.
    ///
    /// A codeword gives only zeros, so the values depend on the errors alone.
    fn syndromes(&self, received: &[u8]) -> Vec<Gf256> {
        let word: Vec<Gf256> = received.iter().map(|&byte| Gf256::new(byte)).collect();
        (0..)
            .take(self.generator_tail.len())
            .map(|i| poly::eval(&word, Gf256::alpha_pow(i)))
            .collect()
    }
}

/// Berlekamp-Massey: the error locator Λ(x), or `None` if it has more roots than can be repaired.
///
/// Λ is the product of (1 − X·x) over all errors, where X is α to the power of the error's position.
/// Its coefficients λ₀ = 1, λ₁, … satisfy Sᵣ + λ₁·Sᵣ₋₁ + λ₂·Sᵣ₋₂ + … = 0 for every syndrome that has
/// enough others before it. The algorithm finds the shortest such rule by going through the
/// syndromes once and adjusting the rule whenever it predicts one wrongly.
///
/// The result starts with a non-zero coefficient, so its degree is its length minus 1.
fn error_locator(syndromes: &[Gf256]) -> Option<Vec<Gf256>> {
    let mut locator = vec![Gf256::ONE];
    // The number of errors that `locator` assumes. Its degree can be lower, never higher.
    let mut errors = 0;
    // The rule from before `errors` last grew, scaled so that adding it changes the prediction by
    // exactly 1. It gains one power of x per step to stay lined up with the current syndrome.
    let mut correction = vec![Gf256::ONE, Gf256::ZERO];
    for r in 0..syndromes.len() {
        // λ₀·Sᵣ + λ₁·Sᵣ₋₁ + …: λ₀ is the last coefficient, and Sᵣ the last of the first r + 1.
        let discrepancy = locator
            .iter()
            .rev()
            .zip(syndromes.iter().take(r + 1).rev())
            .fold(Gf256::ZERO, |sum, (&c, &s)| sum + c * s);
        // `None` means that the discrepancy is zero: the rule already predicts this syndrome.
        if let Some(inverse) = discrepancy.inv() {
            let adjusted = poly::add(&locator, &poly::scale(&correction, discrepancy));
            if 2 * errors <= r {
                errors = r + 1 - errors;
                correction = poly::scale(&locator, inverse);
            }
            locator = adjusted;
        }
        correction.push(Gf256::ZERO);
    }
    let leading_zeros = locator.iter().take_while(|&&c| c == Gf256::ZERO).count();
    let locator = locator.split_off(leading_zeros);
    // A degree below `errors` means a root at infinity, which is no position.
    (2 * errors <= syndromes.len() && locator.len() == errors + 1).then_some(locator)
}

/// One wrong byte.
struct ErrorPosition {
    /// Its index in the received word.
    index: usize,
    /// The root of the error locator that belongs to it: α⁻ᵖ, where p is the power of x that the
    /// byte is the coefficient of.
    root: Gf256,
}

/// Chien search: every position whose α⁻ᵖ is a root of `locator`.
fn locate_errors(locator: &[Gf256], word_len: usize) -> Vec<ErrorPosition> {
    // The last byte belongs to x⁰, so count from there. α⁻¹ = α²⁵⁴.
    let mut root = Gf256::ONE;
    let mut errors = Vec::new();
    for index in (0..word_len).rev() {
        if poly::eval(locator, root) == Gf256::ZERO {
            errors.push(ErrorPosition { index, root });
        }
        root *= Gf256::alpha_pow(254);
    }
    errors
}

/// Forney's formula: what was added to each wrong byte, in the order of `errors`.
///
/// With Ω(x) = S(x)·Λ(x) without the powers from xⁿ⁻ᵏ up, the size of the error whose root is x is
/// Ω(x) / (x·Λ′(x)). `None` would mean a double root, and [`locate_errors`] finds as many different
/// roots as the degree allows.
fn error_sizes(
    syndromes: &[Gf256],
    locator: &[Gf256],
    errors: &[ErrorPosition],
) -> Option<Vec<Gf256>> {
    // S(x) has S₀ as its constant term, so the highest power comes from the last syndrome.
    let syndrome_poly: Vec<Gf256> = syndromes.iter().rev().copied().collect();
    let mut evaluator = poly::mul(&syndrome_poly, locator);
    let evaluator = evaluator.split_off(evaluator.len().saturating_sub(syndromes.len()));
    // The derivative of c·xⁱ is c added to itself i times, times xⁱ⁻¹. Here that is 0 for an even i
    // and c·xⁱ⁻¹ for an odd one. So x·Λ′(x) is Λ(x) without its even powers.
    let mut odd_part = locator.to_vec();
    for c in odd_part.iter_mut().rev().step_by(2) {
        *c = Gf256::ZERO;
    }
    errors
        .iter()
        .map(|e| poly::eval(&evaluator, e.root).checked_div(poly::eval(&odd_part, e.root)))
        .collect()
}

/// What [`ReedSolomon::decode`] did to a word it accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corrected {
    /// The number of bytes that were wrong and have been changed: 0 to (n − k) / 2.
    pub errors: usize,
}

/// [`ReedSolomon::decode`] could not give a codeword.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The received word is not n bytes long.
    WrongLength {
        /// n, the length the code needs.
        expected: usize,
        /// The length that was given.
        actual: usize,
    },
    /// More than (n − k) / 2 bytes are wrong.
    Uncorrectable,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength { expected, actual } => write!(
                f,
                "the code needs exactly {expected} received bytes, got {actual}"
            ),
            Self::Uncorrectable => f.write_str("too many wrong bytes to repair"),
        }
    }
}

impl Error for DecodeError {}

/// [`ReedSolomon::new`] was called with values that do not satisfy 0 < k < n ≤ 255.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidParameters {
    /// The requested codeword length.
    pub n: usize,
    /// The requested number of data bytes.
    pub k: usize,
}

impl fmt::Display for InvalidParameters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { n, k } = self;
        write!(
            f,
            "RS({n},{k}) is not a valid code: 0 < k < n <= {MAX_CODEWORD_LEN} is required"
        )
    }
}

impl Error for InvalidParameters {}

/// The data given to [`ReedSolomon::encode`] is not k bytes long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongDataLength {
    /// k, the length the code needs.
    pub expected: usize,
    /// The length that was given.
    pub actual: usize,
}

impl fmt::Display for WrongDataLength {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { expected, actual } = self;
        write!(
            f,
            "the code needs exactly {expected} data bytes, got {actual}"
        )
    }
}

impl Error for WrongDataLength {}

/// The reference for the cross-checks is the `reed-solomon` crate, a test-only dependency.
///
/// - It uses the same field (`0x11D`, α = 2), the same roots (starting at α⁰) and the same byte
///   order, so parity can be compared directly.
/// - Its code is independent of ours: tables written out as numbers, its own encoding loop.
/// - A crate, rather than committed output of a script, gives new random inputs to compare whenever
///   the seed or the case count changes, and the decoder tests can use it too.
/// - Vetted at 0.2.1: MIT, no dependencies, no known advisory, `unsafe` only behind a feature that
///   is off. It has had no release since 2018, which is acceptable for a fixed algorithm that never
///   reaches the released program.
#[cfg(test)]
mod tests {
    extern crate std;

    use alloc::string::ToString;
    use std::time::{Duration, Instant};

    use proptest::collection::vec as vec_of;
    use proptest::prelude::*;
    use proptest::test_runner::RngSeed;

    use super::*;

    const PROPTEST_SEED: u64 = 0x5253;

    /// The Air Book's codes (C1, C2, header), then the extremes.
    const CODES: [(usize, usize); 8] = [
        (32, 28),
        (28, 24),
        (32, 8),
        (2, 1),
        (255, 1),
        (255, 254),
        (255, 223),
        (7, 3),
    ];

    /// A code from the list, or any other valid one, with data of the right length.
    fn code_and_data() -> impl Strategy<Value = (usize, usize, Vec<u8>)> {
        let any_code = (2_usize..=255).prop_flat_map(|n| (Just(n), 1..n));
        prop_oneof![proptest::sample::select(&CODES[..]), any_code]
            .prop_flat_map(|(n, k)| (Just(n), Just(k), vec_of(any::<u8>(), k)))
    }

    /// A codeword, and what to XOR onto it: one non-zero byte at each of several different indices.
    /// `error_count` turns (n, k) into the range to draw the number of errors from.
    fn damaged_codeword(
        error_count: fn(usize, usize) -> core::ops::RangeInclusive<usize>,
    ) -> impl Strategy<Value = (usize, usize, Vec<u8>, Vec<(usize, u8)>)> {
        code_and_data().prop_flat_map(move |(n, k, data)| {
            let indices: Vec<usize> = (0..n).collect();
            let errors = proptest::sample::subsequence(indices, error_count(n, k))
                .prop_flat_map(|at| {
                    let sizes = vec_of(1..=u8::MAX, at.len());
                    (Just(at), sizes)
                })
                .prop_map(|(at, sizes)| at.into_iter().zip(sizes).collect());
            (Just(n), Just(k), Just(encode(n, k, &data)), errors)
        })
    }

    fn damage(codeword: &[u8], errors: &[(usize, u8)]) -> Vec<u8> {
        let mut word = codeword.to_vec();
        for &(index, size) in errors {
            word[index] ^= size;
        }
        word
    }

    /// Decodes `received` and checks what must hold for any input. Returns the result and the word.
    fn decode(n: usize, k: usize, received: &[u8]) -> (Result<Corrected, DecodeError>, Vec<u8>) {
        let mut word = received.to_vec();
        let result = ReedSolomon::new(n, k).unwrap().decode(&mut word);
        let changed = word.iter().zip(received).filter(|(a, b)| a != b).count();
        match result {
            Ok(Corrected { errors }) => {
                assert_eq!(word, encode(n, k, &word[..k]), "not a codeword");
                assert_eq!(errors, changed);
                assert!(errors <= (n - k) / 2);
            }
            Err(error) => {
                assert_eq!(error, DecodeError::Uncorrectable);
                assert_eq!(changed, 0, "changed in spite of the error");
            }
        }
        (result, word)
    }

    fn encode(n: usize, k: usize, data: &[u8]) -> Vec<u8> {
        ReedSolomon::new(n, k).unwrap().encode(data).unwrap()
    }

    fn reference(n: usize, k: usize, data: &[u8]) -> Vec<u8> {
        reed_solomon::Encoder::new(n - k).encode(data).to_vec()
    }

    #[test]
    fn exactly_the_valid_parameters_are_accepted() {
        for n in 0..=300 {
            for k in 0..=300 {
                let valid = 0 < k && k < n && n <= 255;
                // Building all 32 385 valid codes is slow, so take those near the limits.
                if valid && (3..n - 2).contains(&k) {
                    continue;
                }
                let result = ReedSolomon::new(n, k);
                if valid {
                    assert!(result.is_ok(), "RS({n},{k})");
                } else {
                    assert_eq!(result, Err(InvalidParameters { n, k }));
                }
            }
        }
        for (n, k) in [(usize::MAX, 1), (usize::MAX, usize::MAX), (1, usize::MAX)] {
            assert_eq!(ReedSolomon::new(n, k), Err(InvalidParameters { n, k }));
        }
    }

    #[test]
    fn data_of_any_other_length_is_rejected() {
        let rs = ReedSolomon::new(28, 24).unwrap();
        for actual in (0..=300).filter(|&len| len != 24) {
            let expected = 24;
            assert_eq!(
                rs.encode(&vec![0; actual]),
                Err(WrongDataLength { expected, actual })
            );
        }
    }

    #[test]
    fn errors_say_what_is_wrong() {
        assert_eq!(
            InvalidParameters { n: 256, k: 8 }.to_string(),
            "RS(256,8) is not a valid code: 0 < k < n <= 255 is required"
        );
        let error = WrongDataLength {
            expected: 24,
            actual: 3,
        };
        assert_eq!(
            error.to_string(),
            "the code needs exactly 24 data bytes, got 3"
        );
        let error = DecodeError::WrongLength {
            expected: 28,
            actual: 3,
        };
        assert_eq!(
            error.to_string(),
            "the code needs exactly 28 received bytes, got 3"
        );
        assert_eq!(
            DecodeError::Uncorrectable.to_string(),
            "too many wrong bytes to repair"
        );
    }

    #[test]
    fn a_received_word_of_any_other_length_is_rejected() {
        let rs = ReedSolomon::new(28, 24).unwrap();
        for actual in (0..=300).filter(|&len| len != 28) {
            let mut word = vec![1; actual];
            let expected = 28;
            assert_eq!(
                rs.decode(&mut word),
                Err(DecodeError::WrongLength { expected, actual })
            );
            assert_eq!(word, vec![1; actual]);
        }
    }

    /// The example that `docs/learn/11-reed-solomon.md` computes by hand.
    #[test]
    fn learn_chapter_example() {
        let rs = ReedSolomon::new(7, 3).unwrap();
        let codeword = rs.encode(&[1, 2, 3]).unwrap();
        assert_eq!(codeword, [0x01, 0x02, 0x03, 0x8B, 0xF3, 0x8E, 0xF6]);
        let mut received = vec![0x01, 0x07, 0x03, 0x8B, 0xF3, 0x8F, 0xF6];

        let syndromes = rs.syndromes(&received);
        assert_eq!(syndromes, [0x04, 0xA2, 0xBD, 0xB6].map(Gf256::new));
        let locator = error_locator(&syndromes).unwrap();
        assert_eq!(locator, [0x40, 0x22, 0x01].map(Gf256::new));
        let errors = locate_errors(&locator, 7);
        let found: Vec<_> = errors.iter().map(|e| (e.index, e.root.value())).collect();
        assert_eq!(found, [(5, 0x8E), (1, 0x6C)]);
        let sizes = error_sizes(&syndromes, &locator, &errors).unwrap();
        assert_eq!(sizes, [0x01, 0x05].map(Gf256::new));

        assert_eq!(rs.decode(&mut received), Ok(Corrected { errors: 2 }));
        assert_eq!(received, codeword);
    }

    /// Every error of one byte, for each of the Air Book's codes.
    #[test]
    fn every_single_error_is_repaired() {
        for (n, k) in [(32, 28), (28, 24), (32, 8)] {
            let data: Vec<u8> = (1..).take(k).collect();
            let codeword = encode(n, k, &data);
            for index in 0..n {
                for size in 1..=u8::MAX {
                    let (result, word) = decode(n, k, &damage(&codeword, &[(index, size)]));
                    assert_eq!(result, Ok(Corrected { errors: 1 }));
                    assert_eq!(word, codeword);
                }
            }
        }
    }

    /// Changing the last n − k bytes in every way gives every possible list of syndromes, so with two
    /// parity bytes this covers all behaviour of the decoder. The number of words it accepts is
    /// known: the codeword itself, and each of the 255 error sizes at each of the n positions.
    #[test]
    fn all_syndromes_of_two_parity_bytes() {
        for n in [3, 32] {
            let codeword = encode(n, n - 2, &vec![0x5A; n - 2]);
            let mut accepted = 0;
            for (a, b) in (0..=u8::MAX).flat_map(|a| (0..=u8::MAX).map(move |b| (a, b))) {
                let received = damage(&codeword, &[(n - 2, a), (n - 1, b)]);
                accepted += usize::from(decode(n, n - 2, &received).0.is_ok());
            }
            assert_eq!(accepted, 1 + 255 * n, "RS({n},{})", n - 2);
        }
    }

    /// One parity byte shows an error but cannot locate it.
    #[test]
    fn one_parity_byte_detects_but_never_repairs() {
        for (n, k) in [(2, 1), (255, 254)] {
            let codeword = encode(n, k, &vec![7; k]);
            assert_eq!(decode(n, k, &codeword).0, Ok(Corrected { errors: 0 }));
            for index in 0..n {
                let received = damage(&codeword, &[(index, 0x80)]);
                assert_eq!(decode(n, k, &received).0, Err(DecodeError::Uncorrectable));
            }
        }
    }

    /// Three errors turn one RS(32,28) codeword into a word two bytes away from another. The decoder
    /// must accept that one: this is the miscorrection that the module text warns about.
    #[test]
    fn beyond_capacity_it_can_repair_into_another_codeword() {
        let sent = encode(32, 28, &[0; 28]);
        // g(x) itself is a codeword with 5 bytes that are not zero. Copy 3 of them.
        let mut data = [0; 28];
        data[27] = 1;
        let other = encode(32, 28, &data);
        let mut received = sent.clone();
        received[27..30].copy_from_slice(&other[27..30]);
        let (result, word) = decode(32, 28, &received);
        assert_eq!(result, Ok(Corrected { errors: 2 }));
        assert_eq!(word, other);
        assert_ne!(word, sent);
    }

    /// A symbol lasts 50 ms, and 16 of them pass for each C1 codeword. This asks for one decode in a
    /// tenth of one symbol, even in an unoptimised build. Measured on a desktop PC: about 12 µs
    /// unoptimised and 1 µs in a release build.
    #[test]
    fn decoding_is_much_faster_than_a_symbol() {
        let rs = ReedSolomon::new(32, 28).unwrap();
        let codeword = rs.encode(&[0xA5; 28]).unwrap();
        let received = damage(&codeword, &[(3, 0xFF), (30, 0x01)]);
        // The fastest of many runs, so that a busy machine does not fail the test.
        let fastest = (0..200)
            .map(|_| {
                let mut word = received.clone();
                let start = Instant::now();
                let result = rs.decode(&mut word);
                let elapsed = start.elapsed();
                assert_eq!(result, Ok(Corrected { errors: 2 }));
                elapsed
            })
            .min()
            .unwrap();
        std::println!("fastest RS(32,28) decode with 2 errors: {fastest:?}");
        assert!(fastest < Duration::from_millis(5), "{fastest:?}");
    }

    /// The codewords printed in section 9 of the Air Book.
    #[test]
    fn air_book_worked_examples() {
        let header = [0x6E, 0x64, 0x01, 0x01, 0x01, 0x00, 0x00, 0x0A];
        let header_parity = [
            0x40, 0x87, 0xB3, 0x07, 0xD8, 0x69, 0xA1, 0x5F, 0xEE, 0x88, 0xDB, 0xCE, 0x51, 0x83,
            0x29, 0xFE, 0x05, 0x40, 0x4C, 0x8F, 0x19, 0x2F, 0xF6, 0x0D,
        ];
        assert_eq!(
            encode(32, 8, &header),
            [&header[..], &header_parity].concat()
        );

        let mut body = b"hello nerd".to_vec();
        body.resize(24, 0);
        let c2 = encode(28, 24, &body);
        assert_eq!(c2, [&body[..], &[0x4D, 0x19, 0xBA, 0xB1]].concat());
        // A C2 codeword is already a multiple of C1's generator, which has the same roots.
        assert_eq!(encode(32, 28, &c2), [&c2[..], &[0; 4]].concat());

        // The example with N = 2, where C1 has parity that is not zero.
        let x0: Vec<u8> = (0x00..0x18).collect();
        let x1: Vec<u8> = (0x18..0x30).collect();
        let x0 = encode(28, 24, &x0);
        let x1 = encode(28, 24, &x1);
        assert_eq!(x0[24..], [0x69, 0x05, 0xFB, 0x97]);
        assert_eq!(x1[24..], [0x1D, 0x6A, 0xE2, 0x95]);
        let interleaved: Vec<u8> = x0.iter().zip(&x1).flat_map(|(&a, &b)| [a, b]).collect();
        assert_eq!(
            encode(32, 28, &interleaved[..28])[28..],
            [0xBA, 0xE4, 0xC9, 0x97]
        );
        assert_eq!(
            encode(32, 28, &interleaved[28..])[28..],
            [0x27, 0x6A, 0xFB, 0xB6]
        );
    }

    /// With the single data byte 1, the parity is g(x) without its leading 1. So this compares all
    /// 254 generators.
    #[test]
    fn every_generator_matches_the_reference() {
        for parity_len in 1..=254 {
            let n = parity_len + 1;
            let codeword = encode(n, 1, &[1]);
            assert_eq!(codeword, reference(n, 1, &[1]), "{parity_len} parity bytes");
            let tail = ReedSolomon::new(n, 1).unwrap().generator_tail;
            assert!(
                tail.iter()
                    .map(|c| c.value())
                    .eq(codeword[1..].iter().copied())
            );
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: RngSeed::Fixed(PROPTEST_SEED),
            ..ProptestConfig::default()
        })]

        #[test]
        fn codewords_keep_the_data_and_are_zero_at_every_root((n, k, data) in code_and_data()) {
            let codeword = encode(n, k, &data);
            prop_assert_eq!(codeword.len(), n);
            prop_assert_eq!(&codeword[..k], &data[..]);
            let poly: Vec<Gf256> = codeword.into_iter().map(Gf256::new).collect();
            for i in (0..).take(n - k) {
                prop_assert_eq!(poly::eval(&poly, Gf256::alpha_pow(i)), Gf256::ZERO, "root {}", i);
            }
        }

        #[test]
        fn codewords_match_the_reference((n, k, data) in code_and_data()) {
            prop_assert_eq!(encode(n, k, &data), reference(n, k, &data));
        }

        #[test]
        fn errors_within_capacity_are_repaired(
            (n, k, codeword, errors) in damaged_codeword(|n, k| 0..=(n - k) / 2)
        ) {
            let (result, word) = decode(n, k, &damage(&codeword, &errors));
            prop_assert_eq!(result, Ok(Corrected { errors: errors.len() }));
            prop_assert_eq!(word, codeword);
        }

        /// `decode` checks that the result is a codeword or an error. It is never the codeword that
        /// was sent, because that one is too far away.
        #[test]
        fn errors_beyond_capacity_give_an_error_or_another_codeword(
            (n, k, codeword, errors) in damaged_codeword(|n, k| (n - k) / 2 + 1..=n - k)
        ) {
            let (_, word) = decode(n, k, &damage(&codeword, &errors));
            prop_assert_ne!(word, codeword);
        }

        #[test]
        fn any_word_gives_an_error_or_a_codeword((n, received) in (2_usize..=255)
            .prop_flat_map(|n| (Just(n), vec_of(any::<u8>(), n))), k in 1_usize..255)
        {
            // `decode` contains the checks.
            let _ = decode(n, 1 + k % (n - 1), &received);
        }

        /// Also beyond the capacity: both must reject a word, or repair it into the same codeword.
        ///
        /// The reference panics when a product of its polynomials has more than 256 coefficients,
        /// which can happen from 171 parity bytes up. The other tests cover those codes.
        #[test]
        fn decoding_matches_the_reference(
            (n, k, codeword, errors) in damaged_codeword(|n, k| 0..=n - k)
        ) {
            if n - k > 170 {
                return Ok(());
            }
            let received = damage(&codeword, &errors);
            let (result, word) = decode(n, k, &received);
            match reed_solomon::Decoder::new(n - k).correct(&received, None) {
                Ok(expected) => {
                    prop_assert!(result.is_ok());
                    prop_assert_eq!(&word[..], &expected[..]);
                }
                Err(_) => prop_assert_eq!(result, Err(DecodeError::Uncorrectable)),
            }
        }
    }
}
