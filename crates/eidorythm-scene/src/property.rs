//! The names of the node properties that structured edits, the property
//! catalogue and the property sampler address.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A property of a node that the `set_property` and keyframe operations of
/// the `eidorythm-edit` crate can address, written as its dotted name.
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
