//! Evaluation tests against hand-computed values.
//!
//! Every expected number is a literal or derived in the test from the
//! definition it checks, never from the code under test.

use std::path::Path;

use eidorythm_eval::{EvalError, EvaluatedContent, EvaluatedNode, EvaluatedScene, evaluate};
use eidorythm_scene::{
    Animatable, Color, Composition, CompositionRef, Easing, ErrorCode, FORMAT_VERSION, FontWeight,
    Group, Keyframe, MAX_TOTAL_NESTING_DEPTH, Node, NodeContent, Project, Rect, Repeat,
    RoundedRect, Size, Text, TimeInterval, Transform, Vec2, load_and_validate, validate,
};
use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};

fn r(num: i64, den: i64) -> Rational {
    Rational::new(num, den).unwrap()
}

fn t(num: i64, den: i64) -> Timestamp {
    Timestamp::new(r(num, den))
}

fn secs(seconds: i64) -> Timestamp {
    Timestamp::from_secs(seconds)
}

fn keyframes<T>(list: Vec<(Timestamp, T, Easing)>) -> Animatable<T> {
    Animatable::Keyframes(
        list.into_iter()
            .map(|(time, value, easing)| Keyframe {
                time,
                value,
                easing,
            })
            .collect(),
    )
}

fn vec2(x: f64, y: f64) -> Vec2 {
    Vec2 { x, y }
}

fn size(width: f64, height: f64) -> Size {
    Size { width, height }
}

fn color(r: f64, g: f64, b: f64, a: f64) -> Color {
    Color { r, g, b, a }
}

fn rect(id: &str) -> Node {
    Node::new(
        id,
        NodeContent::Rect(Rect {
            size: Animatable::Static(size(10.0, 10.0)),
            fill: None,
            stroke: None,
        }),
    )
}

fn group(id: &str, children: Vec<Node>) -> Node {
    Node::new(id, NodeContent::Group(Group { children }))
}

fn instance(id: &str, composition: &str) -> Node {
    Node::new(
        id,
        NodeContent::Composition(CompositionRef {
            composition: composition.to_owned(),
        }),
    )
}

fn composition(id: &str, frame_rate: FrameRate, duration: i64, nodes: Vec<Node>) -> Composition {
    Composition {
        id: id.to_owned(),
        width: 640,
        height: 360,
        frame_rate,
        duration: Duration::from_secs(duration),
        nodes,
    }
}

/// A project with one 10-second composition `main` at 30 frames per second.
fn project(nodes: Vec<Node>) -> Project {
    projects(vec![composition("main", FrameRate::FPS_30, 10, nodes)])
}

fn projects(compositions: Vec<Composition>) -> Project {
    Project {
        version: FORMAT_VERSION,
        revision: 0,
        assets: Vec::new(),
        compositions,
    }
}

fn eval(project: &Project, time: Timestamp) -> EvaluatedScene {
    evaluate(project, "main", time).unwrap_or_else(|error| panic!("at {time}: {error}"))
}

fn node<'a>(scene: &'a EvaluatedScene, id: &str) -> &'a EvaluatedNode {
    scene
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap_or_else(|| panic!("no node {id}"))
}

fn rotation_at(project: &Project, id: &str, time: Timestamp) -> f64 {
    node(&eval(project, time), id).rotation
}

fn position_at(project: &Project, id: &str, time: Timestamp) -> Vec2 {
    node(&eval(project, time), id).position
}

fn shape(node: &EvaluatedNode) -> (Size, Option<Color>) {
    match &node.content {
        EvaluatedContent::Rect(shape) | EvaluatedContent::Ellipse(shape) => {
            (shape.size, shape.fill)
        }
        other => panic!("not a rect or ellipse: {other:?}"),
    }
}

fn corner_radius(node: &EvaluatedNode) -> f64 {
    match &node.content {
        EvaluatedContent::RoundedRect(rect) => rect.corner_radius,
        other => panic!("not a rounded rect: {other:?}"),
    }
}

fn close(actual: f64, expected: f64, tolerance: f64) -> bool {
    (actual - expected).abs() <= tolerance
}

/// A node whose rotation, an unrestricted scalar, carries the keyframes.
fn rotating(id: &str, rotation: Animatable<f64>) -> Node {
    Node {
        transform: Transform {
            rotation,
            ..Transform::identity()
        },
        ..rect(id)
    }
}

// Easing.

#[test]
fn linear_easing_at_several_parameters() {
    let project = project(vec![rotating(
        "n",
        keyframes(vec![
            (secs(0), 0.0, Easing::Linear),
            (secs(4), 10.0, Easing::Linear),
        ]),
    )]);
    for (time, expected) in [
        (secs(1), 2.5),
        (secs(2), 5.0),
        (secs(3), 7.5),
        (t(2, 5), 1.0),
    ] {
        let value = rotation_at(&project, "n", time);
        assert!(close(value, expected, 1e-12), "at {time}: {value}");
    }
    // u = 1/4 between 0 and 10 is exactly 2.5.
    assert_eq!(rotation_at(&project, "n", secs(1)), 2.5);
}

#[test]
fn step_easing_holds_until_the_next_keyframe() {
    let card = Node::new(
        "card",
        NodeContent::RoundedRect(RoundedRect {
            size: Animatable::Static(size(800.0, 450.0)),
            corner_radius: keyframes(vec![
                (secs(0), 0.0, Easing::Step),
                (secs(1), 24.0, Easing::Step),
            ]),
            fill: None,
            stroke: None,
        }),
    );
    let project = project(vec![card]);
    let radius = |time| corner_radius(node(&eval(&project, time), "card"));
    assert_eq!(radius(t(1, 2)), 0.0);
    assert_eq!(radius(t(999, 1000)), 0.0);
    assert_eq!(radius(t(29, 30)), 0.0);
    assert_eq!(radius(secs(1)), 24.0);
    assert_eq!(radius(t(1001, 1000)), 24.0);
}

