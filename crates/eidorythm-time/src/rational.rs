//! Normalized integer rational numbers.

use core::cmp::Ordering;
use core::fmt;

use crate::TimeError;

/// An exact rational number `numer / denom` with 64-bit integer parts.
///
/// The representation is canonical, and every constructor and operation keeps
/// it that way:
///
/// - the denominator is positive,
/// - the numerator and denominator have no common factor other than 1,
/// - zero is stored as `0/1`.
///
/// Because equal values always have the same fields, the derived [`Eq`] and
/// [`Hash`] agree with numeric equality.
/// [`Ord`] compares by exact cross-multiplication in 128-bit integers.
///
/// Arithmetic is checked: each operation computes the exact result in 128-bit
/// integers, reduces it, and returns [`TimeError::Overflow`] if the reduced
/// result does not fit in `i64`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rational {
    num: i64,
    den: i64,
}

impl Rational {
    /// The value 0.
    pub const ZERO: Self = Self { num: 0, den: 1 };

    /// The value 1.
    pub const ONE: Self = Self { num: 1, den: 1 };

    /// Creates the rational `num / den` in lowest terms.
    ///
    /// The sign is moved to the numerator, so `Rational::new(1, -2)` equals
    /// `Rational::new(-1, 2)`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::ZeroDenominator`] if `den` is zero, and
    /// [`TimeError::Overflow`] if the normalized value does not fit, which only
    /// happens when moving the sign would negate `i64::MIN` (for example
    /// `Rational::new(1, i64::MIN)`).
    pub fn new(num: i64, den: i64) -> Result<Self, TimeError> {
        Self::from_i128(i128::from(num), i128::from(den))
    }

    /// Creates the rational `value / 1`.
    #[must_use]
    pub const fn from_integer(value: i64) -> Self {
        Self { num: value, den: 1 }
    }

    /// Wraps parts that the caller guarantees are already normalized.
    ///
    /// Used for constants and for results whose normalization follows from the
    /// inputs (such as the reciprocal of a positive reduced rational).
    pub(crate) const fn from_normalized(num: i64, den: i64) -> Self {
        Self { num, den }
    }

    /// Normalizes an exact 128-bit fraction and narrows it to `i64` parts.
    pub(crate) fn from_i128(num: i128, den: i128) -> Result<Self, TimeError> {
        if den == 0 {
            return Err(TimeError::ZeroDenominator);
        }
        let num_abs = num.unsigned_abs();
        let den_abs = den.unsigned_abs();
        // `den_abs` is nonzero, so the gcd is at least 1 and both divisions are
        // exact and cannot panic.
        let divisor = gcd(num_abs, den_abs);
        let num_abs = num_abs / divisor;
        let den_abs = den_abs / divisor;

        let negative = num_abs != 0 && ((num < 0) != (den < 0));
        let signed_num = if negative {
            0_i128.checked_sub_unsigned(num_abs)
        } else {
            i128::try_from(num_abs).ok()
        }
        .ok_or(TimeError::Overflow)?;

        let num = i64::try_from(signed_num).map_err(|_| TimeError::Overflow)?;
        let den = i64::try_from(den_abs).map_err(|_| TimeError::Overflow)?;
        Ok(Self { num, den })
    }

    /// The numerator in lowest terms; carries the sign.
    #[must_use]
    pub const fn numer(self) -> i64 {
        self.num
    }

    /// The denominator in lowest terms; always positive.
    #[must_use]
    pub const fn denom(self) -> i64 {
        self.den
    }

