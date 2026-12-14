//! The own value of one property of one node at a composition time.
//!
//! The sampler walks only the chain from the evaluated composition down to
//! the node, mapping time and counting depth as the evaluation walk does, and
//! samples and limits the value with the same helpers.

use core::fmt;
use core::slice;

use eidorythm_scene::{
    Animatable, Color, ErrorCode, MAX_TOTAL_NESTING_DEPTH, Node, NodeContent, Project,
    PropertyName, Size, Stroke, Vec2,
};
use eidorythm_time::Timestamp;
use serde::Serialize;

use crate::EvalError;
use crate::evaluate::{color, find, non_negative, overflow, sample, unit};
use crate::timing;

/// The own value of the animatable property `property` of the node
/// `node_id` at `time` on the timeline of the composition `composition`.
///
/// `instance_path` holds the ids of the `composition` nodes the node is
/// reached through, outermost first, exactly as
/// [`EvaluatedNode::instance_path`](crate::EvaluatedNode::instance_path)
/// reports them; it is empty for a node of `composition` itself.
///
/// The value is the node's property sampled at its local time, after the
/// time offsets and repetition of the node and its ancestors and after
/// keyframe easing, and is never combined with any ancestor.
///
/// # Errors
///
/// - [`PropertySampleError::Eval`] with the error [`crate::evaluate`] would
///   give for the composition, the time and the nodes on the path, such as
///   [`EvalError::TimeOutOfRange`].
/// - [`PropertySampleError::UnknownNode`] when the path or the node id is
///   not reached.
/// - [`PropertySampleError::UnknownProperty`] when the node has no keyframes
///   to address under `property`.
pub fn sample_property(
    project: &Project,
    composition: &str,
    time: Timestamp,
    instance_path: &[String],
    node_id: &str,
    property: PropertyName,
) -> Result<SampledValue, PropertySampleError> {
    let root = find(project, composition).ok_or_else(|| EvalError::UnknownComposition {
        composition: composition.to_owned(),
    })?;
    if !timing::within(time, root.duration) {
        return Err(EvalError::TimeOutOfRange {
            composition: root.id.clone(),
            time,
            duration: root.duration,
        }
        .into());
    }

    let mut open = vec![root.id.as_str()];
    let mut current = root;
    let mut time = time;
    let mut depth = 0;
    for (resolved, element) in instance_path.iter().enumerate() {
        let unknown = || PropertySampleError::UnknownNode {
            instance_path: instance_path[..resolved].to_vec(),
            node_id: element.clone(),
        };
        let (ancestors, node) = locate(&current.nodes, |node| {
            node.id == *element && matches!(node.content, NodeContent::Composition(_))
        })
        .ok_or_else(unknown)?;
        let NodeContent::Composition(reference) = &node.content else {
            return Err(unknown());
        };
        (time, depth) = descend(&ancestors, node, time, depth)?;
        let Some(nested) = find(project, &reference.composition) else {
            return Err(EvalError::DanglingCompositionReference {
                node_id: node.id.clone(),
                composition: reference.composition.clone(),
            }
            .into());
        };
        if open.contains(&nested.id.as_str()) {
            return Err(EvalError::CompositionCycle {
                node_id: node.id.clone(),
                composition: nested.id.clone(),
            }
            .into());
        }
        open.push(&nested.id);
        current = nested;
    }

    let (ancestors, node) = locate(&current.nodes, |node| node.id == node_id).ok_or_else(|| {
        PropertySampleError::UnknownNode {
            instance_path: instance_path.to_vec(),
            node_id: node_id.to_owned(),
        }
    })?;
    let (time, _) = descend(&ancestors, node, time, depth)?;
    let Some((label, field)) = field(node, property) else {
        return Err(PropertySampleError::UnknownProperty {
            node_id: node.id.clone(),
            property,
        });
    };
    Ok(match field {
        Field::Number(value, limit) => {
            let value = sample(node, label, value, time)?;
            SampledValue::Number(match limit {
                Limit::None => value,
                Limit::Unit => unit(value),
                Limit::NonNegative => non_negative(value),
            })
        }
        Field::Vec2(value) => SampledValue::Vec2(sample(node, label, value, time)?),
        Field::Size(value) => {
            let size = sample(node, label, value, time)?;
            SampledValue::Size(Size {
                width: non_negative(size.width),
                height: non_negative(size.height),
            })
        }
        Field::Color(value) => SampledValue::Color(color(sample(node, label, value, time)?)),
    })
}