#[test]
fn bezier_on_the_diagonal_equals_linear() {
    let project = project(vec![rotating(
        "n",
        keyframes(vec![
            (
                secs(0),
                0.0,
                Easing::CubicBezier {
                    x1: 0.3,
                    y1: 0.3,
                    x2: 0.7,
                    y2: 0.7,
                },
            ),
            (secs(1), 100.0, Easing::Linear),
        ]),
    )]);
    for (time, expected) in [(t(1, 10), 10.0), (t(1, 4), 25.0), (t(3, 5), 60.0)] {
        let value = rotation_at(&project, "n", time);
        assert!(close(value, expected, 1e-9), "at {time}: {value}");
    }
}

#[test]
fn symmetric_ease_in_out_is_half_way_at_the_middle() {
    let project = project(vec![rotating(
        "n",
        keyframes(vec![
            (
                secs(0),
                0.0,
                Easing::CubicBezier {
                    x1: 0.42,
                    y1: 0.0,
                    x2: 0.58,
                    y2: 1.0,
                },
            ),
            (secs(2), 1.0, Easing::Linear),
        ]),
    )]);
    let value = rotation_at(&project, "n", secs(1));
    assert!(close(value, 0.5, 1e-9), "{value}");
    assert_eq!(rotation_at(&project, "n", secs(0)), 0.0);
    assert_eq!(rotation_at(&project, "n", secs(2)), 1.0);
}

/// The Bernstein polynomial of one coordinate of a timing curve.
fn bezier(p1: f64, p2: f64, s: f64) -> f64 {
    3.0 * s * (1.0 - s).powi(2) * p1 + 3.0 * s.powi(2) * (1.0 - s) * p2 + s.powi(3)
}

/// The exact rational equal to an `f64` in `(0, 1)` with at most 60
/// fractional bits.
#[allow(clippy::cast_possible_truncation)]
fn dyadic(value: f64) -> Rational {
    assert!(0.0 < value && value < 1.0, "{value}");
    let numerator = value * 2.0_f64.powi(60);
    assert_eq!(numerator.fract(), 0.0, "{value} needs more than 60 bits");
    // Below 2^60 and integral, so the conversion is exact.
    r(numerator as i64, 1 << 60)
}

#[test]
fn asymmetric_bezier_matches_the_polynomial() {
    let (x1, y1, x2, y2) = (0.25, 0.1, 0.25, 1.0);
    let project = project(vec![rotating(
        "n",
        keyframes(vec![
            (secs(0), 0.0, Easing::CubicBezier { x1, y1, x2, y2 }),
            (secs(1), 1.0, Easing::Linear),
        ]),
    )]);
    for s in [0.1, 0.3, 0.5, 0.75, 0.9] {
        // The keyframes span one second, so the time is the parameter u.
        let u = dyadic(bezier(x1, x2, s));
        let expected = bezier(y1, y2, s);
        let value = rotation_at(&project, "n", Timestamp::new(u));
        assert!(
            close(value, expected, 1e-9),
            "s = {s}: {value} != {expected}"
        );
    }
}

// Keyframe boundaries.

#[test]
fn scalar_keyframe_boundaries() {
    let project = project(vec![rotating(
        "n",
        keyframes(vec![
            (secs(1), 0.1, Easing::Linear),
            (secs(3), 7.3, Easing::Linear),
            (secs(5), -2.9, Easing::Linear),
        ]),
    )]);
    let at = |time| rotation_at(&project, "n", time);
    // Before the first keyframe: its value.
    assert_eq!(at(secs(0)).to_bits(), 0.1_f64.to_bits());
    assert_eq!(at(t(999, 1000)).to_bits(), 0.1_f64.to_bits());
    // Exactly at each keyframe: its value, bit for bit.
    assert_eq!(at(secs(1)).to_bits(), 0.1_f64.to_bits());
    assert_eq!(at(secs(3)).to_bits(), 7.3_f64.to_bits());
    assert_eq!(at(secs(5)).to_bits(), (-2.9_f64).to_bits());
    // Between keyframes.
    assert!(close(at(secs(2)), 3.7, 1e-12), "{}", at(secs(2)));
    assert!(close(at(t(7, 2)), 7.3 - 10.2 / 4.0, 1e-12));
    // After the last keyframe: its value.
    assert_eq!(at(t(5001, 1000)).to_bits(), (-2.9_f64).to_bits());
    assert_eq!(at(t(99, 10)).to_bits(), (-2.9_f64).to_bits());
}

#[test]
fn vec2_keyframe_boundaries() {
    let project = project(vec![Node {
        transform: Transform {
            position: keyframes(vec![
                (secs(2), vec2(0.3, -1.7), Easing::Linear),
                (secs(4), vec2(100.3, 18.3), Easing::Linear),
            ]),
            ..Transform::identity()
        },
        ..rect("n")
    }]);
    let at = |time| position_at(&project, "n", time);
    assert_eq!(at(secs(1)), vec2(0.3, -1.7));
    assert_eq!(at(secs(2)), vec2(0.3, -1.7));
    let middle = at(secs(3));
    assert!(close(middle.x, 50.3, 1e-12) && close(middle.y, 8.3, 1e-12));
    let quarter = at(t(5, 2));
    assert!(close(quarter.x, 25.3, 1e-12) && close(quarter.y, 3.3, 1e-12));
    assert_eq!(at(secs(4)), vec2(100.3, 18.3));
    assert_eq!(at(secs(9)), vec2(100.3, 18.3));
}

