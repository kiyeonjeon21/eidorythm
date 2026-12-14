//! The property catalogue: every property of a node that an edit operation
//! addresses, with its current value.

use eidorythm_scene::{Diagnostic, ErrorCode, Node, NodeContent, Project};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::PropertyName;
use crate::apply::{locate, node_ref};
use crate::property::{SlotRef, slot_ref};

/// The operations of a property that `set_property` alone addresses.
const SET_PROPERTY: &[&str] = &["set_property"];

/// The operations of a property that is animatable now.
const SET_PROPERTY_AND_KEYFRAMES: &[&str] = &[
    "set_property",
    "set_keyframe",
    "insert_keyframe",
    "remove_keyframe",
];

/// Every property of `node` that an edit operation addresses, with its
/// current value.
///
/// Entries keyed by a [`PropertyName`] come first, in [`PropertyName::ALL`]
/// order, followed by the [`NodeField`] entries in [`NodeField::ALL`] order.
/// A [`PropertyName`] is listed exactly when
/// [`EditOperation::SetProperty`](crate::EditOperation::SetProperty) on this
/// node gets past property resolution, so an unlisted name is
/// `unknown_property`.
#[must_use]
pub fn node_properties(node: &Node) -> Vec<PropertyEntry> {
    let mut entries = Vec::new();
    for &property in PropertyName::ALL {
        let Ok(slot) = slot_ref(node, property) else {
            continue;
        };
        let (value, nullable) = match &slot {
            SlotRef::Vec2(target) => (json(target), false),
            SlotRef::Number(target) => (json(target), false),
            SlotRef::Size(target) => (json(target), false),
            SlotRef::Color(target) => (json(target), false),
            SlotRef::Fill(target) => (json(target), true),
            SlotRef::Clip(target) => (json(target), true),
            SlotRef::Stroke(target) => (json(target), true),
            SlotRef::Commands(target) => (json(target), false),
            SlotRef::Font(target) => (json(target), true),
            SlotRef::FontWeight(target) => (json(target), false),
            SlotRef::Id(target) => (json(target), false),
        };
        let animatable = slot.animated().is_ok();
        entries.push(PropertyEntry {
            key: PropertyKey::Property(property),
            operations: if animatable {
                SET_PROPERTY_AND_KEYFRAMES
            } else {
                SET_PROPERTY
            },
            animatable,
            nullable,
            value_type: value_type(property),
            value,
        });
    }
    for &field in NodeField::ALL {
        let (operations, nullable, value_type, value) = match field {
            NodeField::Name => (&["set_name"], true, ValueType::String, json(&node.name)),
            NodeField::ContentText => match &node.content {
                NodeContent::Text(text) => {
                    (&["update_text"], false, ValueType::String, json(&text.text))
                }
                _ => continue,
            },
            NodeField::TimeOffset => (
                &["modify_time_range"],
                false,
                ValueType::Duration,
                json(&node.time_offset),
            ),
            NodeField::Visibility => (
                &["modify_time_range"],
                false,
                ValueType::TimeIntervals,
                json(&node.visibility),
            ),
            NodeField::Repeat => (
                &["modify_time_range"],
                true,
                ValueType::Repeat,
                json(&node.repeat),
            ),
        };
        entries.push(PropertyEntry {
            key: PropertyKey::Field(field),
            operations,
            animatable: false,
            nullable,
            value_type,
            value,
        });
    }
    entries
}

/// The catalogue of the node with id `node_id`, in any composition at any
/// depth, as [`node_properties`] lists it.
///
/// # Errors
///
/// Returns a [`Diagnostic`] with [`ErrorCode::UnknownNode`], `path` `""` and
/// `node_id` set, when no node has the id.
pub fn properties_of(project: &Project, node_id: &str) -> Result<Vec<PropertyEntry>, Diagnostic> {
    locate(project, node_id)
        .and_then(|location| node_ref(project, &location).ok())
        .map(node_properties)
        .ok_or_else(|| Diagnostic {
            node_id: Some(node_id.to_owned()),
            ..Diagnostic::new(
                ErrorCode::UnknownNode,
                "",
                format!("no node has the id {node_id:?}"),
            )
        })
}

/// A value in the JSON form it has in a `.eido` document, written as
/// `Side::new` in the diff writes the project, so the listing cannot panic.
fn json<T: Serialize + ?Sized>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or_default()
}

