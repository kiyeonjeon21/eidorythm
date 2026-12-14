//! The depth-first walk that evaluates a composition at one time.

use eidorythm_scene::{
    Animatable, Color, Composition, CompositionRef, MAX_TOTAL_NESTING_DEPTH, Node, NodeContent,
    Project, Size, Stroke, Transform, Vec2,
};
use eidorythm_time::Timestamp;

use crate::error::EvalError;
use crate::interpolate::{self, Lerp, SampleError};
use crate::scene::{
    EvaluatedContent, EvaluatedImage, EvaluatedInstance, EvaluatedNode, EvaluatedPath,
    EvaluatedRoundedRect, EvaluatedScene, EvaluatedShape, EvaluatedStroke, EvaluatedText,
};
use crate::timing;

/// The affine transform that maps every point to itself.
const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Evaluates the composition `composition` of `project` at `time` on the
/// composition's own timeline.
///
/// The result lists every node of the composition, and of every composition
/// it places, back to front with its resolved values (see [`EvaluatedScene`]).
/// The function is pure: the same arguments always give an equal scene.
///
/// The project should have passed [`eidorythm_scene::validate`]; an
/// unvalidated project is still evaluated without panicking, but may fail
/// with an error that validation would have reported.
///
/// # Errors
///
/// - [`EvalError::UnknownComposition`] if no composition has the id
///   `composition`.
/// - [`EvalError::TimeOutOfRange`] if `time` is below 0 or at or after the
///   composition's duration.
/// - [`EvalError::TimeOverflow`] if an exact time computed for a node does
///   not fit in 64-bit integers.
/// - [`EvalError::NonFiniteResult`] if a resolved value, transform or
///   opacity is NaN or infinite.
/// - [`EvalError::DanglingCompositionReference`],
///   [`EvalError::CompositionCycle`], [`EvalError::EmptyKeyframes`] and
///   [`EvalError::NestingTooDeep`] for projects that validation rejects.
pub fn evaluate(
    project: &Project,
    composition: &str,
    time: Timestamp,
) -> Result<EvaluatedScene, EvalError> {
    let root = find(project, composition).ok_or_else(|| EvalError::UnknownComposition {
        composition: composition.to_owned(),
    })?;
    if !timing::within(time, root.duration) {
        return Err(EvalError::TimeOutOfRange {
            composition: root.id.clone(),
            time,
            duration: root.duration,
        });
    }

    let mut walk = Walk {
        project,
        nodes: Vec::new(),
        open: vec![root.id.as_str()],
        instance_path: Vec::new(),
    };
    let context = Context {
        time,
        world: IDENTITY,
        opacity: 1.0,
        visible: true,
        depth: 0,
    };
    for node in &root.nodes {
        walk.node(node, context)?;
    }
    Ok(EvaluatedScene {
        composition: root.id.clone(),
        time,
        width: root.width,
        height: root.height,
        nodes: walk.nodes,
    })
}

/// The first composition with the id `id`.
pub(crate) fn find<'a>(project: &'a Project, id: &str) -> Option<&'a Composition> {
    project
        .compositions
        .iter()
        .find(|composition| composition.id == id)
}

/// What a node inherits from its parent.
#[derive(Clone, Copy)]
struct Context {
    /// The parent's local time, on which the node's visibility is tested and
    /// from which its time offset is subtracted.
    time: Timestamp,
    /// The parent's transform to the canvas.
    world: [f64; 6],
    /// The product of the opacities of every ancestor.
    opacity: f64,
    /// Whether every ancestor is shown.
    visible: bool,
    /// The parent's depth, counting through the `composition` nodes it is
    /// reached through; 0 for a top-level node of the evaluated composition.
    depth: usize,
}

/// The state of one evaluation: the output so far and the path to the node
/// being evaluated.
struct Walk<'a> {
    project: &'a Project,
    nodes: Vec<EvaluatedNode>,
    /// The compositions being evaluated, outermost first; placing one of them
    /// again would be a cycle.
    open: Vec<&'a str>,
    /// The ids of the `composition` nodes the current node is reached
    /// through, outermost first.
    instance_path: Vec<String>,
}

