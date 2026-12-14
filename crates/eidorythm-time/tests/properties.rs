//! Property tests for exact time arithmetic, frame conversion, ranges, parsing
//! and remapping.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use eidorythm_time::{
    Duration, FrameRate, ParseErrorKind, Rational, TimeError, TimeRange, TimeRemap, Timestamp,
};
use proptest::prelude::*;

/// Integers biased toward the edges of `i64`, where overflow bugs live.
fn edge_i64() -> impl Strategy<Value = i64> {
    prop_oneof![
        any::<i64>(),
        -1000_i64..=1000,
        Just(i64::MIN),
        Just(i64::MIN + 1),
        Just(i64::MAX),
        Just(i64::MAX - 1),
        Just(0),
        Just(1),
        Just(-1),
    ]
}

/// Any representable rational, including extreme numerators and denominators.
fn any_rational() -> impl Strategy<Value = Rational> {
    (edge_i64(), edge_i64()).prop_filter_map("not representable", |(num, den)| {
        Rational::new(num, den).ok()
    })
}

/// Rationals small enough that sums, products and quotients always fit.
fn small_rational() -> impl Strategy<Value = Rational> {
    (-100_000_i64..=100_000, 1_i64..=100_000)
        .prop_map(|(num, den)| Rational::new(num, den).unwrap())
}

/// Rationals with small denominators, so that chains of a few remap steps
/// always fit and the remap laws can be checked on every case.
fn remap_rational() -> impl Strategy<Value = Rational> {
    (-10_000_i64..=10_000, 1_i64..=100).prop_map(|(num, den)| Rational::new(num, den).unwrap())
}

/// The four standard rates plus arbitrary positive rationals.
fn frame_rate() -> impl Strategy<Value = FrameRate> {
    prop_oneof![
        Just(FrameRate::FPS_24),
        Just(FrameRate::FPS_30),
        Just(FrameRate::FPS_60),
        Just(FrameRate::NTSC_30),
        (1_i64..=1_000_000, 1_i64..=1_000_000)
            .prop_map(|(num, den)| FrameRate::new(num, den).unwrap()),
    ]
}

