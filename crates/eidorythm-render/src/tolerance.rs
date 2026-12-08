//! How far a render may drift from its reference image.
//!
//! Two pairs of limits live here. [`MAX_CHANNEL_DIFF_TOLERANCE`] and
//! [`MEAN_CHANNEL_DIFF_TOLERANCE`] bound the GPU backend against the CPU
//! reference; [`GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE`] and
//! [`GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE`] bound a CPU render against its
//! committed golden image.
//!
//! # CPU against GPU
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
//!
//! # CPU against a golden image
//!
//! A golden image is a CPU render committed to the repository. Re-rendering a
//! golden on the machine that produced it gives identical bytes (a difference
//! of 0), because the CPU backend is deterministic there. The limits leave a
//! little room for another machine, whose CPU may round antialiasing coverage
//! or bilinear samples differently by a few levels on some pixels, and for
//! nothing a real change produces:
//!
//! - The maximum catches local changes: a moved edge, a missing or extra item
//!   or a wrong color differs by far more than 8 levels on some pixel.
//! - The mean catches small changes spread over the image: a background off
//!   by 3 levels everywhere stays under the maximum but moves the mean to
//!   about 2, a hundred times the limit. A mean of 0.02 still allows, for
//!   example, a 1-level difference on 2% of all channels.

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

/// The largest per-channel difference allowed at any pixel between a CPU
/// render and its golden image.
pub const GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE: u8 = 8;

/// The largest mean per-channel difference allowed over the whole image
/// between a CPU render and its golden image.
pub const GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE: f64 = 0.02;

/// Whether `stats` is within both [`GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE`] and
/// [`GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE`].
#[must_use]
pub fn within_golden_tolerance(stats: &DiffStats) -> bool {
    stats.max_channel_diff <= GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE
        && stats.mean_channel_diff <= GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE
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

    #[test]
    fn golden_limits_are_inclusive_required_and_tighter_than_cpu_versus_gpu() {
        let at_limit = DiffStats {
            max_channel_diff: GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE,
            mean_channel_diff: GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE,
        };
        assert!(within_golden_tolerance(&at_limit));
        assert!(within_golden_tolerance(&DiffStats {
            max_channel_diff: 0,
            mean_channel_diff: 0.0,
        }));
        assert!(!within_golden_tolerance(&DiffStats {
            max_channel_diff: GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE + 1,
            ..at_limit
        }));
        assert!(!within_golden_tolerance(&DiffStats {
            mean_channel_diff: GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE + 0.001,
            ..at_limit
        }));
        assert!(!within_golden_tolerance(&DiffStats {
            mean_channel_diff: f64::NAN,
            ..at_limit
        }));
        const {
            assert!(GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE < MAX_CHANNEL_DIFF_TOLERANCE);
            assert!(GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE < MEAN_CHANNEL_DIFF_TOLERANCE);
        }
    }
}
