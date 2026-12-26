//! Polynomials whose coefficients are elements of GF(2⁸).
//!
//! A polynomial is a slice of coefficients, **highest power first**, the order of the Air Book
//! (section 5.1): `[a, b, c]` is a·x² + b·x + c. Leading zeros are allowed and change nothing, and
//! the empty slice is the zero polynomial. Results are not trimmed: their length depends only on the
//! lengths of the inputs and, for a division, on the degree of the divisor.
//!
//! ```
//! use nerd_fec::gf::Gf256;
//! use nerd_fec::poly;
//!
//! // (x + 1)(x + 2) = x² + 3x + 2
//! let product = poly::mul(&[1, 1].map(Gf256::new), &[1, 2].map(Gf256::new));
//! assert_eq!(product, [1, 3, 2].map(Gf256::new));
//! // It is zero where one of its factors is.
//! assert_eq!(poly::eval(&product, Gf256::new(2)), Gf256::ZERO);
//! ```
//!
//! No function panics, for any input. The caller bounds the lengths: time and memory grow with
//! them.

use alloc::vec;
use alloc::vec::Vec;

use crate::gf::Gf256;

/// The value of the polynomial at `x`, by Horner's rule: a·x² + b·x + c = (a·x + b)·x + c.
#[must_use]
pub fn eval(poly: &[Gf256], x: Gf256) -> Gf256 {
    poly.iter().fold(Gf256::ZERO, |sum, &c| sum * x + c)
}

/// The sum, which is also the difference. It is as long as the longer input.
#[must_use]
pub fn add(a: &[Gf256], b: &[Gf256]) -> Vec<Gf256> {
    let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut sum = long.to_vec();
    // The constant terms are at the end, so line the inputs up there.
    for (s, &c) in sum.iter_mut().rev().zip(short.iter().rev()) {
        *s += c;
    }
    sum
}

/// Every coefficient multiplied by `factor`.
#[must_use]
pub fn scale(poly: &[Gf256], factor: Gf256) -> Vec<Gf256> {
    poly.iter().map(|&c| c * factor).collect()
}

/// The product. Its length is `a.len() + b.len() - 1`, or 0 if an input is empty.
#[must_use]
pub fn mul(a: &[Gf256], b: &[Gf256]) -> Vec<Gf256> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut product = vec![Gf256::ZERO; a.len() + b.len() - 1];
    for (i, &x) in a.iter().enumerate() {
        for (p, &y) in product.iter_mut().skip(i).zip(b) {
            *p += x * y;
        }
    }
    product
}

/// Quotient and remainder of `dividend / divisor`, or `None` if the divisor is zero.
///
/// `dividend = quotient · divisor + remainder`, and the remainder has as many coefficients as the
/// divisor's degree (fewer only if the dividend is shorter than that).
///
/// ```
/// use nerd_fec::gf::Gf256;
/// use nerd_fec::poly;
///
/// // x² + 3x + 7 = (x + 1)(x + 2) + 5
/// let (quotient, remainder) =
///     poly::div_rem(&[1, 3, 7].map(Gf256::new), &[1, 1].map(Gf256::new)).unwrap();
/// assert_eq!(quotient, [1, 2].map(Gf256::new));
/// assert_eq!(remainder, [5].map(Gf256::new));
/// assert_eq!(poly::div_rem(&[Gf256::ONE], &[Gf256::ZERO]), None);
/// ```
#[must_use]
pub fn div_rem(dividend: &[Gf256], divisor: &[Gf256]) -> Option<(Vec<Gf256>, Vec<Gf256>)> {
    let leading_zeros = divisor.iter().take_while(|&&c| c == Gf256::ZERO).count();
    let (&lead, tail) = divisor.get(leading_zeros..)?.split_first()?;
    // Divide by divisor / lead, which starts with 1. The remainder stays the same, and the quotient
    // comes out `lead` times too large.
    let lead_inverse = lead.inv()?;
    let mut quotient = dividend.to_vec();
    divide_in_place(&mut quotient, &scale(tail, lead_inverse));
    let remainder = quotient.split_off(quotient.len().saturating_sub(tail.len()));
    for q in &mut quotient {
        *q *= lead_inverse;
    }
    Some((quotient, remainder))
}

