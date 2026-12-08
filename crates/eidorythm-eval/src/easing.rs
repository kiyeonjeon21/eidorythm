//! Easing curves: how far a value has moved toward the next keyframe.

use eidorythm_scene::Easing;

/// Newton steps tried before falling back to bisection.
const NEWTON_ITERATIONS: u32 = 8;

/// Bisection steps of the fallback; 64 halvings of `[0, 1]` reach the
/// resolution of `f64`.
const BISECTION_ITERATIONS: u32 = 64;

/// How close `x(s)` must be to the parameter for Newton's method to stop.
const SOLVE_TOLERANCE: f64 = 1e-14;

/// Below this slope a Newton step is unreliable, so bisection takes over.
const MIN_SLOPE: f64 = 1e-9;

/// The weight of the next keyframe's value for the interpolation parameter
/// `u`, the fraction of the way from one keyframe's time to the next one's.
///
/// `u` is in `[0, 1)` when called by the evaluator.
/// Linear easing returns `u`, step easing 0 (the value holds), and a cubic
/// Bezier curve the `y` of the curve point whose `x` is `u`.
/// The weight is exactly 0 at `u = 0` and exactly 1 at `u = 1` for every
/// easing but step, which holds the earlier value until the next keyframe.
pub(crate) fn weight(easing: Easing, u: f64) -> f64 {
    match easing {
        Easing::Linear => u,
        Easing::Step => 0.0,
        Easing::CubicBezier { x1, y1, x2, y2 } => cubic_bezier(x1, y1, x2, y2, u),
    }
}

/// The CSS-style timing curve from (0, 0) to (1, 1) with control points
/// (`x1`, `y1`) and (`x2`, `y2`), evaluated at `x = u`.
///
/// The curve parameter `s` with `x(s) = u` is found by Newton's method from
/// `s = u`, at most [`NEWTON_ITERATIONS`] steps; if that does not converge
/// within [`SOLVE_TOLERANCE`], by [`BISECTION_ITERATIONS`] steps of bisection
/// on `[0, 1]`, where `x(s)` is non-decreasing because `x1` and `x2` are in
/// `[0, 1]`.
/// The result is `y(s)`.
/// Every step is fixed, so the same input always gives the same bits.
/// A control point that is not finite (which validation rejects) gives NaN,
/// so the evaluator reports it instead of returning a made-up value.
fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, u: f64) -> f64 {
    if !(x1.is_finite() && y1.is_finite() && x2.is_finite() && y2.is_finite()) {
        return f64::NAN;
    }
    if u <= 0.0 {
        return 0.0;
    }
    if u >= 1.0 {
        return 1.0;
    }
    if x1.to_bits() == y1.to_bits() && x2.to_bits() == y2.to_bits() {
        // The curve is the diagonal y = x.
        return u;
    }
    bezier(y1, y2, solve_parameter(x1, x2, u))
}

