//! Shared fixtures and helpers for the edit tests.

#![allow(dead_code)]

use std::path::PathBuf;

use eidorythm_edit::{EditBatch, EditOperation, apply_batch};
use eidorythm_scene::{
    Animatable, Asset, AssetKind, Color, Composition, CompositionRef, Diagnostic, Easing, Ellipse,
    FontWeight, Group, Image, Keyframe, Node, NodeContent, Path, PathCommand, Project, Rect,
    RoundedRect, Size, Stroke, Text, Vec2, load_and_validate, to_canonical_string, validate,
};
use eidorythm_time::{Duration, FrameRate, Timestamp};
use serde_json::Value;

pub fn color(r: f64, g: f64, b: f64) -> Color {
    Color { r, g, b, a: 1.0 }
}

pub fn size(width: f64, height: f64) -> Animatable<Size> {
    Animatable::Static(Size { width, height })
}

/// A valid project with every node kind, a nested group, three assets and
/// two compositions.
///
/// `main` holds `background` (rect), `card` (group of `card_box`
/// rounded rect with a stroke, `card_title` text with keyframed opacity,
/// `card_logo` image and `card_extras` group holding `card_dot` ellipse),
/// `badge` (ellipse without fill or stroke), `arrow` (path) and `instance`
/// (composition node showing `inner`). `inner` holds `inner_box` (rect).
pub fn sample() -> Project {
    let card = Node::new(
        "card",
        NodeContent::Group(Group {
            children: vec![
                Node::new(
                    "card_box",
                    NodeContent::RoundedRect(RoundedRect {
                        size: size(600.0, 300.0),
                        corner_radius: Animatable::Static(24.0),
                        fill: Some(Animatable::Static(color(0.2, 0.3, 0.4))),
                        stroke: Some(Stroke {
                            color: Animatable::Static(color(1.0, 1.0, 1.0)),
                            width: Animatable::Static(2.0),
                        }),
                    }),
                ),
                Node {
                    opacity: Animatable::Keyframes(vec![
                        Keyframe {
                            time: Timestamp::ZERO,
                            value: 0.0,
                            easing: Easing::Linear,
                        },
                        Keyframe {
                            time: Timestamp::from_secs(1),
                            value: 1.0,
                            easing: Easing::Linear,
                        },
                    ]),
                    ..Node::new(
                        "card_title",
                        NodeContent::Text(Text {
                            text: "Card".to_owned(),
                            font: None,
                            font_weight: FontWeight::Semibold,
                            font_size: Animatable::Static(48.0),
                            letter_spacing: Animatable::Static(0.0),
                            color: Animatable::Static(color(1.0, 1.0, 1.0)),
                        }),
                    )
                },
                Node::new(
                    "card_logo",
                    NodeContent::Image(Image {
                        asset: "logo".to_owned(),
                        size: size(64.0, 64.0),
                    }),
                ),
                Node::new(
                    "card_extras",
                    NodeContent::Group(Group {
                        children: vec![Node::new(
                            "card_dot",
                            NodeContent::Ellipse(Ellipse {
                                size: size(10.0, 10.0),
                                fill: Some(Animatable::Static(color(1.0, 0.0, 0.0))),
                                stroke: None,
                            }),
                        )],
                    }),
                ),
            ],
        }),
    );
    Project {
        version: eidorythm_scene::FORMAT_VERSION,
        revision: 0,
        assets: vec![
            Asset {
                id: "logo".to_owned(),
                kind: AssetKind::Image,
                path: "assets/logo.png".to_owned(),
            },
            Asset {
                id: "logo_alt".to_owned(),
                kind: AssetKind::Image,
                path: "assets/logo_alt.png".to_owned(),
            },
            Asset {
                id: "brand".to_owned(),
                kind: AssetKind::Font,
                path: "fonts/brand.ttf".to_owned(),
            },
        ],
        compositions: vec![
            Composition {
                id: "main".to_owned(),
                width: 1920,
                height: 1080,
                frame_rate: FrameRate::FPS_30,
                duration: Duration::from_secs(5),
                nodes: vec![
                    Node::new(
                        "background",
                        NodeContent::Rect(Rect {
                            size: size(1920.0, 1080.0),
                            fill: Some(Animatable::Static(color(0.1, 0.1, 0.1))),
                            stroke: None,
                        }),
                    ),
                    card,
                    Node::new(
                        "badge",
                        NodeContent::Ellipse(Ellipse {
                            size: size(40.0, 40.0),
                            fill: None,
                            stroke: None,
                        }),
                    ),
                    Node::new(
                        "arrow",
                        NodeContent::Path(Path {
                            commands: vec![
                                PathCommand::MoveTo(Vec2 { x: 0.0, y: 0.0 }),
                                PathCommand::LineTo(Vec2 { x: 10.0, y: 5.0 }),
                                PathCommand::Close,
                            ],
                            fill: Some(Animatable::Static(color(0.0, 1.0, 0.0))),
                            stroke: None,
                        }),
                    ),
                    Node::new(
                        "instance",
                        NodeContent::Composition(CompositionRef {
                            composition: "inner".to_owned(),
                        }),
                    ),
                ],
            },
            Composition {
                id: "inner".to_owned(),
                width: 200,
                height: 200,
                frame_rate: FrameRate::FPS_30,
                duration: Duration::from_secs(2),
                nodes: vec![Node::new(
                    "inner_box",
                    NodeContent::Rect(Rect {
                        size: size(200.0, 200.0),
                        fill: Some(Animatable::Static(color(0.5, 0.5, 0.5))),
                        stroke: None,
                    }),
                )],
            },
        ],
    }
}

