//! Property tests: arbitrary projects round-trip through the canonical form,
//! loading and validating arbitrary input never panics, and every document
//! the loader accepts matches the generated JSON Schema.

use std::sync::LazyLock;

use eidorythm_scene::{
    Animatable, Asset, AssetKind, Clip, Color, Composition, CompositionRef, Easing, Ellipse,
    ErrorCode, FORMAT_VERSION, FontWeight, Group, Image, Keyframe, MAX_NAME_LENGTH, Node,
    NodeContent, Path, PathCommand, Project, Rect, Repeat, RoundedRect, Size, Stroke, Text,
    TimeInterval, Transform, Vec2, json_schema, load_and_validate, load_str, to_canonical_string,
    validate,
};
use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::{Value, json};

/// Where the generators draw numbers and ids from.
#[derive(Clone, Copy)]
struct Gen {
    number: fn() -> BoxedStrategy<f64>,
    id: fn() -> BoxedStrategy<String>,
}

/// Projects that can be saved: finite numbers, any ids.
const SAVABLE: Gen = Gen {
    number: finite,
    id: any_text,
};

/// Projects that break the semantic rules often: non-finite numbers and ids
/// from a tiny alphabet, so ids collide, references resolve and compositions
/// form cycles.
const ANYTHING: Gen = Gen {
    number: any_number,
    id: few_ids,
};

/// Any finite `f64`, including zeros, subnormals and extremes.
fn finite() -> BoxedStrategy<f64> {
    use proptest::num::f64::{NEGATIVE, NORMAL, POSITIVE, SUBNORMAL, ZERO};
    (POSITIVE | NEGATIVE | NORMAL | SUBNORMAL | ZERO).boxed()
}

/// Any `f64`, also infinities and NaN, with the range boundaries 0 and 1
/// drawn often.
fn any_number() -> BoxedStrategy<f64> {
    use proptest::num::f64::{INFINITE, NEGATIVE, NORMAL, POSITIVE, QUIET_NAN, SUBNORMAL, ZERO};
    prop_oneof![
        POSITIVE | NEGATIVE | NORMAL | SUBNORMAL | ZERO | INFINITE | QUIET_NAN,
        Just(0.0),
        Just(1.0),
        -0.5..1.5,
    ]
    .boxed()
}

fn any_text() -> BoxedStrategy<String> {
    text().boxed()
}

fn few_ids() -> BoxedStrategy<String> {
    "[ab]{0,1}".boxed()
}

