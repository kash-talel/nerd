//! Arithmetic in GF(2⁸), the field with 256 elements that Reed-Solomon computes in.
//!
//! The Air Book (section 5.1) fixes the field: polynomial `0x11D` (x⁸ + x⁴ + x³ + x² + 1) and
//! generator α = `0x02`. The ideas are explained in `docs/learn/10-galois-fields.md`.
//!
//! ```
//! use nerd_fec::gf::Gf256;
//!
//! let (a, b) = (Gf256::new(0x07), Gf256::new(0x03));
//! assert_eq!(a + b, Gf256::new(0x04)); // 0b111 XOR 0b011
//! assert_eq!(a * b, Gf256::new(0x09)); // not 21: no carries
//! assert_eq!((a * b).checked_div(b), Some(a));
//! assert_eq!(a.checked_div(Gf256::ZERO), None);
//! ```
//!
//! No operation panics, for any input. Table lookups are not constant-time, so never use this
//! module for cryptography. Error correction only handles bytes that are sent over the air anyway.

use core::ops::{Add, AddAssign, Mul, MulAssign, Sub, SubAssign};

/// x⁸ + x⁴ + x³ + x² + 1: bit i is the coefficient of xⁱ.
const POLYNOMIAL: u16 = 0x11D;

/// Number of non-zero elements. The powers of α repeat after this many steps.
const ORDER: usize = 255;

/// Two logarithms add up to at most 254 + 254, so two copies of the cycle make `% 255`
/// unnecessary in a multiplication.
const EXP_LEN: usize = 2 * ORDER;

struct Tables {
    /// `exp[i]` = αⁱ.
    exp: [u8; EXP_LEN],
    /// `log[a]` = the i in 0..255 with αⁱ = a. `log[0]` is a filler: zero has no logarithm.
    log: [u8; 256],
}

static TABLES: Tables = build_tables();

/// Runs in the compiler: the program contains only the finished tables.
const fn build_tables() -> Tables {
    let mut exp = [0; EXP_LEN];
    let mut log = [0; 256];
    let mut power: u16 = 1;
    let mut i = 0;
    while i < ORDER {
        // `power` is below 256 and `i` below 255 here, so no cast loses bits.
        exp[i] = power as u8;
        exp[i + ORDER] = power as u8;
        log[power as usize] = i as u8;
        power <<= 1;
        if power & 0x100 != 0 {
            power ^= POLYNOMIAL;
        }
        i += 1;
    }
    Tables { exp, log }
}

/// One element of GF(2⁸), stored as a byte.
///
/// `+`, `-` and `*` are the field operations. There is no `/`, because dividing by zero would have
/// to panic: use [`checked_div`](Self::checked_div).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Gf256(u8);

impl Gf256 {
    /// The element that changes nothing when added.
    pub const ZERO: Self = Self(0);
    /// The element that changes nothing when multiplied.
    pub const ONE: Self = Self(1);
    /// The generator α: its powers are all 255 non-zero elements.
    pub const ALPHA: Self = Self(2);

    /// Every byte is a field element.
    #[must_use]
    pub const fn new(byte: u8) -> Self {
        Self(byte)
    }