impl<'a> Walk<'a> {
    /// Evaluates `node`, appends it, and then evaluates what it contains.
    ///
    /// The walk recurses once per level of nesting, so a node deeper than
    /// [`MAX_TOTAL_NESTING_DEPTH`] stops it before the stack can run out.
    fn node(&mut self, node: &'a Node, parent: Context) -> Result<(), EvalError> {
        let depth = parent.depth + 1;
        if depth > MAX_TOTAL_NESTING_DEPTH {
            return Err(EvalError::NestingTooDeep {
                node_id: node.id.clone(),
            });
        }
        let visible = parent.visible && timing::is_visible(&node.visibility, parent.time);
        let local_time = timing::local_time(parent.time, node.time_offset, node.repeat.as_ref())
            .map_err(|_| overflow(node))?;

        let Transform {
            anchor,
            position,
            scale,
            rotation,
        } = &node.transform;
        let anchor = sample(node, "transform/anchor", anchor, local_time)?;
        let position = sample(node, "transform/position", position, local_time)?;
        let scale = sample(node, "transform/scale", scale, local_time)?;
        let rotation = sample(node, "transform/rotation", rotation, local_time)?;
        let own_opacity = unit(sample(node, "opacity", &node.opacity, local_time)?);

        let world = multiply(
            parent.world,
            local_transform(anchor, position, scale, rotation),
        );
        if !world.iter().all(|coefficient| coefficient.is_finite()) {
            return Err(non_finite(node, "transform"));
        }
        let opacity = parent.opacity * own_opacity;
        if !opacity.is_finite() {
            return Err(non_finite(node, "opacity"));
        }

        let content = content(node, local_time)?;
        self.nodes.push(EvaluatedNode {
            id: node.id.clone(),
            name: node.name.clone(),
            instance_path: self.instance_path.clone(),
            draw_order: self.nodes.len(),
            depth,
            visible,
            opacity,
            local_time,
            anchor,
            position,
            scale,
            rotation,
            transform: world,
            clip: node.clip,
            content,
        });

        let context = Context {
            time: local_time,
            world,
            opacity,
            visible,
            depth,
        };
        match &node.content {
            NodeContent::Group(group) => {
                for child in &group.children {
                    self.node(child, context)?;
                }
            }
            NodeContent::Composition(reference) => self.instance(node, reference, context)?,
            NodeContent::Rect(_)
            | NodeContent::RoundedRect(_)
            | NodeContent::Ellipse(_)
            | NodeContent::Path(_)
            | NodeContent::Text(_)
            | NodeContent::Image(_) => {}
        }
        Ok(())
    }

    /// Evaluates the composition placed by the `composition` node `node`,
    /// whose own values are in `context`.
    ///
    /// The nested composition runs on the node's local time and is shown
    /// only while that time is within its range `[0, duration)`.
    fn instance(
        &mut self,
        node: &'a Node,
        reference: &'a CompositionRef,
        context: Context,
    ) -> Result<(), EvalError> {
        let Some(nested) = find(self.project, &reference.composition) else {
            return Err(EvalError::DanglingCompositionReference {
                node_id: node.id.clone(),
                composition: reference.composition.clone(),
            });
        };
        if self.open.contains(&nested.id.as_str()) {
            return Err(EvalError::CompositionCycle {
                node_id: node.id.clone(),
                composition: nested.id.clone(),
            });
        }
        let context = Context {
            visible: context.visible && timing::within(context.time, nested.duration),
            ..context
        };
        self.open.push(&nested.id);
        self.instance_path.push(node.id.clone());
        for child in &nested.nodes {
            self.node(child, context)?;
        }
        self.instance_path.pop();
        self.open.pop();
        Ok(())
    }
}