    /// Returns `true` if the value is zero.
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.num == 0
    }

    /// Returns `true` if the value is strictly greater than zero.
    #[must_use]
    pub const fn is_positive(self) -> bool {
        self.num > 0
    }

    /// Returns `true` if the value is strictly less than zero.
    #[must_use]
    pub const fn is_negative(self) -> bool {
        self.num < 0
    }

    /// Returns `self + rhs`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the reduced sum does not fit.
    pub fn checked_add(self, rhs: Self) -> Result<Self, TimeError> {
        let num = wide_mul(self.num, rhs.den)
            .checked_add(wide_mul(rhs.num, self.den))
            .ok_or(TimeError::Overflow)?;
        Self::from_i128(num, wide_mul(self.den, rhs.den))
    }

    /// Returns `self - rhs`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the reduced difference does not fit.
    pub fn checked_sub(self, rhs: Self) -> Result<Self, TimeError> {
        let num = wide_mul(self.num, rhs.den)
            .checked_sub(wide_mul(rhs.num, self.den))
            .ok_or(TimeError::Overflow)?;
        Self::from_i128(num, wide_mul(self.den, rhs.den))
    }

    /// Returns `self * rhs`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the reduced product does not fit.
    pub fn checked_mul(self, rhs: Self) -> Result<Self, TimeError> {
        Self::from_i128(wide_mul(self.num, rhs.num), wide_mul(self.den, rhs.den))
    }

    /// Returns `self / rhs`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::DivisionByZero`] if `rhs` is zero and
    /// [`TimeError::Overflow`] if the reduced quotient does not fit.
    pub fn checked_div(self, rhs: Self) -> Result<Self, TimeError> {
        if rhs.is_zero() {
            return Err(TimeError::DivisionByZero);
        }
        Self::from_i128(wide_mul(self.num, rhs.den), wide_mul(self.den, rhs.num))
    }

    /// Returns `-self`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the numerator is `i64::MIN`.
    pub fn checked_neg(self) -> Result<Self, TimeError> {
        let num = self.num.checked_neg().ok_or(TimeError::Overflow)?;
        Ok(Self { num, den: self.den })
    }

    /// Returns `1 / self`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::DivisionByZero`] if `self` is zero and
    /// [`TimeError::Overflow`] if the numerator is `i64::MIN`.
    pub fn checked_recip(self) -> Result<Self, TimeError> {
        Self::ONE.checked_div(self)
    }

    /// Converts the value to the nearest `f64` the division of its parts
    /// gives: the numerator and the denominator are each converted to `f64`
    /// and then divided.
    ///
    /// This is the one lossy exit from exact time.
    /// Both conversions round when a part needs more than 53 significant bits,
    /// so the result is close to the exact value but not always the closest
    /// `f64`, and different rationals can give the same `f64`.
    /// Keep time exact for as long as possible and convert only a final
    /// quantity, such as an interpolation parameter between 0 and 1.
    /// The result is always finite, because both parts fit in `i64` and the
    /// denominator is positive.
    #[must_use]
    pub fn to_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }

    /// Formats the value as an exact decimal string, such as `"2.5"` or
    /// `"-0.03125"`.
    ///
    /// Returns `None` when the value has no finite decimal expansion, which is
    /// the case exactly when the reduced denominator has a prime factor other
    /// than 2 or 5 (for example 1/3 or 1001/30000).
    /// Integers are written without a decimal point, and the output never has
    /// trailing fractional zeros.
    /// The result parses back to the same value with
    /// [`Rational::parse_decimal`].
    #[must_use]
    pub fn to_decimal_string(self) -> Option<String> {
        let mut rest = self.den.unsigned_abs();
        while rest.is_multiple_of(2) {
            rest /= 2;
        }
        while rest.is_multiple_of(5) {
            rest /= 5;
        }
        if rest != 1 {
            return None;
        }

        // Long division in u128: the remainder stays below the denominator,
        // which is below 2^63, so multiplying it by 10 cannot overflow, and the
        // loop ends after at most 63 digits because the denominator is
        // 2^a * 5^b.
        let den = u128::from(self.den.unsigned_abs());
        let magnitude = u128::from(self.num.unsigned_abs());
        let mut out = String::new();
        if self.is_negative() {
            out.push('-');
        }
        out.push_str(&(magnitude / den).to_string());
        let mut remainder = magnitude % den;
        if remainder != 0 {
            out.push('.');
        }
        while remainder != 0 {
            remainder = remainder.checked_mul(10)?;
            let digit = u32::try_from(remainder / den).ok()?;
            out.push(char::from_digit(digit, 10)?);
            remainder %= den;
        }
        Some(out)
    }
}

/// Multiplies two `i64` values exactly in `i128`.
///
/// This cannot overflow: `|a * b| <= 2^63 * 2^63 = 2^126 < i128::MAX`.
pub(crate) fn wide_mul(a: i64, b: i64) -> i128 {
    i128::from(a) * i128::from(b)
}

