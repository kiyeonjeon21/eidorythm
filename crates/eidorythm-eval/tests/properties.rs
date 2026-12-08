//! Property tests: evaluation of valid projects succeeds at every time in
//! range, interpolation stays between and lands on keyframe values, and
//! evaluation is repeatable.

use std::path::Path;
use std::sync::LazyLock;

use eidorythm_eval::{EvaluatedScene, evaluate};
use eidorythm_scene::{
    Animatable, Color, Composition, CompositionRef, Easing, Ellipse, FORMAT_VERSION, FontWeight,
    Group, Keyframe, Node, NodeContent, Project, Rect, Repeat, RoundedRect, Size, Text,
    TimeInterval, Transform, Vec2, load_and_validate, validate,
};
use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};
use proptest::collection::vec;
use proptest::prelude::*;

fn rational(numerator: core::ops::Range<i64>, denominator: i64) -> BoxedStrategy<Rational> {
    (numerator, 1..=denominator)
        .prop_map(|(num, den)| Rational::new(num, den).unwrap())
        .boxed()
}

/// A positive rational from 1/8 to 40.
fn positive() -> BoxedStrategy<Rational> {
    rational(1..41, 8)
}

fn easing() -> impl Strategy<Value = Easing> + Clone {
    prop_oneof![
        Just(Easing::Linear),
        Just(Easing::Step),
        (0.0..=1.0, -2.0..3.0, 0.0..=1.0, -2.0..3.0)
            .prop_map(|(x1, y1, x2, y2)| Easing::CubicBezier { x1, y1, x2, y2 }),
    ]
}

/// Keyframes with strictly increasing times from `start`.
fn keyframes<T: Clone + core::fmt::Debug + 'static>(
    start: BoxedStrategy<Rational>,
    value: impl Strategy<Value = T> + Clone + 'static,
) -> BoxedStrategy<Vec<Keyframe<T>>> {
    (start, vec((positive(), value, easing()), 1..5))
        .prop_map(|(start, steps)| {
            let mut time = start;
            let mut list = Vec::new();
            for (step, value, easing) in steps {
                list.push(Keyframe {
                    time: Timestamp::new(time),
                    value,
                    easing,
                });
                time = time.checked_add(step).unwrap();
            }
            list
        })
        .boxed()
}

fn animatable<T: Clone + core::fmt::Debug + 'static>(
    value: impl Strategy<Value = T> + Clone + 'static,
) -> BoxedStrategy<Animatable<T>> {
    prop_oneof![
        value.clone().prop_map(Animatable::Static),
        keyframes(rational(-40..40, 4), value).prop_map(Animatable::Keyframes),
    ]
    .boxed()
}

fn number() -> impl Strategy<Value = f64> + Clone {
    -1000.0..1000.0
}

fn unit() -> impl Strategy<Value = f64> + Clone {
    0.0..=1.0
}

fn vec2(component: impl Strategy<Value = f64> + Clone) -> impl Strategy<Value = Vec2> + Clone {
    (component.clone(), component).prop_map(|(x, y)| Vec2 { x, y })
}

fn size() -> impl Strategy<Value = Size> + Clone {
    (0.0..500.0, 0.0..500.0).prop_map(|(width, height)| Size { width, height })
}

fn color() -> impl Strategy<Value = Color> + Clone {
    (unit(), unit(), unit(), unit()).prop_map(|(r, g, b, a)| Color { r, g, b, a })
}

fn transform() -> impl Strategy<Value = Transform> {
    (
        animatable(vec2(number())),
        animatable(vec2(number())),
        animatable(vec2(-3.0..3.0)),
        animatable(number()),
    )
        .prop_map(|(anchor, position, scale, rotation)| Transform {
            anchor,
            position,
            scale,
            rotation,
        })
}

fn interval() -> impl Strategy<Value = TimeInterval> {
    (rational(-20..40, 4), positive()).prop_map(|(start, length)| TimeInterval {
        start: Timestamp::new(start),
        end: Timestamp::new(start.checked_add(length).unwrap()),
    })
}

fn repeat() -> impl Strategy<Value = Option<Repeat>> {
    proptest::option::of((positive(), 1..5_u32).prop_map(|(period, count)| Repeat {
        period: Duration::new(period),
        count,
    }))
}