/// One value of an animatable property, written in the JSON form of one
/// keyframe value of the property, as `insert_keyframe` takes it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SampledValue {
    /// `transform.rotation`, `opacity`, `content.corner_radius`,
    /// `content.stroke.width`, `content.font_size` and
    /// `content.letter_spacing`.
    Number(f64),
    /// `transform.anchor`, `transform.position` and `transform.scale`.
    Vec2(Vec2),
    /// `content.size`.
    Size(Size),
    /// `content.fill`, `content.stroke.color` and `content.color`.
    Color(Color),
}

/// Why the own value of a property could not be sampled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropertySampleError {
    /// Evaluating the composition, the time or a node on the path failed as
    /// it would for [`crate::evaluate`].
    Eval(EvalError),
    /// The id `node_id` was not reached: it names no `composition` node of
    /// the composition reached through `instance_path`, or, as the last
    /// step, no node of it.
    UnknownNode {
        /// The part of the instance path that was resolved before `node_id`.
        instance_path: Vec<String>,
        /// The id that was not reached.
        node_id: String,
    },
    /// The node does not have the property, the property is not animatable,
    /// or its value is `null`.
    UnknownProperty {
        /// The id of the node.
        node_id: String,
        /// The requested property.
        property: PropertyName,
    },
}

impl PropertySampleError {
    /// The stable error code: the code of the [`EvalError`] for
    /// [`Self::Eval`], [`ErrorCode::UnknownNode`] and
    /// [`ErrorCode::UnknownProperty`] otherwise.
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Eval(error) => error.code(),
            Self::UnknownNode { .. } => ErrorCode::UnknownNode,
            Self::UnknownProperty { .. } => ErrorCode::UnknownProperty,
        }
    }

    /// The id of the node the error is about, if it is about one.
    pub fn node_id(&self) -> Option<&str> {
        match self {
            Self::Eval(error) => error.node_id(),
            Self::UnknownNode { node_id, .. } | Self::UnknownProperty { node_id, .. } => {
                Some(node_id)
            }
        }
    }
}

impl From<EvalError> for PropertySampleError {
    fn from(error: EvalError) -> Self {
        Self::Eval(error)
    }
}

impl fmt::Display for PropertySampleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Eval(error) => error.fmt(f),
            Self::UnknownNode {
                instance_path,
                node_id,
            } => write!(
                f,
                "the node {node_id:?} is not reached through the instance path {instance_path:?}"
            ),
            Self::UnknownProperty { node_id, property } => write!(
                f,
                "node {node_id:?} has no animatable value under the property {:?}",
                property.as_str()
            ),
        }
    }
}

impl std::error::Error for PropertySampleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Eval(error) => Some(error),
            Self::UnknownNode { .. } | Self::UnknownProperty { .. } => None,
        }
    }
}

/// The first node of `nodes`, in document order and through groups, that
/// `accept` holds for, with the groups it is reached through, outermost
/// first.
///
/// The search keeps its own stack, so a deeply nested group of an
/// unvalidated project cannot exhaust the call stack.
fn locate<'a>(
    nodes: &'a [Node],
    accept: impl Fn(&Node) -> bool,
) -> Option<(Vec<&'a Node>, &'a Node)> {
    let mut groups: Vec<&'a Node> = Vec::new();
    let mut siblings: Vec<slice::Iter<'a, Node>> = vec![nodes.iter()];
    while let Some(level) = siblings.last_mut() {
        let Some(node) = level.next() else {
            siblings.pop();
            groups.pop();
            continue;
        };
        if accept(node) {
            return Some((groups, node));
        }
        if let NodeContent::Group(group) = &node.content {
            groups.push(node);
            siblings.push(group.children.iter());
        }
    }
    None
}

/// Maps `time`, the local time of the parent of `ancestors[0]` at `depth`,
/// through every group of `ancestors` and then `node`, as the evaluation walk
/// does for each node it enters, and returns the local time and depth of
/// `node`.
fn descend(
    ancestors: &[&Node],
    node: &Node,
    mut time: Timestamp,
    mut depth: usize,
) -> Result<(Timestamp, usize), EvalError> {
    for node in ancestors.iter().copied().chain([node]) {
        depth += 1;
        if depth > MAX_TOTAL_NESTING_DEPTH {
            return Err(EvalError::NestingTooDeep {
                node_id: node.id.clone(),
            });
        }
        time = timing::local_time(time, node.time_offset, node.repeat.as_ref())
            .map_err(|_| overflow(node))?;
    }
    Ok((time, depth))
}

