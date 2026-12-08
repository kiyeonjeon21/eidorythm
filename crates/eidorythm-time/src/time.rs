//! Timestamps and durations measured in exact rational seconds.

use core::fmt;

use crate::{Rational, TimeError};

/// A point in time, in exact rational seconds.
///
/// Timestamps may be negative, for example a parent time before a nested
/// composition starts.
/// The zero point is whatever the owning timeline defines; [`TimeRemap`]
/// converts between timelines.
///
/// [`TimeRemap`]: crate::TimeRemap
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timestamp(Rational);

/// A signed length of time, in exact rational seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Duration(Rational);

impl Timestamp {
    /// Time zero.
    pub const ZERO: Self = Self(Rational::ZERO);

    /// Creates a timestamp `seconds` after time zero.
    #[must_use]
    pub const fn new(seconds: Rational) -> Self {
        Self(seconds)
    }

    /// Creates a timestamp at a whole number of seconds.
    #[must_use]
    pub const fn from_secs(seconds: i64) -> Self {
        Self(Rational::from_integer(seconds))
    }

    /// The timestamp in seconds since time zero.
    #[must_use]
    pub const fn as_rational(self) -> Rational {
        self.0
    }

    /// Returns `self + duration`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the exact result does not fit.
    pub fn checked_add(self, duration: Duration) -> Result<Self, TimeError> {
        self.0.checked_add(duration.0).map(Self)
    }

    /// Returns `self - duration`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the exact result does not fit.
    pub fn checked_sub(self, duration: Duration) -> Result<Self, TimeError> {
        self.0.checked_sub(duration.0).map(Self)
    }

    /// Returns the signed duration `self - earlier`, which is negative when
    /// `earlier` is in fact after `self`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the exact result does not fit.
    pub fn checked_duration_since(self, earlier: Self) -> Result<Duration, TimeError> {
        self.0.checked_sub(earlier.0).map(Duration)
    }
}

impl Duration {
    /// The zero-length duration.
    pub const ZERO: Self = Self(Rational::ZERO);

    /// Creates a duration of `seconds`.
    #[must_use]
    pub const fn new(seconds: Rational) -> Self {
        Self(seconds)
    }

    /// Creates a duration of a whole number of seconds.
    #[must_use]
    pub const fn from_secs(seconds: i64) -> Self {
        Self(Rational::from_integer(seconds))
    }

    /// The duration in seconds.
    #[must_use]
    pub const fn as_rational(self) -> Rational {
        self.0
    }

    /// Returns `true` if the duration is zero.
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0.is_zero()
    }

    /// Returns `true` if the duration is less than zero.
    #[must_use]
    pub const fn is_negative(self) -> bool {
        self.0.is_negative()
    }

    /// Returns `self + rhs`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the exact result does not fit.
    pub fn checked_add(self, rhs: Self) -> Result<Self, TimeError> {
        self.0.checked_add(rhs.0).map(Self)
    }

    /// Returns `self - rhs`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the exact result does not fit.
    pub fn checked_sub(self, rhs: Self) -> Result<Self, TimeError> {
        self.0.checked_sub(rhs.0).map(Self)
    }

    /// Returns `-self`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the numerator is `i64::MIN`.
    pub fn checked_neg(self) -> Result<Self, TimeError> {
        self.0.checked_neg().map(Self)
    }

    /// Returns the duration scaled by `factor`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the exact result does not fit.
    pub fn checked_mul(self, factor: Rational) -> Result<Self, TimeError> {
        self.0.checked_mul(factor).map(Self)
    }

    /// Returns the duration divided by `divisor`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::DivisionByZero`] if `divisor` is zero and
    /// [`TimeError::Overflow`] if the exact result does not fit.
    pub fn checked_div(self, divisor: Rational) -> Result<Self, TimeError> {
        self.0.checked_div(divisor).map(Self)
    }
}

impl From<Rational> for Timestamp {
    fn from(seconds: Rational) -> Self {
        Self(seconds)
    }
}

impl From<Rational> for Duration {
    fn from(seconds: Rational) -> Self {
        Self(seconds)
    }
}

/// Writes the seconds the same way as [`Rational`], for example `5/2`.
impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// Writes the seconds the same way as [`Rational`], for example `5/2`.
impl fmt::Display for Duration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(num: i64, den: i64) -> Rational {
        Rational::new(num, den).unwrap()
    }

    #[test]
    fn timestamp_duration_arithmetic_is_exact() {
        let t = Timestamp::new(r(1, 3));
        let d = Duration::new(r(1, 6));
        assert_eq!(t.checked_add(d), Ok(Timestamp::new(r(1, 2))));
        assert_eq!(t.checked_sub(d), Ok(Timestamp::new(r(1, 6))));
        assert_eq!(
            Timestamp::from_secs(1).checked_duration_since(Timestamp::new(r(5, 2))),
            Ok(Duration::new(r(-3, 2)))
        );
        assert_eq!(d.checked_mul(r(3, 1)), Ok(Duration::new(r(1, 2))));
        assert_eq!(d.checked_div(r(1, 2)), Ok(Duration::new(r(1, 3))));
        assert_eq!(d.checked_neg(), Ok(Duration::new(r(-1, 6))));
        assert_eq!(d.checked_add(d), Ok(Duration::new(r(1, 3))));
        assert_eq!(d.checked_sub(d), Ok(Duration::ZERO));
    }

    #[test]
    fn overflow_returns_error() {
        let late = Timestamp::from_secs(i64::MAX);
        assert_eq!(
            late.checked_add(Duration::from_secs(1)),
            Err(TimeError::Overflow)
        );
        assert_eq!(
            Timestamp::from_secs(i64::MIN).checked_duration_since(Timestamp::from_secs(1)),
            Err(TimeError::Overflow)
        );
        assert_eq!(
            Duration::from_secs(i64::MIN).checked_neg(),
            Err(TimeError::Overflow)
        );
        assert_eq!(
            Duration::from_secs(1).checked_div(Rational::ZERO),
            Err(TimeError::DivisionByZero)
        );
    }

    #[test]
    fn default_is_zero() {
        assert_eq!(Timestamp::default(), Timestamp::ZERO);
        assert_eq!(Duration::default(), Duration::ZERO);
        assert!(Duration::default().is_zero());
    }
}
