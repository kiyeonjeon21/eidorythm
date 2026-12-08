//! Node properties by name, with typed access for setting values and
//! editing keyframes.

use eidorythm_scene::{
    Animatable, Clip, Color, Easing, ErrorCode, FontWeight, Keyframe, Node, NodeContent,
    PathCommand, Size, Stroke, Vec2,
};
use eidorythm_time::Timestamp;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::apply::Failure;
use crate::batch::{path_segments, pointer, shape_mismatch};

/// A property of a node that [`crate::EditOperation::SetProperty`] and the
/// keyframe operations can address, written as its dotted name.
///
/// Each name maps to one field of the data model, and a value given for it
/// is read as exactly that field's type, in the JSON form the field has in a
/// `.eido` document. The `content.*` names exist only on the node kinds that
/// have the field; any other node kind reports `unknown_property`.
///
/// The animatable properties (see [`PropertyName::is_animatable`]) are the
/// ones whose value is `{"static": ..}` or `{"keyframes": [..]}`; the
/// keyframe operations address only those.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum PropertyName {
    /// `transform.anchor`: the animatable anchor point, `{"x", "y"}`, of
    /// every node.
    #[serde(rename = "transform.anchor")]
    TransformAnchor,
    /// `transform.position`: the animatable position, `{"x", "y"}`, of every
    /// node.
    #[serde(rename = "transform.position")]
    TransformPosition,
    /// `transform.scale`: the animatable scale, `{"x", "y"}`, of every node.
    #[serde(rename = "transform.scale")]
    TransformScale,
    /// `transform.rotation`: the animatable rotation in degrees of every
    /// node.
    #[serde(rename = "transform.rotation")]
    TransformRotation,
    /// `opacity`: the animatable opacity of every node.
    #[serde(rename = "opacity")]
    Opacity,
    /// `clip`: the clip of every node, `{"origin", "size", "corner_radius"}`
    /// or `null`.
    #[serde(rename = "clip")]
    Clip,
    /// `content.size`: the animatable size, `{"width", "height"}`, of `rect`,
    /// `rounded_rect`, `ellipse` and `image` nodes.
    #[serde(rename = "content.size")]
    ContentSize,
    /// `content.corner_radius`: the animatable corner radius of
    /// `rounded_rect` nodes.
    #[serde(rename = "content.corner_radius")]
    ContentCornerRadius,
    /// `content.fill`: the animatable fill color, or `null` for none, of
    /// `rect`, `rounded_rect`, `ellipse` and `path` nodes. It is animatable
    /// only while it is not `null`.
    #[serde(rename = "content.fill")]
    ContentFill,
    /// `content.stroke`: the whole outline, `{"color", "width"}` or `null`,
    /// of `rect`, `rounded_rect`, `ellipse` and `path` nodes.
    #[serde(rename = "content.stroke")]
    ContentStroke,
    /// `content.stroke.color`: the animatable outline color of a shape node
    /// whose stroke is not `null`.
    #[serde(rename = "content.stroke.color")]
    ContentStrokeColor,
    /// `content.stroke.width`: the animatable outline width of a shape node
    /// whose stroke is not `null`.
    #[serde(rename = "content.stroke.width")]
    ContentStrokeWidth,
    /// `content.commands`: the list of drawing commands of `path` nodes.
    #[serde(rename = "content.commands")]
    ContentCommands,
    /// `content.font`: the font asset id, or `null` for the built-in font, of
    /// `text` nodes.
    #[serde(rename = "content.font")]
    ContentFont,
    /// `content.font_weight`: the built-in font weight, `"regular"` or
    /// `"semibold"`, of `text` nodes.
    #[serde(rename = "content.font_weight")]
    ContentFontWeight,
    /// `content.font_size`: the animatable font size of `text` nodes.
    #[serde(rename = "content.font_size")]
    ContentFontSize,
    /// `content.letter_spacing`: the animatable letter spacing of `text`
    /// nodes.
    #[serde(rename = "content.letter_spacing")]
    ContentLetterSpacing,
    /// `content.color`: the animatable text color of `text` nodes.
    #[serde(rename = "content.color")]
    ContentColor,
    /// `content.asset`: the image asset id of `image` nodes.
    #[serde(rename = "content.asset")]
    ContentAsset,
    /// `content.composition`: the id of the composition a `composition` node
    /// shows.
    #[serde(rename = "content.composition")]
    ContentComposition,
}