/// The resolved kind-specific values of `node` at `time`.
fn content(node: &Node, time: Timestamp) -> Result<EvaluatedContent, EvalError> {
    Ok(match &node.content {
        NodeContent::Group(_) => EvaluatedContent::Group,
        NodeContent::Rect(rect) => EvaluatedContent::Rect(EvaluatedShape {
            size: size(node, &rect.size, time)?,
            fill: fill(node, rect.fill.as_ref(), time)?,
            stroke: stroke(node, rect.stroke.as_ref(), time)?,
        }),
        NodeContent::RoundedRect(rect) => EvaluatedContent::RoundedRect(EvaluatedRoundedRect {
            size: size(node, &rect.size, time)?,
            corner_radius: non_negative(sample(
                node,
                "content/corner_radius",
                &rect.corner_radius,
                time,
            )?),
            fill: fill(node, rect.fill.as_ref(), time)?,
            stroke: stroke(node, rect.stroke.as_ref(), time)?,
        }),
        NodeContent::Ellipse(ellipse) => EvaluatedContent::Ellipse(EvaluatedShape {
            size: size(node, &ellipse.size, time)?,
            fill: fill(node, ellipse.fill.as_ref(), time)?,
            stroke: stroke(node, ellipse.stroke.as_ref(), time)?,
        }),
        NodeContent::Path(path) => EvaluatedContent::Path(EvaluatedPath {
            commands: path.commands.clone(),
            fill: fill(node, path.fill.as_ref(), time)?,
            stroke: stroke(node, path.stroke.as_ref(), time)?,
        }),
        NodeContent::Text(text) => EvaluatedContent::Text(EvaluatedText {
            text: text.text.clone(),
            font: text.font.clone(),
            font_weight: text.font_weight,
            font_size: non_negative(sample(node, "content/font_size", &text.font_size, time)?),
            letter_spacing: sample(node, "content/letter_spacing", &text.letter_spacing, time)?,
            color: color(sample(node, "content/color", &text.color, time)?),
        }),
        NodeContent::Image(image) => EvaluatedContent::Image(EvaluatedImage {
            asset: image.asset.clone(),
            size: size(node, &image.size, time)?,
        }),
        NodeContent::Composition(reference) => EvaluatedContent::Composition(EvaluatedInstance {
            composition: reference.composition.clone(),
        }),
    })
}

/// Samples `value` at `time`, naming `node` and `property` in any error.
pub(crate) fn sample<T: Lerp>(
    node: &Node,
    property: &'static str,
    value: &Animatable<T>,
    time: Timestamp,
) -> Result<T, EvalError> {
    let value = interpolate::sample(value, time).map_err(|error| match error {
        SampleError::Empty => EvalError::EmptyKeyframes {
            node_id: node.id.clone(),
            property,
        },
        SampleError::Time(_) => overflow(node),
    })?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(non_finite(node, property))
    }
}

pub(crate) fn size(
    node: &Node,
    value: &Animatable<Size>,
    time: Timestamp,
) -> Result<Size, EvalError> {
    let size = sample(node, "content/size", value, time)?;
    Ok(Size {
        width: non_negative(size.width),
        height: non_negative(size.height),
    })
}

fn fill(
    node: &Node,
    value: Option<&Animatable<Color>>,
    time: Timestamp,
) -> Result<Option<Color>, EvalError> {
    value
        .map(|value| sample(node, "content/fill", value, time).map(color))
        .transpose()
}

fn stroke(
    node: &Node,
    value: Option<&Stroke>,
    time: Timestamp,
) -> Result<Option<EvaluatedStroke>, EvalError> {
    value
        .map(|stroke| {
            Ok(EvaluatedStroke {
                color: color(sample(node, "content/stroke/color", &stroke.color, time)?),
                width: non_negative(sample(node, "content/stroke/width", &stroke.width, time)?),
            })
        })
        .transpose()
}

/// Limits a color's channels to `[0, 1]`, which an overshooting cubic Bezier
/// easing can leave.
pub(crate) fn color(value: Color) -> Color {
    Color {
        r: unit(value.r),
        g: unit(value.g),
        b: unit(value.b),
        a: unit(value.a),
    }
}

/// Limits `value` to `[0, 1]`; NaN stays NaN.
pub(crate) fn unit(value: f64) -> f64 {
    // Constant, ordered bounds: this cannot panic.
    value.clamp(0.0, 1.0)
}

/// Limits `value` to `[0, inf)`; NaN stays NaN, which `f64::max` would not
/// keep.
pub(crate) fn non_negative(value: f64) -> f64 {
    if value < 0.0 { 0.0 } else { value }
}

