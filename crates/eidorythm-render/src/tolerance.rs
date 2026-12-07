//! How far the GPU backend may drift from the CPU reference.
//!
//! Both backends rasterize the same outlines with the same paints, but they
//! compute antialiasing coverage differently and round at different points, so
//! pixels on shape and glyph edges differ slightly. Interior pixels agree.
//! The mean is the primary signal: a real bug (a missing item, a wrong color,
//! a misplaced glyph) moves it far more than edge antialiasing does. The
//! maximum bounds how wrong any single edge pixel may be.
//!
//! The values come from measuring the probe scene on an Apple M5 (Metal) at
//! 800x600 and 320x240, with headroom; `docs/adr/0001-rendering-stack.md`
//! records the measurements.

use crate::diff::DiffStats;

/// The largest per-channel difference allowed at any pixel.
pub const MAX_CHANNEL_DIFF_TOLERANCE: u8 = 72;

/// The largest mean per-channel difference allowed over the whole image.
pub const MEAN_CHANNEL_DIFF_TOLERANCE: f64 = 0.15;

/// Whether `stats` is within both [`MAX_CHANNEL_DIFF_TOLERANCE`] and
/// [`MEAN_CHANNEL_DIFF_TOLERANCE`].
#[must_use]
pub fn within_tolerance(stats: &DiffStats) -> bool {
    stats.max_channel_diff <= MAX_CHANNEL_DIFF_TOLERANCE
        && stats.mean_channel_diff <= MEAN_CHANNEL_DIFF_TOLERANCE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_limits_are_inclusive_and_required() {
        let at_limit = DiffStats {
            max_channel_diff: MAX_CHANNEL_DIFF_TOLERANCE,
            mean_channel_diff: MEAN_CHANNEL_DIFF_TOLERANCE,
        };
        assert!(within_tolerance(&at_limit));
        assert!(!within_tolerance(&DiffStats {
            max_channel_diff: MAX_CHANNEL_DIFF_TOLERANCE.saturating_add(1),
            ..at_limit
        }));
        assert!(!within_tolerance(&DiffStats {
            mean_channel_diff: MEAN_CHANNEL_DIFF_TOLERANCE + 0.01,
            ..at_limit
        }));
        assert!(!within_tolerance(&DiffStats {
            mean_channel_diff: f64::NAN,
            ..at_limit
        }));
    }
}
