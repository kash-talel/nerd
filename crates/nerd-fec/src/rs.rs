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
//! assert_eq!(rs.encode(&[1, 2, 3])?, [1, 2, 3, 4, 4]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Parity protects against accidents, not against people: anyone can compute it.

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
}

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
    use alloc::string::ToString;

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
    }
}