/// Asset paths, with a good share of absolute and escaping ones.
fn asset_path() -> impl Strategy<Value = String> {
    prop_oneof![any::<String>(), r"(\.\.|\.|a|C:|/|\\){0,4}"]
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

/// Node names: any text, which is often invalid (control characters), plus
/// a good share of empty, readable and limit-length names.
fn name() -> impl Strategy<Value = String> + Clone {
    prop_oneof![
        any::<String>(),
        Just(String::new()),
        "[A-Za-z0-9 \u{e9}\u{d55c}]{1,16}",
        (MAX_NAME_LENGTH..=MAX_NAME_LENGTH + 1).prop_map(|length| "n".repeat(length)),
    ]
}

fn vec2(g: Gen) -> impl Strategy<Value = Vec2> + Clone {
    ((g.number)(), (g.number)()).prop_map(|(x, y)| Vec2 { x, y })
}

fn size(g: Gen) -> impl Strategy<Value = Size> + Clone {
    ((g.number)(), (g.number)()).prop_map(|(width, height)| Size { width, height })
}

fn color(g: Gen) -> impl Strategy<Value = Color> + Clone {
    ((g.number)(), (g.number)(), (g.number)(), (g.number)()).prop_map(|(r, g, b, a)| Color {
        r,
        g,
        b,
        a,
    })
}

fn easing(g: Gen) -> impl Strategy<Value = Easing> + Clone {
    prop_oneof![
        Just(Easing::Linear),
        Just(Easing::Step),
        ((g.number)(), (g.number)(), (g.number)(), (g.number)())
            .prop_map(|(x1, y1, x2, y2)| Easing::CubicBezier { x1, y1, x2, y2 }),
    ]
}

/// Static values and keyframe lists, with every easing.
fn animatable<T: Clone + core::fmt::Debug + 'static>(
    g: Gen,
    value: impl Strategy<Value = T> + Clone + 'static,
) -> BoxedStrategy<Animatable<T>> {
    let keyframe =
        (timestamp(), value.clone(), easing(g)).prop_map(|(time, value, easing)| Keyframe {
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

fn stroke(g: Gen) -> impl Strategy<Value = Stroke> + Clone {
    (animatable(g, color(g)), animatable(g, (g.number)()))
        .prop_map(|(color, width)| Stroke { color, width })
}

fn fill(g: Gen) -> impl Strategy<Value = Option<Animatable<Color>>> + Clone {
    option::of(animatable(g, color(g)))
}

fn path_command(g: Gen) -> impl Strategy<Value = PathCommand> + Clone {
    prop_oneof![
        vec2(g).prop_map(PathCommand::MoveTo),
        vec2(g).prop_map(PathCommand::LineTo),
        (vec2(g), vec2(g)).prop_map(|(control, to)| PathCommand::QuadTo { control, to }),
        (vec2(g), vec2(g), vec2(g)).prop_map(|(control1, control2, to)| PathCommand::CubicTo {
            control1,
            control2,
            to
        }),
        Just(PathCommand::Close),
    ]
}

/// Every node kind except `group`.
fn leaf_content(g: Gen) -> impl Strategy<Value = NodeContent> {
    let stroke = || option::of(stroke(g));
    let fill = || fill(g);
    let size = || animatable(g, size(g));
    let number = || animatable(g, (g.number)());
    prop_oneof![
        (size(), fill(), stroke()).prop_map(|(size, fill, stroke)| NodeContent::Rect(Rect {
            size,
            fill,
            stroke
        })),
        (size(), number(), fill(), stroke()).prop_map(|(size, corner_radius, fill, stroke)| {
            NodeContent::RoundedRect(RoundedRect {
                size,
                corner_radius,
                fill,
                stroke,
            })
        }),
        (size(), fill(), stroke()).prop_map(|(size, fill, stroke)| {
            NodeContent::Ellipse(Ellipse { size, fill, stroke })
        }),
        (vec(path_command(g), 0..5), fill(), stroke()).prop_map(|(commands, fill, stroke)| {
            NodeContent::Path(Path {
                commands,
                fill,
                stroke,
            })
        }),
        (
            text(),
            option::of((g.id)()),
            any::<bool>(),
            number(),
            animatable(g, finite()),
            animatable(g, color(g))
        )
            .prop_map(|(text, font, semibold, font_size, letter_spacing, color)| {
                // A font asset decides its own weight, so only the
                // built-in font takes another one.
                let font_weight = if semibold && font.is_none() {
                    FontWeight::Semibold
                } else {
                    FontWeight::Regular
                };
                NodeContent::Text(Text {
                    text,
                    font,
                    font_weight,
                    font_size,
                    letter_spacing,
                    color,
                })
            }),
        ((g.id)(), size()).prop_map(|(asset, size)| NodeContent::Image(Image { asset, size })),
        (g.id)().prop_map(|composition| NodeContent::Composition(CompositionRef { composition })),
    ]
}

fn node_with(g: Gen, content: impl Strategy<Value = NodeContent>) -> impl Strategy<Value = Node> {
    let transform = (
        animatable(g, vec2(g)),
        animatable(g, vec2(g)),
        animatable(g, vec2(g)),
        animatable(g, (g.number)()),
    )
        .prop_map(|(anchor, position, scale, rotation)| Transform {
            anchor,
            position,
            scale,
            rotation,
        });
    let clip = (vec2(g), size(g), (g.number)()).prop_map(|(origin, size, corner_radius)| Clip {
        origin,
        size,
        corner_radius,
    });
    let repeat = (duration(), any::<u32>()).prop_map(|(period, count)| Repeat { period, count });
    let interval = (timestamp(), timestamp()).prop_map(|(start, end)| TimeInterval { start, end });
    (
        ((g.id)(), option::of(name())),
        transform,
        animatable(g, (g.number)()),
        option::of(clip),
        duration(),
        option::of(repeat),
        vec(interval, 0..3),
        content,
    )
        .prop_map(
            |((id, name), transform, opacity, clip, time_offset, repeat, visibility, content)| {
                Node {
                    id,
                    name,
                    transform,
                    opacity,
                    clip,
                    time_offset,
                    repeat,
                    visibility,
                    content,
                }
            },
        )
}

/// Node trees of every kind, with groups nested a few levels deep.
fn node(g: Gen) -> impl Strategy<Value = Node> {
    node_with(g, leaf_content(g)).prop_recursive(3, 24, 4, move |inner| {
        node_with(
            g,
            vec(inner, 0..4).prop_map(|children| NodeContent::Group(Group { children })),
        )
    })
}

fn project(g: Gen) -> impl Strategy<Value = Project> {
    let asset = (
        (g.id)(),
        prop_oneof![Just(AssetKind::Image), Just(AssetKind::Font)],
        asset_path(),
    )
        .prop_map(|(id, kind, path)| Asset { id, kind, path });
    let composition = (
        (g.id)(),
        prop_oneof![any::<u32>(), 0..=8193_u32],
        prop_oneof![any::<u32>(), 0..=8193_u32],
        frame_rate(),
        duration(),
        vec(node(g), 0..4),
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
    (any::<u64>(), vec(asset, 0..3), vec(composition, 0..3)).prop_map(
        |(revision, assets, compositions)| Project {
            version: FORMAT_VERSION,
            revision,
            assets,
            compositions,
        },
    )
}

/// JSON values to put in place of a part of a document.
fn json_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        finite().prop_map(Value::from),
        r"[a-z0-9/.:\-]{0,6}".prop_map(Value::from),
        Just(json!([])),
        Just(json!({})),
        Just(json!({"static": 2.0})),
        Just(json!({"keyframes": []})),
    ]
}

/// Walks down `root` along `steps`, stopping early at a scalar or an empty
/// container, and changes the value reached: `action` 0 replaces it, 1
/// removes one of its members or elements, 2 duplicates an element of an
/// array or adds an unknown member to an object.
fn mutate(root: &mut Value, steps: &[Index], action: u8, replacement: Value) {
    let mut current = root;
    for step in steps {
        let len = match &*current {
            Value::Array(items) => items.len(),
            Value::Object(map) => map.len(),
            _ => 0,
        };
        if len == 0 {
            break;
        }
        let index = step.index(len);
        current = match current {
            Value::Array(items) => &mut items[index],
            Value::Object(map) => map.values_mut().nth(index).unwrap(),
            _ => unreachable!(),
        };
    }
    let pick = steps.last().map_or(0, |step| step.index(usize::MAX));
    match (action, current) {
        (1, Value::Array(items)) if !items.is_empty() => {
            items.remove(pick % items.len());
        }
        (1, Value::Object(map)) if !map.is_empty() => {
            let key = map.keys().nth(pick % map.len()).unwrap().clone();
            map.remove(&key);
        }
        (2, Value::Array(items)) if !items.is_empty() => {
            let copy = items[pick % items.len()].clone();
            items.push(copy);
        }
        (2, Value::Object(map)) => {
            map.insert("unexpected".to_owned(), replacement);
        }
        (_, current) => *current = replacement,
    }
}

/// Walks down `root` along `steps` like [`mutate`] and rewrites the value
/// reached in a form that derived `Deserialize` impls tolerate but the format
/// does not define: an object becomes the array of its member values and a
/// string `s` becomes `{s: null}`. Returns whether anything changed.
fn reshape(root: &mut Value, steps: &[Index]) -> bool {
    let mut current = root;
    for step in steps {
        let len = match &*current {
            Value::Array(items) => items.len(),
            Value::Object(map) => map.len(),
            _ => 0,
        };
        if len == 0 {
            break;
        }
        let index = step.index(len);
        current = match current {
            Value::Array(items) => &mut items[index],
            Value::Object(map) => map.values_mut().nth(index).unwrap(),
            _ => unreachable!(),
        };
    }
    match current {
        Value::Object(map) => {
            *current = Value::Array(map.values().cloned().collect());
            true
        }
        Value::String(name) => {
            *current = json!({ name.clone(): null });
            true
        }
        _ => false,
    }
}

/// The validator of the generated schema, built once.
fn schema_validator() -> &'static jsonschema::Validator {
    static VALIDATOR: LazyLock<jsonschema::Validator> =
        LazyLock::new(|| jsonschema::validator_for(&json_schema()).unwrap());
    &VALIDATOR
}

#[test]
fn the_node_generator_yields_named_and_unnamed_nodes() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;

    let mut runner = TestRunner::deterministic();
    let (mut named, mut unnamed) = (0, 0);
    for _ in 0..64 {
        let node = node_with(SAVABLE, leaf_content(SAVABLE))
            .new_tree(&mut runner)
            .unwrap()
            .current();
        if node.name.is_some() {
            named += 1;
        } else {
            unnamed += 1;
        }
    }
    assert!(named > 0 && unnamed > 0, "{named} named, {unnamed} unnamed");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn every_accepted_document_matches_the_schema(
        project in project(SAVABLE),
        mutations in vec((vec(any::<Index>(), 0..12), 0..3_u8, json_value()), 0..4),
        reshapes in vec(vec(any::<Index>(), 0..12), 0..3),
    ) {
        let mut value = serde_json::to_value(&project).unwrap();
        for (steps, action, replacement) in mutations {
            mutate(&mut value, &steps, action, replacement);
        }
        for steps in reshapes {
            reshape(&mut value, &steps);
        }
        if load_str(&value.to_string()).is_ok() {
            let errors: Vec<String> = schema_validator()
                .iter_errors(&value)
                .map(|error| format!("{error} at {}", error.instance_path()))
                .collect();
            prop_assert!(errors.is_empty(), "accepted but not schema-valid: {:#?}", errors);
        }
    }

    #[test]
    fn reshaped_documents_are_rejected(
        project in project(SAVABLE),
        steps in vec(any::<Index>(), 0..12),
    ) {
        let mut value = serde_json::to_value(&project).unwrap();
        if reshape(&mut value, &steps) {
            let errors = load_str(&value.to_string()).unwrap_err();
            prop_assert!(
                errors.iter().any(|error| error.code == ErrorCode::InvalidStructure),
                "{:?}",
                errors
            );
            prop_assert!(!schema_validator().is_valid(&value));
        }
    }

    #[test]
    fn save_then_load_is_identity(project in project(SAVABLE)) {
        let saved = to_canonical_string(&project).unwrap();
        let loaded = load_str(&saved).unwrap();
        prop_assert_eq!(loaded, project);
    }

    #[test]
    fn canonical_save_is_idempotent(project in project(SAVABLE)) {
        let saved = to_canonical_string(&project).unwrap();
        let resaved = to_canonical_string(&load_str(&saved).unwrap()).unwrap();
        prop_assert_eq!(resaved, saved);
    }

    #[test]
    fn loading_arbitrary_text_never_panics(input in any::<String>()) {
        let _ = load_str(&input);
        let _ = load_and_validate(&input);
    }

    #[test]
    fn validating_arbitrary_bytes_never_panics(bytes in vec(any::<u8>(), 0..512)) {
        let _ = load_and_validate(&String::from_utf8_lossy(&bytes));
    }

    #[test]
    fn validating_generated_projects_never_panics(project in project(ANYTHING)) {
        let diagnostics = validate(&project);
        prop_assert_eq!(validate(&project), diagnostics.clone(), "validation is deterministic");
        // A project that can be saved reloads to the same diagnostics.
        if let Ok(saved) = to_canonical_string(&project) {
            let reloaded = load_and_validate(&saved).err().unwrap_or_default();
            prop_assert_eq!(reloaded, diagnostics);
        }
    }

    #[test]
    fn validating_value_mutated_documents_never_panics(
        project in project(SAVABLE),
        mutations in vec((vec(any::<Index>(), 0..12), 0..3_u8, json_value()), 1..4),
    ) {
        let mut value = serde_json::to_value(&project).unwrap();
        for (steps, action, replacement) in mutations {
            mutate(&mut value, &steps, action, replacement);
        }
        let _ = load_and_validate(&value.to_string());
        if let Ok(project) = serde_json::from_value::<Project>(value) {
            let _ = validate(&project);
        }
    }

    #[test]
    fn loading_mutated_documents_never_panics(
        project in project(SAVABLE),
        cuts in vec((any::<Index>(), any::<Index>()), 1..4),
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
        let _ = load_and_validate(&text);
    }
}
