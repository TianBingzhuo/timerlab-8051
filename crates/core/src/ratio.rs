//! Nonnegative, reduced, bounded exact rational. Every potentially overflowing operation is checked.
use crate::Error;
use std::{cmp::Ordering, fmt, str::FromStr};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ratio {
    num: u128,
    den: u128,
}
fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}
/// A private, fixed-width intermediate for rational subtraction only.
/// Public values remain reduced u128 fractions; this is not an arbitrary-precision type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Wide {
    hi: u128,
    lo: u128,
}
impl Wide {
    fn product(a: u128, b: u128) -> Self {
        let mask = u64::MAX as u128;
        let (a0, a1, b0, b1) = (a & mask, a >> 64, b & mask, b >> 64);
        let low = a0 * b0;
        let middle = a1 * b0 + (low >> 64);
        let carry = middle >> 64;
        let upper_middle = a0 * b1 + (middle & mask);
        Self {
            hi: a1 * b1 + carry + (upper_middle >> 64),
            lo: (upper_middle << 64) | (low & mask),
        }
    }
    fn abs_diff(self, rhs: Self) -> Self {
        let (large, small) = if self >= rhs {
            (self, rhs)
        } else {
            (rhs, self)
        };
        let (lo, borrow) = large.lo.overflowing_sub(small.lo);
        Self {
            hi: large.hi - small.hi - u128::from(borrow),
            lo,
        }
    }
    fn div_rem(self, divisor: u128) -> (Self, u128) {
        debug_assert_ne!(divisor, 0);
        if self.hi == 0 {
            return (
                Self {
                    hi: 0,
                    lo: self.lo / divisor,
                },
                self.lo % divisor,
            );
        }
        let mut quotient = Self { hi: 0, lo: 0 };
        let mut remainder = 0u128;
        for bit in (0..256).rev() {
            let input_bit = if bit >= 128 {
                (self.hi >> (bit - 128)) & 1
            } else {
                (self.lo >> bit) & 1
            };
            let carry = remainder >> 127 != 0;
            remainder = (remainder << 1) | input_bit;
            if carry || remainder >= divisor {
                // With the high carry, the mathematical remainder has an implicit 2^128.
                // Since the previous remainder was < divisor, subtraction fits in u128.
                remainder = remainder.wrapping_sub(divisor);
                if bit >= 128 {
                    quotient.hi |= 1u128 << (bit - 128);
                } else {
                    quotient.lo |= 1u128 << bit;
                }
            }
        }
        (quotient, remainder)
    }
}
impl Ratio {
    pub const ZERO: Self = Self { num: 0, den: 1 };
    pub const ONE: Self = Self { num: 1, den: 1 };
    pub const fn integer(num: u128) -> Self {
        Self { num, den: 1 }
    }
    pub fn new(num: u128, den: u128) -> Result<Self, Error> {
        if den == 0 {
            return Err(Error::ZeroDenominator);
        }
        let g = gcd(num, den);
        Ok(Self {
            num: num / g,
            den: den / g,
        })
    }
    pub const fn numerator(self) -> u128 {
        self.num
    }
    pub const fn denominator(self) -> u128 {
        self.den
    }
    pub const fn floor(self) -> u128 {
        self.num / self.den
    }
    pub fn ceil(self) -> Result<u128, Error> {
        self.floor()
            .checked_add(u128::from(self.num % self.den != 0))
            .ok_or(Error::Overflow)
    }
    pub fn checked_mul(self, rhs: Self) -> Result<Self, Error> {
        let a = gcd(self.num, rhs.den);
        let b = gcd(rhs.num, self.den);
        Self::new(
            (self.num / a)
                .checked_mul(rhs.num / b)
                .ok_or(Error::Overflow)?,
            (self.den / b)
                .checked_mul(rhs.den / a)
                .ok_or(Error::Overflow)?,
        )
    }
    pub fn checked_div(self, rhs: Self) -> Result<Self, Error> {
        if rhs.num == 0 {
            return Err(Error::ZeroDenominator);
        }
        self.checked_mul(Self::new(rhs.den, rhs.num)?)
    }
    pub fn abs_diff(self, rhs: Self) -> Result<Self, Error> {
        let g = gcd(self.den, rhs.den);
        let difference =
            Wide::product(self.num, rhs.den / g).abs_diff(Wide::product(rhs.num, self.den / g));
        if difference == (Wide { hi: 0, lo: 0 }) {
            return Ok(Self::ZERO);
        }
        // Reduced inputs guarantee that only the shared denominator factor can cancel.
        // Reduce BEFORE checking the final numerator and denominator for overflow.
        let reduction = gcd(difference.div_rem(g).1, g);
        let numerator = difference.div_rem(reduction).0;
        if numerator.hi != 0 {
            return Err(Error::Overflow);
        }
        Self::new(
            numerator.lo,
            (self.den / g)
                .checked_mul(rhs.den / reduction)
                .ok_or(Error::Overflow)?,
        )
    }
    /// Decimal input is an invariant wire/UI-adapter format, NOT an implicit locale parser.
    /// Locale adapters must normalize separators explicitly; commas/grouping are rejected here.
    pub fn parse_decimal(text: &str) -> Result<Self, Error> {
        let s = text.trim();
        if s.is_empty() || s.len() > 64 {
            return Err(Error::Syntax);
        }
        let mut point = false;
        let mut digits = 0;
        for c in s.bytes() {
            if c == b'.' && !point {
                point = true;
                continue;
            }
            if !c.is_ascii_digit() {
                return Err(Error::Syntax);
            }
            digits += 1;
        }
        if digits == 0 {
            return Err(Error::Syntax);
        }
        // A long pasted value such as 1.000... must not overflow solely due to zero scale.
        let s = if point {
            s.trim_end_matches('0').trim_end_matches('.')
        } else {
            s
        };
        let mut num = 0u128;
        let mut den = 1u128;
        let mut point = false;
        for c in s.bytes() {
            if c == b'.' {
                point = true;
                continue;
            }
            num = num
                .checked_mul(10)
                .and_then(|n| n.checked_add((c - b'0') as u128))
                .ok_or(Error::Overflow)?;
            if point {
                den = den.checked_mul(10).ok_or(Error::Overflow)?;
            }
        }
        Self::new(num, den)
    }
}
impl FromStr for Ratio {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        Self::parse_decimal(s)
    }
}
impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}
// Continued-fraction comparison never multiplies the two denominators.
impl Ord for Ratio {
    fn cmp(&self, other: &Self) -> Ordering {
        let (mut a, mut b, mut c, mut d) = (self.num, self.den, other.num, other.den);
        let mut reverse = false;
        loop {
            let order = (a / b).cmp(&(c / d));
            if order != Ordering::Equal {
                return if reverse { order.reverse() } else { order };
            }
            let (r, s) = (a % b, c % d);
            if r == 0 || s == 0 {
                let order = r.cmp(&s);
                return if reverse { order.reverse() } else { order };
            }
            (a, b, c, d) = (b, r, d, s);
            reverse = !reverse;
        }
    }
}
impl PartialOrd for Ratio {
    fn partial_cmp(&self, rhs: &Self) -> Option<Ordering> {
        Some(self.cmp(rhs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimals_are_exact() {
        assert_eq!(
            Ratio::parse_decimal("11.0592").unwrap(),
            Ratio::new(6912, 625).unwrap()
        );
        assert_eq!(
            Ratio::parse_decimal("0.000001").unwrap(),
            Ratio::new(1, 1_000_000).unwrap()
        );
        for s in ["", ".", "NaN", "inf", "1,25", "1e3", "-1", "1.2.3"] {
            assert!(s.parse::<Ratio>().is_err(), "{s}");
        }
    }
    #[test]
    fn multiplication_cross_cancels() {
        let r = Ratio::new(u128::MAX, 2).unwrap();
        let s = Ratio::new(2, u128::MAX).unwrap();
        assert_eq!(r.checked_mul(s).unwrap(), Ratio::ONE);
        assert_eq!(
            Ratio::integer(u128::MAX).checked_mul(Ratio::integer(2)),
            Err(Error::Overflow)
        );
    }
    #[test]
    fn comparison_does_not_overflow() {
        assert!(Ratio::new(u128::MAX, u128::MAX - 1).unwrap() > Ratio::ONE);
        for a in 0..30 {
            for b in 1..30 {
                for c in 0..30 {
                    for d in 1..30 {
                        assert_eq!(
                            Ratio::new(a, b).unwrap().cmp(&Ratio::new(c, d).unwrap()),
                            (a * d).cmp(&(c * b))
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn zero_is_canonical() {
        assert_eq!(Ratio::new(0, 900).unwrap(), Ratio::ZERO);
        assert!(Ratio::new(1, 0).is_err());
    }
    #[test]
    fn decimal_trailing_zeros_do_not_consume_precision() {
        assert_eq!(
            Ratio::parse_decimal(&format!("1.{}", "0".repeat(39))).unwrap(),
            Ratio::ONE
        );
        assert_eq!(
            Ratio::parse_decimal(&format!(".{}", "0".repeat(63))).unwrap(),
            Ratio::ZERO
        );
        assert_eq!(
            Ratio::parse_decimal(&format!("11.0592{}", "0".repeat(40))).unwrap(),
            Ratio::new(6912, 625).unwrap()
        );
        assert_eq!(
            Ratio::parse_decimal(&format!("{}.0", u128::MAX)).unwrap(),
            Ratio::integer(u128::MAX)
        );
        for s in [".", "1..000", ".0.000", "1.00x00"] {
            assert_eq!(Ratio::parse_decimal(s), Err(Error::Syntax));
        }
        assert_eq!(
            Ratio::parse_decimal(&format!("1.{}", "0".repeat(63))),
            Err(Error::Syntax)
        );
    }
    #[test]
    fn subtraction_reduces_before_range_check() {
        let a = Ratio::new(u128::MAX - 1, 3).unwrap();
        let b = Ratio::new(u128::MAX - 1, 2).unwrap();
        let expected = Ratio::new(u128::MAX - 1, 6).unwrap();
        assert_eq!(a.abs_diff(b), Ok(expected));
        assert_eq!(b.abs_diff(a), Ok(expected));
        // The unreduced least-common denominator overflows, but the answer 1/6 fits.
        let g = (1u128 << 126) - 1;
        let a = Ratio::new(1, 2 * g).unwrap();
        let b = Ratio::new((g + 3) / 2, 3 * g).unwrap();
        assert_eq!(a.abs_diff(b), Ok(Ratio::new(1, 6).unwrap()));
    }
    #[test]
    fn subtraction_cancels_large_common_integer_parts() {
        let base = 1u128 << 63;
        let b = (1u128 << 63) - 1;
        let d = (1u128 << 63) - 3;
        let a = Ratio::new(base * b + 1, b).unwrap();
        let c = Ratio::new(base * d + 1, d).unwrap();
        assert_eq!(a.abs_diff(c), Ok(Ratio::new(2, b * d).unwrap()));
    }
    #[test]
    fn subtraction_still_rejects_unrepresentable_results() {
        let a = Ratio::new(1, u128::MAX).unwrap();
        let b = Ratio::new(1, u128::MAX - 1).unwrap();
        assert_eq!(a.abs_diff(b), Err(Error::Overflow));
        assert_eq!(
            Ratio::integer(u128::MAX).abs_diff(Ratio::new(1, 2).unwrap()),
            Err(Error::Overflow)
        );
    }
    #[test]
    fn wide_product_division_roundtrips_full_width() {
        let values = [
            1,
            2,
            3,
            (1u128 << 64) - 1,
            1u128 << 64,
            (1u128 << 127) - 1,
            1u128 << 127,
            u128::MAX - 1,
            u128::MAX,
        ];
        for a in values {
            for b in values {
                let product = Wide::product(a, b);
                let (quotient, remainder) = product.div_rem(a);
                assert_eq!(quotient, Wide { hi: 0, lo: b });
                assert_eq!(remainder, 0);
            }
        }
        assert_eq!(
            Wide::product(u128::MAX, u128::MAX),
            Wide {
                hi: u128::MAX - 1,
                lo: 1
            }
        );
    }
}
