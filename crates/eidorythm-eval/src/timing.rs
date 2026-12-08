//! Node timing: visibility, time offset, repetition and ranges, all in exact
//! rational time.

use eidorythm_scene::{Repeat, TimeInterval};
use eidorythm_time::{Duration, Rational, TimeError, Timestamp};

/// Whether a node with these visibility intervals is shown at `parent_time`.
///
/// An empty list means always shown; otherwise the node is shown when the
/// time lies in at least one half-open interval `[start, end)`.
pub(crate) fn is_visible(intervals: &[TimeInterval], parent_time: Timestamp) -> bool {
    intervals.is_empty()
        || intervals
            .iter()
            .any(|interval| interval.start <= parent_time && parent_time < interval.end)
}

/// Whether `time` lies in `[0, duration)`.
pub(crate) fn within(time: Timestamp, duration: Duration) -> bool {
    let time = time.as_rational();
    !time.is_negative() && time < duration.as_rational()
}

/// The local time of a node at `parent_time`.
///
/// The local time is `parent_time - offset`, then mapped by the repetition,
/// if there is one (see [`repeat`]).
pub(crate) fn local_time(
    parent_time: Timestamp,
    offset: Duration,
    repetition: Option<&Repeat>,
) -> Result<Timestamp, TimeError> {
    let local = parent_time.checked_sub(offset)?;
    match repetition {
        None => Ok(local),
        Some(repetition) => repeat(local, repetition),
    }
}

/// Maps a local time through a repetition of `count` cycles of `period`.
///
/// - Before 0 the time passes through unchanged.
/// - In `[0, period * count)` it becomes `local mod period`, so every seam
///   `k * period` maps to 0.
/// - At or after `period * count` it holds at `period`, the end of the last
///   cycle.
///
/// A period that is not positive or a count of 0 (which validation rejects)
/// make the span empty, so every time from 0 on holds at `period`.
pub(crate) fn repeat(local: Timestamp, repetition: &Repeat) -> Result<Timestamp, TimeError> {
    let time = local.as_rational();
    if time.is_negative() {
        return Ok(local);
    }
    let period = repetition.period.as_rational();
    let span = period.checked_mul(Rational::from(i64::from(repetition.count)))?;
    if time >= span {
        return Ok(Timestamp::new(period));
    }
    // Here 0 <= time < period * count, so the period is positive.
    let cycles = time.checked_div(period)?;
    // The denominator is positive, so this is a floor that cannot panic.
    let whole = cycles.numer().div_euclid(cycles.denom());
    let start = period.checked_mul(Rational::from(whole))?;
    time.checked_sub(start).map(Timestamp::new)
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

    fn interval(start: Timestamp, end: Timestamp) -> TimeInterval {
        TimeInterval { start, end }
    }

    fn cycles(period: Rational, count: u32) -> Repeat {
        Repeat {
            period: Duration::new(period),
            count,
        }
    }

    #[test]
    fn visibility_is_half_open() {
        let intervals = [interval(t(2, 1), t(4, 1))];
        assert!(!is_visible(&intervals, t(1999, 1000)));
        assert!(is_visible(&intervals, t(2, 1)));
        assert!(is_visible(&intervals, t(3999, 1000)));
        assert!(!is_visible(&intervals, t(4, 1)));
        assert!(is_visible(&[], t(-100, 1)));
    }

    #[test]
    fn visibility_takes_any_matching_interval() {
        let intervals = [interval(t(5, 1), t(6, 1)), interval(t(0, 1), t(1, 1))];
        assert!(is_visible(&intervals, t(1, 2)));
        assert!(is_visible(&intervals, t(11, 2)));
        assert!(!is_visible(&intervals, t(3, 1)));
    }

    #[test]
    fn range_is_half_open_from_zero() {
        let duration = Duration::from_secs(3);
        assert!(within(t(0, 1), duration));
        assert!(within(t(2999, 1000), duration));
        assert!(!within(t(3, 1), duration));
        assert!(!within(t(-1, 1000), duration));
    }

    #[test]
    fn offset_subtracts_from_the_parent_time() {
        let offset = Duration::new(r(3, 2));
        assert_eq!(local_time(t(2, 1), offset, None), Ok(t(1, 2)));
        assert_eq!(local_time(t(0, 1), offset, None), Ok(t(-3, 2)));
        let negative = Duration::new(r(-1, 3));
        assert_eq!(local_time(t(1, 1), negative, None), Ok(t(4, 3)));
    }

    #[test]
    fn repetition_wraps_inside_the_span_and_holds_after_it() {
        let repetition = cycles(r(2, 3), 3);
        assert_eq!(repeat(t(-1, 5), &repetition), Ok(t(-1, 5)));
        assert_eq!(repeat(t(0, 1), &repetition), Ok(t(0, 1)));
        assert_eq!(repeat(t(1, 2), &repetition), Ok(t(1, 2)));
        assert_eq!(repeat(t(2, 3), &repetition), Ok(t(0, 1)));
        assert_eq!(repeat(t(5, 6), &repetition), Ok(t(1, 6)));
        assert_eq!(repeat(t(4, 3), &repetition), Ok(t(0, 1)));
        assert_eq!(repeat(t(1999, 1000), &repetition), Ok(t(1997, 3000)));
        assert_eq!(repeat(t(2, 1), &repetition), Ok(t(2, 3)));
        assert_eq!(repeat(t(9, 1), &repetition), Ok(t(2, 3)));
    }

    #[test]
    fn degenerate_repetition_holds_at_the_period() {
        assert_eq!(repeat(t(1, 2), &cycles(r(1, 1), 0)), Ok(t(1, 1)));
        assert_eq!(repeat(t(1, 2), &cycles(Rational::ZERO, 4)), Ok(t(0, 1)));
        assert_eq!(repeat(t(1, 2), &cycles(r(-1, 1), 4)), Ok(t(-1, 1)));
    }

    #[test]
    fn overflow_is_an_error() {
        let offset = Duration::from_secs(i64::MIN);
        assert_eq!(local_time(t(1, 1), offset, None), Err(TimeError::Overflow));
        let repetition = cycles(r(i64::MAX, 1), 2);
        assert_eq!(repeat(t(1, 1), &repetition), Err(TimeError::Overflow));
    }
}
