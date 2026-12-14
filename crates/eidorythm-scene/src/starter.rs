//! The project `eidorythm init` writes.

use eidorythm_time::{Duration, FrameRate, Timestamp};

use crate::model::{
    Animatable, Color, Composition, Easing, FORMAT_VERSION, FontWeight, Keyframe, Node,
    NodeContent, Project, Rect, Size, Text, Transform, Vec2,
};

impl Project {
    /// A small valid project to start from: one 1920x1080, 30 fps, five-second
    /// composition with a background rectangle and a title that fades in.
    pub fn starter() -> Self {
        Self {
            version: FORMAT_VERSION,
            revision: 0,
            assets: Vec::new(),
            compositions: vec![Composition {
                id: "main".to_owned(),
                width: 1920,
                height: 1080,
                frame_rate: FrameRate::FPS_30,
                duration: Duration::from_secs(5),
                nodes: vec![
                    Node::new(
                        "background",
                        NodeContent::Rect(Rect {
                            size: Animatable::Static(Size {
                                width: 1920.0,
                                height: 1080.0,
                            }),
                            fill: Some(Animatable::Static(Color {
                                r: 0.07,
                                g: 0.08,
                                b: 0.1,
                                a: 1.0,
                            })),
                            stroke: None,
                        }),
                    ),
                    Node {
                        transform: Transform {
                            position: Animatable::Static(Vec2 { x: 160.0, y: 460.0 }),
                            ..Transform::identity()
                        },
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
                            "title",
                            NodeContent::Text(Text {
                                text: "Hello, Eidorythm".to_owned(),
                                font: None,
                                font_weight: FontWeight::Regular,
                                font_size: Animatable::Static(120.0),
                                letter_spacing: Animatable::Static(0.0),
                                color: Animatable::Static(Color {
                                    r: 1.0,
                                    g: 1.0,
                                    b: 1.0,
                                    a: 1.0,
                                }),
                            }),
                        )
                    },
                ],
            }],
        }
    }
}

impl Node {
    /// A node with the given id and content, no name, an identity transform,
    /// full opacity, no clip, no time offset, no repetition and always
    /// visible.
    pub fn new(id: impl Into<String>, content: NodeContent) -> Self {
        Self {
            id: id.into(),
            name: None,
            transform: Transform::identity(),
            opacity: Animatable::Static(1.0),
            clip: None,
            time_offset: Duration::ZERO,
            repeat: None,
            visibility: Vec::new(),
            content,
        }
    }
}

impl Transform {
    /// The transform that leaves a node where it is: anchor and position at
    /// the origin, scale 1 and no rotation.
    pub fn identity() -> Self {
        Self {
            anchor: Animatable::Static(Vec2 { x: 0.0, y: 0.0 }),
            position: Animatable::Static(Vec2 { x: 0.0, y: 0.0 }),
            scale: Animatable::Static(Vec2 { x: 1.0, y: 1.0 }),
            rotation: Animatable::Static(0.0),
        }
    }
}