/// Denominators of the form 2^a * 5^b, up to the largest that fits in `i64`.
fn decimal_denominator() -> impl Strategy<Value = i64> {
    (0_u32..=62).prop_flat_map(|twos| {
        let power_of_two = 2_i64.pow(twos);
        let max_fives = (0_u32..=27)
            .take_while(|&fives| power_of_two.checked_mul(5_i64.pow(fives)).is_some())
            .last()
            .unwrap_or(0);
        (0..=max_fives).prop_map(move |fives| power_of_two * 5_i64.pow(fives))
    })
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn assert_normalized(value: Rational) {
    assert!(
        value.denom() > 0,
        "{value:?} has a non-positive denominator"
    );
    assert_eq!(
        gcd(
            value.numer().unsigned_abs().into(),
            value.denom().unsigned_abs().into()
        ),
        1,
        "{value:?} is not reduced"
    );
}

/// Whether `value` equals `num/den`, by comparing it with the reduced form of
/// `num/den`: every `Rational` is normalized, so equal values have equal
/// parts. Unlike cross-multiplication, this cannot overflow, even when `den`
/// is a power of ten far beyond `i64`.
fn same_value(value: Rational, num: i128, den: i128) -> bool {
    assert_ne!(den, 0, "{num}/{den} has a zero denominator");
    let divisor = i128::try_from(gcd(num.unsigned_abs(), den.unsigned_abs())).unwrap();
    let (mut num, mut den) = (num / divisor, den / divisor);
    if den < 0 {
        (num, den) = (-num, -den);
    }
    i128::from(value.numer()) == num && i128::from(value.denom()) == den
}

/// Absolute value of a test input that is known to be far from `i64::MIN`.
fn abs(value: Rational) -> Rational {
    if value.is_negative() {
        value.checked_neg().unwrap()
    } else {
        value
    }
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn is_overflow_or_div_zero(error: TimeError) -> bool {
    matches!(error, TimeError::Overflow | TimeError::DivisionByZero)
}

proptest! {
    #[test]
    fn prop_new_is_normalized_and_exact(num in edge_i64(), den in edge_i64()) {
        match Rational::new(num, den) {
            Ok(value) => {
                assert_normalized(value);
                prop_assert!(same_value(value, i128::from(num), i128::from(den)));
            }
            Err(TimeError::ZeroDenominator) => prop_assert_eq!(den, 0),
            Err(TimeError::Overflow) => {
                // Only negating i64::MIN during sign normalization can overflow.
                prop_assert!(den < 0);
                prop_assert!(num == i64::MIN || den == i64::MIN);
            }
            Err(other) => prop_assert!(false, "unexpected error {other:?}"),
        }
    }

    #[test]
    fn prop_equal_values_are_eq_and_hash_equal(
        num in -1_000_000_i64..=1_000_000,
        den in 1_i64..=1_000_000,
        factor in prop_oneof![-1_000_000_i64..=-1, 1_i64..=1_000_000],
    ) {
        let a = Rational::new(num, den).unwrap();
        let b = Rational::new(num * factor, den * factor).unwrap();
        prop_assert_eq!(a, b);
        prop_assert_eq!(hash_of(&a), hash_of(&b));
        prop_assert_eq!(a.cmp(&b), std::cmp::Ordering::Equal);
    }

    #[test]
    fn prop_ordering_agrees_with_cross_multiplication(a in any_rational(), b in any_rational()) {
        let expected = (i128::from(a.numer()) * i128::from(b.denom()))
            .cmp(&(i128::from(b.numer()) * i128::from(a.denom())));
        prop_assert_eq!(a.cmp(&b), expected);
        prop_assert_eq!(a == b, expected.is_eq());
        prop_assert_eq!(b.cmp(&a), expected.reverse());
    }

    #[test]
    fn prop_ordering_agrees_with_sign_of_difference(a in small_rational(), b in small_rational()) {
        let difference = a.checked_sub(b).unwrap();
        prop_assert_eq!(a.cmp(&b), difference.numer().cmp(&0));
    }

    #[test]
    fn prop_extreme_arithmetic_returns_error_or_normalized_value(
        a in any_rational(),
        b in any_rational(),
    ) {
        let results = [
            a.checked_add(b),
            a.checked_sub(b),
            a.checked_mul(b),
            a.checked_div(b),
            a.checked_neg(),
            a.checked_recip(),
        ];
        for result in results {
            match result {
                Ok(value) => assert_normalized(value),
                Err(error) => prop_assert!(is_overflow_or_div_zero(error), "{error:?}"),
            }
        }
        if let Ok(sum) = a.checked_add(b) {
            prop_assert_eq!(sum.checked_sub(b), Ok(a));
        }
        if let (Ok(product), false) = (a.checked_mul(b), b.is_zero()) {
            prop_assert_eq!(product.checked_div(b), Ok(a));
        }
    }

    #[test]
    fn prop_small_arithmetic_is_exact(a in small_rational(), b in small_rational()) {
        let (an, ad) = (i128::from(a.numer()), i128::from(a.denom()));
        let (bn, bd) = (i128::from(b.numer()), i128::from(b.denom()));

        let sum = a.checked_add(b).unwrap();
        assert_normalized(sum);
        prop_assert!(same_value(sum, an * bd + bn * ad, ad * bd));

        let difference = a.checked_sub(b).unwrap();
        assert_normalized(difference);
        prop_assert!(same_value(difference, an * bd - bn * ad, ad * bd));

        let product = a.checked_mul(b).unwrap();
        assert_normalized(product);
        prop_assert!(same_value(product, an * bn, ad * bd));

        if b.is_zero() {
            prop_assert_eq!(a.checked_div(b), Err(TimeError::DivisionByZero));
        } else {
            let quotient = a.checked_div(b).unwrap();
            assert_normalized(quotient);
            prop_assert!(same_value(quotient, an * bd, ad * bn));
        }

        prop_assert_eq!(a.checked_add(b), b.checked_add(a));
        prop_assert_eq!(a.checked_mul(b), b.checked_mul(a));
    }

    #[test]
    fn prop_time_arithmetic_never_panics(
        t in any_rational(),
        d in any_rational(),
        s in any_rational(),
    ) {
        let t = Timestamp::new(t);
        let d = Duration::new(d);
        for result in [t.checked_add(d), t.checked_sub(d)] {
            match result {
                Ok(value) => assert_normalized(value.as_rational()),
                Err(error) => prop_assert_eq!(error, TimeError::Overflow),
            }
        }
        for result in [
            d.checked_add(d),
            d.checked_sub(d),
            d.checked_neg(),
            d.checked_mul(s),
            d.checked_div(s),
            t.checked_duration_since(t),
        ] {
            match result {
                Ok(value) => assert_normalized(value.as_rational()),
                Err(error) => prop_assert!(is_overflow_or_div_zero(error), "{error:?}"),
            }
        }
    }

    #[test]
    fn prop_frame_time_frame_identity(
        frame in prop_oneof![
            -1_000_000_000_000_000_i64..=1_000_000_000_000_000,
            -1_000_000_000_i64..=1_000_000_000,
            -100_000_i64..=100_000,
        ],
        rate in frame_rate(),
    ) {
        let fps = rate.as_rational();
        let time = rate.time_of_frame(frame);
        let expected_num = i128::from(frame) * i128::from(fps.denom());
        match time {
            Ok(time) => {
                prop_assert!(same_value(time.as_rational(), expected_num, fps.numer().into()));
                prop_assert_eq!(rate.frame_index(time), Ok(frame));
            }
            Err(error) => {
                // Standard rates cover this whole frame range without overflow.
                prop_assert!(
                    ![FrameRate::FPS_24, FrameRate::FPS_30, FrameRate::FPS_60, FrameRate::NTSC_30]
                        .contains(&rate),
                    "standard rate {rate} failed at frame {frame}: {error:?}"
                );
                prop_assert_eq!(error, TimeError::Overflow);
            }
        }
    }

    #[test]
    fn prop_extreme_frames_round_trip_or_overflow(frame in edge_i64(), rate in frame_rate()) {
        match rate.time_of_frame(frame) {
            Ok(time) => prop_assert_eq!(rate.frame_index(time), Ok(frame)),
            Err(error) => prop_assert_eq!(error, TimeError::Overflow),
        }
    }

    #[test]
    fn prop_frame_index_brackets_time(time in small_rational(), rate in frame_rate()) {
        let time = Timestamp::new(time);
        let frame = rate.frame_index(time).unwrap();
        let frame_start = rate.time_of_frame(frame).unwrap();
        let next_start = rate.time_of_frame(frame + 1).unwrap();
        prop_assert!(frame_start <= time);
        prop_assert!(time < next_start);
        prop_assert_eq!(
            next_start.checked_duration_since(frame_start),
            Ok(rate.frame_duration())
        );
    }

    #[test]
    fn prop_frame_index_of_extreme_time_never_panics(time in any_rational(), rate in frame_rate()) {
        match rate.frame_index(Timestamp::new(time)) {
            Ok(_) => {}
            Err(error) => prop_assert_eq!(error, TimeError::Overflow),
        }
    }

    #[test]
    fn prop_range_boundaries_are_half_open(
        start in small_rational(),
        length in small_rational(),
        probe in small_rational(),
    ) {
        let start = Timestamp::new(start);
        let end = start.checked_add(Duration::new(abs(length))).unwrap();
        let range = TimeRange::new(start, end).unwrap();
        let probe = Timestamp::new(probe);

        prop_assert_eq!(range.contains(probe), start <= probe && probe < end);
        prop_assert!(!range.contains(end));
        prop_assert_eq!(range.contains(start), !range.is_empty());
        prop_assert_eq!(range.is_empty(), start == end);
        prop_assert!(!range.duration().unwrap().is_negative());

        // A range that starts where this one ends is adjacent, never overlapping.
        let after = TimeRange::new(end, end.checked_add(Duration::from_secs(1)).unwrap()).unwrap();
        prop_assert!(!range.overlaps(after));
        prop_assert!(!after.overlaps(range));
        prop_assert_eq!(range.intersection(after), None);

        // Reversed bounds are rejected unless the range is empty.
        prop_assert_eq!(TimeRange::new(end, start).is_err(), start != end);
        if start != end {
            prop_assert_eq!(
                TimeRange::new(end, start),
                Err(TimeError::InvalidRange { start: end, end: start })
            );
        }
    }

    #[test]
    fn prop_range_overlap_is_symmetric_and_matches_containment(
        a in small_rational(),
        b in small_rational(),
        c in small_rational(),
        d in small_rational(),
    ) {
        let first = TimeRange::new(Timestamp::new(a.min(b)), Timestamp::new(a.max(b))).unwrap();
        let second = TimeRange::new(Timestamp::new(c.min(d)), Timestamp::new(c.max(d))).unwrap();
        prop_assert_eq!(first.overlaps(second), second.overlaps(first));
        prop_assert_eq!(first.intersection(second), second.intersection(first));
        if let Some(common) = first.intersection(second) {
            prop_assert!(!common.is_empty());
            prop_assert!(first.contains(common.start()) && second.contains(common.start()));
        }
        // Each range's start is in the other exactly when it starts inside it.
        let starts_inside = (first.contains(second.start()) && !second.is_empty())
            || (second.contains(first.start()) && !first.is_empty());
        prop_assert_eq!(first.overlaps(second), starts_inside);
    }

    #[test]
    fn prop_decimal_parse_matches_integer_construction(
        negative in any::<bool>(),
        int_part in prop_oneof![0_u32..=1000, any::<u32>()],
        frac_digits in proptest::collection::vec(0_u8..=9, 0..=25),
    ) {
        // The literal is at most 10 + 25 digits, so its unreduced value fits in i128.
        let mut text = String::new();
        if negative {
            text.push('-');
        }
        text.push_str(&int_part.to_string());
        let mut num = i128::from(int_part);
        let mut den = 1_i128;
        if !frac_digits.is_empty() {
            text.push('.');
        }
        for digit in &frac_digits {
            text.push(char::from(b'0' + digit));
            num = num * 10 + i128::from(*digit);
            den *= 10;
        }
        if negative {
            num = -num;
        }
        let divisor = i128::try_from(gcd(num.unsigned_abs(), den.unsigned_abs())).unwrap();
        let fits = i64::try_from(num / divisor).is_ok() && i64::try_from(den / divisor).is_ok();

        let result = Rational::parse_decimal(&text);
        prop_assert_eq!(text.parse::<Rational>(), result);
        if fits {
            let parsed = result.unwrap();
            assert_normalized(parsed);
            prop_assert!(same_value(parsed, num, den), "{text} parsed as {parsed}");
        } else {
            prop_assert_eq!(result, Err(TimeError::Parse { kind: ParseErrorKind::Overflow }));
        }
    }

    #[test]
    fn prop_decimal_format_round_trips(
        num in edge_i64(),
        den in decimal_denominator(),
    ) {
        let value = Rational::new(num, den).unwrap();
        let decimal = value.to_decimal_string().unwrap();
        prop_assert_eq!(Rational::parse_decimal(&decimal), Ok(value));
    }

    #[test]
    fn prop_display_round_trips(value in any_rational()) {
        prop_assert_eq!(value.to_string().parse::<Rational>(), Ok(value));
    }

    #[test]
    fn prop_non_decimal_values_have_no_decimal_string(num in 1_i64..=1_000_000, den in 1_i64..=1_000_000) {
        let value = Rational::new(num, den).unwrap();
        let mut rest = value.denom().unsigned_abs();
        while rest.is_multiple_of(2) {
            rest /= 2;
        }
        while rest.is_multiple_of(5) {
            rest /= 5;
        }
        prop_assert_eq!(value.to_decimal_string().is_some(), rest == 1);
    }

    #[test]
    fn prop_parse_never_panics(input in "\\PC{0,40}") {
        match input.parse::<Rational>() {
            Ok(value) => assert_normalized(value),
            Err(TimeError::Parse { .. } | TimeError::ZeroDenominator) => {}
            Err(other) => prop_assert!(false, "unexpected error {other:?} for {input:?}"),
        }
    }

    #[test]
    fn prop_parse_rejects_non_numeric_text(
        prefix in "[0-9]{0,3}",
        bad in "[a-zA-Z_ ,eE]",
        suffix in "[0-9.]{0,3}",
    ) {
        let input = format!("{prefix}{bad}{suffix}");
        let result = Rational::parse_decimal(&input);
        prop_assert!(
            matches!(
                result,
                Err(TimeError::Parse {
                    kind: ParseErrorKind::InvalidCharacter { .. }
                })
            ),
            "{input:?} gave {result:?}"
        );
    }

    #[test]
    fn prop_remap_composition_matches_sequential_application(
        outer_offset in remap_rational(),
        outer_scale in remap_rational(),
        inner_offset in remap_rational(),
        inner_scale in remap_rational(),
        time in remap_rational(),
    ) {
        let outer = TimeRemap::new(Timestamp::new(outer_offset), outer_scale);
        let inner = TimeRemap::new(Timestamp::new(inner_offset), inner_scale);
        let time = Timestamp::new(time);
        let composed = outer.then(inner).unwrap();
        let sequential = inner.apply(outer.apply(time).unwrap()).unwrap();
        prop_assert_eq!(composed.apply(time), Ok(sequential));
    }

    #[test]
    fn prop_remap_inverse_round_trips(
        offset in remap_rational(),
        scale in remap_rational(),
        time in remap_rational(),
    ) {
        let remap = TimeRemap::new(Timestamp::new(offset), scale);
        let time = Timestamp::new(time);
        if scale.is_zero() {
            prop_assert_eq!(remap.inverse(), Err(TimeError::ZeroScale));
            return Ok(());
        }
        let inverse = remap.inverse().unwrap();
        let local = remap.apply(time).unwrap();
        prop_assert_eq!(inverse.apply(local), Ok(time));
        prop_assert_eq!(remap.then(inverse), Ok(TimeRemap::IDENTITY));
        prop_assert_eq!(inverse.then(remap), Ok(TimeRemap::IDENTITY));
        prop_assert_eq!(inverse.inverse(), Ok(remap));
    }

    #[test]
    fn prop_remap_with_extreme_values_never_panics(
        offset in any_rational(),
        scale in any_rational(),
        time in any_rational(),
    ) {
        let remap = TimeRemap::new(Timestamp::new(offset), scale);
        for result in [remap.apply(Timestamp::new(time)).map(|_| ()), remap.then(remap).map(|_| ())] {
            if let Err(error) = result {
                prop_assert_eq!(error, TimeError::Overflow);
            }
        }
        match remap.inverse() {
            Ok(inverse) => assert_normalized(inverse.scale()),
            Err(error) => prop_assert!(matches!(error, TimeError::Overflow | TimeError::ZeroScale)),
        }
    }
}

/// A 20-digit fraction whose reduced denominator still fits in `i64`, so the
/// value is accepted, while the unreduced denominator is `10^20`. Comparing it
/// by cross-multiplication overflowed `i128`; this input was found by
/// `prop_decimal_parse_matches_integer_construction`.
#[test]
fn long_decimal_fraction_compares_without_overflow() {
    let text = "87.11230000023157930240";
    let num: i128 = 8_711_230_000_023_157_930_240;
    let den: i128 = 100_000_000_000_000_000_000;
    let parsed = Rational::parse_decimal(text).unwrap();
    assert_normalized(parsed);
    assert!(same_value(parsed, num, den), "{text} parsed as {parsed}");
}
