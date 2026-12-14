//! Tests of the own-value sampler: it agrees with the evaluated scene, keeps
//! a node's own opacity under a transparent ancestor, and reports every edge
//! case of ADR 0006 with the stated code.

use eidorythm_eval::{
    EvalError, EvaluatedContent, EvaluatedNode, PropertySampleError, SampledValue, evaluate,
    sample_property,
};
use eidorythm_scene::{
    Animatable, Asset, AssetKind, Clip, Color, Composition, CompositionRef, Easing, Ellipse,
    ErrorCode, FORMAT_VERSION, FontWeight, Group, Image, Keyframe, MAX_TOTAL_NESTING_DEPTH, Node,
    NodeContent, Path, PathCommand, Project, PropertyName, Rect, Repeat, RoundedRect, Size, Stroke,
    Text, TimeInterval, Transform, Vec2, validate,
};
use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};

fn t(num: i64, den: i64) -> Timestamp {
    Timestamp::new(Rational::new(num, den).unwrap())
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

const EASE: Easing = Easing::CubicBezier {
    x1: 0.42,
    y1: 0.0,
    x2: 0.58,
    y2: 1.0,
};

/// An overshooting easing, so the limits of the evaluator take effect.
const OVERSHOOT: Easing = Easing::CubicBezier {
    x1: 0.5,
    y1: 3.0,
    x2: 0.5,
    y2: -2.0,
};

fn stroke() -> Stroke {
    Stroke {
        color: keyframes(vec![
            (secs(0), color(1.0, 0.0, 0.0, 1.0), OVERSHOOT),
            (secs(3), color(0.0, 0.0, 1.0, 0.5), Easing::Linear),
        ]),
        width: keyframes(vec![
            (secs(0), 4.0, OVERSHOOT),
            (secs(2), 0.0, Easing::Linear),
        ]),
    }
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

fn text(id: &str) -> Node {
    Node::new(
        id,
        NodeContent::Text(Text {
            text: "Hello".to_owned(),
            font: None,
            font_weight: FontWeight::Semibold,
            font_size: keyframes(vec![
                (secs(0), 24.0, Easing::Step),
                (secs(1), 48.0, OVERSHOOT),
                (secs(3), 12.0, Easing::Linear),
            ]),
            letter_spacing: keyframes(vec![(secs(0), -2.0, EASE), (secs(2), 6.0, Easing::Linear)]),
            color: keyframes(vec![
                (secs(0), color(0.0, 0.5, 1.0, 1.0), OVERSHOOT),
                (secs(2), color(1.0, 0.5, 0.0, 0.0), Easing::Linear),
            ]),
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

fn composition(id: &str, duration: i64, nodes: Vec<Node>) -> Composition {
    Composition {
        id: id.to_owned(),
        width: 640,
        height: 360,
        frame_rate: FrameRate::FPS_30,
        duration: Duration::from_secs(duration),
        nodes,
    }
}

fn projects(compositions: Vec<Composition>) -> Project {
    Project {
        version: FORMAT_VERSION,
        revision: 0,
        assets: Vec::new(),
        compositions,
    }
}

/// A project with one 10-second composition `main`.
fn project(nodes: Vec<Node>) -> Project {
    projects(vec![composition("main", 10, nodes)])
}

fn ramp() -> Animatable<f64> {
    keyframes(vec![
        (secs(0), 0.0, Easing::Linear),
        (secs(10), 100.0, Easing::Linear),
    ])
}

/// Every node kind, with groups, time offsets, repetition, linear, step,
/// eased and overshooting keyframes, a composition placed twice at different
/// offsets and a group whose opacity is not 1.
fn rich() -> Project {
    let shapes = Node {
        time_offset: Duration::new(Rational::new(1, 2).unwrap()),
        repeat: Some(Repeat {
            period: Duration::from_secs(3),
            count: 2,
        }),
        transform: Transform {
            position: keyframes(vec![
                (secs(0), vec2(0.0, 0.0), EASE),
                (secs(3), vec2(300.0, -60.0), Easing::Linear),
            ]),
            rotation: keyframes(vec![
                (secs(0), -30.0, Easing::Step),
                (secs(1), 45.0, Easing::Linear),
            ]),
            ..Transform::identity()
        },
        ..group(
            "shapes",
            vec![
                Node {
                    opacity: keyframes(vec![
                        (secs(0), 0.0, OVERSHOOT),
                        (secs(2), 1.0, Easing::Linear),
                    ]),
                    clip: Some(Clip {
                        origin: vec2(0.0, 0.0),
                        size: size(50.0, 50.0),
                        corner_radius: 4.0,
                    }),
                    transform: Transform {
                        anchor: keyframes(vec![
                            (secs(0), vec2(5.0, 5.0), EASE),
                            (secs(2), vec2(15.0, -5.0), Easing::Linear),
                        ]),
                        scale: keyframes(vec![
                            (secs(0), vec2(1.0, 1.0), OVERSHOOT),
                            (secs(2), vec2(2.0, 0.5), Easing::Linear),
                        ]),
                        ..Transform::identity()
                    },
                    ..Node::new(
                        "box",
                        NodeContent::Rect(Rect {
                            size: keyframes(vec![
                                (secs(0), size(10.0, 40.0), OVERSHOOT),
                                (secs(2), size(80.0, 0.0), Easing::Linear),
                            ]),
                            fill: Some(keyframes(vec![
                                (secs(0), color(0.0, 0.0, 0.0, 1.0), OVERSHOOT),
                                (secs(2), color(1.0, 1.0, 1.0, 1.0), Easing::Linear),
                            ])),
                            stroke: Some(stroke()),
                        }),
                    )
                },
                Node {
                    time_offset: Duration::new(Rational::new(1, 3).unwrap()),
                    ..Node::new(
                        "card",
                        NodeContent::RoundedRect(RoundedRect {
                            size: Animatable::Static(size(200.0, 100.0)),
                            corner_radius: keyframes(vec![
                                (secs(0), 12.0, OVERSHOOT),
                                (secs(2), 0.0, Easing::Linear),
                            ]),
                            fill: None,
                            stroke: Some(stroke()),
                        }),
                    )
                },
                text("label"),
            ],
        )
    };
    let dot = Node::new(
        "dot",
        NodeContent::Ellipse(Ellipse {
            size: Animatable::Static(size(20.0, 20.0)),
            fill: Some(Animatable::Static(color(0.2, 0.4, 0.6, 0.8))),
            stroke: None,
        }),
    );
    let line = Node {
        repeat: Some(Repeat {
            period: Duration::new(Rational::new(5, 2).unwrap()),
            count: 3,
        }),
        ..Node::new(
            "line",
            NodeContent::Path(Path {
                commands: vec![
                    PathCommand::MoveTo(vec2(0.0, 0.0)),
                    PathCommand::LineTo(vec2(10.0, 0.0)),
                    PathCommand::Close,
                ],
                fill: Some(keyframes(vec![
                    (secs(0), color(1.0, 0.0, 0.0, 1.0), EASE),
                    (secs(2), color(0.0, 1.0, 0.0, 1.0), Easing::Linear),
                ])),
                stroke: Some(stroke()),
            }),
        )
    };
    let picture = Node::new(
        "picture",
        NodeContent::Image(Image {
            asset: "photo".to_owned(),
            size: keyframes(vec![
                (secs(0), size(100.0, 50.0), EASE),
                (secs(4), size(200.0, 100.0), Easing::Linear),
            ]),
        }),
    );
    let faded = Node {
        opacity: Animatable::Static(0.5),
        ..group(
            "faded",
            vec![Node {
                opacity: keyframes(vec![
                    (secs(0), 1.0, Easing::Linear),
                    (secs(10), 0.0, Easing::Linear),
                ]),
                ..rect("dimmed")
            }],
        )
    };
    let left = instance("left", "badge");
    let right = Node {
        time_offset: Duration::new(Rational::new(3, 2).unwrap()),
        ..instance("right", "badge")
    };
    let badge = composition(
        "badge",
        4,
        vec![Node {
            transform: Transform {
                rotation: ramp(),
                ..Transform::identity()
            },
            ..group(
                "badge_group",
                vec![Node {
                    opacity: keyframes(vec![(secs(0), 0.0, EASE), (secs(4), 1.0, Easing::Linear)]),
                    transform: Transform {
                        position: keyframes(vec![
                            (secs(0), vec2(0.0, 0.0), EASE),
                            (secs(4), vec2(400.0, 200.0), Easing::Linear),
                        ]),
                        ..Transform::identity()
                    },
                    ..text("badge_text")
                }],
            )
        }],
    );
    let mut project = projects(vec![
        composition(
            "main",
            10,
            vec![shapes, dot, line, picture, faded, left, right],
        ),
        badge,
    ]);
    project.assets.push(Asset {
        id: "photo".to_owned(),
        kind: AssetKind::Image,
        path: "photo.png".to_owned(),
    });
    project
}

/// The value of `property` that `node` holds, read from the evaluated scene,
/// or `None` when the sampler must answer `unknown_property`; `opacity` is
/// handled by the caller.
fn evaluated(node: &EvaluatedNode, property: PropertyName) -> Option<SampledValue> {
    let (size, corner_radius, fill, stroke) = match &node.content {
        EvaluatedContent::Rect(shape) | EvaluatedContent::Ellipse(shape) => {
            (Some(shape.size), None, Some(shape.fill), Some(shape.stroke))
        }
        EvaluatedContent::RoundedRect(rect) => (
            Some(rect.size),
            Some(rect.corner_radius),
            Some(rect.fill),
            Some(rect.stroke),
        ),
        EvaluatedContent::Path(path) => (None, None, Some(path.fill), Some(path.stroke)),
        EvaluatedContent::Image(image) => (Some(image.size), None, None, None),
        EvaluatedContent::Group | EvaluatedContent::Text(_) | EvaluatedContent::Composition(_) => {
            (None, None, None, None)
        }
    };
    let text = match &node.content {
        EvaluatedContent::Text(text) => Some(text),
        _ => None,
    };
    let stroke = stroke.flatten();
    match property {
        PropertyName::TransformAnchor => Some(SampledValue::Vec2(node.anchor)),
        PropertyName::TransformPosition => Some(SampledValue::Vec2(node.position)),
        PropertyName::TransformScale => Some(SampledValue::Vec2(node.scale)),
        PropertyName::TransformRotation => Some(SampledValue::Number(node.rotation)),
        PropertyName::Opacity => unreachable!("opacity is compared by the caller"),
        PropertyName::ContentSize => size.map(SampledValue::Size),
        PropertyName::ContentCornerRadius => corner_radius.map(SampledValue::Number),
        PropertyName::ContentFill => fill.flatten().map(SampledValue::Color),
        PropertyName::ContentStrokeColor => stroke.map(|stroke| SampledValue::Color(stroke.color)),
        PropertyName::ContentStrokeWidth => stroke.map(|stroke| SampledValue::Number(stroke.width)),
        PropertyName::ContentFontSize => text.map(|text| SampledValue::Number(text.font_size)),
        PropertyName::ContentLetterSpacing => {
            text.map(|text| SampledValue::Number(text.letter_spacing))
        }
        PropertyName::ContentColor => text.map(|text| SampledValue::Color(text.color)),
        PropertyName::Clip
        | PropertyName::ContentStroke
        | PropertyName::ContentCommands
        | PropertyName::ContentFont
        | PropertyName::ContentFontWeight
        | PropertyName::ContentAsset
        | PropertyName::ContentComposition => None,
    }
}

#[test]
fn sampled_values_match_the_evaluated_scene() {
    let project = rich();
    assert_eq!(validate(&project), []);
    let mut compared_opacity = 0;
    let mut skipped_opacity = 0;
    let mut placements_differ = false;
    for time in [secs(0), t(7, 10), t(5, 3), t(13, 4), secs(5), t(37, 5)] {
        let scene = evaluate(&project, "main", time).unwrap();
        for (index, node) in scene.nodes.iter().enumerate() {
            let sample = |property| {
                sample_property(
                    &project,
                    "main",
                    time,
                    &node.instance_path,
                    &node.id,
                    property,
                )
            };
            for &property in PropertyName::ALL {
                if property == PropertyName::Opacity {
                    continue;
                }
                let sampled = sample(property);
                match evaluated(node, property) {
                    Some(expected) => {
                        assert_eq!(
                            sampled,
                            Ok(expected),
                            "{} {:?} {} at {time}",
                            node.id,
                            node.instance_path,
                            property.as_str()
                        );
                    }
                    None => {
                        let error = sampled.unwrap_err();
                        assert_eq!(error.code(), ErrorCode::UnknownProperty, "{error}");
                        assert_eq!(error.node_id(), Some(node.id.as_str()));
                    }
                }
            }

            // The parent is the nearest earlier node one level up, and its
            // evaluated opacity is the product over every ancestor.
            let ancestors = scene.nodes[..index]
                .iter()
                .rev()
                .find(|other| other.depth + 1 == node.depth)
                .map_or(1.0, |parent| parent.opacity);
            let SampledValue::Number(opacity) = sample(PropertyName::Opacity).unwrap() else {
                panic!("opacity is a number");
            };
            if ancestors == 1.0 {
                assert_eq!(opacity, node.opacity, "{} at {time}", node.id);
                compared_opacity += 1;
            } else {
                skipped_opacity += 1;
            }
        }

        let badge_text = |placement: &str| {
            scene
                .nodes
                .iter()
                .find(|node| node.id == "badge_text" && node.instance_path == [placement])
                .unwrap()
        };
        let (left, right) = (badge_text("left"), badge_text("right"));
        assert_ne!(left.local_time, right.local_time);
        let at = |placement: &str| {
            sample_property(
                &project,
                "main",
                time,
                &[placement.to_owned()],
                "badge_text",
                PropertyName::TransformPosition,
            )
            .unwrap()
        };
        placements_differ |= at("left") != at("right");
    }
    assert!(placements_differ);
    assert!(compared_opacity > 0 && skipped_opacity > 0);
}

#[test]
fn own_opacity_is_defined_under_a_transparent_group() {
    let project = project(vec![Node {
        opacity: Animatable::Static(0.0),
        ..group(
            "hidden_group",
            vec![Node {
                opacity: Animatable::Static(0.5),
                ..rect("half")
            }],
        )
    }]);
    let sampled = sample_property(
        &project,
        "main",
        secs(1),
        &[],
        "half",
        PropertyName::Opacity,
    )
    .unwrap();
    assert_eq!(sampled, SampledValue::Number(0.5));
    let scene = evaluate(&project, "main", secs(1)).unwrap();
    let half = scene.nodes.iter().find(|node| node.id == "half").unwrap();
    assert_eq!(half.opacity, 0.0);
}

#[test]
fn starter_title_serializes_as_keyframe_values() {
    let project = Project::starter();
    let sample = |property| {
        let value = sample_property(&project, "main", t(1, 4), &[], "title", property).unwrap();
        serde_json::to_string(&value).unwrap()
    };
    assert_eq!(sample(PropertyName::Opacity), "0.25");
    assert_eq!(
        sample(PropertyName::TransformPosition),
        r#"{"x":160.0,"y":460.0}"#
    );
}

// The edge table of ADR 0006.

/// `main` places `mid` through `outer`, and `mid` places `leaf` through
/// `inner`, inside a group; every node is a valid one of its kind.
fn nested() -> Project {
    projects(vec![
        composition(
            "main",
            10,
            vec![
                instance("outer", "mid"),
                Node {
                    visibility: vec![TimeInterval {
                        start: secs(5),
                        end: secs(6),
                    }],
                    ..group("shown_later", vec![rect("in_hidden_group")])
                },
                Node {
                    visibility: vec![TimeInterval {
                        start: secs(5),
                        end: secs(6),
                    }],
                    transform: Transform {
                        rotation: Animatable::Static(15.0),
                        ..Transform::identity()
                    },
                    ..rect("shown_later_too")
                },
                rect("plain"),
                text("words"),
            ],
        ),
        composition(
            "mid",
            2,
            vec![group("mid_group", vec![instance("inner", "leaf")])],
        ),
        composition(
            "leaf",
            1,
            vec![Node {
                transform: Transform {
                    rotation: ramp(),
                    ..Transform::identity()
                },
                ..rect("leaf_rect")
            }],
        ),
    ])
}

fn path(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|&id| id.to_owned()).collect()
}

fn sample_err(
    project: &Project,
    composition: &str,
    time: Timestamp,
    instance_path: &[&str],
    node_id: &str,
    property: PropertyName,
) -> PropertySampleError {
    sample_property(
        project,
        composition,
        time,
        &path(instance_path),
        node_id,
        property,
    )
    .unwrap_err()
}

fn unknown_node(instance_path: &[&str], node_id: &str) -> PropertySampleError {
    PropertySampleError::UnknownNode {
        instance_path: path(instance_path),
        node_id: node_id.to_owned(),
    }
}

#[test]
fn properties_without_keyframes_to_address_are_unknown() {
    let project = rich();
    let cases = [
        ("box", PropertyName::Clip),
        ("label", PropertyName::ContentFontWeight),
        ("label", PropertyName::ContentFont),
        ("box", PropertyName::ContentStroke),
        ("line", PropertyName::ContentCommands),
        ("picture", PropertyName::ContentAsset),
        ("left", PropertyName::ContentComposition),
        // A null fill.
        ("card", PropertyName::ContentFill),
        // Stroke parts with a null stroke.
        ("dot", PropertyName::ContentStrokeColor),
        ("dot", PropertyName::ContentStrokeWidth),
        // Wrong kinds.
        ("label", PropertyName::ContentSize),
        ("shapes", PropertyName::ContentColor),
        ("box", PropertyName::ContentCornerRadius),
    ];
    for (node_id, property) in cases {
        let error = sample_err(&project, "main", secs(1), &[], node_id, property);
        assert_eq!(error.code(), ErrorCode::UnknownProperty, "{error}");
        assert_eq!(error.node_id(), Some(node_id));
        assert_eq!(
            error,
            PropertySampleError::UnknownProperty {
                node_id: node_id.to_owned(),
                property,
            }
        );
    }
}

#[test]
fn unreached_nodes_are_unknown() {
    let project = nested();
    assert_eq!(validate(&project), []);
    let opacity = PropertyName::Opacity;
    let cases = [
        // An id no node has.
        (vec![], "missing", unknown_node(&[], "missing")),
        // An empty path to a node of a nested composition.
        (vec![], "leaf_rect", unknown_node(&[], "leaf_rect")),
        (vec![], "mid_group", unknown_node(&[], "mid_group")),
        // A path one element too short.
        (
            vec!["outer"],
            "leaf_rect",
            unknown_node(&["outer"], "leaf_rect"),
        ),
        // A path element that names nothing.
        (vec!["nowhere"], "leaf_rect", unknown_node(&[], "nowhere")),
        (
            vec!["outer", "nowhere"],
            "leaf_rect",
            unknown_node(&["outer"], "nowhere"),
        ),
        // A path element that is a real node but not a composition node.
        (vec!["plain"], "leaf_rect", unknown_node(&[], "plain")),
        (
            vec!["outer", "mid_group"],
            "leaf_rect",
            unknown_node(&["outer"], "mid_group"),
        ),
        // A composition node of another composition than the one reached.
        (vec!["inner"], "leaf_rect", unknown_node(&[], "inner")),
    ];
    for (instance_path, node_id, expected) in cases {
        let error = sample_err(&project, "main", secs(1), &instance_path, node_id, opacity);
        assert_eq!(error.code(), ErrorCode::UnknownNode, "{error}");
        let PropertySampleError::UnknownNode { node_id: named, .. } = &expected else {
            unreachable!();
        };
        assert_eq!(error.node_id(), Some(named.as_str()));
        assert_eq!(error, expected);
    }
    // The full path reaches it.
    assert_eq!(
        sample_property(
            &project,
            "main",
            secs(1),
            &path(&["outer", "inner"]),
            "leaf_rect",
            opacity,
        ),
        Ok(SampledValue::Number(1.0))
    );
}

#[test]
fn compositions_and_times_outside_them_are_errors() {
    let project = nested();
    let opacity = PropertyName::Opacity;
    let error = sample_err(&project, "nope", secs(0), &[], "plain", opacity);
    assert_eq!(error.code(), ErrorCode::UnknownComposition);
    assert_eq!(
        error,
        PropertySampleError::Eval(EvalError::UnknownComposition {
            composition: "nope".to_owned(),
        })
    );
    assert_eq!(error.node_id(), None);

    for time in [t(-1, 30), secs(10)] {
        let error = sample_err(&project, "main", time, &[], "plain", opacity);
        assert_eq!(error.code(), ErrorCode::TimeOutOfRange, "{time}");
        assert_eq!(
            error,
            PropertySampleError::Eval(evaluate(&project, "main", time).unwrap_err())
        );
    }
}

#[test]
fn hidden_nodes_still_have_their_own_values() {
    let project = nested();
    let scene = evaluate(&project, "main", secs(1)).unwrap();
    let find = |id: &str| scene.nodes.iter().find(|node| node.id == id).unwrap();
    // Hidden by its own visibility.
    assert!(!find("shown_later_too").visible);
    assert_eq!(
        sample_property(
            &project,
            "main",
            secs(1),
            &[],
            "shown_later_too",
            PropertyName::TransformRotation,
        ),
        Ok(SampledValue::Number(15.0))
    );
    // Hidden by a hidden ancestor.
    assert!(!find("in_hidden_group").visible);
    assert_eq!(
        sample_property(
            &project,
            "main",
            secs(1),
            &[],
            "in_hidden_group",
            PropertyName::ContentSize,
        ),
        Ok(SampledValue::Size(size(10.0, 10.0)))
    );
}

#[test]
fn nested_composition_outside_its_range_still_samples() {
    // `leaf` runs for 1 s, so at 3/2 s its node is outside its range.
    let project = nested();
    let time = t(3, 2);
    let scene = evaluate(&project, "main", time).unwrap();
    let leaf = scene
        .nodes
        .iter()
        .find(|node| node.id == "leaf_rect")
        .unwrap();
    assert!(!leaf.visible);
    assert_eq!(leaf.local_time, time);
    assert_eq!(
        sample_property(
            &project,
            "main",
            time,
            &path(&["outer", "inner"]),
            "leaf_rect",
            PropertyName::TransformRotation,
        ),
        Ok(SampledValue::Number(15.0))
    );
}

#[test]
fn unvalidated_projects_fail_as_evaluate_does() {
    let opacity = PropertyName::Opacity;

    let dangling = project(vec![instance("i", "missing")]);
    let error = sample_err(&dangling, "main", secs(0), &["i"], "x", opacity);
    assert_eq!(error.code(), ErrorCode::DanglingCompositionReference);
    assert_eq!(error.node_id(), Some("i"));
    assert_eq!(
        error,
        PropertySampleError::Eval(evaluate(&dangling, "main", secs(0)).unwrap_err())
    );

    let cyclic = projects(vec![
        composition("main", 10, vec![instance("to_b", "b")]),
        composition("b", 10, vec![instance("to_main", "main")]),
    ]);
    let error = sample_err(&cyclic, "main", secs(0), &["to_b", "to_main"], "x", opacity);
    assert_eq!(error.code(), ErrorCode::CompositionCycle);
    assert_eq!(
        error,
        PropertySampleError::Eval(evaluate(&cyclic, "main", secs(0)).unwrap_err())
    );

    // `MAX_TOTAL_NESTING_DEPTH + 1` compositions, each placing the next, so
    // the last one's node is one level too deep.
    let levels = MAX_TOTAL_NESTING_DEPTH + 1;
    let deep = projects(
        (0..levels)
            .map(|level| {
                let node = if level + 1 < levels {
                    instance(&format!("p{level}"), &format!("c{}", level + 1))
                } else {
                    rect("leaf")
                };
                composition(&format!("c{level}"), 1, vec![node])
            })
            .collect(),
    );
    let instance_path: Vec<String> = (0..levels - 1).map(|level| format!("p{level}")).collect();
    let error = sample_property(&deep, "c0", secs(0), &instance_path, "leaf", opacity).unwrap_err();
    assert_eq!(error.code(), ErrorCode::LimitNestingDepth);
    assert_eq!(error.node_id(), Some("leaf"));
    assert_eq!(
        error,
        PropertySampleError::Eval(evaluate(&deep, "c0", secs(0)).unwrap_err())
    );
}

#[test]
fn errors_display_and_convert() {
    let error = PropertySampleError::from(EvalError::UnknownComposition {
        composition: "c".to_owned(),
    });
    assert_eq!(error.to_string(), "there is no composition with id \"c\"");
    assert!(std::error::Error::source(&error).is_some());
    let error = unknown_node(&["a"], "b");
    assert!(error.to_string().contains("\"b\""));
    let error = PropertySampleError::UnknownProperty {
        node_id: "n".to_owned(),
        property: PropertyName::Clip,
    };
    assert!(error.to_string().contains("\"clip\""));
}
