//! Exact parsing of decimal and fraction literals, using integer arithmetic
//! only.

use core::str::FromStr;

use crate::rational::wide_mul;
use crate::{Duration, ParseErrorKind, Rational, TimeError, Timestamp};

impl Rational {
    /// Parses a decimal literal such as `"2.5"`, `"-0.04"` or `"+12"` into the
    /// exact rational it denotes.
    ///
    /// The accepted grammar is `[+|-] digits [. digits]`, where `digits` is one
    /// or more ASCII digits:
    ///
    /// - both the integer part and, when a decimal point is present, the
    ///   fractional part need at least one digit, so `"."`, `".5"` and `"1."`
    ///   are rejected;
    /// - no whitespace, exponent (`"1e3"`), digit separator or second decimal
    ///   point is accepted;
    /// - leading zeros and trailing fractional zeros are allowed.
    ///
    /// The value is computed with checked integer arithmetic only, so `"2.5"`
    /// is exactly `5/2` and no floating point value is involved.
    /// The integer part is accumulated in 128-bit integers, and the fractional
    /// digits are folded from the right as reduced rationals
    /// (`x = (digit + x) / 10`).
    /// Each partial value `0.d_j...d_k` has a reduced denominator that divides
    /// the final one, so a literal is accepted exactly when its reduced value
    /// fits, however many digits it has; in particular every output of
    /// [`Rational::to_decimal_string`] parses back.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Parse`] with a [`ParseErrorKind`] describing the
    /// first problem, including [`ParseErrorKind::Overflow`] when the reduced
    /// value does not fit in `i64` parts.
    pub fn parse_decimal(input: &str) -> Result<Self, TimeError> {
        if input.is_empty() {
            return Err(ParseErrorKind::Empty.into());
        }
        let (negative, sign_len, body) = split_sign(input);
        let (int_digits, frac_digits) = match body.split_once('.') {
            Some((int_digits, frac_digits)) => (int_digits, Some(frac_digits)),
            None => (body, None),
        };
        check_digits(int_digits, sign_len)?;
        if let Some(frac_digits) = frac_digits {
            // The fractional part starts after the integer digits and the point.
            check_digits(frac_digits, sign_len + int_digits.len() + 1)?;
        }
        if int_digits.is_empty() {
            return Err(ParseErrorKind::MissingIntegerDigits.into());
        }
        if frac_digits == Some("") {
            return Err(ParseErrorKind::MissingFractionDigits.into());
        }

        let fraction = fold_fraction(frac_digits.unwrap_or_default()).map_err(as_parse_error)?;
        // |integer| <= 2^63 whenever the result fits and the denominator is
        // below 2^63, so the checked product overflows only for values that
        // would not fit anyway.
        let magnitude = accumulate_digits(0, int_digits)?
            .checked_mul(i128::from(fraction.denom()))
            .and_then(|scaled| scaled.checked_add(i128::from(fraction.numer())))
            .ok_or(ParseErrorKind::Overflow)?;
        finish(negative, magnitude, i128::from(fraction.denom()))
    }
}

/// The value `0.digits` as a reduced rational in `[0, 1)`.
///
/// Folding from the last digit keeps every partial value's denominator a
/// divisor of the final denominator, so this overflows only when the result
/// itself does not fit.
/// Each step computes `(digit + x) / 10` as one 128-bit fraction, because the
/// unreduced `digit + x` alone can exceed `i64` even when `x` and the step's
/// result both fit.
fn fold_fraction(digits: &str) -> Result<Rational, TimeError> {
    let mut fraction = Rational::ZERO;
    for byte in digits.bytes().rev() {
        debug_assert!(byte.is_ascii_digit(), "digits were not checked");
        let digit = i64::from(byte.wrapping_sub(b'0'));
        let numerator = wide_mul(digit, fraction.denom())
            .checked_add(i128::from(fraction.numer()))
            .ok_or(TimeError::Overflow)?;
        fraction = Rational::from_i128(numerator, wide_mul(fraction.denom(), 10))?;
    }
    Ok(fraction)
}

/// Parses either a decimal literal (see [`Rational::parse_decimal`]) or a
/// fraction `[+|-] digits / digits` such as `"30000/1001"`, which is the form
/// [`Rational`]'s `Display` writes.
///
/// A fraction with a zero denominator is rejected with
/// [`TimeError::ZeroDenominator`].
impl FromStr for Rational {
    type Err = TimeError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let Some((num_part, den_part)) = input.split_once('/') else {
            return Self::parse_decimal(input);
        };
        let (negative, sign_len, num_digits) = split_sign(num_part);
        check_digits(num_digits, sign_len)?;
        let den_offset = num_part.len() + 1;
        check_digits(den_part, den_offset)?;
        if num_digits.is_empty() {
            return Err(ParseErrorKind::MissingIntegerDigits.into());
        }
        if den_part.is_empty() {
            return Err(ParseErrorKind::MissingDenominatorDigits.into());
        }
        finish(
            negative,
            accumulate_digits(0, num_digits)?,
            accumulate_digits(0, den_part)?,
        )
    }
}