impl PropertyName {
    /// Every property, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::TransformAnchor,
        Self::TransformPosition,
        Self::TransformScale,
        Self::TransformRotation,
        Self::Opacity,
        Self::Clip,
        Self::ContentSize,
        Self::ContentCornerRadius,
        Self::ContentFill,
        Self::ContentStroke,
        Self::ContentStrokeColor,
        Self::ContentStrokeWidth,
        Self::ContentCommands,
        Self::ContentFont,
        Self::ContentFontWeight,
        Self::ContentFontSize,
        Self::ContentLetterSpacing,
        Self::ContentColor,
        Self::ContentAsset,
        Self::ContentComposition,
    ];

    /// The dotted name, for example `"transform.position"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TransformAnchor => "transform.anchor",
            Self::TransformPosition => "transform.position",
            Self::TransformScale => "transform.scale",
            Self::TransformRotation => "transform.rotation",
            Self::Opacity => "opacity",
            Self::Clip => "clip",
            Self::ContentSize => "content.size",
            Self::ContentCornerRadius => "content.corner_radius",
            Self::ContentFill => "content.fill",
            Self::ContentStroke => "content.stroke",
            Self::ContentStrokeColor => "content.stroke.color",
            Self::ContentStrokeWidth => "content.stroke.width",
            Self::ContentCommands => "content.commands",
            Self::ContentFont => "content.font",
            Self::ContentFontWeight => "content.font_weight",
            Self::ContentFontSize => "content.font_size",
            Self::ContentLetterSpacing => "content.letter_spacing",
            Self::ContentColor => "content.color",
            Self::ContentAsset => "content.asset",
            Self::ContentComposition => "content.composition",
        }
    }

    /// Whether the property holds a static or keyframed value, so the
    /// keyframe operations can address it.
    pub const fn is_animatable(self) -> bool {
        match self {
            Self::TransformAnchor
            | Self::TransformPosition
            | Self::TransformScale
            | Self::TransformRotation
            | Self::Opacity
            | Self::ContentSize
            | Self::ContentCornerRadius
            | Self::ContentFill
            | Self::ContentStrokeColor
            | Self::ContentStrokeWidth
            | Self::ContentFontSize
            | Self::ContentLetterSpacing
            | Self::ContentColor => true,
            Self::Clip
            | Self::ContentStroke
            | Self::ContentCommands
            | Self::ContentFont
            | Self::ContentFontWeight
            | Self::ContentAsset
            | Self::ContentComposition => false,
        }
    }
}