    /// The element as a byte.
    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }

    /// α to the power `n`, for any `n`.
    ///
    /// ```
    /// use nerd_fec::gf::Gf256;
    ///
    /// assert_eq!(Gf256::alpha_pow(3), Gf256::new(8));
    /// assert_eq!(Gf256::alpha_pow(8), Gf256::new(0x1D)); // 0x100 XOR 0x11D
    /// assert_eq!(Gf256::alpha_pow(255), Gf256::ONE); // the cycle starts again
    /// ```
    #[must_use]
    pub fn alpha_pow(n: u32) -> Self {
        // Reduce before the cast, so that it is lossless whatever the width of `usize`.
        Self(TABLES.exp[(n % ORDER as u32) as usize])
    }

    /// The `i` in 0..255 with αⁱ = `self`, or `None` for zero, which is no power of α.
    ///
    /// ```
    /// use nerd_fec::gf::Gf256;
    ///
    /// assert_eq!(Gf256::new(8).log(), Some(3));
    /// assert_eq!(Gf256::ZERO.log(), None);
    /// ```
    #[must_use]
    pub fn log(self) -> Option<u8> {
        (self != Self::ZERO).then(|| TABLES.log[usize::from(self.0)])
    }

    /// The element that gives 1 when multiplied by `self`, or `None` for zero.
    ///
    /// ```
    /// use nerd_fec::gf::Gf256;
    ///
    /// // 0x8E · 2 = 0x11C, and 0x11C XOR 0x11D = 1.
    /// assert_eq!(Gf256::new(2).inv(), Some(Gf256::new(0x8E)));
    /// assert_eq!(Gf256::ZERO.inv(), None);
    /// ```
    #[must_use]
    pub fn inv(self) -> Option<Self> {
        Self::ONE.checked_div(self)
    }

    /// `self / divisor`, or `None` if `divisor` is zero.
    ///
    /// ```
    /// use nerd_fec::gf::Gf256;
    ///
    /// let nine = Gf256::new(9);
    /// assert_eq!(nine.checked_div(Gf256::new(3)), Some(Gf256::new(7)));
    /// assert_eq!(nine.checked_div(Gf256::ZERO), None);
    /// ```
    #[must_use]
    pub fn checked_div(self, divisor: Self) -> Option<Self> {
        let divisor_log = usize::from(divisor.log()?);
        Some(match self.log() {
            // Adding a full cycle keeps the exponent from going below zero.
            Some(log) => Self(TABLES.exp[usize::from(log) + ORDER - divisor_log]),
            None => Self::ZERO,
        })
    }

    /// `self` multiplied by itself `n` times. Anything to the power 0 is 1, zero included.
    ///
    /// ```
    /// use nerd_fec::gf::Gf256;
    ///
    /// assert_eq!(Gf256::new(3).pow(2), Gf256::new(5)); // (x + 1)² = x² + 1
    /// assert_eq!(Gf256::ZERO.pow(0), Gf256::ONE);
    /// ```
    #[must_use]
    pub fn pow(self, n: u32) -> Self {
        match self.log() {
            // Reducing `n` first keeps the product small: at most 254 · 254.
            Some(log) => Self::alpha_pow(u32::from(log) * (n % ORDER as u32)),
            None if n == 0 => Self::ONE,
            None => Self::ZERO,
        }
    }
}

impl From<u8> for Gf256 {
    fn from(byte: u8) -> Self {
        Self(byte)
    }
}

impl From<Gf256> for u8 {
    fn from(element: Gf256) -> Self {
        element.0
    }
}

#[expect(
    clippy::suspicious_arithmetic_impl,
    reason = "addition in GF(2^8) is XOR"
)]
impl Add for Gf256 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self(self.0 ^ rhs.0)
    }
}

/// The same as addition: every element is its own negative.
#[expect(
    clippy::suspicious_arithmetic_impl,
    reason = "subtraction in GF(2^8) is addition"
)]
impl Sub for Gf256 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        self + rhs
    }
}

#[expect(
    clippy::suspicious_arithmetic_impl,
    reason = "multiplying powers of alpha adds their exponents"
)]
impl Mul for Gf256 {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        match (self.log(), rhs.log()) {
            (Some(a), Some(b)) => Self(TABLES.exp[usize::from(a) + usize::from(b)]),
            _ => Self::ZERO,
        }
    }
}