#[test]
fn size_and_color_keyframe_boundaries() {
    let project = project(vec![Node::new(
        "n",
        NodeContent::Rect(Rect {
            size: keyframes(vec![
                (secs(1), size(10.0, 20.0), Easing::Linear),
                (secs(2), size(30.0, 60.0), Easing::Linear),
            ]),
            fill: Some(keyframes(vec![
                (secs(1), color(0.1, 0.2, 0.3, 1.0), Easing::Linear),
                (secs(3), color(0.5, 0.6, 0.7, 0.0), Easing::Linear),
            ])),
            stroke: None,
        }),
    )]);
    let at = |time| shape(node(&eval(&project, time), "n"));

    let (before_size, before_fill) = at(t(1, 2));
    assert_eq!(before_size, size(10.0, 20.0));
    assert_eq!(before_fill, Some(color(0.1, 0.2, 0.3, 1.0)));

    let (first_size, first_fill) = at(secs(1));
    assert_eq!(first_size, size(10.0, 20.0));
    assert_eq!(first_fill, Some(color(0.1, 0.2, 0.3, 1.0)));

    let (middle_size, middle_fill) = at(t(3, 2));
    assert!(close(middle_size.width, 20.0, 1e-12) && close(middle_size.height, 40.0, 1e-12));
    let middle_fill = middle_fill.unwrap();
    for (channel, expected) in [
        (middle_fill.r, 0.2),
        (middle_fill.g, 0.3),
        (middle_fill.b, 0.4),
        (middle_fill.a, 0.75),
    ] {
        assert!(close(channel, expected, 1e-12), "{middle_fill:?}");
    }

    let (last_size, _) = at(secs(2));
    assert_eq!(last_size, size(30.0, 60.0));
    let (_, last_fill) = at(secs(3));
    assert_eq!(last_fill, Some(color(0.5, 0.6, 0.7, 0.0)));
    let (after_size, after_fill) = at(secs(8));
    assert_eq!(after_size, size(30.0, 60.0));
    assert_eq!(after_fill, Some(color(0.5, 0.6, 0.7, 0.0)));
}

#[test]
fn overshooting_easing_is_limited_to_the_valid_range() {
    let overshoot = Easing::CubicBezier {
        x1: 0.5,
        y1: 3.0,
        x2: 0.5,
        y2: 3.0,
    };
    let project = project(vec![Node {
        opacity: keyframes(vec![(secs(0), 0.0, overshoot), (secs(1), 1.0, overshoot)]),
        transform: Transform {
            rotation: keyframes(vec![(secs(0), 0.0, overshoot), (secs(1), 1.0, overshoot)]),
            ..Transform::identity()
        },
        ..rect("n")
    }]);
    let scene = eval(&project, t(1, 2));
    let n = node(&scene, "n");
    // y(1/2) = 3/8 * 3 + 3/8 * 3 + 1/8 = 2.375: rotation is unrestricted,
    // opacity is limited to 1.
    assert!(close(n.rotation, 2.375, 1e-9), "{}", n.rotation);
    assert_eq!(n.opacity, 1.0);
}

// Visibility.

#[test]
fn visibility_interval_is_half_open() {
    let project = project(vec![Node {
        visibility: vec![TimeInterval {
            start: secs(2),
            end: secs(4),
        }],
        ..rect("n")
    }]);
    let visible = |time| node(&eval(&project, time), "n").visible;
    assert!(!visible(t(1999, 1000)));
    assert!(visible(secs(2)));
    assert!(visible(t(3999, 1000)));
    assert!(!visible(secs(4)));
    assert!(!visible(secs(0)));
}

#[test]
fn empty_visibility_is_always_visible() {
    let project = project(vec![rect("n")]);
    for time in [secs(0), t(1, 1000), secs(5), t(9999, 1000)] {
        assert!(node(&eval(&project, time), "n").visible, "{time}");
    }
}

#[test]
fn child_of_a_hidden_group_is_hidden_but_present() {
    let project = project(vec![Node {
        visibility: vec![TimeInterval {
            start: secs(1),
            end: secs(2),
        }],
        ..group("g", vec![rect("child")])
    }]);
    let hidden = eval(&project, secs(3));
    assert!(!node(&hidden, "g").visible);
    assert!(!node(&hidden, "child").visible);
    assert_eq!(hidden.nodes.len(), 2);
    let shown = eval(&project, secs(1));
    assert!(node(&shown, "g").visible && node(&shown, "child").visible);
}

#[test]
fn visibility_is_tested_on_the_parent_timeline() {
    // The child's interval [1, 2) is on the group's local time, which is the
    // composition time minus 3.
    let project = project(vec![Node {
        time_offset: Duration::from_secs(3),
        visibility: vec![TimeInterval {
            start: secs(3),
            end: secs(5),
        }],
        ..group(
            "g",
            vec![Node {
                visibility: vec![TimeInterval {
                    start: secs(1),
                    end: secs(2),
                }],
                ..rect("child")
            }],
        )
    }]);
    let at = |time| {
        let scene = eval(&project, time);
        (node(&scene, "g").visible, node(&scene, "child").visible)
    };
    assert_eq!(at(secs(3)), (true, false));
    assert_eq!(at(secs(4)), (true, true));
    assert_eq!(at(t(4999, 1000)), (true, true));
    assert_eq!(at(secs(5)), (false, false));
}

