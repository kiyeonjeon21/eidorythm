//! Frame rates and exact frame index to time conversion.

use core::fmt;

use crate::rational::wide_mul;
use crate::{Duration, Rational, TimeError, Timestamp};

/// A positive frame rate in frames per second, stored as a reduced rational.
///
/// Frame `i` starts at time `i / rate` and covers the half-open interval
/// `[time_of_frame(i), time_of_frame(i + 1))`.
/// Conversions in both directions are exact, so frame 10^9 at 30000/1001 is
/// exactly `10^9 * 1001 / 30000` seconds and converts back to 10^9.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FrameRate(Rational);

impl FrameRate {
    /// 24 frames per second.
    pub const FPS_24: Self = Self(Rational::from_integer(24));

    /// 30 frames per second.
    pub const FPS_30: Self = Self(Rational::from_integer(30));

    /// 60 frames per second.
    pub const FPS_60: Self = Self(Rational::from_integer(60));

    /// NTSC 29.97 frames per second, exactly 30000/1001.
    pub const NTSC_30: Self = Self(Rational::from_normalized(30000, 1001));

    /// Creates the frame rate `num / den` frames per second.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::ZeroDenominator`] if `den` is zero,
    /// [`TimeError::Overflow`] if the fraction cannot be normalized, and
    /// [`TimeError::NonPositiveFrameRate`] if the rate is zero or negative.
    pub fn new(num: i64, den: i64) -> Result<Self, TimeError> {
        Self::from_rational(Rational::new(num, den)?)
    }

    /// Creates a frame rate from frames per second.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::NonPositiveFrameRate`] if `fps` is zero or
    /// negative.
    pub fn from_rational(fps: Rational) -> Result<Self, TimeError> {
        if fps.is_positive() {
            Ok(Self(fps))
        } else {
            Err(TimeError::NonPositiveFrameRate { rate: fps })
        }
    }

    /// The rate in frames per second.
    #[must_use]
    pub const fn as_rational(self) -> Rational {
        self.0
    }

    /// The exact length of one frame, `1 / rate` seconds.
    #[must_use]
    pub const fn frame_duration(self) -> Duration {
        // The rate is positive and reduced, so its reciprocal is too.
        Duration::new(Rational::from_normalized(self.0.denom(), self.0.numer()))
    }

    /// The exact start time of frame `frame`, `frame / rate` seconds.
    ///
    /// Negative frame indices give times before zero.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the reduced time does not fit.
    pub fn time_of_frame(self, frame: i64) -> Result<Timestamp, TimeError> {
        Rational::from_i128(wide_mul(frame, self.0.denom()), i128::from(self.0.numer()))
            .map(Timestamp::new)
    }

    /// The index of the frame that contains `time`.
    ///
    /// This is `floor(time * rate)`, rounding toward negative infinity, so a
    /// time on a frame boundary belongs to the frame that starts there and
    /// `-1/48` seconds at 24 frames per second is frame `-1`.
    /// For every frame `i` whose time fits,
    /// `frame_index(time_of_frame(i)) == i`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the frame index does not fit in
    /// `i64`.
    pub fn frame_index(self, time: Timestamp) -> Result<i64, TimeError> {
        let time = time.as_rational();
        let num = wide_mul(time.numer(), self.0.numer());
        // Both denominators are positive, so `den > 0` and the Euclidean
        // division is a floor that cannot panic.
        let den = wide_mul(time.denom(), self.0.denom());
        i64::try_from(num.div_euclid(den)).map_err(|_| TimeError::Overflow)
    }
}

