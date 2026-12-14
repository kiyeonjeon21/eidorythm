//! The twelve edit operations.

use eidorythm_scene::{AssetKind, Easing, Node, Repeat, TimeInterval};
use eidorythm_time::{Duration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::property::PropertyName;

/// One structured change to a project.
///
/// Written as an object whose `op` member names the operation next to the
/// operation's own members, for example
/// `{"op": "update_text", "node_id": "title", "text": "Hello"}`. Unknown
/// operations and unknown members are rejected.
///
/// Nodes and assets are always named by their stable id, never by position.
/// Times are exact rationals written as strings such as `"5/2"`.
///
/// An operation is checked against the project as it is when the operation
/// runs, so in a batch every operation sees the effects of the ones before it
/// (see [`crate::apply_batch`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum EditOperation {
    /// Inserts a new node, with its whole subtree, into a composition's
    /// top-level nodes or a group's children.
    ///
    /// Every id in the new subtree must be unused in the project.
    CreateNode {
        /// The id of the composition or `group` node that receives the node.
        /// An id that names both a composition and a node is rejected as
        /// ambiguous.
        parent: String,
        /// The position among the parent's nodes, back to front, from 0 to
        /// the number of nodes the parent has (which appends).
        index: usize,
        /// The node to insert.
        node: Box<Node>,
    },
    /// Removes a node and its whole subtree.
    DeleteNode {
        /// The id of the node to remove.
        node_id: String,
    },
    /// Moves a node, with its subtree, to a composition's top-level nodes or
    /// a group's children, possibly in another composition.
    ///
    /// A node cannot move into itself or its own subtree.
    MoveNode {
        /// The id of the node to move.
        node_id: String,
        /// The id of the composition or `group` node that receives the node,
        /// resolved as for [`EditOperation::CreateNode`].
        parent: String,
        /// The position among the new parent's nodes once the node has left
        /// its old place, from 0 to the number of those nodes.
        index: usize,
    },
    /// Replaces the whole value of one property of a node.
    SetProperty {
        /// The id of the node.
        node_id: String,
        /// The property, by its dotted name (see [`PropertyName`]).
        property: PropertyName,
        /// The new value, in exactly the JSON form the property has in a
        /// `.eido` document, for example `{"static": 0.5}` for `opacity` or
        /// `null` to remove an optional property such as `content.fill`.
        value: Value,
    },
    /// Changes the value, the easing or both of the existing keyframe at an
    /// exact time of a keyframed property.
    ///
    /// At least one of `value` and `easing` must be given.
    SetKeyframe {
        /// The id of the node.
        node_id: String,
        /// The animatable property (see [`PropertyName::is_animatable`]).
        property: PropertyName,
        /// The local time of the keyframe to change; it must match a
        /// keyframe's time exactly.
        time: Timestamp,
        /// The new value, in the JSON form of one value of the property, for
        /// example `{"x": 10.0, "y": 0.0}` for `transform.position`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Value>,
        /// The new easing towards the next keyframe.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        easing: Option<Easing>,
    },
    /// Adds a keyframe at a time the property has no keyframe at, keeping
    /// the keyframes sorted by time.
    ///
    /// On a static property the static value is replaced by a keyframe list
    /// holding only the new keyframe. A single keyframe holds its value at
    /// every time, so the property shows the inserted value everywhere until
    /// more keyframes are added; the old static value is not kept.
    InsertKeyframe {
        /// The id of the node.
        node_id: String,
        /// The animatable property (see [`PropertyName::is_animatable`]).
        property: PropertyName,
        /// The local time of the new keyframe.
        time: Timestamp,
        /// The value at that time, in the JSON form of one value of the
        /// property.
        value: Value,
        /// How the value moves from this keyframe to the next one.
        easing: Easing,
    },
    /// Removes the keyframe at an exact time of a keyframed property.
    ///
    /// Removing the only keyframe of a property is rejected with
    /// `empty_keyframes`, since a keyframed property needs at least one
    /// keyframe; use [`EditOperation::SetProperty`] to make it static.
    RemoveKeyframe {
        /// The id of the node.
        node_id: String,
        /// The animatable property (see [`PropertyName::is_animatable`]).
        property: PropertyName,
        /// The local time of the keyframe to remove; it must match a
        /// keyframe's time exactly.
        time: Timestamp,
    },
    /// Moves a node to another position among its siblings, changing which
    /// nodes it is drawn over.
    ReorderLayer {
        /// The id of the node.
        node_id: String,
        /// The new position among its siblings, back to front, from 0 to the
        /// number of siblings minus one.
        index: usize,
    },
    /// Replaces an asset, in one of two forms.
    ///
    /// - With `path` (and optionally `kind`), the asset `asset_id` is
    ///   re-pointed at another file, so every node using it uses the new
    ///   file. A changed kind must still suit every node that uses the asset.
    /// - With `node_id`, the `image` node draws the image asset `asset_id`
    ///   instead of its current one, or the `text` node uses the font asset
    ///   `asset_id`.
    ///
    /// Exactly one of `path` and `node_id` must be given, and `kind` only
    /// with `path`.
    ReplaceAsset {
        /// The id of the asset to re-point, or the asset the node should use.
        asset_id: String,
        /// The new file path of the asset, relative to the project file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// The new kind of the asset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<AssetKind>,
        /// The id of the `image` or `text` node that should use the asset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_id: Option<String>,
    },
    /// Sets the string a `text` node shows.
    UpdateText {
        /// The id of the `text` node.
        node_id: String,
        /// The new text.
        text: String,
    },
    /// Changes when a node is shown: any of its time offset, visibility
    /// intervals and repetition.
    ///
    /// At least one of the three must be given; members left out keep their
    /// value.
    ModifyTimeRange {
        /// The id of the node.
        node_id: String,
        /// Where the node's local timeline starts on its parent's timeline.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time_offset: Option<Duration>,
        /// The parent-time intervals in which the node is shown; an empty
        /// list means always shown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visibility: Option<Vec<TimeInterval>>,
        /// The repetition of the node's local timeline, or `null` to remove
        /// it.
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        repeat: Option<Option<Repeat>>,
    },
    /// Sets or clears the human-readable name of a node.
    ///
    /// The name is separate from the node's id, which never changes. It must
    /// pass the same checks as a name in a `.eido` document; an invalid one
    /// is rejected with `invalid_name`.
    SetName {
        /// The id of the node.
        node_id: String,
        /// The new name, or `null` to remove the node's name. The member is
        /// required, so a clear is always written out as `null`.
        #[serde(deserialize_with = "Option::deserialize")]
        name: Option<String>,
    },
}

impl EditOperation {
    /// The operation's name as written in the `op` member, for example
    /// `"create_node"`.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::CreateNode { .. } => "create_node",
            Self::DeleteNode { .. } => "delete_node",
            Self::MoveNode { .. } => "move_node",
            Self::SetProperty { .. } => "set_property",
            Self::SetKeyframe { .. } => "set_keyframe",
            Self::InsertKeyframe { .. } => "insert_keyframe",
            Self::RemoveKeyframe { .. } => "remove_keyframe",
            Self::ReorderLayer { .. } => "reorder_layer",
            Self::ReplaceAsset { .. } => "replace_asset",
            Self::UpdateText { .. } => "update_text",
            Self::ModifyTimeRange { .. } => "modify_time_range",
            Self::SetName { .. } => "set_name",
        }
    }
}

/// Reads a member that is present, so that a written `null` becomes
/// `Some(None)` and only a missing member is `None`.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