/// A mutable reference to one property of a node, typed by the property's
/// value type.
pub(crate) enum Slot<'a> {
    Vec2(&'a mut Animatable<Vec2>),
    Number(&'a mut Animatable<f64>),
    Size(&'a mut Animatable<Size>),
    Color(&'a mut Animatable<Color>),
    Fill(&'a mut Option<Animatable<Color>>),
    Clip(&'a mut Option<Clip>),
    Stroke(&'a mut Option<Stroke>),
    Commands(&'a mut Vec<PathCommand>),
    Font(&'a mut Option<String>),
    FontWeight(&'a mut FontWeight),
    Id(&'a mut String),
}

/// A mutable reference to an animatable property.
pub(crate) enum Animated<'a> {
    Vec2(&'a mut Animatable<Vec2>),
    Number(&'a mut Animatable<f64>),
    Size(&'a mut Animatable<Size>),
    Color(&'a mut Animatable<Color>),
}

/// The kind of a node as written in its `kind` member.
pub(crate) const fn kind_name(content: &NodeContent) -> &'static str {
    match content {
        NodeContent::Group(_) => "group",
        NodeContent::Rect(_) => "rect",
        NodeContent::RoundedRect(_) => "rounded_rect",
        NodeContent::Ellipse(_) => "ellipse",
        NodeContent::Path(_) => "path",
        NodeContent::Text(_) => "text",
        NodeContent::Image(_) => "image",
        NodeContent::Composition(_) => "composition",
    }
}

/// The kind of a node with its indefinite article, for messages: `"a rect"`,
/// `"an ellipse"`.
pub(crate) fn with_article(content: &NodeContent) -> String {
    let kind = kind_name(content);
    let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {kind}")
}

/// The fill and stroke of a shape node, or `None` for other kinds.
fn paint(
    content: &mut NodeContent,
) -> Option<(&mut Option<Animatable<Color>>, &mut Option<Stroke>)> {
    match content {
        NodeContent::Rect(rect) => Some((&mut rect.fill, &mut rect.stroke)),
        NodeContent::RoundedRect(rect) => Some((&mut rect.fill, &mut rect.stroke)),
        NodeContent::Ellipse(ellipse) => Some((&mut ellipse.fill, &mut ellipse.stroke)),
        NodeContent::Path(path) => Some((&mut path.fill, &mut path.stroke)),
        NodeContent::Group(_)
        | NodeContent::Text(_)
        | NodeContent::Image(_)
        | NodeContent::Composition(_) => None,
    }
}

/// The property of the node, or why the node does not have it.
pub(crate) fn slot(node: &mut Node, property: PropertyName) -> Result<Slot<'_>, String> {
    let kind = with_article(&node.content);
    let missing = || format!("{kind} node has no property {}", property.as_str());
    let content = &mut node.content;
    match property {
        PropertyName::TransformAnchor => Ok(Slot::Vec2(&mut node.transform.anchor)),
        PropertyName::TransformPosition => Ok(Slot::Vec2(&mut node.transform.position)),
        PropertyName::TransformScale => Ok(Slot::Vec2(&mut node.transform.scale)),
        PropertyName::TransformRotation => Ok(Slot::Number(&mut node.transform.rotation)),
        PropertyName::Opacity => Ok(Slot::Number(&mut node.opacity)),
        PropertyName::Clip => Ok(Slot::Clip(&mut node.clip)),
        PropertyName::ContentSize => match content {
            NodeContent::Rect(rect) => Ok(Slot::Size(&mut rect.size)),
            NodeContent::RoundedRect(rect) => Ok(Slot::Size(&mut rect.size)),
            NodeContent::Ellipse(ellipse) => Ok(Slot::Size(&mut ellipse.size)),
            NodeContent::Image(image) => Ok(Slot::Size(&mut image.size)),
            NodeContent::Group(_)
            | NodeContent::Path(_)
            | NodeContent::Text(_)
            | NodeContent::Composition(_) => Err(missing()),
        },
        PropertyName::ContentCornerRadius => match content {
            NodeContent::RoundedRect(rect) => Ok(Slot::Number(&mut rect.corner_radius)),
            _ => Err(missing()),
        },
        PropertyName::ContentFill => match paint(content) {
            Some((fill, _)) => Ok(Slot::Fill(fill)),
            None => Err(missing()),
        },
        PropertyName::ContentStroke => match paint(content) {
            Some((_, stroke)) => Ok(Slot::Stroke(stroke)),
            None => Err(missing()),
        },
        PropertyName::ContentStrokeColor | PropertyName::ContentStrokeWidth => {
            let Some((_, stroke)) = paint(content) else {
                return Err(missing());
            };
            let Some(stroke) = stroke.as_mut() else {
                return Err(format!(
                    "the node's stroke is null, so it has no property {}; set content.stroke first",
                    property.as_str()
                ));
            };
            Ok(if property == PropertyName::ContentStrokeColor {
                Slot::Color(&mut stroke.color)
            } else {
                Slot::Number(&mut stroke.width)
            })
        }
        PropertyName::ContentCommands => match content {
            NodeContent::Path(path) => Ok(Slot::Commands(&mut path.commands)),
            _ => Err(missing()),
        },
        PropertyName::ContentFont
        | PropertyName::ContentFontWeight
        | PropertyName::ContentFontSize
        | PropertyName::ContentLetterSpacing
        | PropertyName::ContentColor => {
            let NodeContent::Text(text) = content else {
                return Err(missing());
            };
            Ok(match property {
                PropertyName::ContentFont => Slot::Font(&mut text.font),
                PropertyName::ContentFontWeight => Slot::FontWeight(&mut text.font_weight),
                PropertyName::ContentFontSize => Slot::Number(&mut text.font_size),
                PropertyName::ContentLetterSpacing => Slot::Number(&mut text.letter_spacing),
                _ => Slot::Color(&mut text.color),
            })
        }
        PropertyName::ContentAsset => match content {
            NodeContent::Image(image) => Ok(Slot::Id(&mut image.asset)),
            _ => Err(missing()),
        },
        PropertyName::ContentComposition => match content {
            NodeContent::Composition(reference) => Ok(Slot::Id(&mut reference.composition)),
            _ => Err(missing()),
        },
    }
}

impl<'a> Slot<'a> {
    /// Replaces the property's whole value with `value` read as the
    /// property's type.
    pub(crate) fn set(self, value: &Value) -> Result<(), String> {
        match self {
            Self::Vec2(target) => *target = typed(value)?,
            Self::Number(target) => *target = typed(value)?,
            Self::Size(target) => *target = typed(value)?,
            Self::Color(target) => *target = typed(value)?,
            Self::Fill(target) => *target = typed(value)?,
            Self::Clip(target) => *target = typed(value)?,
            Self::Stroke(target) => *target = typed(value)?,
            Self::Commands(target) => *target = typed(value)?,
            Self::Font(target) => *target = typed(value)?,
            Self::FontWeight(target) => *target = typed(value)?,
            Self::Id(target) => *target = typed(value)?,
        }
        Ok(())
    }

    /// The property as an animatable value, or why it is not one.
    pub(crate) fn animated(self) -> Result<Animated<'a>, String> {
        match self {
            Self::Vec2(target) => Ok(Animated::Vec2(target)),
            Self::Number(target) => Ok(Animated::Number(target)),
            Self::Size(target) => Ok(Animated::Size(target)),
            Self::Color(target) => Ok(Animated::Color(target)),
            Self::Fill(Some(target)) => Ok(Animated::Color(target)),
            Self::Fill(None) => Err(
                "the node's fill is null, so it has no keyframes; set content.fill first"
                    .to_owned(),
            ),
            Self::Clip(_)
            | Self::Stroke(_)
            | Self::Commands(_)
            | Self::FontWeight(_)
            | Self::Font(_)
            | Self::Id(_) => Err("the property is not animatable".to_owned()),
        }
    }
}

impl Animated<'_> {
    /// Changes the value, the easing or both of the keyframe at `time`.
    pub(crate) fn set_keyframe(
        self,
        time: Timestamp,
        value: Option<&Value>,
        easing: Option<Easing>,
    ) -> Result<(), Failure> {
        match self {
            Self::Vec2(target) => set_keyframe(target, time, value, easing),
            Self::Number(target) => set_keyframe(target, time, value, easing),
            Self::Size(target) => set_keyframe(target, time, value, easing),
            Self::Color(target) => set_keyframe(target, time, value, easing),
        }
    }

    /// Adds a keyframe at `time`, converting a static value to a keyframe
    /// list.
    pub(crate) fn insert_keyframe(
        self,
        time: Timestamp,
        value: &Value,
        easing: Easing,
    ) -> Result<(), Failure> {
        match self {
            Self::Vec2(target) => insert_keyframe(target, time, value, easing),
            Self::Number(target) => insert_keyframe(target, time, value, easing),
            Self::Size(target) => insert_keyframe(target, time, value, easing),
            Self::Color(target) => insert_keyframe(target, time, value, easing),
        }
    }

    /// Removes the keyframe at `time`.
    pub(crate) fn remove_keyframe(self, time: Timestamp) -> Result<(), Failure> {
        match self {
            Self::Vec2(target) => remove_keyframe(target, time),
            Self::Number(target) => remove_keyframe(target, time),
            Self::Size(target) => remove_keyframe(target, time),
            Self::Color(target) => remove_keyframe(target, time),
        }
    }
}

/// The keyframes of a keyframed property, or the failure for a static one.
fn keyframes<T>(target: &mut Animatable<T>) -> Result<&mut Vec<Keyframe<T>>, Failure> {
    match target {
        Animatable::Keyframes(keyframes) => Ok(keyframes),
        Animatable::Static(_) => Err(Failure::new(
            ErrorCode::UnknownKeyframe,
            "the property is static, so it has no keyframes",
        )),
    }
}

/// The index of the keyframe at exactly `time`.
fn keyframe_at<T>(keyframes: &[Keyframe<T>], time: Timestamp) -> Result<usize, Failure> {
    keyframes
        .iter()
        .position(|keyframe| keyframe.time == time)
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::UnknownKeyframe,
                format!("the property has no keyframe at time {time}"),
            )
        })
}

fn set_keyframe<T: Serialize + DeserializeOwned>(
    target: &mut Animatable<T>,
    time: Timestamp,
    value: Option<&Value>,
    easing: Option<Easing>,
) -> Result<(), Failure> {
    let keyframes = keyframes(target)?;
    let index = keyframe_at(keyframes, time)?;
    let value = value
        .map(|value| typed(value).map_err(|message| Failure::new(ErrorCode::InvalidValue, message)))
        .transpose()?;
    if let Some(keyframe) = keyframes.get_mut(index) {
        if let Some(value) = value {
            keyframe.value = value;
        }
        if let Some(easing) = easing {
            keyframe.easing = easing;
        }
    }
    Ok(())
}

fn insert_keyframe<T: Serialize + DeserializeOwned>(
    target: &mut Animatable<T>,
    time: Timestamp,
    value: &Value,
    easing: Easing,
) -> Result<(), Failure> {
    let value = typed(value).map_err(|message| Failure::new(ErrorCode::InvalidValue, message))?;
    let keyframe = Keyframe {
        time,
        value,
        easing,
    };
    match target {
        Animatable::Static(_) => *target = Animatable::Keyframes(vec![keyframe]),
        Animatable::Keyframes(keyframes) => {
            let index = keyframes.partition_point(|existing| existing.time < time);
            if keyframes
                .get(index)
                .is_some_and(|existing| existing.time == time)
            {
                return Err(Failure::new(
                    ErrorCode::KeyframesDuplicateTime,
                    format!("the property already has a keyframe at time {time}"),
                ));
            }
            keyframes.insert(index, keyframe);
        }
    }
    Ok(())
}

fn remove_keyframe<T>(target: &mut Animatable<T>, time: Timestamp) -> Result<(), Failure> {
    let keyframes = keyframes(target)?;
    let index = keyframe_at(keyframes, time)?;
    keyframes.remove(index);
    Ok(())
}

/// Reads `value` as exactly the type `T`, in its documented JSON form.
///
/// Derived deserialize impls also accept forms the format does not define,
/// such as an object written as a positional array, so the value must also
/// have the JSON shape `T` is written in.
pub(crate) fn typed<T: Serialize + DeserializeOwned>(value: &Value) -> Result<T, String> {
    let typed: T = serde_path_to_error::deserialize(value).map_err(|err| {
        let segments = path_segments(err.path());
        if segments.is_empty() {
            err.inner().to_string()
        } else {
            format!("{}: {}", pointer(&segments), err.inner())
        }
    })?;
    let written = serde_json::to_value(&typed).map_err(|err| err.to_string())?;
    let mut segments = Vec::new();
    match shape_mismatch(&written, Some(value), &mut segments) {
        None => Ok(typed),
        Some(message) if segments.is_empty() => Err(message),
        Some(message) => Err(format!("{}: {message}", pointer(&segments))),
    }
}