// Offset and repetition.

fn ramp() -> Animatable<f64> {
    keyframes(vec![
        (secs(0), 10.0, Easing::Linear),
        (secs(1), 110.0, Easing::Linear),
    ])
}

#[test]
fn positive_offset_delays_the_local_timeline() {
    let project = project(vec![Node {
        time_offset: Duration::from_secs(2),
        ..rotating("n", ramp())
    }]);
    let scene = eval(&project, t(9, 4));
    let n = node(&scene, "n");
    assert_eq!(n.local_time, t(1, 4));
    assert_eq!(n.rotation, 35.0);
    let early = eval(&project, secs(1));
    assert_eq!(node(&early, "n").local_time, secs(-1));
    assert_eq!(node(&early, "n").rotation, 10.0);
}

#[test]
fn negative_offset_advances_the_local_timeline() {
    let project = project(vec![Node {
        time_offset: Duration::new(r(-1, 2)),
        ..rotating("n", ramp())
    }]);
    let n = eval(&project, secs(0));
    assert_eq!(node(&n, "n").local_time, t(1, 2));
    assert_eq!(node(&n, "n").rotation, 60.0);
    assert_eq!(node(&eval(&project, t(1, 2)), "n").rotation, 110.0);
}

fn repeating(offset: Duration) -> Project {
    project(vec![Node {
        time_offset: offset,
        repeat: Some(Repeat {
            period: Duration::from_secs(1),
            count: 3,
        }),
        ..rotating("n", ramp())
    }])
}

#[test]
fn repetition_restarts_at_each_seam() {
    let project = repeating(Duration::ZERO);
    let at = |time| {
        let scene = eval(&project, time);
        let n = node(&scene, "n");
        (n.local_time, n.rotation)
    };
    let start = at(secs(0));
    let before_period = at(t(999, 1000));
    assert_eq!(start, (secs(0), 10.0));
    assert_eq!(before_period.0, t(999, 1000));
    for seam in [1, 2] {
        assert_eq!(at(secs(seam)), start, "seam {seam}");
        assert_eq!(
            at(t(seam * 1000 - 1, 1000)),
            before_period,
            "before seam {seam}"
        );
        assert_eq!(at(t(seam * 2 + 1, 2)), at(t(1, 2)), "cycle {seam}");
    }
    // The last cycle ends just before period * count.
    assert_eq!(at(t(2999, 1000)), before_period);
}

#[test]
fn repetition_holds_at_the_period_after_the_span() {
    let project = repeating(Duration::ZERO);
    for time in [secs(3), t(3001, 1000), secs(7)] {
        let scene = eval(&project, time);
        let n = node(&scene, "n");
        assert_eq!(n.local_time, secs(1), "{time}");
        assert_eq!(n.rotation, 110.0, "{time}");
    }
}

#[test]
fn repetition_passes_negative_local_time_through() {
    let project = repeating(Duration::from_secs(2));
    let scene = eval(&project, t(1, 2));
    let n = node(&scene, "n");
    assert_eq!(n.local_time, t(-3, 2));
    assert_eq!(n.rotation, 10.0);
    // The cycles start at the offset.
    let seam = eval(&project, secs(3));
    assert_eq!(node(&seam, "n").local_time, secs(0));
    assert_eq!(node(&eval(&project, secs(5)), "n").local_time, secs(1));
}

// Nested compositions.

#[test]
fn nested_composition_time_is_exact_at_ntsc_frames() {
    let rate = FrameRate::NTSC_30;
    let project = projects(vec![
        composition(
            "main",
            rate,
            10,
            vec![Node {
                time_offset: Duration::from_secs(2),
                ..instance("instance", "inner")
            }],
        ),
        composition(
            "inner",
            FrameRate::FPS_24,
            1,
            vec![rotating("inner_node", ramp())],
        ),
    ]);
    let at = |frame| {
        let time = rate.time_of_frame(frame).unwrap();
        let scene = eval(&project, time);
        let n = node(&scene, "inner_node").clone();
        (time, n)
    };

    // Frame 59 starts at 59059/30000 s, just before the offset of 2 s.
    let (time, before) = at(59);
    assert_eq!(time, t(59059, 30000));
    assert!(!before.visible);
    assert_eq!(before.local_time, t(59059 - 60000, 30000));

    // Frame 60 starts at 1001/500 s, so the nested time is exactly 1/500 s.
    let (time, first) = at(60);
    assert_eq!(time, t(1001, 500));
    assert!(first.visible);
    assert_eq!(first.local_time, t(1, 500));
    assert!(close(first.rotation, 10.0 + 100.0 / 500.0, 1e-12));

    // Frame 89 is the last one before the nested duration of 1 s ends at 3 s.
    let (time, last) = at(89);
    assert_eq!(time, t(89089, 30000));
    assert!(last.visible);
    assert_eq!(last.local_time, t(29089, 30000));

    // Frame 90 starts at 3003/1000 s, past the nested duration.
    let (time, after) = at(90);
    assert_eq!(time, t(3003, 1000));
    assert!(!after.visible);
    assert_eq!(after.local_time, t(1003, 1000));

    // The instance itself has no visibility intervals and stays visible.
    let scene = eval(&project, rate.time_of_frame(59).unwrap());
    assert!(node(&scene, "instance").visible);
}