/// The transform from a node's local coordinates to its parent's:
/// `translate(position) * rotate(rotation) * scale(scale) * translate(-anchor)`.
///
/// The rotation is clockwise in degrees on a canvas whose `y` grows downward.
fn local_transform(anchor: Vec2, position: Vec2, scale: Vec2, rotation: f64) -> [f64; 6] {
    let (sin, cos) = rotation.to_radians().sin_cos();
    let a = cos * scale.x;
    let b = sin * scale.x;
    // Subtracting from +0 rather than negating keeps an unrotated transform
    // free of -0.
    let c = 0.0 - sin * scale.y;
    let d = cos * scale.y;
    let e = position.x - (a * anchor.x + c * anchor.y);
    let f = position.y - (b * anchor.x + d * anchor.y);
    [a, b, c, d, e, f]
}

/// The transform that applies `inner` first and then `outer`.
fn multiply(outer: [f64; 6], inner: [f64; 6]) -> [f64; 6] {
    let [a1, b1, c1, d1, e1, f1] = outer;
    let [a2, b2, c2, d2, e2, f2] = inner;
    [
        a1 * a2 + c1 * b2,
        b1 * a2 + d1 * b2,
        a1 * c2 + c1 * d2,
        b1 * c2 + d1 * d2,
        a1 * e2 + c1 * f2 + e1,
        b1 * e2 + d1 * f2 + f1,
    ]
}

pub(crate) fn overflow(node: &Node) -> EvalError {
    EvalError::TimeOverflow {
        node_id: node.id.clone(),
    }
}

fn non_finite(node: &Node, property: &'static str) -> EvalError {
    EvalError::NonFiniteResult {
        node_id: node.id.clone(),
        property,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec2(x: f64, y: f64) -> Vec2 {
        Vec2 { x, y }
    }

    fn apply(m: [f64; 6], x: f64, y: f64) -> (f64, f64) {
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }

    #[test]
    fn identity_inputs_give_the_identity() {
        let m = local_transform(vec2(0.0, 0.0), vec2(0.0, 0.0), vec2(1.0, 1.0), 0.0);
        assert_eq!(m.map(f64::to_bits), IDENTITY.map(f64::to_bits));
        assert_eq!(multiply(IDENTITY, m), IDENTITY);
    }

    #[test]
    fn anchor_lands_on_position() {
        let m = local_transform(vec2(10.0, 20.0), vec2(300.0, 400.0), vec2(2.0, 3.0), 37.0);
        let (x, y) = apply(m, 10.0, 20.0);
        assert!((x - 300.0).abs() < 1e-9 && (y - 400.0).abs() < 1e-9);
    }

    #[test]
    fn positive_rotation_is_clockwise_with_y_down() {
        // 90 degrees clockwise on a y-down canvas turns +x into +y.
        let m = local_transform(vec2(0.0, 0.0), vec2(0.0, 0.0), vec2(1.0, 1.0), 90.0);
        let (x, y) = apply(m, 1.0, 0.0);
        assert!(x.abs() < 1e-12 && (y - 1.0).abs() < 1e-12, "{x} {y}");
    }

    #[test]
    fn multiply_applies_inner_first() {
        let translate = [1.0, 0.0, 0.0, 1.0, 5.0, 0.0];
        let scale = [2.0, 0.0, 0.0, 2.0, 0.0, 0.0];
        assert_eq!(apply(multiply(scale, translate), 1.0, 0.0), (12.0, 0.0));
        assert_eq!(apply(multiply(translate, scale), 1.0, 0.0), (7.0, 0.0));
    }

    #[test]
    fn limits_keep_nan_for_the_finite_check() {
        assert_eq!(unit(-0.5), 0.0);
        assert_eq!(unit(1.5), 1.0);
        assert_eq!(unit(0.25), 0.25);
        assert!(unit(f64::NAN).is_nan());
        assert_eq!(non_negative(-3.0), 0.0);
        assert_eq!(non_negative(3.0), 3.0);
        assert!(non_negative(f64::NAN).is_nan());
    }
}