/// Parses seconds with [`Rational`]'s `FromStr`, so `"2.5"` is exactly 5/2 s.
impl FromStr for Timestamp {
    type Err = TimeError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        input.parse().map(Self::new)
    }
}

/// Parses seconds with [`Rational`]'s `FromStr`, so `"2.5"` is exactly 5/2 s.
impl FromStr for Duration {
    type Err = TimeError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        input.parse().map(Self::new)
    }
}

/// Splits an optional leading `+` or `-` from `input`.
///
/// Returns whether the sign was `-`, the byte length of the sign and the rest.
fn split_sign(input: &str) -> (bool, usize, &str) {
    if let Some(rest) = input.strip_prefix('-') {
        (true, 1, rest)
    } else if let Some(rest) = input.strip_prefix('+') {
        (false, 1, rest)
    } else {
        (false, 0, input)
    }
}

/// Rejects the first character of `digits` that is not an ASCII digit,
/// reporting its byte offset as `offset` plus its position in `digits`.
fn check_digits(digits: &str, offset: usize) -> Result<(), TimeError> {
    match digits.char_indices().find(|(_, c)| !c.is_ascii_digit()) {
        Some((index, character)) => Err(ParseErrorKind::InvalidCharacter {
            index: offset + index,
            character,
        }
        .into()),
        None => Ok(()),
    }
}

/// Appends the decimal `digits` to `acc` with checked integer arithmetic.
///
/// Callers run [`check_digits`] first so that a bad character is reported
/// before an overflow; this function only sees ASCII digits.
fn accumulate_digits(mut acc: i128, digits: &str) -> Result<i128, TimeError> {
    for byte in digits.bytes() {
        debug_assert!(byte.is_ascii_digit(), "digits were not checked");
        let digit = i128::from(byte.wrapping_sub(b'0'));
        acc = acc
            .checked_mul(10)
            .and_then(|acc| acc.checked_add(digit))
            .ok_or(ParseErrorKind::Overflow)?;
    }
    Ok(acc)
}

/// Applies the sign and builds the reduced rational, reporting a value that
/// does not fit as a parse overflow.
fn finish(negative: bool, magnitude: i128, denominator: i128) -> Result<Rational, TimeError> {
    let numerator = if negative {
        magnitude.checked_neg().ok_or(ParseErrorKind::Overflow)?
    } else {
        magnitude
    };
    Rational::from_i128(numerator, denominator).map_err(as_parse_error)
}