/// Greatest common divisor by Euclid's algorithm; `gcd(0, 0) == 0`.
fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Default for Rational {
    fn default() -> Self {
        Self::ZERO
    }
}

impl From<i64> for Rational {
    fn from(value: i64) -> Self {
        Self::from_integer(value)
    }
}

impl Ord for Rational {
    fn cmp(&self, other: &Self) -> Ordering {
        // Both denominators are positive, so cross-multiplying preserves order.
        wide_mul(self.num, other.den).cmp(&wide_mul(other.num, self.den))
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Writes `num` for integers and `num/den` otherwise, for example `5/2`.
impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

impl fmt::Debug for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Rational({}/{})", self.num, self.den)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    use super::*;

    fn r(num: i64, den: i64) -> Rational {
        Rational::new(num, den).unwrap()
    }

    fn hash_of(value: Rational) -> u64 {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }

    #[test]
    fn new_reduces_and_moves_sign_to_numerator() {
        let value = r(6, -4);
        assert_eq!((value.numer(), value.denom()), (-3, 2));
        let value = r(-6, -4);
        assert_eq!((value.numer(), value.denom()), (3, 2));
    }

    #[test]
    fn zero_is_canonical() {
        for den in [1, -1, 7, -7, i64::MAX, i64::MIN] {
            assert_eq!(r(0, den), Rational::ZERO);
            assert_eq!(r(0, den).denom(), 1);
        }
    }

    #[test]
    fn zero_denominator_is_rejected() {
        assert_eq!(Rational::new(1, 0), Err(TimeError::ZeroDenominator));
        assert_eq!(Rational::new(0, 0), Err(TimeError::ZeroDenominator));
    }

    #[test]
    fn equal_values_are_eq_and_hash_equal() {
        let a = r(1, 2);
        let b = r(500, 1000);
        let c = r(-7, -14);
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert_eq!(hash_of(a), hash_of(b));
        assert_eq!(hash_of(a), hash_of(c));
    }

    #[test]
    fn i64_min_edge_cases_do_not_panic() {
        let min = r(i64::MIN, 1);
        assert_eq!(min.numer(), i64::MIN);
        assert_eq!(Rational::new(i64::MIN, -1), Err(TimeError::Overflow));
        assert_eq!(Rational::new(1, i64::MIN), Err(TimeError::Overflow));
        assert_eq!(r(i64::MIN, i64::MIN), Rational::ONE);
        assert_eq!(r(2, i64::MIN), r(-1, 1 << 62));
        assert_eq!(r(i64::MIN, 2), r(-(1 << 62), 1));
        assert_eq!(min.checked_neg(), Err(TimeError::Overflow));
        assert_eq!(min.checked_recip(), Err(TimeError::Overflow));
        assert_eq!(min.checked_mul(r(-1, 1)), Err(TimeError::Overflow));
        assert_eq!(min.checked_div(r(-1, 1)), Err(TimeError::Overflow));
        assert_eq!(min.checked_sub(Rational::ONE), Err(TimeError::Overflow));
        assert_eq!(min.checked_add(min), Err(TimeError::Overflow));
        assert_eq!(min.checked_mul(min), Err(TimeError::Overflow));
        assert_eq!(min.checked_add(Rational::ONE), Ok(r(i64::MIN + 1, 1)));
    }

    #[test]
    fn i64_max_overflow_returns_error() {
        let max = r(i64::MAX, 1);
        assert_eq!(max.checked_add(Rational::ONE), Err(TimeError::Overflow));
        assert_eq!(max.checked_mul(r(2, 1)), Err(TimeError::Overflow));
        assert_eq!(max.checked_add(r(1, 2)), Err(TimeError::Overflow));
        assert_eq!(max.checked_neg(), Ok(r(-i64::MAX, 1)));
        // Coprime denominators near the limit make the product denominator overflow.
        let a = r(1, i64::MAX);
        let b = r(1, i64::MAX - 1);
        assert_eq!(a.checked_add(b), Err(TimeError::Overflow));
        assert_eq!(a.checked_mul(b), Err(TimeError::Overflow));
    }

    #[test]
    fn arithmetic_is_exact_and_reduced() {
        assert_eq!(r(1, 6).checked_add(r(1, 3)), Ok(r(1, 2)));
        assert_eq!(r(1, 2).checked_sub(r(3, 4)), Ok(r(-1, 4)));
        assert_eq!(r(2, 3).checked_mul(r(9, 4)), Ok(r(3, 2)));
        assert_eq!(r(2, 3).checked_div(r(-4, 9)), Ok(r(-3, 2)));
        assert_eq!(r(-2, 3).checked_neg(), Ok(r(2, 3)));
        assert_eq!(r(-2, 3).checked_recip(), Ok(r(-3, 2)));
        // Large intermediates that reduce back into range succeed.
        let big = r(i64::MAX, 3);
        assert_eq!(big.checked_mul(r(3, i64::MAX)), Ok(Rational::ONE));
        assert_eq!(big.checked_sub(big), Ok(Rational::ZERO));
    }

    #[test]
    fn division_by_zero_is_an_error() {
        assert_eq!(
            r(1, 2).checked_div(Rational::ZERO),
            Err(TimeError::DivisionByZero)
        );
        assert_eq!(
            Rational::ZERO.checked_recip(),
            Err(TimeError::DivisionByZero)
        );
    }

    #[test]
    fn ordering_is_numeric() {
        assert!(r(1, 3) < r(1, 2));
        assert!(r(-1, 2) < r(-1, 3));
        // 1 + 1/(MAX - 1) < 1 + 1/(MAX - 2): differs only far beyond floating point precision.
        assert!(r(i64::MAX, i64::MAX - 1) < r(i64::MAX - 1, i64::MAX - 2));
        assert!(r(i64::MIN, 1) < r(i64::MIN + 1, 1));
        assert!(r(i64::MAX - 1, i64::MAX) < Rational::ONE);
        assert_eq!(r(2, 4).cmp(&r(1, 2)), Ordering::Equal);
    }

    #[test]
    fn display_uses_integer_or_fraction_form() {
        assert_eq!(r(4, 2).to_string(), "2");
        assert_eq!(r(-5, 2).to_string(), "-5/2");
        assert_eq!(r(30000, 1001).to_string(), "30000/1001");
    }

    #[test]
    fn to_f64_divides_the_parts() {
        assert_eq!(r(1, 4).to_f64().to_bits(), 0.25_f64.to_bits());
        assert_eq!(r(-5, 2).to_f64().to_bits(), (-2.5_f64).to_bits());
        assert_eq!(Rational::ZERO.to_f64().to_bits(), 0.0_f64.to_bits());
        assert_eq!(r(7, 1).to_f64().to_bits(), 7.0_f64.to_bits());
        assert_eq!(r(1, 3).to_f64().to_bits(), (1.0_f64 / 3.0).to_bits());
        assert_eq!(
            r(1001, 30000).to_f64().to_bits(),
            (1001.0_f64 / 30000.0).to_bits()
        );
        // Parts beyond 53 bits round, but the result stays finite and close.
        let near_one = r(i64::MAX - 1, i64::MAX);
        assert_eq!(near_one.to_f64().to_bits(), 1.0_f64.to_bits());
        assert_eq!(
            r(i64::MIN, 1).to_f64().to_bits(),
            (-(2.0_f64.powi(63))).to_bits()
        );
        assert!(r(1, i64::MAX).to_f64() > 0.0);
    }

    #[test]
    fn decimal_string_is_exact_when_finite() {
        assert_eq!(r(5, 2).to_decimal_string().as_deref(), Some("2.5"));
        assert_eq!(r(-1, 32).to_decimal_string().as_deref(), Some("-0.03125"));
        assert_eq!(r(7, 1).to_decimal_string().as_deref(), Some("7"));
        assert_eq!(Rational::ZERO.to_decimal_string().as_deref(), Some("0"));
        assert_eq!(
            r(i64::MIN, 1 << 62).to_decimal_string().as_deref(),
            Some("-2")
        );
        assert_eq!(
            r(1, 1 << 62).to_decimal_string().as_deref(),
            Some("0.00000000000000000021684043449710088680149056017398834228515625")
        );
        assert_eq!(r(1, 3).to_decimal_string(), None);
        assert_eq!(r(1001, 30000).to_decimal_string(), None);
    }
}
