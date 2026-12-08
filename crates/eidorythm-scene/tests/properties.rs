//! Property tests: arbitrary projects round-trip through the canonical form,
//! and loading arbitrary input never panics.

use eidorythm_scene::{
    Animatable, Asset, AssetKind, Clip, Color, Composition, CompositionRef, Easing, Ellipse,
    FORMAT_VERSION, Group, Image, Keyframe, Node, NodeContent, Path, PathCommand, Project, Rect,
    Repeat, RoundedRect, Size, Stroke, Text, TimeInterval, Transform, Vec2, load_str,
    to_canonical_string,
};
use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;

/// Any finite `f64`, including zeros, subnormals and extremes.
fn finite() -> impl Strategy<Value = f64> + Clone {
    use proptest::num::f64::{NEGATIVE, NORMAL, POSITIVE, SUBNORMAL, ZERO};
    POSITIVE | NEGATIVE | NORMAL | SUBNORMAL | ZERO
}

fn rational() -> impl Strategy<Value = Rational> + Clone {
    (any::<i64>(), 1..=i64::MAX)
        .prop_filter_map("representable", |(num, den)| Rational::new(num, den).ok())
}

fn timestamp() -> impl Strategy<Value = Timestamp> + Clone {
    rational().prop_map(Timestamp::new)
}

fn duration() -> impl Strategy<Value = Duration> + Clone {
    rational().prop_map(Duration::new)
}

fn frame_rate() -> impl Strategy<Value = FrameRate> {
    rational().prop_filter_map("positive", |fps| FrameRate::from_rational(fps).ok())
}

fn text() -> impl Strategy<Value = String> + Clone {
    any::<String>()
}

fn vec2() -> impl Strategy<Value = Vec2> + Clone {
    (finite(), finite()).prop_map(|(x, y)| Vec2 { x, y })
}

fn size() -> impl Strategy<Value = Size> + Clone {
    (finite(), finite()).prop_map(|(width, height)| Size { width, height })
}

fn color() -> impl Strategy<Value = Color> + Clone {
    (finite(), finite(), finite(), finite()).prop_map(|(r, g, b, a)| Color { r, g, b, a })
}

fn easing() -> impl Strategy<Value = Easing> + Clone {
    prop_oneof![
        Just(Easing::Linear),
        Just(Easing::Step),
        (finite(), finite(), finite(), finite()).prop_map(|(x1, y1, x2, y2)| Easing::CubicBezier {
            x1,
            y1,
            x2,
            y2
        }),
    ]
}

/// Static values and keyframe lists, with every easing.
fn animatable<T: Clone + core::fmt::Debug + 'static>(
    value: impl Strategy<Value = T> + Clone + 'static,
) -> BoxedStrategy<Animatable<T>> {
    let keyframe =
        (timestamp(), value.clone(), easing()).prop_map(|(time, value, easing)| Keyframe {
            time,
            value,
            easing,
        });
    prop_oneof![
        value.prop_map(Animatable::Static),
        vec(keyframe, 0..4).prop_map(Animatable::Keyframes),
    ]
    .boxed()
}

fn stroke() -> impl Strategy<Value = Stroke> + Clone {
    (animatable(color()), animatable(finite())).prop_map(|(color, width)| Stroke { color, width })
}

fn fill() -> impl Strategy<Value = Option<Animatable<Color>>> + Clone {
    option::of(animatable(color()))
}

fn path_command() -> impl Strategy<Value = PathCommand> + Clone {
    prop_oneof![
        vec2().prop_map(PathCommand::MoveTo),
        vec2().prop_map(PathCommand::LineTo),
        (vec2(), vec2()).prop_map(|(control, to)| PathCommand::QuadTo { control, to }),
        (vec2(), vec2(), vec2()).prop_map(|(control1, control2, to)| PathCommand::CubicTo {
            control1,
            control2,
            to
        }),
        Just(PathCommand::Close),
    ]
}

