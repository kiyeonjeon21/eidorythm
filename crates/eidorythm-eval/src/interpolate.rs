//! Sampling an [`Animatable`] property at a local time.

use eidorythm_scene::{Animatable, Color, Size, Vec2};
use eidorythm_time::{TimeError, Timestamp};

use crate::easing;

/// A property value that can be blended between two keyframes.
pub(crate) trait Lerp: Copy {
    /// The value `weight` of the way from `self` to `other`.
    ///
    /// A weight of exactly 0 returns `self` unchanged.
    fn lerp(self, other: Self, weight: f64) -> Self;

    /// Whether every number in the value is finite.
    fn is_finite(self) -> bool;
}

impl Lerp for f64 {
    fn lerp(self, other: Self, weight: f64) -> Self {
        if weight == 0.0 {
            return self;
        }
        // The weighted sum cannot overflow for finite values and a weight in
        // [0, 1], unlike `self + (other - self) * weight`.
        let value = (1.0 - weight) * self + weight * other;
        if (0.0..=1.0).contains(&weight) {
            // Rounding must not carry the value past either end. Written with
            // comparisons rather than `clamp`, which panics on NaN bounds.
            let (low, high) = (self.min(other), self.max(other));
            if value < low {
                return low;
            }
            if value > high {
                return high;
            }
        }
        value
    }

    fn is_finite(self) -> bool {
        f64::is_finite(self)
    }
}

impl Lerp for Vec2 {
    fn lerp(self, other: Self, weight: f64) -> Self {
        Self {
            x: self.x.lerp(other.x, weight),
            y: self.y.lerp(other.y, weight),
        }
    }

    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Lerp for Size {
    fn lerp(self, other: Self, weight: f64) -> Self {
        Self {
            width: self.width.lerp(other.width, weight),
            height: self.height.lerp(other.height, weight),
        }
    }

    fn is_finite(self) -> bool {
        self.width.is_finite() && self.height.is_finite()
    }
}

impl Lerp for Color {
    /// Blends each channel separately, in sRGB with straight alpha.
    fn lerp(self, other: Self, weight: f64) -> Self {
        Self {
            r: self.r.lerp(other.r, weight),
            g: self.g.lerp(other.g, weight),
            b: self.b.lerp(other.b, weight),
            a: self.a.lerp(other.a, weight),
        }
    }

    fn is_finite(self) -> bool {
        self.r.is_finite() && self.g.is_finite() && self.b.is_finite() && self.a.is_finite()
    }
}

/// Why a property could not be sampled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SampleError {
    /// The property is keyframed but has no keyframes.
    Empty,
    /// An exact time computation failed.
    Time(TimeError),
}

/// The value of `property` at local time `time`.
///
/// - A static value is returned as is.
/// - At or before the first keyframe's time, the first keyframe's value.
/// - At or after the last keyframe's time, the last keyframe's value.
/// - Exactly at a keyframe's time, that keyframe's value, bit for bit.
/// - Otherwise between keyframe `k` and `k + 1`, with
///   `u = (time - t_k) / (t_k+1 - t_k)` computed exactly and converted to
///   `f64` once, the value is blended by the easing of keyframe `k`.
///
/// Keyframe `k` is the last one whose time is at or before `time`, so even an
/// unsorted list gives a span of positive length and never divides by zero.
pub(crate) fn sample<T: Lerp>(property: &Animatable<T>, time: Timestamp) -> Result<T, SampleError> {
    let keyframes = match property {
        Animatable::Static(value) => return Ok(*value),
        Animatable::Keyframes(keyframes) => keyframes,
    };
    let (Some(first), Some(last)) = (keyframes.first(), keyframes.last()) else {
        return Err(SampleError::Empty);
    };
    if time <= first.time {
        return Ok(first.value);
    }
    if time >= last.time {
        return Ok(last.value);
    }
    for pair in keyframes.windows(2).rev() {
        let [current, next] = pair else {
            continue;
        };
        if current.time > time {
            continue;
        }
        if current.time == time {
            return Ok(current.value);
        }
        let elapsed = time.checked_duration_since(current.time);
        let span = next.time.checked_duration_since(current.time);
        let u = elapsed
            .and_then(|elapsed| {
                span.and_then(|span| elapsed.as_rational().checked_div(span.as_rational()))
            })
            .map_err(SampleError::Time)?;
        // The one place a time-derived quantity becomes a float.
        let weight = easing::weight(current.easing, u.to_f64());
        return Ok(current.value.lerp(next.value, weight));
    }
    // Unreachable: the first keyframe is before `time`, so some window starts
    // at or before it. Holding the first value keeps this total.
    Ok(first.value)
}

#[cfg(test)]
mod tests {
    use eidorythm_scene::{Easing, Keyframe};
    use eidorythm_time::Rational;

    use super::*;

    fn t(num: i64, den: i64) -> Timestamp {
        Timestamp::new(Rational::new(num, den).unwrap())
    }

    fn keyframe<T>(time: Timestamp, value: T, easing: Easing) -> Keyframe<T> {
        Keyframe {
            time,
            value,
            easing,
        }
    }

    #[test]
    fn linear_quarter_between_zero_and_ten_is_two_and_a_half() {
        let property = Animatable::Keyframes(vec![
            keyframe(t(0, 1), 0.0, Easing::Linear),
            keyframe(t(4, 1), 10.0, Easing::Linear),
        ]);
        assert_eq!(sample(&property, t(1, 1)), Ok(2.5));
        assert_eq!(sample(&property, t(2, 1)), Ok(5.0));
        assert_eq!(sample(&property, t(3, 1)), Ok(7.5));
    }

    #[test]
    fn static_value_is_returned_at_any_time() {
        let property = Animatable::Static(0.3);
        for time in [t(-5, 1), t(0, 1), t(7, 3)] {
            assert_eq!(sample(&property, time), Ok(0.3));
        }
    }

    #[test]
    fn empty_keyframes_are_an_error() {
        let property: Animatable<f64> = Animatable::Keyframes(Vec::new());
        assert_eq!(sample(&property, t(0, 1)), Err(SampleError::Empty));
    }

    #[test]
    fn unsorted_keyframes_never_divide_by_zero() {
        let property = Animatable::Keyframes(vec![
            keyframe(t(0, 1), 0.0, Easing::Linear),
            keyframe(t(3, 1), 30.0, Easing::Linear),
            keyframe(t(1, 1), 10.0, Easing::Linear),
            keyframe(t(1, 1), 11.0, Easing::Linear),
            keyframe(t(4, 1), 40.0, Easing::Linear),
        ]);
        for time in [t(1, 2), t(1, 1), t(2, 1), t(3, 1), t(7, 2)] {
            assert!(sample(&property, time).is_ok(), "{time}");
        }
    }

    #[test]
    fn lerp_stays_between_the_ends_for_weights_in_range() {
        let (a, b) = (0.1, 0.3);
        for weight in [1e-17, 0.1, 0.5, 0.9, 1.0 - 1e-16, 1.0] {
            let value = a.lerp(b, weight);
            assert!((a..=b).contains(&value), "{weight}: {value}");
        }
        assert_eq!(a.lerp(b, 1.0), b);
        // An overshooting weight is not clamped.
        assert!(0.0.lerp(10.0, 1.5) > 10.0);
        assert!(0.0.lerp(10.0, -0.5) < 0.0);
    }

    #[test]
    fn lerp_does_not_overflow_for_extreme_ends() {
        let value = (-f64::MAX).lerp(f64::MAX, 0.5);
        assert!(value.is_finite());
        assert_eq!(value, 0.0);
    }
}