/// Shape and text content; with `instance`, also a `composition` node
/// placing the composition `inner`.
fn leaf_content(instance: bool) -> BoxedStrategy<NodeContent> {
    let fill = || proptest::option::of(animatable(color()));
    let shapes = prop_oneof![
        (animatable(size()), fill()).prop_map(|(size, fill)| NodeContent::Rect(Rect {
            size,
            fill,
            stroke: None,
        })),
        (animatable(size()), animatable(0.0..50.0), fill()).prop_map(
            |(size, corner_radius, fill)| NodeContent::RoundedRect(RoundedRect {
                size,
                corner_radius,
                fill,
                stroke: None,
            })
        ),
        (animatable(size()), fill()).prop_map(|(size, fill)| NodeContent::Ellipse(Ellipse {
            size,
            fill,
            stroke: None,
        })),
        (
            any::<bool>(),
            animatable(0.0..200.0),
            animatable(-50.0..50.0),
            animatable(color())
        )
            .prop_map(|(semibold, font_size, letter_spacing, color)| {
                NodeContent::Text(Text {
                    text: "t".to_owned(),
                    font: None,
                    font_weight: if semibold {
                        FontWeight::Semibold
                    } else {
                        FontWeight::Regular
                    },
                    font_size,
                    letter_spacing,
                    color,
                })
            }),
    ];
    if instance {
        prop_oneof![
            3 => shapes,
            1 => Just(NodeContent::Composition(CompositionRef {
                composition: "inner".to_owned(),
            })),
        ]
        .boxed()
    } else {
        shapes.boxed()
    }
}

/// A node with the given content and generated placement and timing; its id
/// is set later by [`renumber`].
fn node_with(content: BoxedStrategy<NodeContent>) -> BoxedStrategy<Node> {
    (
        transform(),
        animatable(unit()),
        rational(-20..20, 4),
        repeat(),
        vec(interval(), 0..3),
        content,
    )
        .prop_map(
            |(transform, opacity, offset, repeat, visibility, content)| Node {
                transform,
                opacity,
                time_offset: Duration::new(offset),
                repeat,
                visibility,
                ..Node::new("", content)
            },
        )
        .boxed()
}

fn tree(instance: bool) -> BoxedStrategy<Node> {
    node_with(leaf_content(instance))
        .prop_recursive(3, 24, 4, |inner| {
            node_with(
                vec(inner, 0..4)
                    .prop_map(|children| NodeContent::Group(Group { children }))
                    .boxed(),
            )
        })
        .boxed()
}

/// Gives every node a unique id, as validation requires.
fn renumber(project: &mut Project) {
    fn visit(node: &mut Node, next: &mut usize) {
        node.id = format!("n{next}");
        *next += 1;
        if let NodeContent::Group(group) = &mut node.content {
            for child in &mut group.children {
                visit(child, next);
            }
        }
    }
    let mut next = 0;
    for composition in &mut project.compositions {
        for node in &mut composition.nodes {
            visit(node, &mut next);
        }
    }
}

/// A valid project with a composition `main` that may place a composition
/// `inner`, and a time in `main`'s range.
fn project_and_time() -> impl Strategy<Value = (Project, Timestamp)> {
    (
        positive(),
        vec(tree(true), 0..5),
        positive(),
        vec(tree(false), 0..4),
        0..1000_i64,
    )
        .prop_map(|(duration, nodes, inner_duration, inner_nodes, step)| {
            let composition = |id: &str, duration: Rational, nodes| Composition {
                id: id.to_owned(),
                width: 640,
                height: 360,
                frame_rate: FrameRate::FPS_30,
                duration: Duration::new(duration),
                nodes,
            };
            let mut project = Project {
                version: FORMAT_VERSION,
                revision: 0,
                assets: Vec::new(),
                compositions: vec![
                    composition("main", duration, nodes),
                    composition("inner", inner_duration, inner_nodes),
                ],
            };
            renumber(&mut project);
            let fraction = Rational::new(step, 1000).unwrap();
            let time = Timestamp::new(duration.checked_mul(fraction).unwrap());
            (project, time)
        })
}

static COMPREHENSIVE: LazyLock<Project> = LazyLock::new(|| {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/projects/valid/comprehensive.eido");
    load_and_validate(&std::fs::read_to_string(path).unwrap()).unwrap()
});

/// A project with one node `n` whose rotation is `rotation`, in a
/// composition `main` of 1000 seconds.
fn rotating(rotation: Animatable<f64>) -> Project {
    Project {
        version: FORMAT_VERSION,
        revision: 0,
        assets: Vec::new(),
        compositions: vec![Composition {
            id: "main".to_owned(),
            width: 64,
            height: 64,
            frame_rate: FrameRate::FPS_24,
            duration: Duration::from_secs(1000),
            nodes: vec![Node {
                transform: Transform {
                    rotation,
                    ..Transform::identity()
                },
                ..Node::new(
                    "n",
                    NodeContent::Group(Group {
                        children: Vec::new(),
                    }),
                )
            }],
        }],
    }
}

