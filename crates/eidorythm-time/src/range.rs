//! Half-open time ranges.

use crate::{Duration, TimeError, Timestamp};

/// A half-open time range `[start, end)` with `start <= end`.
///
/// A range contains `start` but not `end`, so ranges that touch at a boundary
/// do not overlap.
/// A range with `start == end` is empty: it contains no timestamp and overlaps
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeRange {
    start: Timestamp,
    end: Timestamp,
}

impl TimeRange {
    /// Creates the range `[start, end)`.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::InvalidRange`] if `end` is before `start`.
    pub fn new(start: Timestamp, end: Timestamp) -> Result<Self, TimeError> {
        if end < start {
            return Err(TimeError::InvalidRange { start, end });
        }
        Ok(Self { start, end })
    }

    /// The first timestamp in the range.
    #[must_use]
    pub const fn start(self) -> Timestamp {
        self.start
    }

    /// The first timestamp after the range.
    #[must_use]
    pub const fn end(self) -> Timestamp {
        self.end
    }

    /// The length `end - start`, never negative.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if the exact length does not fit.
    pub fn duration(self) -> Result<Duration, TimeError> {
        self.end.checked_duration_since(self.start)
    }

    /// Returns `true` if the range has zero length.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.start == self.end
    }

    /// Returns `true` if `start <= time < end`.
    #[must_use]
    pub fn contains(self, time: Timestamp) -> bool {
        self.start <= time && time < self.end
    }

    /// Returns `true` if some timestamp lies in both ranges.
    ///
    /// Adjacent ranges such as `[0, 1)` and `[1, 2)` do not overlap, and an
    /// empty range overlaps nothing.
    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        self.intersection(other).is_some()
    }

    /// The non-empty range of timestamps in both ranges, or `None` when no
    /// timestamp is in both.
    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        let start = self.start.max(other.start);
        let end = self.end.min(other.end);
        (start < end).then_some(Self { start, end })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rational;

    fn t(num: i64, den: i64) -> Timestamp {
        Timestamp::new(Rational::new(num, den).unwrap())
    }

    fn range(start: i64, end: i64) -> TimeRange {
        TimeRange::new(Timestamp::from_secs(start), Timestamp::from_secs(end)).unwrap()
    }

    #[test]
    fn contains_is_half_open() {
        let r = range(1, 2);
        assert!(r.contains(Timestamp::from_secs(1)));
        assert!(r.contains(t(3, 2)));
        // With k = i64::MAX / 2: (2k - 1) / k is just below 2, (2k + 1) / k just above.
        assert!(r.contains(t(i64::MAX - 2, i64::MAX / 2)));
        assert!(!r.contains(Timestamp::from_secs(2)));
        assert!(!r.contains(t(i64::MAX - 1, i64::MAX)));
        assert!(!r.contains(t(i64::MAX, (i64::MAX - 1) / 2)));
    }

    #[test]
    fn end_before_start_is_rejected() {
        let start = Timestamp::from_secs(2);
        let end = t(3, 2);
        assert_eq!(
            TimeRange::new(start, end),
            Err(TimeError::InvalidRange { start, end })
        );
    }

    #[test]
    fn empty_range_contains_and_overlaps_nothing() {
        let empty = range(1, 1);
        assert!(empty.is_empty());
        assert!(!empty.contains(Timestamp::from_secs(1)));
        assert!(!empty.overlaps(range(0, 2)));
        assert!(!range(0, 2).overlaps(empty));
        assert_eq!(empty.duration(), Ok(Duration::ZERO));
    }

    #[test]
    fn adjacent_ranges_do_not_overlap() {
        assert!(!range(0, 1).overlaps(range(1, 2)));
        assert!(!range(1, 2).overlaps(range(0, 1)));
        assert_eq!(range(0, 1).intersection(range(1, 2)), None);
    }

    #[test]
    fn overlapping_ranges_intersect() {
        assert!(range(0, 2).overlaps(range(1, 3)));
        assert_eq!(range(0, 2).intersection(range(1, 3)), Some(range(1, 2)));
        assert_eq!(range(0, 10).intersection(range(3, 4)), Some(range(3, 4)));
        assert_eq!(range(0, 4).duration(), Ok(Duration::from_secs(4)));
    }

    #[test]
    fn duration_overflow_returns_error() {
        let wide = range(i64::MIN, i64::MAX);
        assert_eq!(wide.duration(), Err(TimeError::Overflow));
    }
}
