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
//!
//! // Two bytes known to be unreliable: twice as many as this code can repair without the hint.
//! word[0] = 9;
//! word[3] = 9;
//! assert_eq!(rs.decode_with_erasures(&mut word, &[0, 3])?.erasures, 2);
//! assert_eq!(word, [1, 2, 3, 4, 4]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Parity protects against accidents, not against people: anyone can compute it.
//!
//! **A decoded word is not proven right.** A word with more than (n − k) / 2 wrong bytes can lie
//! close to a codeword that was never sent. [`ReedSolomon::decode`] then "repairs" it into that one
//! and reports success, and no Reed-Solomon decoder can tell the difference. Erasures make this more
//! likely: with n − k of them, [`ReedSolomon::decode_with_erasures`] accepts every word. The
//! authenticated encryption of the layers above (`docs/spec/protocol.md`) rejects such a message, so
//! treat the output of this module as untrusted.

use alloc::vec;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;
use core::iter::repeat_n;
use core::mem::replace;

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
        Ok(Self::with_valid_parameters(n, k))
    }

    /// Like [`new`](Self::new), for constants of this crate that satisfy 0 < `k` < `n` ≤ 255.
    pub(crate) fn with_valid_parameters(n: usize, k: usize) -> Self {
        let mut generator = vec![Gf256::ONE];
        let mut root = Gf256::ONE; // α⁰
        for _ in k..n {
            // x − root is x + root in this field.
            generator = poly::mul(&generator, &[Gf256::ONE, root]);
            root *= Gf256::ALPHA;
        }
        Self {
            data_len: k,
            generator_tail: generator.split_off(1),
        }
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
        Ok(self.encode_valid_length(data))
    }

    /// Like [`encode`](Self::encode), for a caller that has already cut the data into k bytes.
    pub(crate) fn encode_valid_length(&self, data: &[u8]) -> Vec<u8> {
        // data(x) · xⁿ⁻ᵏ: the data, then a zero in place of each parity byte.
        let mut work: Vec<Gf256> = data
            .iter()
            .map(|&byte| Gf256::new(byte))
            .chain(repeat_n(Gf256::ZERO, self.generator_tail.len()))
            .collect();
        poly::divide_in_place(&mut work, &self.generator_tail);
        // The division left the quotient where the data was; only the remainder is needed.
        let parity = work.iter().skip(self.data_len).map(|c| c.value());
        data.iter().copied().chain(parity).collect()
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
        self.decode_with_erasures(received, &[])
    }

    /// Like [`decode`](Self::decode), but with a list of bytes that are known to be unreliable.
    ///
    /// `erasures` holds their indices in `received`, in any order. Their values are ignored, so a
    /// marked byte may also be right. With f marks, the word is repaired if at most (n − k − f) / 2 of
    /// the *other* bytes are wrong: 2·e + f ≤ n − k.
    ///
    /// After `Ok`, `received` is a codeword, but not always the one sent. **With f = n − k marks there
    /// is always such a codeword, so success then proves nothing.** After an error, `received` is
    /// unchanged. The work has the same bound as for `decode`.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::WrongLength`] unless `received` is exactly n bytes long.
    /// - [`DecodeError::TooManyErasures`] if there are more than n − k marks.
    /// - [`DecodeError::ErasureOutOfRange`] if a mark is not below n.
    /// - [`DecodeError::DuplicateErasure`] if a byte is marked twice.
    /// - [`DecodeError::Uncorrectable`] if no codeword is close enough to `received`.
    pub fn decode_with_erasures(
        &self,
        received: &mut [u8],
        erasures: &[usize],
    ) -> Result<Corrected, DecodeError> {
        let expected = self.data_len + self.generator_tail.len();
        if received.len() != expected {
            return Err(DecodeError::WrongLength {
                expected,
                actual: received.len(),
            });
        }
        // The marks are checked even if the word turns out to need no repair: a bad list is a bug in
        // the caller, and must not stay hidden until the first damaged word.
        let marked = self.marked_bytes(erasures)?;
        let syndromes = self.syndromes(received);
        if syndromes.iter().all(|&s| s == Gf256::ZERO) {
            return Ok(Corrected::default());
        }
        let erasure_locator = erasure_locator(&marked);
        let error_locator = error_locator(&forney_syndromes(&syndromes, &erasure_locator))
            .ok_or(DecodeError::Uncorrectable)?;
        // Ψ(x) = Γ(x)·Λ(x): its roots are all the bytes to repair, marked or not.
        let locator = poly::mul(&erasure_locator, &error_locator);
        let repairs = locate(&locator, received.len());
        // With fewer different roots than its degree, the locator does not describe a set of
        // positions in this word, or it has an error where there is an erasure already. With all of
        // them, the repair below gives a codeword: Ψ then reproduces every syndrome, so the sizes that
        // Forney's formula computes from it have exactly these syndromes, and taking them out leaves
        // only zeros.
        if repairs.len() != locator.len() - 1 {
            return Err(DecodeError::Uncorrectable);
        }
        let sizes = sizes(&syndromes, &locator, &repairs).ok_or(DecodeError::Uncorrectable)?;
        // Nothing can fail from here on, so an error never leaves a half-repaired word.
        let mut corrected = Corrected::default();
        for (position, size) in repairs.iter().zip(sizes) {
            // A marked byte that was right all along.
            if size == Gf256::ZERO {
                continue;
            }
            if let Some(byte) = received.get_mut(position.index) {
                *byte ^= size.value();
            }
            if marked.get(position.index) == Some(&true) {
                corrected.erasures += 1;
            } else {
                corrected.errors += 1;
            }
        }
        Ok(corrected)
    }

    /// Checks the list of erasures and turns it into one flag for each byte of the word.
    fn marked_bytes(&self, erasures: &[usize]) -> Result<Vec<bool>, DecodeError> {
        let max = self.generator_tail.len();
        // First, so that the length of the list bounds the work below.
        if erasures.len() > max {
            return Err(DecodeError::TooManyErasures {
                max,
                actual: erasures.len(),
            });
        }
        let word_len = self.data_len + max;
        let mut marked = vec![false; word_len];
        for &index in erasures {
            let mark = marked
                .get_mut(index)
                .ok_or(DecodeError::ErasureOutOfRange { index, word_len })?;
            if replace(mark, true) {
                return Err(DecodeError::DuplicateErasure { index });
            }
        }
        Ok(marked)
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

/// The erasure locator Γ(x): the product of (1 − X·x) over all marked bytes, where X is α to the power
/// of the byte's position. Without marks it is 1. Its degree is its length minus 1.
fn erasure_locator(marked: &[bool]) -> Vec<Gf256> {
    let mut locator = vec![Gf256::ONE];
    // The last byte belongs to x⁰, so count from there.
    let mut x = Gf256::ONE;
    for &is_marked in marked.iter().rev() {
        if is_marked {
            // 1 − X·x is X·x + 1 in this field.
            locator = poly::mul(&locator, &[x, Gf256::ONE]);
        }
        x *= Gf256::ALPHA;
    }
    locator
}

/// The syndromes with the influence of the f erasures removed; f fewer than before.
///
/// They are the coefficients of S(x)·Γ(x) from xᶠ up to xⁿ⁻ᵏ⁻¹. Every one of them is a sum over the
/// wrong bytes, in which a byte at a root of Γ counts zero times. What is left follows the same kind of
/// rule as the syndromes of a word with errors only, so [`error_locator`] can read it.
fn forney_syndromes(syndromes: &[Gf256], erasure_locator: &[Gf256]) -> Vec<Gf256> {
    let erasures = erasure_locator.len() - 1;
    poly::mul(&syndrome_poly(syndromes), erasure_locator)
        .into_iter()
        .rev() // from the constant term up
        .take(syndromes.len())
        .skip(erasures)
        .collect()
}

/// S(x) = S₀ + S₁·x + …, highest power first: that is the last syndrome.
fn syndrome_poly(syndromes: &[Gf256]) -> Vec<Gf256> {
    syndromes.iter().rev().copied().collect()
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

/// One byte to repair.
struct Position {
    /// Its index in the received word.
    index: usize,
    /// The root of the locator that belongs to it: α⁻ᵖ, where p is the power of x that the
    /// byte is the coefficient of.
    root: Gf256,
}

/// Chien search: every position whose α⁻ᵖ is a root of `locator`.
fn locate(locator: &[Gf256], word_len: usize) -> Vec<Position> {
    // The last byte belongs to x⁰, so count from there. α⁻¹ = α²⁵⁴.
    let mut root = Gf256::ONE;
    let mut positions = Vec::new();
    for index in (0..word_len).rev() {
        if poly::eval(locator, root) == Gf256::ZERO {
            positions.push(Position { index, root });
        }
        root *= Gf256::alpha_pow(254);
    }
    positions
}

/// Forney's formula: what was added to each byte, in the order of `positions`. It is zero for an
/// erased byte that was right.
///
/// `locator` is Ψ(x), whose roots are the errors and the erasures together. With Ω(x) = S(x)·Ψ(x)
/// without the powers from xⁿ⁻ᵏ up, the size of the error whose root is x is Ω(x) / (x·Ψ′(x)). `None`
/// would mean a double root, which the caller has excluded by counting the roots.
fn sizes(syndromes: &[Gf256], locator: &[Gf256], positions: &[Position]) -> Option<Vec<Gf256>> {
    let mut evaluator = poly::mul(&syndrome_poly(syndromes), locator);
    let evaluator = evaluator.split_off(evaluator.len().saturating_sub(syndromes.len()));
    // The derivative of c·xⁱ is c added to itself i times, times xⁱ⁻¹. Here that is 0 for an even i
    // and c·xⁱ⁻¹ for an odd one. So x·Ψ′(x) is Ψ(x) without its even powers.
    let mut odd_part = locator.to_vec();
    for c in odd_part.iter_mut().rev().step_by(2) {
        *c = Gf256::ZERO;
    }
    positions
        .iter()
        .map(|p| poly::eval(&evaluator, p.root).checked_div(poly::eval(&odd_part, p.root)))
        .collect()
}

/// What the decoder did to a word it accepted. The sum is the number of bytes it changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Corrected {
    /// The number of bytes that were wrong without being marked as erasures: 0 to (n − k) / 2.
    pub errors: usize,
    /// The number of erasures that were really wrong. The other marked bytes had the right value.
    pub erasures: usize,
}

/// The decoder could not give a codeword.
///
/// The errors about erasures only come from [`ReedSolomon::decode_with_erasures`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The received word is not n bytes long.
    WrongLength {
        /// n, the length the code needs.
        expected: usize,
        /// The length that was given.
        actual: usize,
    },
    /// More bytes are marked as erasures than there are parity bytes.
    TooManyErasures {
        /// n − k, the most that the code can fill in.
        max: usize,
        /// The number of marks that was given.
        actual: usize,
    },
    /// An erasure points past the end of the word.
    ErasureOutOfRange {
        /// The index that was given.
        index: usize,
        /// n, which every index must be below.
        word_len: usize,
    },
    /// The same byte is marked as an erasure twice.
    DuplicateErasure {
        /// The index that was given twice.
        index: usize,
    },
    /// Too many bytes are wrong: 2·e + f > n − k, for e wrong bytes besides the f erasures.
    Uncorrectable,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength { expected, actual } => write!(
                f,
                "the code needs exactly {expected} received bytes, got {actual}"
            ),
            Self::TooManyErasures { max, actual } => write!(
                f,
                "the code can fill in at most {max} erased bytes, got {actual}"
            ),
            Self::ErasureOutOfRange { index, word_len } => write!(
                f,
                "erased byte {index} is outside the word of {word_len} bytes"
            ),
            Self::DuplicateErasure { index } => {
                write!(f, "byte {index} is marked as erased more than once")
            }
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
/// - It is not used for erasures: beyond the capacity it counts them wrongly, so it accepts words that
///   it should reject, and it panics on others. An exhaustive search over a small code replaces it.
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

    fn corrected(errors: usize, erasures: usize) -> Corrected {
        Corrected { errors, erasures }
    }

    /// Decodes `received` without erasures and checks what must hold for any input.
    fn decode(n: usize, k: usize, received: &[u8]) -> (Result<Corrected, DecodeError>, Vec<u8>) {
        let mut word = received.to_vec();
        let result = ReedSolomon::new(n, k).unwrap().decode(&mut word);
        assert_eq!((result, word.clone()), decode_erased(n, k, received, &[]));
        (result, word)
    }

    /// Decodes `received` with a valid list of erasures and checks what must hold for any such input.
    /// Returns the result and the word.
    fn decode_erased(
        n: usize,
        k: usize,
        received: &[u8],
        erasures: &[usize],
    ) -> (Result<Corrected, DecodeError>, Vec<u8>) {
        let mut word = received.to_vec();
        let rs = ReedSolomon::new(n, k).unwrap();
        let result = rs.decode_with_erasures(&mut word, erasures);
        let changed: Vec<usize> = (0..n).filter(|&i| word[i] != received[i]).collect();
        let marked = changed.iter().filter(|i| erasures.contains(i)).count();
        match result {
            Ok(done) => {
                assert_eq!(word, encode(n, k, &word[..k]), "not a codeword");
                assert_eq!(done, corrected(changed.len() - marked, marked));
                assert!(2 * done.errors + erasures.len() <= n - k);
            }
            Err(error) => {
                assert_eq!(error, DecodeError::Uncorrectable);
                assert!(changed.is_empty(), "changed in spite of the error");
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
        let error = DecodeError::TooManyErasures { max: 4, actual: 5 };
        assert_eq!(
            error.to_string(),
            "the code can fill in at most 4 erased bytes, got 5"
        );
        let (index, word_len) = (28, 28);
        assert_eq!(
            DecodeError::ErasureOutOfRange { index, word_len }.to_string(),
            "erased byte 28 is outside the word of 28 bytes"
        );
        assert_eq!(
            DecodeError::DuplicateErasure { index }.to_string(),
            "byte 28 is marked as erased more than once"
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
        let errors = locate(&locator, 7);
        let found: Vec<_> = errors.iter().map(|e| (e.index, e.root.value())).collect();
        assert_eq!(found, [(5, 0x8E), (1, 0x6C)]);
        let found = sizes(&syndromes, &locator, &errors).unwrap();
        assert_eq!(found, [0x01, 0x05].map(Gf256::new));

        assert_eq!(rs.decode(&mut received), Ok(corrected(2, 0)));
        assert_eq!(received, codeword);
    }

    /// The example that `docs/learn/12-erasures-and-interleaving.md` computes by hand.
    #[test]
    fn learn_chapter_erasure_example() {
        let codeword = [0x01, 0x02, 0x03, 0x8B, 0xF3, 0x8E, 0xF6];
        let mut received = [0x01, 0x07, 0x03, 0x89, 0xF3, 0x8F, 0xF6];
        let rs = ReedSolomon::new(7, 3).unwrap();
        assert_eq!(rs.decode(&mut received), Err(DecodeError::Uncorrectable));

        let syndromes = rs.syndromes(&received);
        assert_eq!(syndromes, [0x06, 0xB2, 0x3D, 0xC2].map(Gf256::new));
        let gamma = erasure_locator(&rs.marked_bytes(&[1, 5]).unwrap());
        assert_eq!(gamma, [0x40, 0x22, 0x01].map(Gf256::new));
        let modified = forney_syndromes(&syndromes, &gamma);
        assert_eq!(modified, [0x1A, 0xD0].map(Gf256::new));
        let lambda = error_locator(&modified).unwrap();
        assert_eq!(lambda, [0x08, 0x01].map(Gf256::new));
        let psi = poly::mul(&gamma, &lambda);
        assert_eq!(psi, [0x3A, 0x4D, 0x2A, 0x01].map(Gf256::new));
        let positions = locate(&psi, 7);
        let found: Vec<_> = positions
            .iter()
            .map(|p| (p.index, p.root.value()))
            .collect();
        assert_eq!(found, [(5, 0x8E), (3, 0xAD), (1, 0x6C)]);
        let found = sizes(&syndromes, &psi, &positions).unwrap();
        assert_eq!(found, [0x01, 0x02, 0x05].map(Gf256::new));

        let result = rs.decode_with_erasures(&mut received, &[1, 5]);
        assert_eq!(result, Ok(corrected(1, 2)));
        assert_eq!(received, codeword);
    }

    #[test]
    fn bad_erasure_lists_are_rejected() {
        let rs = ReedSolomon::new(28, 24).unwrap();
        let codeword = encode(28, 24, &[7; 24]);
        // Also when the word itself needs no repair.
        for received in [codeword.clone(), damage(&codeword, &[(3, 1)])] {
            let check = |erasures: &[usize], expected| {
                let mut word = received.clone();
                let result = rs.decode_with_erasures(&mut word, erasures);
                assert_eq!(result, Err(expected), "{erasures:?}");
                assert_eq!(word, received);
            };
            for index in [28, 29, 255, 256, usize::MAX] {
                let word_len = 28;
                let expected = DecodeError::ErasureOutOfRange { index, word_len };
                check(&[index], expected);
                check(&[0, 27, 5, index], expected);
            }
            check(&[3, 3], DecodeError::DuplicateErasure { index: 3 });
            check(&[27, 0, 1, 27], DecodeError::DuplicateErasure { index: 27 });
            for actual in [5, 28, 10_000] {
                let list: Vec<usize> = (0..actual).collect();
                check(&list, DecodeError::TooManyErasures { max: 4, actual });
            }
        }
        // The length of the word is checked first.
        let (expected, actual) = (28, 27);
        assert_eq!(
            rs.decode_with_erasures(&mut [0; 27], &[99]),
            Err(DecodeError::WrongLength { expected, actual })
        );
    }

    /// With f = n − k erasures there is exactly one codeword that agrees with the other k bytes.
    /// So everything is accepted, also a word that has nothing to do with the one sent.
    #[test]
    fn as_many_erasures_as_parity_bytes_accept_every_word() {
        for (n, k) in CODES {
            let codeword = encode(n, k, &vec![0xC3; k]);
            let erasures: Vec<usize> = (0..n - k).collect();
            let errors: Vec<(usize, u8)> = erasures.iter().map(|&i| (i, 0x11)).collect();
            let received = damage(&codeword, &errors);
            let (result, word) = decode_erased(n, k, &received, &erasures);
            assert_eq!(result, Ok(corrected(0, n - k)));
            assert_eq!(word, codeword);

            // One more wrong byte, which is not marked.
            let received = damage(&received, &[(n - 1, 1)]);
            let (result, word) = decode_erased(n, k, &received, &erasures);
            assert!(result.is_ok(), "RS({n},{k})");
            assert_ne!(word, codeword);
        }
    }

    /// As in [`all_syndromes_of_two_parity_bytes`], this covers every list of syndromes. One erasure
    /// leaves one parity byte, which cannot locate an error: only the 256 values of the erased byte
    /// are accepted. Two erasures accept everything.
    #[test]
    fn all_syndromes_of_two_parity_bytes_with_erasures() {
        let codeword = encode(7, 5, &[0x5A; 5]);
        for (erasures, expected) in [(&[2][..], 256), (&[6], 256), (&[4, 1], 65_536)] {
            let mut accepted = 0;
            for (a, b) in (0..=u8::MAX).flat_map(|a| (0..=u8::MAX).map(move |b| (a, b))) {
                let received = damage(&codeword, &[(5, a), (6, b)]);
                accepted += usize::from(decode_erased(7, 5, &received, erasures).0.is_ok());
            }
            assert_eq!(accepted, expected, "{erasures:?}");
        }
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
                    assert_eq!(result, Ok(corrected(1, 0)));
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
            assert_eq!(decode(n, k, &codeword).0, Ok(corrected(0, 0)));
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
        assert_eq!(result, Ok(corrected(2, 0)));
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
                assert_eq!(result, Ok(corrected(2, 0)));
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
            prop_assert_eq!(result, Ok(corrected(errors.len(), 0)));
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

        /// Every (e, f) with 2·e + f ≤ n − k, at random positions. The marked bytes are damaged by any
        /// value, zero included, so some of them are right.
        #[test]
        fn all_errors_and_erasures_within_capacity_are_repaired(
            (n, k, codeword, positions, sizes) in proptest::sample::select(
                &[(32, 28), (28, 24), (32, 8), (7, 3), (20, 13), (255, 239)][..]
            ).prop_flat_map(|(n, k)| (
                Just(n),
                Just(k),
                vec_of(any::<u8>(), k).prop_map(move |data| encode(n, k, &data)),
                Just((0..n).collect::<Vec<usize>>()).prop_shuffle(),
                vec_of((any::<u8>(), 1..=u8::MAX), n),
            ))
        ) {
            for f in 0..=n - k {
                for e in 0..=(n - k - f) / 2 {
                    let (erasures, rest) = positions.split_at(f);
                    let mut damages: Vec<(usize, u8)> =
                        erasures.iter().zip(&sizes).map(|(&i, s)| (i, s.0)).collect();
                    let wrong_marks = damages.iter().filter(|d| d.1 != 0).count();
                    damages.extend(rest.iter().zip(&sizes).take(e).map(|(&i, s)| (i, s.1)));
                    let received = damage(&codeword, &damages);
                    let (result, word) = decode_erased(n, k, &received, erasures);
                    prop_assert_eq!(result, Ok(corrected(e, wrong_marks)), "e = {}, f = {}", e, f);
                    prop_assert_eq!(&word, &codeword);
                }
            }
        }

        #[test]
        fn erasures_on_correct_bytes_change_nothing(
            (n, k, codeword, marks) in damaged_codeword(|n, k| 0..=n - k)
        ) {
            let erasures: Vec<usize> = marks.iter().map(|m| m.0).collect();
            let (result, word) = decode_erased(n, k, &codeword, &erasures);
            prop_assert_eq!(result, Ok(corrected(0, 0)));
            prop_assert_eq!(word, codeword);
        }

        /// Any marks, valid or not, on any word: no panic, and no change after an error.
        #[test]
        fn any_erasure_list_is_handled(
            (n, received) in (2_usize..=255).prop_flat_map(|n| (Just(n), vec_of(any::<u8>(), n))),
            k in 1_usize..255,
            erasures in vec_of(0_usize..300, 0..40),
        ) {
            let rs = ReedSolomon::new(n, 1 + k % (n - 1)).unwrap();
            let mut word = received.clone();
            match rs.decode_with_erasures(&mut word, &erasures) {
                Ok(_) => prop_assert_eq!(rs.syndromes(&word), vec![Gf256::ZERO; rs.generator_tail.len()]),
                Err(_) => prop_assert_eq!(word, received),
            }
        }

        /// With one data byte there are only 256 codewords, so a search through all of them gives the
        /// right answer independently: the only codeword with 2·e + f ≤ n − k, or none. This also
        /// covers words beyond the capacity, close to another codeword, and wrongly marked bytes.
        #[test]
        fn erasure_decoding_matches_an_exhaustive_search(
            (n, erasures, errors) in (2_usize..=12).prop_flat_map(|n| {
                let indices: Vec<usize> = (0..n).collect();
                (
                    Just(n),
                    proptest::sample::subsequence(indices.clone(), 0..n),
                    proptest::sample::subsequence(indices, 0..=n),
                )
            }),
            sizes in vec_of(1..=u8::MAX, 12),
            data in any::<u8>(),
        ) {
            let errors: Vec<(usize, u8)> = errors.into_iter().zip(sizes).collect();
            let received = damage(&encode(n, 1, &[data]), &errors);
            let expected: Vec<Vec<u8>> = (0..=u8::MAX)
                .map(|byte| encode(n, 1, &[byte]))
                .filter(|codeword| {
                    let unmarked_errors = (0..n)
                        .filter(|i| !erasures.contains(i) && codeword[*i] != received[*i])
                        .count();
                    2 * unmarked_errors + erasures.len() < n
                })
                .collect();
            prop_assert!(expected.len() <= 1);
            let (result, word) = decode_erased(n, 1, &received, &erasures);
            prop_assert_eq!(result.is_ok(), !expected.is_empty());
            if let Some(codeword) = expected.first() {
                prop_assert_eq!(&word, codeword);
            }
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