/// The nodes of composition `main` in evaluation order, each with its depth
/// and its number of descendants, including the content of the compositions
/// it places.
fn outline(project: &Project) -> Vec<(String, usize, usize)> {
    fn visit(
        project: &Project,
        node: &Node,
        depth: usize,
        out: &mut Vec<(String, usize, usize)>,
    ) -> usize {
        let index = out.len();
        out.push((node.id.clone(), depth, 0));
        let mut descendants = 0;
        match &node.content {
            NodeContent::Group(group) => {
                for child in &group.children {
                    descendants += visit(project, child, depth + 1, out);
                }
            }
            NodeContent::Composition(reference) => {
                for child in &find(project, &reference.composition).nodes {
                    descendants += visit(project, child, depth + 1, out);
                }
            }
            _ => {}
        }
        out[index].2 = descendants;
        descendants + 1
    }
    fn find<'a>(project: &'a Project, id: &str) -> &'a Composition {
        project
            .compositions
            .iter()
            .find(|composition| composition.id == id)
            .unwrap()
    }
    let mut out = Vec::new();
    for node in &find(project, "main").nodes {
        visit(project, node, 1, &mut out);
    }
    out
}

fn rotation(scene: &EvaluatedScene) -> f64 {
    scene.nodes[0].rotation
}

proptest! {
    #[test]
    fn valid_projects_evaluate_at_every_time_in_range((project, time) in project_and_time()) {
        let diagnostics = validate(&project);
        prop_assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let scene = evaluate(&project, "main", time);
        prop_assert!(scene.is_ok(), "at {time}: {scene:?}");
        let scene = scene.unwrap();
        // Walking the document gives each node's depth and number of
        // descendants; the flat list must reproduce both, so that the
        // following nodes with a larger depth are exactly the descendants.
        let expected = outline(&project);
        prop_assert_eq!(scene.nodes.len(), expected.len());
        for (index, node) in scene.nodes.iter().enumerate() {
            prop_assert_eq!(node.draw_order, index);
            let (id, depth, descendants) = &expected[index];
            prop_assert_eq!(&node.id, id);
            prop_assert_eq!(node.depth, *depth);
            let range = scene.nodes[index + 1..]
                .iter()
                .take_while(|later| later.depth > node.depth)
                .count();
            prop_assert_eq!(range, *descendants, "descendants of {}", index);
            prop_assert!((0.0..=1.0).contains(&node.opacity));
            prop_assert!(node.transform.iter().all(|value| value.is_finite()));
        }

        // Evaluating the same input again gives the same scene and bytes.
        let again = evaluate(&project, "main", time).unwrap();
        prop_assert_eq!(
            serde_json::to_string(&again).unwrap(),
            serde_json::to_string(&scene).unwrap()
        );
        prop_assert_eq!(again, scene);
    }

    #[test]
    fn fixture_evaluates_at_every_time_in_range(
        (numerator, denominator) in (1..=100_000_i64).prop_flat_map(|den| (0..10 * den, Just(den)))
    ) {
        let time = Timestamp::new(Rational::new(numerator, denominator).unwrap());
        let scene = evaluate(&COMPREHENSIVE, "main", time);
        prop_assert!(scene.is_ok(), "at {time}: {scene:?}");
        let scene = scene.unwrap();
        prop_assert_eq!(scene.nodes.len(), 9);
        prop_assert_eq!(evaluate(&COMPREHENSIVE, "main", time).unwrap(), scene);
    }

    #[test]
    fn linear_value_lies_between_its_keyframes(
        start in rational(0..40, 8),
        span in positive(),
        (part, whole) in (2..1000_i64).prop_flat_map(|whole| (1..whole, Just(whole))),
        first in -1e6..1e6_f64,
        second in -1e6..1e6_f64,
    ) {
        let end = start.checked_add(span).unwrap();
        let project = rotating(Animatable::Keyframes(vec![
            Keyframe { time: Timestamp::new(start), value: first, easing: Easing::Linear },
            Keyframe { time: Timestamp::new(end), value: second, easing: Easing::Linear },
        ]));
        let fraction = Rational::new(part, whole).unwrap();
        let time = start.checked_add(span.checked_mul(fraction).unwrap()).unwrap();
        let value = rotation(&evaluate(&project, "main", Timestamp::new(time)).unwrap());
        prop_assert!(
            first.min(second) <= value && value <= first.max(second),
            "{value} not between {first} and {second}"
        );
    }

    #[test]
    fn value_at_a_keyframe_time_is_that_keyframe_value(
        list in keyframes(rational(0..40, 8), prop_oneof![
            -1e6..1e6_f64,
            Just(0.1),
            Just(-0.0),
            Just(1e-300),
        ]),
    ) {
        let project = rotating(Animatable::Keyframes(list.clone()));
        for keyframe in &list {
            let scene = evaluate(&project, "main", keyframe.time).unwrap();
            prop_assert_eq!(rotation(&scene).to_bits(), keyframe.value.to_bits());
        }
    }
}