/// Every node kind except `group`.
fn leaf_content() -> impl Strategy<Value = NodeContent> {
    let stroke = || option::of(stroke());
    prop_oneof![
        (animatable(size()), fill(), stroke())
            .prop_map(|(size, fill, stroke)| NodeContent::Rect(Rect { size, fill, stroke })),
        (animatable(size()), animatable(finite()), fill(), stroke()).prop_map(
            |(size, corner_radius, fill, stroke)| NodeContent::RoundedRect(RoundedRect {
                size,
                corner_radius,
                fill,
                stroke
            })
        ),
        (animatable(size()), fill(), stroke()).prop_map(|(size, fill, stroke)| {
            NodeContent::Ellipse(Ellipse { size, fill, stroke })
        }),
        (vec(path_command(), 0..5), fill(), stroke()).prop_map(|(commands, fill, stroke)| {
            NodeContent::Path(Path {
                commands,
                fill,
                stroke,
            })
        }),
        (
            text(),
            option::of(text()),
            animatable(finite()),
            animatable(color())
        )
            .prop_map(|(text, font, font_size, color)| NodeContent::Text(Text {
                text,
                font,
                font_size,
                color
            })),
        (text(), animatable(size()))
            .prop_map(|(asset, size)| NodeContent::Image(Image { asset, size })),
        text().prop_map(|composition| NodeContent::Composition(CompositionRef { composition })),
    ]
}

fn node_with(content: impl Strategy<Value = NodeContent>) -> impl Strategy<Value = Node> {
    let transform = (
        animatable(vec2()),
        animatable(vec2()),
        animatable(vec2()),
        animatable(finite()),
    )
        .prop_map(|(anchor, position, scale, rotation)| Transform {
            anchor,
            position,
            scale,
            rotation,
        });
    let clip = (vec2(), size(), finite()).prop_map(|(origin, size, corner_radius)| Clip {
        origin,
        size,
        corner_radius,
    });
    let repeat = (duration(), any::<u32>()).prop_map(|(period, count)| Repeat { period, count });
    let interval = (timestamp(), timestamp()).prop_map(|(start, end)| TimeInterval { start, end });
    (
        text(),
        transform,
        animatable(finite()),
        option::of(clip),
        duration(),
        option::of(repeat),
        vec(interval, 0..3),
        content,
    )
        .prop_map(
            |(id, transform, opacity, clip, time_offset, repeat, visibility, content)| Node {
                id,
                transform,
                opacity,
                clip,
                time_offset,
                repeat,
                visibility,
                content,
            },
        )
}

/// Node trees of every kind, with groups nested a few levels deep.
fn node() -> impl Strategy<Value = Node> {
    node_with(leaf_content()).prop_recursive(3, 24, 4, |inner| {
        node_with(vec(inner, 0..4).prop_map(|children| NodeContent::Group(Group { children })))
    })
}

fn project() -> impl Strategy<Value = Project> {
    let asset = (
        text(),
        prop_oneof![Just(AssetKind::Image), Just(AssetKind::Font)],
        text(),
    )
        .prop_map(|(id, kind, path)| Asset { id, kind, path });
    let composition = (
        text(),
        any::<u32>(),
        any::<u32>(),
        frame_rate(),
        duration(),
        vec(node(), 0..4),
    )
        .prop_map(
            |(id, width, height, frame_rate, duration, nodes)| Composition {
                id,
                width,
                height,
                frame_rate,
                duration,
                nodes,
            },
        );
    (vec(asset, 0..3), vec(composition, 0..3)).prop_map(|(assets, compositions)| Project {
        version: FORMAT_VERSION,
        assets,
        compositions,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn save_then_load_is_identity(project in project()) {
        let saved = to_canonical_string(&project).unwrap();
        let loaded = load_str(&saved).unwrap();
        prop_assert_eq!(loaded, project);
    }

    #[test]
    fn canonical_save_is_idempotent(project in project()) {
        let saved = to_canonical_string(&project).unwrap();
        let resaved = to_canonical_string(&load_str(&saved).unwrap()).unwrap();
        prop_assert_eq!(resaved, saved);
    }

    #[test]
    fn loading_arbitrary_text_never_panics(input in any::<String>()) {
        let _ = load_str(&input);
    }

    #[test]
    fn loading_mutated_documents_never_panics(
        project in project(),
        cuts in vec((any::<prop::sample::Index>(), any::<prop::sample::Index>()), 1..4),
        insert in "[\\[\\]{}\",:0-9a-z ]{0,8}",
    ) {
        // Delete a few ranges of the canonical text and splice in JSON-ish
        // noise, then load the result.
        let mut bytes = to_canonical_string(&project).unwrap().into_bytes();
        for (start, len) in cuts {
            if bytes.is_empty() {
                break;
            }
            let start = start.index(bytes.len());
            let end = start + len.index(bytes.len() - start).min(16);
            bytes.splice(start..end, insert.bytes());
        }
        let text = String::from_utf8_lossy(&bytes);
        let _ = load_str(&text);
    }
}