#[test]
fn nested_composition_is_hidden_exactly_at_its_duration() {
    let project = projects(vec![
        composition("main", FrameRate::FPS_30, 10, vec![instance("i", "inner")]),
        composition("inner", FrameRate::FPS_24, 2, vec![rect("inner_node")]),
    ]);
    let visible = |time| node(&eval(&project, time), "inner_node").visible;
    assert!(visible(secs(0)));
    assert!(visible(t(1999, 1000)));
    assert!(!visible(secs(2)));
    assert!(!visible(secs(9)));
}

// Transforms, opacity and draw order.

#[test]
fn world_transform_of_a_child_in_a_transformed_group() {
    let project = project(vec![Node {
        transform: Transform {
            anchor: Animatable::Static(vec2(10.0, 20.0)),
            position: Animatable::Static(vec2(100.0, 50.0)),
            scale: Animatable::Static(vec2(2.0, 3.0)),
            rotation: Animatable::Static(30.0),
        },
        ..group(
            "g",
            vec![Node {
                transform: Transform {
                    position: Animatable::Static(vec2(5.0, 7.0)),
                    ..Transform::identity()
                },
                ..rect("child")
            }],
        )
    }]);
    let scene = eval(&project, secs(0));

    // cos 30 = sqrt(3) / 2 and sin 30 = 1 / 2. The group maps p to
    // (100, 50) + R(30) S(2, 3) (p - (10, 20)), where R(30) turns +x toward
    // +y, so a = 2 cos, b = 2 sin, c = -3 sin, d = 3 cos.
    let root3 = 3.0_f64.sqrt();
    let (a, b, c, d) = (root3, 1.0, -1.5, 1.5 * root3);
    let group_expected = [
        a,
        b,
        c,
        d,
        100.0 - (a * 10.0 + c * 20.0),
        50.0 - (b * 10.0 + d * 20.0),
    ];
    // The child's origin is (5, 7) in the group: (5, 7) - (10, 20) is
    // (-5, -13), scaled (-10, -39), rotated (19.5 - 5 sqrt 3, -5 - 19.5 sqrt 3),
    // then moved by (100, 50).
    let child_expected = [a, b, c, d, 119.5 - 5.0 * root3, 45.0 - 19.5 * root3];

    for (id, expected) in [("g", group_expected), ("child", child_expected)] {
        let actual = node(&scene, id).transform;
        for (index, (value, want)) in actual.iter().zip(expected).enumerate() {
            assert!(
                close(*value, want, 1e-9),
                "{id} coefficient {index}: {actual:?} != {expected:?}"
            );
        }
    }
}

#[test]
fn opacity_is_the_product_of_the_ancestors() {
    let project = projects(vec![
        composition(
            "main",
            FrameRate::FPS_30,
            10,
            vec![Node {
                opacity: Animatable::Static(0.5),
                ..group(
                    "g",
                    vec![Node {
                        opacity: Animatable::Static(0.8),
                        ..instance("i", "inner")
                    }],
                )
            }],
        ),
        composition(
            "inner",
            FrameRate::FPS_24,
            5,
            vec![Node {
                opacity: Animatable::Static(0.25),
                ..rect("leaf")
            }],
        ),
    ]);
    let scene = eval(&project, secs(1));
    assert_eq!(node(&scene, "g").opacity, 0.5);
    assert!(close(node(&scene, "i").opacity, 0.4, 1e-15));
    assert!(close(node(&scene, "leaf").opacity, 0.1, 1e-15));
}