/// Long division by a divisor that starts with 1; `tail` is the divisor without that 1.
///
/// Afterwards the last `tail.len()` coefficients of `work` are the remainder, and the ones before
/// are the quotient.
pub(crate) fn divide_in_place(work: &mut [Gf256], tail: &[Gf256]) {
    for i in 0..work.len().saturating_sub(tail.len()) {
        if let Some((&mut q, rest)) = work.get_mut(i..).and_then(<[_]>::split_first_mut) {
            for (w, &t) in rest.iter_mut().zip(tail) {
                *w -= q * t;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::collection::vec as vec_of;
    use proptest::prelude::*;
    use proptest::test_runner::RngSeed;

    use super::*;

    const PROPTEST_SEED: u64 = 16;

    fn element() -> impl Strategy<Value = Gf256> {
        any::<u8>().prop_map(Gf256::new)
    }

    /// Any polynomial of up to 40 coefficients, empty and with leading zeros included.
    fn polynomial() -> impl Strategy<Value = Vec<Gf256>> {
        (0_usize..4, vec_of(element(), 0..=36)).prop_map(|(zeros, coefficients)| {
            let mut poly = vec![Gf256::ZERO; zeros];
            poly.extend(coefficients);
            poly
        })
    }

    fn trimmed(poly: &[Gf256]) -> &[Gf256] {
        let zeros = poly.iter().take_while(|&&c| c == Gf256::ZERO).count();
        &poly[zeros..]
    }

    #[test]
    fn the_empty_slice_is_zero() {
        let p = [3, 7].map(Gf256::new);
        assert_eq!(eval(&[], Gf256::ALPHA), Gf256::ZERO);
        assert_eq!(add(&p, &[]), p);
        assert_eq!(add(&[], &p), p);
        assert_eq!(scale(&[], Gf256::ALPHA), []);
        assert_eq!(mul(&p, &[]), []);
        assert_eq!(mul(&[], &p), []);
        assert_eq!(div_rem(&[], &p), Some((vec![], vec![])));
    }

    #[test]
    fn addition_lines_up_the_constant_terms() {
        let sum = add(&[1, 2, 3].map(Gf256::new), &[5].map(Gf256::new));
        assert_eq!(sum, [1, 2, 6].map(Gf256::new));
    }

    #[test]
    fn dividing_by_zero_is_none() {
        for divisor in [&[][..], &[Gf256::ZERO], &[Gf256::ZERO; 3]] {
            assert_eq!(div_rem(&[Gf256::ONE; 5], divisor), None);
            assert_eq!(div_rem(&[], divisor), None);
        }
    }

    #[test]
    fn dividing_by_a_constant_leaves_no_remainder() {
        let p = [4, 0, 9].map(Gf256::new);
        let c = Gf256::new(0x53);
        assert_eq!(div_rem(&scale(&p, c), &[c]), Some((p.to_vec(), vec![])));
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: RngSeed::Fixed(PROPTEST_SEED),
            ..ProptestConfig::default()
        })]

        #[test]
        fn eval_is_the_sum_of_the_terms(p in polynomial(), x in element()) {
            let mut sum = Gf256::ZERO;
            for (power, &c) in (0..).zip(p.iter().rev()) {
                sum += c * x.pow(power);
            }
            prop_assert_eq!(eval(&p, x), sum);
        }

        /// Computing with polynomials and then inserting x is the same as inserting x first.
        #[test]
        fn operations_agree_with_eval(
            a in polynomial(),
            b in polynomial(),
            factor in element(),
            x in element(),
        ) {
            prop_assert_eq!(eval(&add(&a, &b), x), eval(&a, x) + eval(&b, x));
            prop_assert_eq!(eval(&mul(&a, &b), x), eval(&a, x) * eval(&b, x));
            prop_assert_eq!(eval(&scale(&a, factor), x), eval(&a, x) * factor);
        }

        #[test]
        fn division_is_undone_by_multiplication(a in polynomial(), b in polynomial()) {
            let Some((quotient, remainder)) = div_rem(&a, &b) else {
                prop_assert!(trimmed(&b).is_empty());
                return Ok(());
            };
            let degree = trimmed(&b).len() - 1;
            prop_assert_eq!(remainder.len(), degree.min(a.len()));
            prop_assert_eq!(quotient.len(), a.len() - remainder.len());
            let back = add(&mul(&quotient, &b), &remainder);
            prop_assert_eq!(trimmed(&back), trimmed(&a));
        }
    }
}