/// Writes frames per second like [`Rational`], for example `30000/1001`.
impl fmt::Display for FrameRate {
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
    fn ntsc_large_frame_round_trip_is_exact() {
        let rate = FrameRate::NTSC_30;
        // Roughly one hour, one day and one year of NTSC frames, 10^9 and beyond.
        let frames: [i64; 10] = [
            0,
            1,
            107_892,
            2_589_410,
            945_129_870,
            1_000_000_000,
            1_000_000_001,
            123_456_789_012,
            -1_000_000_000,
            9_000_000_000_000_000 / 1001,
        ];
        for n in frames {
            let time = rate.time_of_frame(n).unwrap();
            assert_eq!(time.as_rational(), r(n * 1001, 30000), "frame {n}");
            assert_eq!(rate.frame_index(time), Ok(n), "frame {n}");
        }
        // Frame 10^9 is exactly 33366666 + 2/3 seconds: no drift.
        let time = rate.time_of_frame(1_000_000_000).unwrap();
        assert_eq!(time.as_rational(), r(100_100_000, 3));
    }

    #[test]
    fn standard_rates_have_expected_values() {
        assert_eq!(FrameRate::FPS_24.as_rational(), r(24, 1));
        assert_eq!(FrameRate::FPS_30.as_rational(), r(30, 1));
        assert_eq!(FrameRate::FPS_60.as_rational(), r(60, 1));
        assert_eq!(FrameRate::NTSC_30.as_rational(), r(30000, 1001));
        assert_eq!(FrameRate::new(60000, 2002), Ok(FrameRate::NTSC_30));
        assert_eq!(FrameRate::NTSC_30.to_string(), "30000/1001");
        assert_eq!(
            FrameRate::NTSC_30.frame_duration(),
            Duration::new(r(1001, 30000))
        );
        assert_eq!(FrameRate::FPS_24.frame_duration(), Duration::new(r(1, 24)));
    }

    #[test]
    fn non_positive_rates_are_rejected() {
        assert_eq!(
            FrameRate::new(0, 1),
            Err(TimeError::NonPositiveFrameRate {
                rate: Rational::ZERO
            })
        );
        assert_eq!(
            FrameRate::new(-24, 1),
            Err(TimeError::NonPositiveFrameRate { rate: r(-24, 1) })
        );
        assert_eq!(FrameRate::new(24, 0), Err(TimeError::ZeroDenominator));
        assert_eq!(FrameRate::new(-24, -1), Ok(FrameRate::FPS_24));
    }

    #[test]
    fn frame_index_floors_toward_negative_infinity() {
        let rate = FrameRate::FPS_24;
        assert_eq!(rate.frame_index(Timestamp::ZERO), Ok(0));
        assert_eq!(rate.frame_index(Timestamp::new(r(1, 48))), Ok(0));
        assert_eq!(rate.frame_index(Timestamp::new(r(1, 24))), Ok(1));
        assert_eq!(rate.frame_index(Timestamp::new(r(-1, 48))), Ok(-1));
        assert_eq!(rate.frame_index(Timestamp::new(r(-1, 24))), Ok(-1));
        assert_eq!(rate.frame_index(Timestamp::new(r(-49, 48))), Ok(-25));
        // 2.5 s at 29.97 fps is frame floor(74.925) = 74.
        assert_eq!(
            FrameRate::NTSC_30.frame_index(Timestamp::new(r(5, 2))),
            Ok(74)
        );
    }

    #[test]
    fn frame_conversion_overflow_returns_error() {
        let rate = FrameRate::FPS_60;
        assert_eq!(
            rate.frame_index(Timestamp::from_secs(i64::MAX)),
            Err(TimeError::Overflow)
        );
        assert_eq!(
            rate.frame_index(Timestamp::from_secs(i64::MAX / 60)),
            Ok(i64::MAX / 60 * 60)
        );
        let slow = FrameRate::new(1, i64::MAX).unwrap();
        assert_eq!(slow.time_of_frame(2), Err(TimeError::Overflow));
        assert_eq!(
            FrameRate::NTSC_30.time_of_frame(i64::MAX),
            Err(TimeError::Overflow)
        );
        assert_eq!(
            FrameRate::NTSC_30.time_of_frame(i64::MIN),
            Err(TimeError::Overflow)
        );
    }
}