#[test]
fn draw_order_is_depth_first_document_order() {
    let placed = |id: &str, x: f64| Node {
        transform: Transform {
            position: Animatable::Static(vec2(x, 0.0)),
            ..Transform::identity()
        },
        ..instance(id, "inner")
    };
    let project = projects(vec![
        composition(
            "main",
            FrameRate::FPS_30,
            10,
            vec![
                rect("background"),
                group("g", vec![rect("a"), group("h", vec![rect("b")])]),
                placed("first", 100.0),
                rect("middle"),
                placed("second", 300.0),
                rect("top"),
            ],
        ),
        composition(
            "inner",
            FrameRate::FPS_24,
            5,
            vec![Node {
                transform: Transform {
                    position: Animatable::Static(vec2(7.0, 9.0)),
                    ..Transform::identity()
                },
                ..rect("inner_node")
            }],
        ),
    ]);
    let scene = eval(&project, secs(0));
    let order: Vec<(&str, Vec<&str>)> = scene
        .nodes
        .iter()
        .map(|node| {
            (
                node.id.as_str(),
                node.instance_path.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        order,
        vec![
            ("background", vec![]),
            ("g", vec![]),
            ("a", vec![]),
            ("h", vec![]),
            ("b", vec![]),
            ("first", vec![]),
            ("inner_node", vec!["first"]),
            ("middle", vec![]),
            ("second", vec![]),
            ("inner_node", vec!["second"]),
            ("top", vec![]),
        ]
    );
    for (index, node) in scene.nodes.iter().enumerate() {
        assert_eq!(node.draw_order, index);
    }
    // Depth counts through groups and `composition` nodes alike.
    let depths: Vec<usize> = scene.nodes.iter().map(|node| node.depth).collect();
    assert_eq!(depths, vec![1, 1, 2, 2, 3, 1, 2, 1, 1, 2, 1]);
    // Each copy of the nested node sits at its instance's position.
    assert_eq!(scene.nodes[6].transform, [1.0, 0.0, 0.0, 1.0, 107.0, 9.0]);
    assert_eq!(scene.nodes[9].transform, [1.0, 0.0, 0.0, 1.0, 307.0, 9.0]);
}

// Errors.

#[test]
fn missing_composition_is_an_error() {
    let project = project(vec![rect("n")]);
    let error = evaluate(&project, "nope", secs(0)).unwrap_err();
    assert_eq!(
        error,
        EvalError::UnknownComposition {
            composition: "nope".to_owned()
        }
    );
    assert_eq!(error.code(), ErrorCode::UnknownComposition);
}

#[test]
fn times_outside_the_composition_are_errors() {
    let project = project(vec![rect("n")]);
    for time in [t(-1, 1000), secs(-5), secs(10), t(10001, 1000), secs(11)] {
        let error = evaluate(&project, "main", time).unwrap_err();
        assert_eq!(
            error,
            EvalError::TimeOutOfRange {
                composition: "main".to_owned(),
                time,
                duration: Duration::from_secs(10),
            }
        );
        assert_eq!(error.code(), ErrorCode::TimeOutOfRange);
    }
}

#[test]
fn first_and_last_frame_times_succeed() {
    let rate = FrameRate::NTSC_30;
    let project = projects(vec![composition("main", rate, 10, vec![rect("n")])]);
    // 10 s at 30000/1001 is 300000/1001, about 299.7 frames: 300 frames,
    // the last starting at 299 * 1001 / 30000 s.
    let last = rate.time_of_frame(299).unwrap();
    assert_eq!(last, t(299_299, 30000));
    assert!(evaluate(&project, "main", Timestamp::ZERO).is_ok());
    assert!(evaluate(&project, "main", last).is_ok());
    assert!(evaluate(&project, "main", rate.time_of_frame(300).unwrap()).is_err());
}

#[test]
fn time_overflow_is_an_error() {
    let huge_offset = project(vec![Node {
        time_offset: Duration::from_secs(i64::MIN),
        ..rect("n")
    }]);
    let error = evaluate(&huge_offset, "main", secs(1)).unwrap_err();
    assert_eq!(
        error,
        EvalError::TimeOverflow {
            node_id: "n".to_owned()
        }
    );
    assert_eq!(error.code(), ErrorCode::TimeOverflow);

    // 1/3 minus an offset of 1/(2^63 - 1) needs a denominator of 3 (2^63 - 1).
    let tiny_offset = project(vec![Node {
        time_offset: Duration::new(r(1, i64::MAX)),
        ..rect("n")
    }]);
    let error = evaluate(&tiny_offset, "main", t(1, 3)).unwrap_err();
    assert_eq!(error.code(), ErrorCode::TimeOverflow);
}

#[test]
fn non_finite_results_are_errors() {
    let project = project(vec![Node {
        transform: Transform {
            scale: Animatable::Static(vec2(f64::MAX, 1.0)),
            ..Transform::identity()
        },
        ..group(
            "g",
            vec![Node {
                transform: Transform {
                    scale: Animatable::Static(vec2(4.0, 1.0)),
                    ..Transform::identity()
                },
                ..rect("child")
            }],
        )
    }]);
    let error = evaluate(&project, "main", secs(0)).unwrap_err();
    assert_eq!(
        error,
        EvalError::NonFiniteResult {
            node_id: "child".to_owned(),
            property: "transform",
        }
    );
    assert_eq!(error.code(), ErrorCode::NonFiniteResult);
}

#[test]
fn unvalidated_projects_fail_without_panicking() {
    let dangling = project(vec![instance("i", "missing")]);
    assert_eq!(
        evaluate(&dangling, "main", secs(0)).unwrap_err().code(),
        ErrorCode::DanglingCompositionReference
    );

    let cyclic = projects(vec![
        composition("main", FrameRate::FPS_30, 10, vec![instance("to_b", "b")]),
        composition(
            "b",
            FrameRate::FPS_30,
            10,
            vec![instance("to_main", "main")],
        ),
    ]);
    assert_eq!(
        evaluate(&cyclic, "main", secs(0)).unwrap_err(),
        EvalError::CompositionCycle {
            node_id: "to_main".to_owned(),
            composition: "main".to_owned(),
        }
    );
    let itself = project(vec![instance("self", "main")]);
    assert_eq!(
        evaluate(&itself, "main", secs(0)).unwrap_err().code(),
        ErrorCode::CompositionCycle
    );

    let empty = project(vec![Node {
        opacity: Animatable::Keyframes(Vec::new()),
        ..rect("n")
    }]);
    assert_eq!(
        evaluate(&empty, "main", secs(0)).unwrap_err(),
        EvalError::EmptyKeyframes {
            node_id: "n".to_owned(),
            property: "opacity",
        }
    );

    let nan = project(vec![Node {
        opacity: Animatable::Static(f64::NAN),
        ..rect("n")
    }]);
    assert_eq!(
        evaluate(&nan, "main", secs(0)).unwrap_err().code(),
        ErrorCode::NonFiniteResult
    );
}

/// `levels` compositions `c0`, `c1`, ..., each placing the next with one
/// `composition` node `p<i>` at depth `i + 1`; the last holds one rect `leaf`,
/// which ends up at depth `levels` when `c0` is evaluated.
fn chain(levels: usize) -> Project {
    projects(
        (0..levels)
            .map(|level| {
                let node = if level + 1 < levels {
                    instance(&format!("p{level}"), &format!("c{}", level + 1))
                } else {
                    rect("leaf")
                };
                composition(&format!("c{level}"), FrameRate::FPS_30, 1, vec![node])
            })
            .collect(),
    )
}

/// Evaluates `c0` of `project` at 0 on a new thread with a 2 MiB stack, the
/// default size of a spawned thread, so that running out of stack would
/// crash the test.
fn evaluate_on_small_stack(project: Project) -> Result<EvaluatedScene, EvalError> {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || evaluate(&project, "c0", secs(0)))
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn nesting_at_the_total_limit_evaluates_on_a_small_stack() {
    let project = chain(MAX_TOTAL_NESTING_DEPTH);
    assert_eq!(validate(&project), []);
    let scene = evaluate_on_small_stack(project).unwrap();
    assert_eq!(scene.nodes.len(), MAX_TOTAL_NESTING_DEPTH);
    let leaf = node(&scene, "leaf");
    assert!(leaf.visible);
    assert_eq!(leaf.instance_path.len(), MAX_TOTAL_NESTING_DEPTH - 1);
    assert_eq!(leaf.instance_path.first().map(String::as_str), Some("p0"));
}

#[test]
fn nesting_past_the_total_limit_is_an_error_not_a_crash() {
    // Validation rejects the chain; evaluation stops at the first node past
    // the limit instead of recursing 5000 levels deep.
    let project = chain(5000);
    assert!(!validate(&project).is_empty());
    let error = evaluate_on_small_stack(project).unwrap_err();
    assert_eq!(
        error,
        EvalError::NestingTooDeep {
            node_id: format!("p{MAX_TOTAL_NESTING_DEPTH}"),
        }
    );
    assert_eq!(error.code(), ErrorCode::LimitNestingDepth);

    // Group nesting counts too, which only an unvalidated project can push
    // past the limit inside one composition.
    let mut deep = rect("leaf");
    for level in (1..=MAX_TOTAL_NESTING_DEPTH).rev() {
        deep = group(&format!("g{level}"), vec![deep]);
    }
    assert_eq!(
        evaluate(&project_named("c0", deep), "c0", secs(0)).unwrap_err(),
        EvalError::NestingTooDeep {
            node_id: "leaf".to_owned(),
        }
    );
}

fn project_named(id: &str, node: Node) -> Project {
    projects(vec![composition(id, FrameRate::FPS_30, 1, vec![node])])
}

// Determinism and serialization.

fn comprehensive() -> Project {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/projects/valid/comprehensive.eido");
    let text = std::fs::read_to_string(path).unwrap();
    load_and_validate(&text).unwrap()
}

#[test]
fn evaluation_order_does_not_change_results() {
    let project = comprehensive();
    let rate = FrameRate::NTSC_30;
    let times: Vec<Timestamp> = (0..300)
        .step_by(7)
        .map(|frame| rate.time_of_frame(frame).unwrap())
        .chain([t(5, 4), t(1001, 500), t(9, 2)])
        .collect();

    let sequential: Vec<(EvaluatedScene, String)> = times
        .iter()
        .map(|&time| {
            let scene = eval(&project, time);
            let json = serde_json::to_string(&scene).unwrap();
            (scene, json)
        })
        .collect();

    // A fixed permutation: multiplying by 17 modulo a prime is a bijection.
    let count = times.len();
    let prime = 47;
    assert!(count < prime);
    let mut shuffled: Vec<usize> = (0..prime)
        .map(|index| index * 17 % prime)
        .filter(|&index| index < count)
        .collect();
    shuffled.reverse();
    assert_eq!(shuffled.len(), count);

    for index in shuffled {
        let scene = eval(&project, times[index]);
        let json = serde_json::to_string(&scene).unwrap();
        assert_eq!(scene, sequential[index].0, "at {}", times[index]);
        assert_eq!(json, sequential[index].1, "at {}", times[index]);
    }
}

fn text(id: &str, font_weight: FontWeight, letter_spacing: Animatable<f64>) -> Node {
    Node::new(
        id,
        NodeContent::Text(Text {
            text: "Eidorythm".to_owned(),
            font: None,
            font_weight,
            font_size: Animatable::Static(48.0),
            letter_spacing,
            color: Animatable::Static(color(1.0, 1.0, 1.0, 1.0)),
        }),
    )
}

fn text_at(project: &Project, id: &str, time: Timestamp) -> (FontWeight, f64) {
    match &node(&eval(project, time), id).content {
        EvaluatedContent::Text(text) => (text.font_weight, text.letter_spacing),
        other => panic!("{id} is not a text node: {other:?}"),
    }
}

#[test]
fn text_carries_its_weight_and_letter_spacing() {
    let project = project(vec![
        text("regular", FontWeight::Regular, Animatable::Static(-3.5)),
        text(
            "semibold",
            FontWeight::Semibold,
            keyframes(vec![
                (secs(0), 0.0, Easing::Linear),
                (secs(1), 8.0, Easing::Linear),
                (secs(2), -4.0, Easing::Linear),
            ]),
        ),
    ]);
    assert_eq!(validate(&project), []);

    // A static value, negative included, is passed through unchanged.
    for time in [secs(0), t(3, 4), secs(2)] {
        let (weight, spacing) = text_at(&project, "regular", time);
        assert_eq!(weight, FontWeight::Regular);
        assert_eq!(spacing.to_bits(), (-3.5_f64).to_bits());
    }

    // A keyframed value is interpolated on the node's local timeline and is
    // not clamped at zero.
    let at = |time| text_at(&project, "semibold", time);
    assert_eq!(at(secs(0)), (FontWeight::Semibold, 0.0));
    assert_eq!(at(t(1, 2)).1, 4.0);
    assert_eq!(at(secs(1)).1, 8.0);
    assert_eq!(at(t(3, 2)).1, 2.0);
    assert_eq!(at(t(7, 4)).1, -1.0);
    assert_eq!(at(secs(2)).1, -4.0);
}

#[test]
fn times_serialize_as_exact_rational_strings() {
    let project = comprehensive();
    let scene = eval(&project, t(1001, 500));
    let json = serde_json::to_value(&scene).unwrap();
    assert_eq!(json["composition"], "main");
    assert_eq!(json["time"], "1001/500");
    assert_eq!(json["width"], 1920);
    assert_eq!(json["height"], 1080);
    let nodes = json["nodes"].as_array().unwrap();
    let title = nodes.iter().find(|n| n["id"] == "intro_title").unwrap();
    assert_eq!(title["local_time"], "1/500");
    assert_eq!(
        title["instance_path"],
        serde_json::json!(["intro_instance"])
    );
    assert_eq!(title["kind"], "text");
    assert_eq!(title["text"], "Intro");
    assert_eq!(title["font"], serde_json::Value::Null);
    assert_eq!(title["font_weight"], "semibold");
    // Letter spacing runs linearly from 6 at local 0 to -1.5 at local 1.
    let spacing = title["letter_spacing"].as_f64().unwrap();
    assert!(close(spacing, 6.0 - 7.5 / 500.0, 1e-12), "{spacing}");
    let wave = nodes.iter().find(|n| n["id"] == "wave").unwrap();
    assert_eq!(wave["kind"], "path");
    assert_eq!(wave["fill"], serde_json::Value::Null);
    assert_eq!(wave["stroke"]["width"], 4.0);
    // Members come in declaration order, and the transform has no negative
    // zero.
    assert_eq!(
        serde_json::to_string(&scene.nodes[0]).unwrap(),
        concat!(
            r#"{"id":"background","instance_path":[],"draw_order":0,"depth":1,"#,
            r#""visible":true,"#,
            r#""opacity":1.0,"local_time":"1001/500","anchor":{"x":0.0,"y":0.0},"#,
            r#""position":{"x":0.0,"y":0.0},"scale":{"x":1.0,"y":1.0},"rotation":0.0,"#,
            r#""transform":[1.0,0.0,0.0,1.0,0.0,0.0],"clip":null,"kind":"rect","#,
            r#""size":{"width":1920.0,"height":1080.0},"#,
            r#""fill":{"r":0.07,"g":0.08,"b":0.1,"a":1.0},"stroke":null}"#
        )
    );
}

#[test]
fn a_node_name_is_carried_into_the_scene_and_left_out_when_absent() {
    let mut named = rect("bar_1");
    named.name = Some("Bar 1 fill".to_owned());
    let project = project(vec![named, rect("plain")]);
    let scene = eval(&project, secs(0));
    assert_eq!(node(&scene, "bar_1").name.as_deref(), Some("Bar 1 fill"));
    assert_eq!(node(&scene, "plain").name, None);

    let json = serde_json::to_value(&scene).unwrap();
    let nodes = json["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["name"], "Bar 1 fill");
    assert!(nodes[1].get("name").is_none(), "{}", nodes[1]);
    // The name comes right after the id.
    let text = serde_json::to_string(&scene.nodes[0]).unwrap();
    assert!(
        text.starts_with(r#"{"id":"bar_1","name":"Bar 1 fill","instance_path":[]"#),
        "{text}"
    );
}

#[test]
fn comprehensive_fixture_at_five_quarters() {
    let project = comprehensive();
    let scene = eval(&project, t(5, 4));
    assert_eq!(scene.time, t(5, 4));
    assert_eq!(scene.nodes.len(), 9);

    let caption = node(&scene, "caption");
    assert!(caption.visible);
    assert_eq!(caption.opacity, 0.5);

    // The card's corner radius steps to 24 at 1 s.
    assert_eq!(corner_radius(node(&scene, "card")), 24.0);
    // The dot repeats every second: 5/4 is 1/4 into its second cycle.
    assert_eq!(node(&scene, "dot").local_time, t(1, 4));
    // The intro starts at 2 s.
    assert!(!node(&scene, "intro_title").visible);
    assert!(node(&scene, "intro_instance").visible);
}

#[test]
fn comprehensive_fixture_stage_moves_and_caption_fades() {
    let project = comprehensive();
    let stage = |time| node(&eval(&project, time), "stage").clone();
    assert_eq!(stage(secs(0)).position, vec2(560.0, 540.0));
    assert_eq!(stage(secs(2)).position, vec2(960.0, 540.0));
    assert!(close(stage(secs(1)).position.x, 760.0, 1e-9));
    assert_eq!(stage(secs(0)).rotation, -5.0);
    assert_ne!(stage(secs(0)).transform, stage(secs(2)).transform);
    // At 2 s the stage is unrotated, so its transform is a translation by
    // position - anchor = (960 - 400, 540 - 225).
    assert_eq!(stage(secs(2)).transform, [1.0, 0.0, 0.0, 1.0, 560.0, 315.0]);

    let caption = |time| node(&eval(&project, time), "caption").clone();
    assert!(!caption(t(1, 2)).visible);
    assert!(caption(secs(1)).visible);
    assert_eq!(caption(secs(1)).opacity, 0.0);
    assert_eq!(caption(t(3, 2)).opacity, 1.0);
    assert!(caption(t(4499, 1000)).visible);
    assert!(!caption(t(9, 2)).visible);
}