/// The type of one value of `property`.
const fn value_type(property: PropertyName) -> ValueType {
    match property {
        PropertyName::TransformAnchor
        | PropertyName::TransformPosition
        | PropertyName::TransformScale => ValueType::Vec2,
        PropertyName::TransformRotation
        | PropertyName::Opacity
        | PropertyName::ContentCornerRadius
        | PropertyName::ContentStrokeWidth
        | PropertyName::ContentFontSize
        | PropertyName::ContentLetterSpacing => ValueType::Number,
        PropertyName::Clip => ValueType::Clip,
        PropertyName::ContentSize => ValueType::Size,
        PropertyName::ContentFill
        | PropertyName::ContentStrokeColor
        | PropertyName::ContentColor => ValueType::Color,
        PropertyName::ContentStroke => ValueType::Stroke,
        PropertyName::ContentCommands => ValueType::PathCommands,
        PropertyName::ContentFont | PropertyName::ContentAsset => ValueType::AssetId,
        PropertyName::ContentFontWeight => ValueType::FontWeight,
        PropertyName::ContentComposition => ValueType::CompositionId,
    }
}

/// One property of a node, as listed by [`node_properties`].
///
/// Written as `{"key", "operations", "animatable", "nullable", "value_type",
/// "value"}`, in that order.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PropertyEntry {
    /// The name the edit operations address the property by.
    pub key: PropertyKey,
    /// The `op` names of the operations that address `key` on this node now,
    /// as [`EditOperation::name`](crate::EditOperation::name) writes them.
    pub operations: &'static [&'static str],
    /// Whether the keyframe operations accept `key` on this node now: the
    /// property is animatable and its value is not `null`.
    pub animatable: bool,
    /// Whether `null` is an accepted value.
    pub nullable: bool,
    /// The type of one value of the property.
    pub value_type: ValueType,
    /// The current value, in exactly the JSON form it has in a `.eido`
    /// document: `{"static": ..}` or `{"keyframes": [..]}` for an animatable
    /// property, and `null` for an absent optional value, including an
    /// absent `name`.
    pub value: Value,
}

/// What a catalogue entry is addressed by, written as one string: the
/// dotted [`PropertyName`] or the [`NodeField`] name.
///
/// The two sets of names do not overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PropertyKey {
    /// A property that [`EditOperation::SetProperty`](crate::EditOperation::SetProperty)
    /// replaces.
    Property(PropertyName),
    /// A member of the node that another operation edits.
    Field(NodeField),
}

impl PropertyKey {
    /// The name as written in JSON, for example `"transform.position"` or
    /// `"content.text"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Property(property) => property.as_str(),
            Self::Field(field) => field.as_str(),
        }
    }
}

/// A member of a node that an operation other than `set_property` edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NodeField {
    /// `name`: the human-readable name, edited by `set_name`.
    #[serde(rename = "name")]
    Name,
    /// `content.text`: the string of a `text` node, edited by `update_text`.
    #[serde(rename = "content.text")]
    ContentText,
    /// `time_offset`: edited by `modify_time_range`.
    #[serde(rename = "time_offset")]
    TimeOffset,
    /// `visibility`: edited by `modify_time_range`.
    #[serde(rename = "visibility")]
    Visibility,
    /// `repeat`: edited by `modify_time_range`.
    #[serde(rename = "repeat")]
    Repeat,
}

impl NodeField {
    /// Every field, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::Name,
        Self::ContentText,
        Self::TimeOffset,
        Self::Visibility,
        Self::Repeat,
    ];

    /// The name as written in JSON, for example `"time_offset"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::ContentText => "content.text",
            Self::TimeOffset => "time_offset",
            Self::Visibility => "visibility",
            Self::Repeat => "repeat",
        }
    }
}

/// The type of one value of a catalogue entry, named by its JSON form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    /// A JSON number.
    Number,
    /// `{"x", "y"}`.
    Vec2,
    /// `{"width", "height"}`.
    Size,
    /// `{"r", "g", "b", "a"}`.
    Color,
    /// `{"origin", "size", "corner_radius"}`.
    Clip,
    /// `{"color", "width"}`, each an animatable value.
    Stroke,
    /// A list of path commands.
    PathCommands,
    /// `"regular"` or `"semibold"`.
    FontWeight,
    /// The id of an asset.
    AssetId,
    /// The id of a composition.
    CompositionId,
    /// A JSON string.
    String,
    /// An exact rational duration written as a string, such as `"5/2"`.
    Duration,
    /// A list of `{"start", "end"}` intervals.
    TimeIntervals,
    /// `{"period", "count"}`.
    Repeat,
}