/// Finds `s` in `[0, 1]` with `bezier(x1, x2, s) = u`.
fn solve_parameter(x1: f64, x2: f64, u: f64) -> f64 {
    let mut s = u;
    for _ in 0..NEWTON_ITERATIONS {
        let error = bezier(x1, x2, s) - u;
        if error.abs() <= SOLVE_TOLERANCE {
            return s;
        }
        let slope = bezier_slope(x1, x2, s);
        if slope.abs() < MIN_SLOPE {
            break;
        }
        s -= error / slope;
        if !(0.0..=1.0).contains(&s) {
            break;
        }
    }

    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for _ in 0..BISECTION_ITERATIONS {
        let middle = 0.5 * (low + high);
        if bezier(x1, x2, middle) < u {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}

/// One coordinate of the cubic Bezier from 0 through `p1` and `p2` to 1:
/// `3 (1 - s)^2 s p1 + 3 (1 - s) s^2 p2 + s^3`.
fn bezier(p1: f64, p2: f64, s: f64) -> f64 {
    let t = 1.0 - s;
    3.0 * t * t * s * p1 + 3.0 * t * s * s * p2 + s * s * s
}

/// The derivative of [`bezier`] with respect to `s`:
/// `3 (1 - s)^2 p1 + 6 (1 - s) s (p2 - p1) + 3 s^2 (1 - p2)`.
fn bezier_slope(p1: f64, p2: f64, s: f64) -> f64 {
    let t = 1.0 - s;
    3.0 * t * t * p1 + 6.0 * t * s * (p2 - p1) + 3.0 * s * s * (1.0 - p2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference polynomial, written out independently of [`bezier`]:
    /// the Bernstein form with the end points 0 and 1.
    fn reference(p1: f64, p2: f64, s: f64) -> f64 {
        let b1 = 3.0 * s * (1.0 - s).powi(2);
        let b2 = 3.0 * s.powi(2) * (1.0 - s);
        let b3 = s.powi(3);
        b1 * p1 + b2 * p2 + b3
    }

    fn curve(x1: f64, y1: f64, x2: f64, y2: f64) -> Easing {
        Easing::CubicBezier { x1, y1, x2, y2 }
    }

    #[test]
    fn linear_weight_is_the_parameter() {
        for u in [0.0, 0.25, 0.5, 0.75, 0.999] {
            assert_eq!(weight(Easing::Linear, u).to_bits(), u.to_bits());
        }
    }

    #[test]
    fn step_weight_is_zero_before_the_next_keyframe() {
        for u in [0.0, 0.5, 0.999_999] {
            assert_eq!(weight(Easing::Step, u).to_bits(), 0.0_f64.to_bits());
        }
    }

    #[test]
    fn bezier_on_the_diagonal_equals_linear() {
        for (x1, x2) in [(0.3, 0.7), (0.0, 1.0), (0.5, 0.5), (1.0, 0.0)] {
            let easing = curve(x1, x1, x2, x2);
            for u in [0.1, 0.25, 0.5, 0.75, 0.9] {
                assert_eq!(weight(easing, u), u, "{easing:?} at {u}");
            }
        }
    }

    #[test]
    fn symmetric_ease_in_out_is_one_half_in_the_middle() {
        // x(1/2) = 3/8 * 0.42 + 3/8 * 0.58 + 1/8 = 1/2, so s = 1/2 and
        // y(1/2) = 3/8 * 0 + 3/8 * 1 + 1/8 = 1/2.
        let value = weight(curve(0.42, 0.0, 0.58, 1.0), 0.5);
        assert!((value - 0.5).abs() <= 1e-12, "{value}");
    }

    #[test]
    fn asymmetric_curve_matches_the_polynomial() {
        // CSS `ease` and an overshooting curve, at chosen curve parameters:
        // the parameter u = x(s) must give y(s).
        let curves = [(0.25, 0.1, 0.25, 1.0), (0.1, -0.6, 0.7, 1.8)];
        for (x1, y1, x2, y2) in curves {
            for s in [0.05, 0.3, 0.5, 0.8, 0.97] {
                let u = reference(x1, x2, s);
                let expected = reference(y1, y2, s);
                let value = weight(curve(x1, y1, x2, y2), u);
                assert!(
                    (value - expected).abs() <= 1e-9,
                    "({x1}, {y1}, {x2}, {y2}) at s = {s}: {value} != {expected}"
                );
            }
        }
    }

    #[test]
    fn known_value_of_css_ease() {
        // s = 0.3: x = 3 * 0.3 * 0.49 * 0.25 + 3 * 0.09 * 0.7 * 0.25 + 0.027
        //            = 0.11025 + 0.04725 + 0.027 = 0.1845,
        //          y = 3 * 0.3 * 0.49 * 0.1 + 3 * 0.09 * 0.7 * 1.0 + 0.027
        //            = 0.0441 + 0.189 + 0.027 = 0.2601.
        let value = weight(curve(0.25, 0.1, 0.25, 1.0), 0.1845);
        assert!((value - 0.2601).abs() <= 1e-9, "{value}");
    }

    #[test]
    fn bezier_ends_are_exact() {
        let curves = [
            curve(0.42, 0.0, 0.58, 1.0),
            curve(0.25, 0.1, 0.25, 1.0),
            curve(0.0, -2.0, 1.0, 3.0),
            curve(1.0, 0.0, 0.0, 1.0),
        ];
        for easing in curves {
            assert_eq!(weight(easing, 0.0).to_bits(), 0.0_f64.to_bits());
            assert_eq!(weight(easing, 1.0).to_bits(), 1.0_f64.to_bits());
        }
    }

    #[test]
    fn flat_slopes_fall_back_to_bisection() {
        // x1 = x2 = 1 makes x'(0) = 3 and x'(1) = 0; x1 = x2 = 0 the reverse.
        for (x1, x2) in [(1.0, 1.0), (0.0, 0.0)] {
            for s in [0.01, 0.2, 0.6, 0.99] {
                let u = reference(x1, x2, s);
                let expected = reference(0.0, 1.0, s);
                let value = weight(curve(x1, 0.0, x2, 1.0), u);
                assert!((value - expected).abs() <= 1e-9, "{x1} {x2} {s}");
            }
        }
    }

    #[test]
    fn bad_control_points_terminate() {
        assert!(weight(curve(f64::NAN, 0.0, 0.5, 1.0), 0.5).is_nan());
        assert!(weight(curve(0.5, f64::INFINITY, 0.5, 1.0), 0.5).is_nan());
        // Out-of-range x control points make x(s) non-monotonic; the solver
        // still ends after its fixed number of steps.
        assert!(weight(curve(4.0, 0.0, -3.0, 1.0), 0.5).is_finite());
    }
}
