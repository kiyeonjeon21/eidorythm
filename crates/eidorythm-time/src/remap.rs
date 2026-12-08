//! Offset and scale mapping between a parent timeline and a local one.

use crate::{Rational, TimeError, Timestamp};

/// An affine map from parent time to local time:
///
/// ```text
/// local = parent * scale + offset
/// ```
///
/// `offset` is the local time at parent time zero, and `scale` is how many
/// local seconds pass per parent second: 1 plays at normal speed, 2 twice as
/// fast, a negative scale plays backwards and 0 holds a single local time.
/// A layer that starts at parent time `s` and plays at speed `k` therefore has
/// `scale = k` and `offset = -s * k`.
///
/// This form (rather than `(parent - start) * scale`) is closed under
/// composition even when a scale is zero, so [`TimeRemap::then`] never has to
/// reject a pair of remaps for being unrepresentable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeRemap {
    offset: Timestamp,
    scale: Rational,
}

impl TimeRemap {
    /// The remap that leaves every time unchanged.
    pub const IDENTITY: Self = Self {
        offset: Timestamp::ZERO,
        scale: Rational::ONE,
    };

    /// Creates the remap `local = parent * scale + offset`.
    #[must_use]
    pub const fn new(offset: Timestamp, scale: Rational) -> Self {
        Self { offset, scale }
    }

    /// The local time at parent time zero.
    #[must_use]
    pub const fn offset(self) -> Timestamp {
        self.offset
    }

    /// Local seconds per parent second.
    #[must_use]
    pub const fn scale(self) -> Rational {
        self.scale
    }

    /// Maps a parent time to local time: `parent * scale + offset`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the exact result does not fit.
    pub fn apply(self, parent: Timestamp) -> Result<Timestamp, TimeError> {
        parent
            .as_rational()
            .checked_mul(self.scale)?
            .checked_add(self.offset.as_rational())
            .map(Timestamp::new)
    }

    /// Returns the remap that applies `self` first and then `inner`, so that
    /// `self.then(inner)?.apply(t)` equals `inner.apply(self.apply(t)?)` for
    /// every `t` where both sides succeed.
    ///
    /// Use it to go from a parent timeline through a nested composition:
    /// `self` maps parent time to the nested composition's time and `inner`
    /// maps that to the time of a layer inside it.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the combined offset or scale does not
    /// fit.
    pub fn then(self, inner: Self) -> Result<Self, TimeError> {
        // inner(self(t)) = (t * s1 + o1) * s2 + o2 = t * (s1 * s2) + (o1 * s2 + o2)
        let scale = self.scale.checked_mul(inner.scale)?;
        let offset = self
            .offset
            .as_rational()
            .checked_mul(inner.scale)?
            .checked_add(inner.offset.as_rational())?;
        Ok(Self::new(Timestamp::new(offset), scale))
    }

    /// Returns the remap from local time back to parent time:
    /// `parent = local * (1 / scale) - offset / scale`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::ZeroScale`] if the scale is zero, since every
    /// parent time then maps to the same local time, and
    /// [`TimeError::Overflow`] if the inverse offset or scale does not fit.
    pub fn inverse(self) -> Result<Self, TimeError> {
        if self.scale.is_zero() {
            return Err(TimeError::ZeroScale);
        }
        let scale = self.scale.checked_recip()?;
        let offset = self
            .offset
            .as_rational()
            .checked_neg()?
            .checked_mul(scale)?;
        Ok(Self::new(Timestamp::new(offset), scale))
    }
}

impl Default for TimeRemap {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(num: i64, den: i64) -> Rational {
        Rational::new(num, den).unwrap()
    }

    fn t(num: i64, den: i64) -> Timestamp {
        Timestamp::new(r(num, den))
    }

    #[test]
    fn identity_leaves_time_unchanged() {
        assert_eq!(TimeRemap::IDENTITY.apply(t(7, 3)), Ok(t(7, 3)));
        assert_eq!(TimeRemap::default(), TimeRemap::IDENTITY);
        assert_eq!(TimeRemap::IDENTITY.inverse(), Ok(TimeRemap::IDENTITY));
    }

    #[test]
    fn apply_uses_documented_formula() {
        // A layer starting at parent time 2 s and playing at double speed.
        let remap = TimeRemap::new(t(-4, 1), r(2, 1));
        assert_eq!(remap.apply(t(2, 1)), Ok(Timestamp::ZERO));
        assert_eq!(remap.apply(t(5, 2)), Ok(t(1, 1)));
        assert_eq!(remap.apply(t(1, 1)), Ok(t(-2, 1)));
    }

    #[test]
    fn composition_matches_sequential_application() {
        let outer = TimeRemap::new(t(-3, 2), r(1001, 1000));
        let inner = TimeRemap::new(t(1, 3), r(-1, 2));
        let composed = outer.then(inner).unwrap();
        for time in [t(0, 1), t(5, 2), t(-7, 3), t(1001, 30000)] {
            let sequential = inner.apply(outer.apply(time).unwrap());
            assert_eq!(composed.apply(time), sequential);
        }
    }

    #[test]
    fn composition_with_zero_scale_is_representable() {
        let hold = TimeRemap::new(t(5, 1), Rational::ZERO);
        let inner = TimeRemap::new(t(1, 1), r(3, 1));
        let composed = hold.then(inner).unwrap();
        assert_eq!(composed.apply(t(100, 1)), Ok(t(16, 1)));
        assert_eq!(composed.apply(t(-100, 1)), Ok(t(16, 1)));
    }

    #[test]
    fn inverse_undoes_apply() {
        let remap = TimeRemap::new(t(-4, 7), r(-30000, 1001));
        let inverse = remap.inverse().unwrap();
        for time in [t(0, 1), t(5, 2), t(-7, 3)] {
            assert_eq!(inverse.apply(remap.apply(time).unwrap()), Ok(time));
        }
        assert_eq!(remap.then(inverse), Ok(TimeRemap::IDENTITY));
        assert_eq!(inverse.then(remap), Ok(TimeRemap::IDENTITY));
    }

    #[test]
    fn zero_scale_has_no_inverse() {
        let hold = TimeRemap::new(t(1, 1), Rational::ZERO);
        assert_eq!(hold.inverse(), Err(TimeError::ZeroScale));
    }

    #[test]
    fn overflow_returns_error() {
        let remap = TimeRemap::new(Timestamp::from_secs(i64::MAX), Rational::ONE);
        assert_eq!(
            remap.apply(Timestamp::from_secs(1)),
            Err(TimeError::Overflow)
        );
        let fast = TimeRemap::new(Timestamp::ZERO, Rational::from_integer(i64::MAX));
        assert_eq!(fast.then(fast), Err(TimeError::Overflow));
        let min_scale = TimeRemap::new(Timestamp::ZERO, Rational::from_integer(i64::MIN));
        assert_eq!(min_scale.inverse(), Err(TimeError::Overflow));
    }
}