/// Reports an arithmetic overflow while parsing as an overflowing literal.
fn as_parse_error(error: TimeError) -> TimeError {
    match error {
        TimeError::Overflow => ParseErrorKind::Overflow.into(),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(num: i64, den: i64) -> Rational {
        Rational::new(num, den).unwrap()
    }

    fn parse_error(kind: ParseErrorKind) -> TimeError {
        TimeError::Parse { kind }
    }

    fn invalid(index: usize, character: char) -> TimeError {
        parse_error(ParseErrorKind::InvalidCharacter { index, character })
    }

    #[test]
    fn parse_two_point_five_is_five_halves() {
        assert_eq!(Rational::parse_decimal("2.5"), Ok(r(5, 2)));
        assert_eq!("2.5".parse::<Rational>(), Ok(r(5, 2)));
        assert_eq!("2.5".parse::<Timestamp>(), Ok(Timestamp::new(r(5, 2))));
        assert_eq!("2.5".parse::<Duration>(), Ok(Duration::new(r(5, 2))));
    }

    #[test]
    fn parses_signed_and_padded_decimals() {
        assert_eq!(Rational::parse_decimal("0"), Ok(Rational::ZERO));
        assert_eq!(Rational::parse_decimal("-0.0"), Ok(Rational::ZERO));
        assert_eq!(Rational::parse_decimal("+12"), Ok(r(12, 1)));
        assert_eq!(Rational::parse_decimal("-0.04"), Ok(r(-1, 25)));
        assert_eq!(Rational::parse_decimal("007.500"), Ok(r(15, 2)));
        assert_eq!(Rational::parse_decimal("1.001"), Ok(r(1001, 1000)));
        assert_eq!(
            Rational::parse_decimal("0.50000000000000000000000000000000000000000000"),
            Ok(r(1, 2))
        );
    }

    #[test]
    fn parses_i64_limits_exactly() {
        assert_eq!(
            Rational::parse_decimal("9223372036854775807"),
            Ok(r(i64::MAX, 1))
        );
        assert_eq!(
            Rational::parse_decimal("-9223372036854775808"),
            Ok(r(i64::MIN, 1))
        );
        assert_eq!(
            Rational::parse_decimal("0.000000000000000001"),
            Ok(r(1, 1_000_000_000_000_000_000))
        );
    }

    #[test]
    fn parses_long_literals_whose_reduced_value_fits() {
        // 2^-62 has 62 fractional digits, far more than 128-bit integers hold.
        assert_eq!(
            Rational::parse_decimal(
                "0.00000000000000000021684043449710088680149056017398834228515625"
            ),
            Ok(r(1, 1 << 62))
        );
        // i64::MAX / 2^28 has 47 significant digits.
        // -(2 - 2^-62): folding its fraction passes through 9 + x > i64::MAX / 2^62.
        for value in [r(i64::MAX, 1 << 28), r(-i64::MAX, 1 << 62)] {
            let decimal = value.to_decimal_string().unwrap();
            assert_eq!(Rational::parse_decimal(&decimal), Ok(value), "{decimal}");
        }
        let padded = format!("{}1.5{}", "0".repeat(100), "0".repeat(100));
        assert_eq!(Rational::parse_decimal(&padded), Ok(r(3, 2)));
    }

    #[test]
    fn rejects_malformed_decimals() {
        let missing_int = parse_error(ParseErrorKind::MissingIntegerDigits);
        let missing_frac = parse_error(ParseErrorKind::MissingFractionDigits);
        assert_eq!(
            Rational::parse_decimal(""),
            Err(parse_error(ParseErrorKind::Empty))
        );
        assert_eq!(Rational::parse_decimal("."), Err(missing_int));
        assert_eq!(Rational::parse_decimal(".5"), Err(missing_int));
        assert_eq!(Rational::parse_decimal("-"), Err(missing_int));
        assert_eq!(Rational::parse_decimal("+.5"), Err(missing_int));
        assert_eq!(Rational::parse_decimal("1."), Err(missing_frac));
        assert_eq!(Rational::parse_decimal("abc"), Err(invalid(0, 'a')));
        assert_eq!(Rational::parse_decimal("1.2.3"), Err(invalid(3, '.')));
        assert_eq!(Rational::parse_decimal("1e3"), Err(invalid(1, 'e')));
        assert_eq!(Rational::parse_decimal("2.5e1"), Err(invalid(3, 'e')));
        assert_eq!(Rational::parse_decimal(" 1"), Err(invalid(0, ' ')));
        assert_eq!(Rational::parse_decimal("1 "), Err(invalid(1, ' ')));
        assert_eq!(Rational::parse_decimal("--1"), Err(invalid(1, '-')));
        assert_eq!(Rational::parse_decimal("+-1"), Err(invalid(1, '-')));
        assert_eq!(Rational::parse_decimal("1_000"), Err(invalid(1, '_')));
        assert_eq!(Rational::parse_decimal("1/2"), Err(invalid(1, '/')));
        assert_eq!(Rational::parse_decimal("٣"), Err(invalid(0, '٣')));
        assert_eq!(Rational::parse_decimal("inf"), Err(invalid(0, 'i')));
        assert_eq!(Rational::parse_decimal("NaN"), Err(invalid(0, 'N')));
    }

    #[test]
    fn rejects_overflowing_literals() {
        let overflow = parse_error(ParseErrorKind::Overflow);
        assert_eq!(
            Rational::parse_decimal("9223372036854775808"),
            Err(overflow)
        );
        assert_eq!(
            Rational::parse_decimal("-9223372036854775809"),
            Err(overflow)
        );
        assert_eq!(Rational::parse_decimal(&"9".repeat(40)), Err(overflow));
        assert_eq!(Rational::parse_decimal(&"9".repeat(4000)), Err(overflow));
        // 10^-19 needs a denominator above i64::MAX.
        assert_eq!(
            Rational::parse_decimal("0.0000000000000000001"),
            Err(overflow)
        );
        assert_eq!(
            Rational::parse_decimal(&format!("0.{}1", "0".repeat(60))),
            Err(overflow)
        );
        assert_eq!("1/99999999999999999999".parse::<Rational>(), Err(overflow));
    }

    #[test]
    fn parses_fractions() {
        assert_eq!("30000/1001".parse::<Rational>(), Ok(r(30000, 1001)));
        assert_eq!("-6/4".parse::<Rational>(), Ok(r(-3, 2)));
        assert_eq!("+6/4".parse::<Rational>(), Ok(r(3, 2)));
        assert_eq!("1/0".parse::<Rational>(), Err(TimeError::ZeroDenominator));
        assert_eq!(
            "/2".parse::<Rational>(),
            Err(parse_error(ParseErrorKind::MissingIntegerDigits))
        );
        assert_eq!(
            "1/".parse::<Rational>(),
            Err(parse_error(ParseErrorKind::MissingDenominatorDigits))
        );
        assert_eq!("1/-2".parse::<Rational>(), Err(invalid(2, '-')));
        assert_eq!("1/2/3".parse::<Rational>(), Err(invalid(3, '/')));
        assert_eq!("1.5/2".parse::<Rational>(), Err(invalid(1, '.')));
    }

    #[test]
    fn display_and_decimal_output_parse_back() {
        for value in [
            r(5, 2),
            r(-30000, 1001),
            r(i64::MIN, 1),
            r(1, i64::MAX),
            Rational::ZERO,
        ] {
            assert_eq!(value.to_string().parse::<Rational>(), Ok(value));
            if let Some(decimal) = value.to_decimal_string() {
                assert_eq!(Rational::parse_decimal(&decimal), Ok(value));
            }
        }
    }
}