/// An animatable property of a node, by the type of its values.
enum Field<'a> {
    Number(&'a Animatable<f64>, Limit),
    Vec2(&'a Animatable<Vec2>),
    Size(&'a Animatable<Size>),
    Color(&'a Animatable<Color>),
}

/// How the evaluator limits a sampled number.
enum Limit {
    None,
    Unit,
    NonNegative,
}

/// The animatable value of `node` that `property` addresses, with the
/// property label the evaluator names it by in errors, or `None` when the
/// node has no such value: the property is not animatable, the node kind
/// lacks it, or it is `null`.
fn field(node: &Node, property: PropertyName) -> Option<(&'static str, Field<'_>)> {
    let transform = &node.transform;
    let content = &node.content;
    Some(match property {
        PropertyName::TransformAnchor => ("transform/anchor", Field::Vec2(&transform.anchor)),
        PropertyName::TransformPosition => ("transform/position", Field::Vec2(&transform.position)),
        PropertyName::TransformScale => ("transform/scale", Field::Vec2(&transform.scale)),
        PropertyName::TransformRotation => (
            "transform/rotation",
            Field::Number(&transform.rotation, Limit::None),
        ),
        PropertyName::Opacity => ("opacity", Field::Number(&node.opacity, Limit::Unit)),
        PropertyName::ContentSize => {
            let size = match content {
                NodeContent::Rect(rect) => &rect.size,
                NodeContent::RoundedRect(rect) => &rect.size,
                NodeContent::Ellipse(ellipse) => &ellipse.size,
                NodeContent::Image(image) => &image.size,
                NodeContent::Group(_)
                | NodeContent::Path(_)
                | NodeContent::Text(_)
                | NodeContent::Composition(_) => return None,
            };
            ("content/size", Field::Size(size))
        }
        PropertyName::ContentCornerRadius => {
            let NodeContent::RoundedRect(rect) = content else {
                return None;
            };
            (
                "content/corner_radius",
                Field::Number(&rect.corner_radius, Limit::NonNegative),
            )
        }
        PropertyName::ContentFill => ("content/fill", Field::Color(paint(content)?.0?)),
        PropertyName::ContentStrokeColor => (
            "content/stroke/color",
            Field::Color(&paint(content)?.1?.color),
        ),
        PropertyName::ContentStrokeWidth => (
            "content/stroke/width",
            Field::Number(&paint(content)?.1?.width, Limit::NonNegative),
        ),
        PropertyName::ContentFontSize => {
            let NodeContent::Text(text) = content else {
                return None;
            };
            (
                "content/font_size",
                Field::Number(&text.font_size, Limit::NonNegative),
            )
        }
        PropertyName::ContentLetterSpacing => {
            let NodeContent::Text(text) = content else {
                return None;
            };
            (
                "content/letter_spacing",
                Field::Number(&text.letter_spacing, Limit::None),
            )
        }
        PropertyName::ContentColor => {
            let NodeContent::Text(text) = content else {
                return None;
            };
            ("content/color", Field::Color(&text.color))
        }
        PropertyName::Clip
        | PropertyName::ContentStroke
        | PropertyName::ContentCommands
        | PropertyName::ContentFont
        | PropertyName::ContentFontWeight
        | PropertyName::ContentAsset
        | PropertyName::ContentComposition => return None,
    })
}

/// The fill and the stroke of a shape node, or `None` for any other kind.
fn paint(content: &NodeContent) -> Option<(Option<&Animatable<Color>>, Option<&Stroke>)> {
    match content {
        NodeContent::Rect(rect) => Some((rect.fill.as_ref(), rect.stroke.as_ref())),
        NodeContent::RoundedRect(rect) => Some((rect.fill.as_ref(), rect.stroke.as_ref())),
        NodeContent::Ellipse(ellipse) => Some((ellipse.fill.as_ref(), ellipse.stroke.as_ref())),
        NodeContent::Path(path) => Some((path.fill.as_ref(), path.stroke.as_ref())),
        NodeContent::Group(_)
        | NodeContent::Text(_)
        | NodeContent::Image(_)
        | NodeContent::Composition(_) => None,
    }
}