/// The path of a file in the repository's `examples` directory.
pub fn example_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

/// The committed flagship project.
pub fn flagship() -> Project {
    let text = std::fs::read_to_string(example_path("flagship.eido")).unwrap();
    load_and_validate(&text).unwrap()
}

pub fn canonical(project: &Project) -> String {
    to_canonical_string(project).unwrap()
}

/// An operation from its JSON form.
pub fn op(json: Value) -> EditOperation {
    serde_json::from_value(json).unwrap()
}

/// Applies one operation as a batch without a base revision.
pub fn apply(project: &Project, json: Value) -> Result<Project, Vec<Diagnostic>> {
    apply_batch(project, &EditBatch::new(vec![op(json)]))
}

/// Applies one operation that must succeed, checking the result is valid
/// and one revision later.
pub fn applied(project: &Project, json: Value) -> Project {
    let edited = apply(project, json).unwrap();
    assert!(validate(&edited).is_empty());
    assert_eq!(edited.revision, project.revision + 1);
    edited
}

/// Applies one operation that must fail, checking that every diagnostic
/// carries the operation's path, and returns the diagnostics.
pub fn rejected(project: &Project, json: Value) -> Vec<Diagnostic> {
    let errors = apply(project, json).unwrap_err();
    assert!(!errors.is_empty());
    for error in &errors {
        assert_eq!(error.path, "/operations/0", "{error}");
    }
    errors
}

/// The node with the id `id`.
pub fn node<'a>(project: &'a Project, id: &str) -> &'a Node {
    fn search<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
        nodes.iter().find_map(|node| {
            if node.id == id {
                return Some(node);
            }
            match &node.content {
                NodeContent::Group(group) => search(&group.children, id),
                _ => None,
            }
        })
    }
    project
        .compositions
        .iter()
        .find_map(|composition| search(&composition.nodes, id))
        .unwrap_or_else(|| panic!("no node {id:?}"))
}

/// The node with the id `id`, mutably.
pub fn node_mut<'a>(project: &'a mut Project, id: &str) -> &'a mut Node {
    fn search<'a>(nodes: &'a mut [Node], id: &str) -> Option<&'a mut Node> {
        nodes.iter_mut().find_map(|node| {
            if node.id == id {
                return Some(node);
            }
            match &mut node.content {
                NodeContent::Group(group) => search(&mut group.children, id),
                _ => None,
            }
        })
    }
    project
        .compositions
        .iter_mut()
        .find_map(|composition| search(&mut composition.nodes, id))
        .unwrap_or_else(|| panic!("no node {id:?}"))
}

/// Whether a node with the id `id` exists.
pub fn has_node(project: &Project, id: &str) -> bool {
    fn search(nodes: &[Node], id: &str) -> bool {
        nodes.iter().any(|node| {
            node.id == id
                || matches!(&node.content, NodeContent::Group(group) if search(&group.children, id))
        })
    }
    project
        .compositions
        .iter()
        .any(|composition| search(&composition.nodes, id))
}

/// The ids of a list of nodes, in order.
pub fn ids(nodes: &[Node]) -> Vec<&str> {
    nodes.iter().map(|node| node.id.as_str()).collect()
}

/// The children of the group node `id`.
pub fn children<'a>(project: &'a Project, id: &str) -> &'a [Node] {
    match &node(project, id).content {
        NodeContent::Group(group) => &group.children,
        _ => panic!("{id:?} is not a group"),
    }
}

/// The text content of the text node `id`, mutably.
pub fn text_mut<'a>(project: &'a mut Project, id: &str) -> &'a mut Text {
    match &mut node_mut(project, id).content {
        NodeContent::Text(text) => text,
        _ => panic!("{id:?} is not a text node"),
    }
}

/// `project` one revision later, for building expected results.
pub fn next(project: &Project) -> Project {
    let mut next = project.clone();
    next.revision += 1;
    next
}