impl AddAssign for Gf256 {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl SubAssign for Gf256 {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl MulAssign for Gf256 {
    fn mul_assign(&mut self, rhs: Self) {
        *self = *self * rhs;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = Gf256> {
        (0..=u8::MAX).map(Gf256::new)
    }

    fn pairs() -> impl Iterator<Item = (Gf256, Gf256)> {
        all().flat_map(|a| all().map(move |b| (a, b)))
    }

    /// "Russian peasant" multiplication: bit by bit, without tables. The field polynomial is
    /// written out again so that a wrong constant above cannot hide.
    fn slow_mul(a: Gf256, b: Gf256) -> Gf256 {
        let (mut a, mut b) = (a.value(), b.value());
        let mut product = 0;
        while b != 0 {
            if b & 1 != 0 {
                product ^= a;
            }
            let overflow = a & 0x80 != 0;
            a <<= 1;
            if overflow {
                a ^= 0x1D;
            }
            b >>= 1;
        }
        Gf256::new(product)
    }

    #[test]
    fn mul_matches_the_slow_reference() {
        for (a, b) in pairs() {
            assert_eq!(a * b, slow_mul(a, b), "{a:?} * {b:?}");
        }
    }

    #[test]
    fn known_powers_of_alpha() {
        // Start of the published table for 0x11D with α = 2, as used by QR codes.
        let expected = [
            1, 2, 4, 8, 16, 32, 64, 128, 29, 58, 116, 232, 205, 135, 19, 38,
        ];
        for (n, byte) in (0..).zip(expected) {
            assert_eq!(Gf256::alpha_pow(n), Gf256::new(byte), "alpha^{n}");
        }
    }

    #[test]
    fn addition_and_subtraction_are_xor() {
        for (a, b) in pairs() {
            assert_eq!((a + b).value(), a.value() ^ b.value());
            assert_eq!(a - b, a + b);
            assert_eq!(a + b - b, a);
        }
    }

    #[test]
    fn addition_and_multiplication_are_commutative() {
        for (a, b) in pairs() {
            assert_eq!(a + b, b + a);
            assert_eq!(a * b, b * a);
        }
    }

    /// Every one of the 2²⁴ triples, so nothing has to be sampled.
    #[test]
    fn multiplication_is_associative_and_distributive() {
        for (a, b) in pairs() {
            let (sum, product) = (a + b, a * b);
            for c in all() {
                assert_eq!(product * c, a * (b * c), "{a:?} {b:?} {c:?}");
                assert_eq!(sum * c, a * c + b * c, "{a:?} {b:?} {c:?}");
            }
        }
    }

    #[test]
    fn identities() {
        for a in all() {
            assert_eq!(a + Gf256::ZERO, a);
            assert_eq!(a * Gf256::ONE, a);
            assert_eq!(a * Gf256::ZERO, Gf256::ZERO);
        }
    }

    #[test]
    fn every_non_zero_element_has_an_inverse() {
        assert_eq!(Gf256::ZERO.inv(), None);
        for a in all().skip(1) {
            assert_eq!(
                a.inv().map(|inverse| a * inverse),
                Some(Gf256::ONE),
                "{a:?}"
            );
        }
    }

    #[test]
    fn division_undoes_multiplication() {
        for (a, b) in pairs() {
            let quotient = a.checked_div(b);
            if b == Gf256::ZERO {
                assert_eq!(quotient, None);
            } else {
                assert_eq!(quotient.map(|q| q * b), Some(a), "{a:?} / {b:?}");
            }
        }
    }

    #[test]
    fn alpha_generates_every_non_zero_element() {
        let mut seen = [false; 256];
        let mut power = Gf256::ONE;
        for n in 0..255_u8 {
            assert!(!seen[usize::from(power.value())], "alpha^{n} repeats");
            seen[usize::from(power.value())] = true;
            assert_eq!(Gf256::alpha_pow(u32::from(n)), power);
            assert_eq!(power.log(), Some(n));
            power *= Gf256::ALPHA;
        }
        assert_eq!(power, Gf256::ONE);
        // 255 different values, and zero is not one of them.
        assert!(!seen[0]);
        assert_eq!(Gf256::ZERO.log(), None);
    }

    #[test]
    fn pow_is_repeated_multiplication() {
        for a in all() {
            let mut expected = Gf256::ONE;
            for n in 0..=600 {
                assert_eq!(a.pow(n), expected, "{a:?}^{n}");
                expected *= a;
            }
        }
    }

    #[test]
    fn huge_exponents_wrap_around_the_cycle() {
        // u32::MAX = 255 · 16 843 009, so it is a whole number of cycles.
        assert_eq!(Gf256::alpha_pow(u32::MAX), Gf256::ONE);
        assert_eq!(Gf256::alpha_pow(u32::MAX - 1), Gf256::new(0x8E));
        assert_eq!(Gf256::ZERO.pow(u32::MAX), Gf256::ZERO);
        for a in all().skip(1) {
            assert_eq!(a.pow(u32::MAX), Gf256::ONE);
            assert_eq!(Some(a.pow(u32::MAX - 1)), a.inv());
        }
    }

    #[test]
    fn assignment_operators_match_the_plain_ones() {
        let (a, b) = (Gf256::new(0x53), Gf256::new(0xCA));
        let mut x = a;
        x += b;
        assert_eq!(x, a + b);
        x -= b;
        assert_eq!(x, a);
        x *= b;
        assert_eq!(x, a * b);
    }
}
