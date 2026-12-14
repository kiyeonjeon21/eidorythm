# ADR 0006: Property catalogue and own values at a time

- Status: Accepted
- Date: 2026-12-15

## Context

The structured editing model of [ADR 0004](0004-structured-editing-model.md) addresses node properties by the closed set of dotted names `PropertyName`, which was defined in `crates/eidorythm-edit/src/property.rs` before this decision.
Which of those names a given node accepts was decided by the crate-private function `slot` in the same file, which maps a `&mut Node` and a `PropertyName` to the field it edits, or to the reason the node does not have it.
A caller could not ask for that answer.
An application using the SDK that wanted to show or edit the properties of a node had to copy the table inside `slot` into its own code, and the copy drifts when the format grows.

The evaluator has a different gap.
`evaluate` in `crates/eidorythm-eval/src/evaluate.rs` reports, for each `EvaluatedNode`, the resolved values of the node's own transform and content, but `EvaluatedNode::opacity` is the node's own opacity multiplied by the opacity of every ancestor (`parent.opacity * own_opacity` in `Walk::node`).
A caller that wanted the node's own opacity at a time, for example to insert a keyframe with the value it shows, could not recover it: dividing by the ancestors' opacity is inexact in floating point and undefined when an ancestor's opacity is 0.
The value the private function `sample` computes for the node was never exposed on its own.

This document records two additions:

- (a) a per-node property catalogue that lists every property of one node that an edit operation addresses, with the name to edit it by, whether it can be keyframed, the type of its values and its current value in `.eido` JSON form;
- (b) a way to read the own value of one property of one node at a composition time.

Both additions are implemented as described below, with answer A to each of the six questions recorded under [Decisions](#decisions).
The existing items they build on are cited with their paths.

## Decision

### Part (a): the property catalogue

#### Signatures

The catalogue lives in `eidorythm-edit`, in the module `crates/eidorythm-edit/src/catalogue.rs`.
Function bodies are omitted.

```rust
use eidorythm_scene::{Diagnostic, ErrorCode, Node, Project};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::PropertyName;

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
pub fn node_properties(node: &Node) -> Vec<PropertyEntry>;

/// The catalogue of the node with id `node_id`, in any composition at any
/// depth, as [`node_properties`] lists it.
///
/// # Errors
///
/// Returns a [`Diagnostic`] with [`ErrorCode::UnknownNode`], `path` `""` and
/// `node_id` set, when no node has the id.
pub fn properties_of(project: &Project, node_id: &str) -> Result<Vec<PropertyEntry>, Diagnostic>;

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
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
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
    pub const fn as_str(self) -> &'static str;
}

/// A member of a node that an operation other than `set_property` edits.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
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
    pub const ALL: &'static [Self];

    /// The name as written in JSON, for example `"time_offset"`.
    pub const fn as_str(self) -> &'static str;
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
```

`operations` follows from the key and from `animatable`.
A `PropertyName` key lists `set_property`, followed by `set_keyframe`, `insert_keyframe` and `remove_keyframe` when `animatable` is true.
A `NodeField` key lists the one operation whose member has the field's name.
`replace_asset` with a `node_id` also changes `content.asset` and `content.font`, but it addresses the asset rather than the property, so it is not listed.

Each `value` is written with `serde_json::to_value(..).unwrap_or_default()`, as `Side::new` in `crates/eidorythm-edit/src/diff.rs` writes the project it compares, so the listing cannot panic and numbers read back bit for bit.

#### Coverage by node kind

Derived from `slot` and its helper `paint` in `crates/eidorythm-edit/src/property.rs`.

| Node kind | `PropertyName` entries | `NodeField` entries |
| --- | --- | --- |
| every kind | `transform.anchor`, `transform.position`, `transform.scale`, `transform.rotation`, `opacity`, `clip` | `name`, `time_offset`, `visibility`, `repeat` |
| `group` | the common entries only | the common entries only |
| `rect`, `ellipse` | common, `content.size`, `content.fill`, `content.stroke`, and `content.stroke.color`, `content.stroke.width` while the stroke is not `null` | common |
| `rounded_rect` | common, `content.size`, `content.corner_radius`, `content.fill`, `content.stroke`, and `content.stroke.color`, `content.stroke.width` while the stroke is not `null` | common |
| `path` | common, `content.fill`, `content.stroke`, `content.stroke.color` and `content.stroke.width` while the stroke is not `null`, `content.commands` | common |
| `text` | common, `content.font`, `content.font_weight`, `content.font_size`, `content.letter_spacing`, `content.color` | common, `content.text` |
| `image` | common, `content.size`, `content.asset` | common |
| `composition` | common, `content.composition` | common |

`content.fill` is listed on every shape kind even when it is `null`: `slot` resolves it then, so `set_property` accepts it, but `Slot::animated` refuses keyframes, so the entry has `animatable` false.
`content.stroke.color` and `content.stroke.width` are not listed while the stroke is `null`, because `slot` reports them as missing then and `set_property` answers `unknown_property`.

#### Every entry and the operations that accept it

| Key | `value_type` | `nullable` | `animatable` | Operations |
| --- | --- | --- | --- | --- |
| `transform.anchor` | `vec2` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `transform.position` | `vec2` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `transform.scale` | `vec2` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `transform.rotation` | `number` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `opacity` | `number` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `clip` | `clip` | true | false | `set_property` |
| `content.size` | `size` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `content.corner_radius` | `number` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `content.fill` | `color` | true | true while not `null` | `set_property`, and the three keyframe operations while not `null` |
| `content.stroke` | `stroke` | true | false | `set_property` |
| `content.stroke.color` | `color` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `content.stroke.width` | `number` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `content.commands` | `path_commands` | false | false | `set_property` |
| `content.font` | `asset_id` | true | false | `set_property` |
| `content.font_weight` | `font_weight` | false | false | `set_property` |
| `content.font_size` | `number` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `content.letter_spacing` | `number` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `content.color` | `color` | false | true | `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe` |
| `content.asset` | `asset_id` | false | false | `set_property` |
| `content.composition` | `composition_id` | false | false | `set_property` |
| `name` | `string` | true | false | `set_name` |
| `content.text` | `string` | false | false | `update_text` |
| `time_offset` | `duration` | false | false | `modify_time_range` |
| `visibility` | `time_intervals` | false | false | `modify_time_range` |
| `repeat` | `repeat` | true | false | `modify_time_range` |

#### Text, timing and the node name

None of these is a `PropertyName`, so `EditOperation::SetProperty` cannot address them.
They are included as `NodeField` keys rather than left out:

- Text is included as `NodeField::ContentText`, key `content.text`, on `text` nodes only, edited by `EditOperation::UpdateText` (`update_text`), whose `text` member takes the entry's `value`.
- Timing is included as three entries, because `EditOperation::ModifyTimeRange` (`modify_time_range`) edits three members, each optional on its own: `time_offset` (`NodeField::TimeOffset`), `visibility` (`NodeField::Visibility`) and `repeat` (`NodeField::Repeat`), each written as the member of the same name in a `.eido` document.
- The node name is included as `NodeField::Name`, key `name`, edited by `EditOperation::SetName` (`set_name`), with `value` the name or `null` when the node has none, so every node lists the entry even though a `.eido` document leaves an absent name out.

Including them gives a caller one list of everything it can edit on a node.
The keys are the names `diff` already reports at the same granularity: its documentation in `crates/eidorythm-edit/src/diff.rs` names `name`, `time_offset`, `repeat`, `visibility` and `content.text` beside the `PropertyName` names, so a catalogue key and a reported change use one vocabulary.
Leaving them out was alternative B of decision 1 and was rejected.

#### Owning crate and SDK re-export

Part (a) is owned by `eidorythm-edit`.
It owns the lookup `slot`, the operation names of `EditOperation::name` and the re-export of `PropertyName`, and depends only on `eidorythm-scene` (for `Node`, `Project`, `Diagnostic`, `ErrorCode` and `PropertyName`), `eidorythm-time`, `serde` and `serde_json`, all of which it already depended on.
`eidorythm-eval` cannot own it: it does not depend on `eidorythm-edit` and has no `serde_json` dependency.
`eidorythm-scene` cannot own it: it knows no edit operations.
`eidorythm-sdk` could only own it by making `slot` and `Slot` public, which would expose mutable access paths that the edit model keeps behind validated batches.

`crates/eidorythm-edit/src/lib.rs` exports `pub use catalogue::{NodeField, PropertyEntry, PropertyKey, ValueType, node_properties, properties_of};`, and the `eidorythm_edit` re-export in `crates/eidorythm-sdk/src/lib.rs` is, as `rustfmt` formats it:

```rust
pub use eidorythm_edit::{
    Change, ChangeKind, EditBatch, EditHistory, EditOperation, NodeField, PropertyEntry,
    PropertyKey, PropertyName, ValueType, apply_batch, batch_to_string, diff, edit_json_schema,
    edit_json_schema_string, node_properties, parse_batch, properties_of,
};
```

#### Name guarantee

The names a catalogue lists must be exactly the names the edit operations accept.
This is guaranteed by structure and checked by a test.

- Entries are keyed by `PropertyName` itself, not by a string, so a listed name cannot be spelled differently from an accepted one.
- `node_properties` decides whether to list a `PropertyName` with the crate-private read lookup `slot_ref(node: &Node, property: PropertyName) -> Result<SlotRef<'_>, String>`, where `SlotRef` mirrors `Slot` variant for variant with shared references.
- `slot` and `slot_ref`, and `paint` with its shared twin, are both expanded from one crate-private macro, `property_lookup!`, that holds the match arms once and is instantiated with `&mut` and with `&`.
  The `&Node` read path and the `&mut Node` path of `SetProperty` therefore cannot drift: a new arm, a changed node kind or a changed `null` rule appears in both or in neither.
- `animatable` is computed by the read twin of `Slot::animated`, generated the same way, so it is true exactly when `SetKeyframe`, `InsertKeyframe` and `RemoveKeyframe` get past property resolution.
- Copying `Node` and calling `slot` on the copy was considered and rejected: it shares the lookup without a macro, but copying a `group` node copies its whole subtree.

The test `every_listed_property_round_trips_through_its_operations` in `crates/eidorythm-edit/tests/catalogue.rs` enforces the equality on a fixture with one node of every kind, plus a shape whose `content.fill` is `null` and one whose `content.stroke` is `null`:

1. For every entry, applying its whole-value operation with the entry's `value` (`set_property`, `update_text`, `modify_time_range` with only that member, or `set_name`) is accepted and `diff` against the input reports only `/revision`.
2. For every entry with `animatable` true, `insert_keyframe` at a time the property has no keyframe at is accepted.
3. For every `PropertyName` in `PropertyName::ALL` that a node does not list, `set_property` is rejected with `unknown_property`.
4. For every listed `PropertyName` entry with `animatable` false, `insert_keyframe` is rejected with `unknown_property`.

### Part (b): own values at a composition time

#### Options compared

Two shapes were considered.

The first is a public sampler that returns the own value of one property of one node at a composition time.

- Pro: it is additive, so `EvaluatedNode`, its JSON and the output of `eidorythm inspect --time --json` stay as they are.
- Pro: it is addressed by the same `PropertyName` as the catalogue and the keyframe operations, and returns the value in the JSON form `InsertKeyframe` takes, so a value read can be written back as a keyframe.
- Pro: it covers every animatable property, not only opacity.
- Pro: it searches only the compositions on the instance path and resolves one value, rather than every value of the evaluated scene.
- Con: it adds a function, a value type and an error type, with failure paths that `evaluate` does not have (unknown node, wrong instance path, unknown property).
- Con: it is a second walk beside `Walk::node` that must compute the same local time, kept in step by shared helpers and a test.
- Con: a caller that already evaluated the scene walks the time chain again for each value it reads.

The second is an own-opacity field on `EvaluatedNode`.

- Pro: one evaluation gives every own value, because every other member of `EvaluatedNode` that holds an animatable property (`anchor`, `position`, `scale`, `rotation` and the content values) is already the node's own value.
- Pro: the value already exists as the local `own_opacity` in `Walk::node`, so the change is small.
- Pro: it adds no error path.
- Con: it is breaking in Rust: `EvaluatedNode` is not `#[non_exhaustive]`, so struct literals and exhaustive patterns downstream stop compiling.
- Con: it changes the JSON of every evaluated node and the output of `eidorythm inspect --time --json`, and the byte-exact expectation in `times_serialize_as_exact_rational_strings` in `crates/eidorythm-eval/tests/evaluate.rs` has to change.
- Con: it is not addressed by `PropertyName`, so a caller maps names to members by hand, the drift part (a) removes.
- Con: reading one value needs a whole-scene evaluation.

Decision: the public sampler `sample_property` is added, because it is additive, is addressed by the same `PropertyName` as the catalogue and the keyframe operations, and covers every animatable property rather than opacity alone.
The own-opacity field is not added; it was alternative B of decision 3 and was rejected.

#### Signatures

The sampler lives in `eidorythm-eval`, in the module `crates/eidorythm-eval/src/sample.rs`, and the SDK wraps it in `crates/eidorythm-sdk/src/project.rs` next to `evaluate`.
Function bodies are omitted.

```rust
// crates/eidorythm-eval/src/sample.rs
use core::fmt;

use eidorythm_scene::{Color, ErrorCode, Project, PropertyName, Size, Vec2};
use eidorythm_time::Timestamp;
use serde::Serialize;

use crate::EvalError;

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
) -> Result<SampledValue, PropertySampleError>;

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
    pub const fn code(&self) -> ErrorCode;

    /// The id of the node the error is about, if it is about one.
    pub fn node_id(&self) -> Option<&str>;
}

// Also implemented: `fmt::Display` and `std::error::Error`.

// crates/eidorythm-sdk/src/project.rs

/// The own value of one property of one node at an exact time, as
/// [`eidorythm_eval::sample_property`] samples it.
///
/// `composition` defaults to the first composition of the project.
///
/// # Errors
///
/// Returns a [`Diagnostic`] with the code of the sampling error, located at
/// the composition when it is known and naming the node it is about.
pub fn sample_property(
    project: &Project,
    composition: Option<&str>,
    time: Timestamp,
    instance_path: &[String],
    node_id: &str,
    property: PropertyName,
) -> Result<SampledValue, Diagnostic>;
```

`crates/eidorythm-eval/src/lib.rs` exports `pub use sample::{PropertySampleError, SampledValue, sample_property};`.
The SDK carries these two re-export lines:

```rust
pub use eidorythm_eval::{EvaluatedScene, SampledValue};
pub use project::{evaluate, load_project, project_to_string, sample_property, save_project};
```

The SDK does not re-export `PropertySampleError`, as it does not re-export `EvalError`: its wrapper reports a `Diagnostic`, like `evaluate`.

#### Naming the property from `eidorythm-eval`

`eidorythm-eval` depends only on `eidorythm-scene` and `eidorythm-time`, so it could not name `PropertyName` while that lived in `eidorythm-edit`.
`PropertyName`, with `PropertyName::ALL`, `PropertyName::as_str` and `PropertyName::is_animatable`, is therefore moved down to the module `crates/eidorythm-scene/src/property.rs`.

- `eidorythm-scene` exports it, and `crates/eidorythm-edit/src/lib.rs` re-exports it with `pub use eidorythm_scene::PropertyName;` in place of its former `pub use property::PropertyName;`, so `eidorythm_edit::PropertyName` and `eidorythm_sdk::PropertyName` keep their paths and the SDK re-export line above is unchanged for it.
- `eidorythm-scene` already depends on `serde` and `schemars`, so the derives move with the type and no dependency is added.
- `slot`, `Slot`, `Animated` and `typed` stay in `crates/eidorythm-edit/src/property.rs`.
- The doc comment of `PropertyName` linked to `crate::EditOperation` in `eidorythm-edit`; in `eidorythm-scene` those links are plain text.

The alternative, an `eidorythm-eval` function taking the dotted `&str` name that the SDK wraps with a `PropertyName`-typed function, was rejected: it gives the evaluator a second table of names to keep in step, and a stringly-typed public parameter.
It was alternative B of decision 4.

Inside `eidorythm-eval`, the sampler resolves the `Animatable` of a node through one private function over `PropertyName`, and samples and limits it with the same `sample`, `unit`, `non_negative` and `color` that `content` and `Walk::node` use, which are `pub(crate)` for this.
It walks only the chain from the composition to the node: it finds each ancestor by id, computes each local time with `timing::local_time`, and checks `MAX_TOTAL_NESTING_DEPTH`, dangling references and composition cycles as `Walk::node` and `Walk::instance` do.
Two tests keep it in step:

- `sampled_values_match_the_evaluated_scene` in `crates/eidorythm-eval/tests/sample.rs` checks, on scenes with groups, offsets, repetition, easing and a composition placed twice, that for every node, instance and animatable property other than `opacity`, the sampled value equals the matching member of `EvaluatedNode`, and that the sampled `opacity` equals `EvaluatedNode::opacity` where every ancestor's opacity is 1.
- `sample_property_accepts_exactly_the_animatable_entries` in `crates/eidorythm-sdk/tests/sdk.rs`, the one crate that sees both parts, checks for every node and every `PropertyName` that `sample_property` succeeds exactly when `node_properties` lists the name with `animatable` true.

#### The own-opacity field, a rejected alternative

The field is not added (decision 3).
Had it been chosen instead of, or as well as, the sampler, it would have been declared in `crates/eidorythm-eval/src/scene.rs` directly after `opacity`:

```rust
    /// The node's own opacity at its local time, from 0 to 1, before it is
    /// combined with any ancestor; [`EvaluatedNode::opacity`] is this value
    /// times the opacity of every ancestor.
    ///
    /// It is the sampled value itself, never derived by dividing `opacity`,
    /// so it is defined when an ancestor's opacity is 0.
    pub own_opacity: f64,
```

It would have carried no serde attribute, so it would always have been written, as `"own_opacity"` directly after `"opacity"`.
It would have been owned by `eidorythm-eval` and reached the SDK through the existing `EvaluatedScene` re-export, with no `pub use` line changed.

#### Definition of own value

The own value of a property of a node at a composition time is the node's property evaluated at the node's local time.
The local time is the composition time mapped through the time offset and repetition of every ancestor from the evaluated composition down, including the `composition` nodes of the instance path and the groups in each composition, and finally through the node's own time offset and repetition, exactly as `Walk::node` computes `EvaluatedNode::local_time`.
The property's keyframes are then interpolated at that local time with their easing, as `interpolate::sample` does.
The result is limited as the evaluator limits the same value: `opacity` and color channels to `[0, 1]`, and sizes, `content.corner_radius`, `content.stroke.width` and `content.font_size` to at least 0.
It is taken before any combination with ancestors: it is not multiplied by an ancestor's opacity, not transformed by an ancestor's transform, and not affected by visibility.
It is obtained by sampling the node's own property and never by dividing an accumulated value such as `EvaluatedNode::opacity` by the opacity of the ancestors.
With an ancestor of opacity 0 the own value is still defined and returned: a node whose own opacity is 0.5 inside a group of opacity 0 has the own value 0.5, while its `EvaluatedNode::opacity` is 0.

#### Edge behavior of the sampler

| Case | Result |
| --- | --- |
| Animatable property the node has, time in range | the own value |
| Non-animatable property, such as `clip` or `content.font_weight` | `unknown_property`, as `insert_keyframe` answers for it; the stored value is in the catalogue |
| `content.fill` that is `null`, or `content.stroke.color` or `content.stroke.width` with a `null` stroke | `unknown_property`, as the keyframe operations answer |
| Property the node kind does not have, such as `content.size` on a `text` node | `unknown_property`, the code `SetProperty` reports for it through `slot`, not `wrong_node_kind` |
| Unknown node id | `unknown_node` |
| Unknown composition | `unknown_composition` |
| Time below 0 or at or after the composition's duration | `time_out_of_range` |
| Node not visible at that time, by its own visibility intervals or a hidden ancestor | the own value; visibility is not consulted |
| An ancestor's opacity is 0 | the own value |
| Node inside a nested composition, addressed by its `instance_path` | the own value, at the local time reached through the `composition` nodes of the path |
| Nested composition outside its own range at that time | the own value; only the evaluated composition's range is checked, as `evaluate` still evaluates such content and marks it not visible |
| Composition placed more than once | each placement is its own path, for example `["card_left"]` and `["card_right"]`, and the two may give different values because their local times differ |
| Instance path empty or too short for a node of a nested composition | `unknown_node`; the path is never completed by search |
| Path element that names no `composition` node of the composition reached so far | `unknown_node`, naming that element |
| Ambiguous path | cannot occur: node ids are unique in a valid project (`duplicate_id`), so an exact path names one occurrence |
| An exact time does not fit in 64-bit integers | `time_overflow` |
| The value is NaN or infinite | `non_finite_result` |
| Invalid project: dangling reference, cycle, empty keyframes, nesting too deep | `dangling_composition_reference`, `composition_cycle`, `empty_keyframes` or `limit_nesting_depth`, as `evaluate` reports them |

#### Edge behavior of the catalogue

| Case | Result |
| --- | --- |
| `properties_of` with an unknown node id | `unknown_node` |
| Property the node kind does not have | not listed; `set_property` on it is `unknown_property` |
| Non-animatable property | listed with `animatable` false and `operations` `["set_property"]` |
| `content.fill` that is `null` | listed with `value` `null`, `animatable` false and `operations` `["set_property"]` |
| `content.stroke` that is `null` | `content.stroke` listed with `value` `null`; `content.stroke.color` and `content.stroke.width` not listed |
| Node without a name | `name` listed with `value` `null` |
| Node of a composition placed more than once | one catalogue: it describes the stored node, which every placement shares, and an edit to it changes every placement |
| Composition or time | not applicable: the catalogue takes neither and lists stored values |

### Error codes

No `ErrorCode` variant is added.

| Code | `ErrorCode` variant | Status | Part | When |
| --- | --- | --- | --- | --- |
| `unknown_node` | `UnknownNode` | existing | (a), (b) | `properties_of` names no node; the sampler does not reach the path or the node |
| `unknown_property` | `UnknownProperty` | existing | (b) | the node has no keyframes to address under the name |
| `unknown_composition` | `UnknownComposition` | existing | (b) | no composition has the id |
| `time_out_of_range` | `TimeOutOfRange` | existing | (b) | the time is outside the evaluated composition |
| `time_overflow` | `TimeOverflow` | existing | (b) | an exact local time overflows |
| `non_finite_result` | `NonFiniteResult` | existing | (b) | the sampled value is NaN or infinite |
| `dangling_composition_reference`, `composition_cycle`, `empty_keyframes`, `limit_nesting_depth` | `DanglingCompositionReference`, `CompositionCycle`, `EmptyKeyframes`, `LimitNestingDepth` | existing | (b) | only for projects validation rejects, through `EvalError` |

`WrongNodeKind`, `InvalidValue` and `InvalidTarget` are not used.
A property missing on a node kind is `unknown_property` for edits, from `property_slot` in `crates/eidorythm-edit/src/apply.rs`, and the sampler keeps that code.
`EvalError` has no variant for an unknown node or property, so these reach the caller through `PropertySampleError`, and `EvalError` itself is unchanged.

### Serialization

`ValueType` is written as a snake case string, `PropertyKey` as the bare name, and a `PropertyEntry` as an object with its members in declaration order.
`SampledValue` is written untagged, as the bare JSON of one value.
For the starter project of `Project::starter`, the `opacity` and `content.text` entries of the node `title`, and its sampled `opacity` and `transform.position` at time `1/4`, are:

```json
{
  "value_types": ["number", "vec2", "path_commands", "time_intervals"],
  "entries": [
    {
      "key": "opacity",
      "operations": ["set_property", "set_keyframe", "insert_keyframe", "remove_keyframe"],
      "animatable": true,
      "nullable": false,
      "value_type": "number",
      "value": {
        "keyframes": [
          { "time": "0", "value": 0.0, "easing": "linear" },
          { "time": "1", "value": 1.0, "easing": "linear" }
        ]
      }
    },
    {
      "key": "content.text",
      "operations": ["update_text"],
      "animatable": false,
      "nullable": false,
      "value_type": "string",
      "value": "Hello, Eidorythm"
    }
  ],
  "sampled": {
    "opacity": 0.25,
    "transform.position": { "x": 160.0, "y": 460.0 }
  }
}
```

The outer object only groups the examples, and `value_types` shows four `ValueType` values; no function returns this object.

### Compatibility

| Item | Change | Kind |
| --- | --- | --- |
| `PropertyName` | moves to `eidorythm-scene` and is re-exported by `eidorythm-edit`; `eidorythm_edit::PropertyName` and `eidorythm_sdk::PropertyName` keep working | additive |
| `edit_json_schema` and `eidorythm schema --edits` | the shape is unchanged; only the `description` text of `PropertyName`, taken from its doc comment, changes where the links to `crate::EditOperation` become plain text | additive, text only |
| `eidorythm-edit` | new `node_properties`, `properties_of`, `PropertyEntry`, `PropertyKey`, `NodeField` and `ValueType` | additive |
| `eidorythm-eval` | new `sample_property`, `SampledValue` and `PropertySampleError`; `evaluate` and `EvalError` unchanged | additive |
| `eidorythm-sdk` | new re-exports and the wrapper `sample_property` | additive |
| `ErrorCode` | no new variant; the doc comments of `UnknownNode` and `UnknownProperty`, which named only edits before, and the grouping paragraph of the type are widened to cover the catalogue and the sampler | additive, docs only |
| `EvaluatedNode` and its JSON | unchanged | none |
| `EvaluatedNode` with the rejected own-opacity field | would have added a member `own_opacity` to the JSON, after `opacity`, and broken struct literals and exhaustive patterns downstream; not done | none, as the field is not added |
| CLI output | no command changes; the rejected field would have added `own_opacity` to every node of `eidorythm inspect --time --json` | none |
| `.eido` format and `FORMAT_VERSION` | unchanged | none |

The repository has no checked-in JSON schema file: `json_schema` in `crates/eidorythm-scene/src/schema.rs` and `edit_json_schema` in `crates/eidorythm-edit/src/schema.rs` generate both schemas at run time, and the new catalogue types are not part of `EditOperation`, so they do not appear in either.

### Usage sketches

Part (a), listing what can be edited on the starter title:

```rust
use eidorythm_sdk::{Project, PropertyKey, PropertyName, properties_of};

let project = Project::starter();
let entries = properties_of(&project, "title")?;
for entry in &entries {
    println!("{} {:?} {}", entry.key.as_str(), entry.value_type, entry.value);
}
let opacity = entries
    .iter()
    .find(|entry| entry.key == PropertyKey::Property(PropertyName::Opacity))
    .ok_or("no opacity")?;
assert!(opacity.animatable);
assert!(opacity.operations.contains(&"insert_keyframe"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

Part (b), reading the own opacity at a time and writing it back as a keyframe:

```rust
use eidorythm_sdk::{
    EditBatch, EditOperation, Easing, Project, PropertyName, Rational, Timestamp, apply_edits,
    sample_property,
};

let mut project = Project::starter();
let time = Timestamp::new(Rational::new(1, 4)?);
let opacity = sample_property(&project, None, time, &[], "title", PropertyName::Opacity)?;
assert_eq!(serde_json::to_value(opacity)?, serde_json::json!(0.25));
let batch = EditBatch {
    base_revision: Some(project.revision),
    operations: vec![EditOperation::InsertKeyframe {
        node_id: "title".to_owned(),
        property: PropertyName::Opacity,
        time,
        value: serde_json::to_value(opacity)?,
        easing: Easing::Linear,
    }],
};
apply_edits(&mut project, &batch).map_err(|diagnostics| format!("{diagnostics:?}"))?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Consequences

- An application using the SDK can build an inspector or an agent prompt from the catalogue without copying the table inside `slot`, and every name it reads is accepted by the operation the entry names.
- A caller reads own values by the same `PropertyName` it edits with, and can turn a value it reads into a keyframe without arithmetic on accumulated values.
- `PropertyName` moved down one crate, so the scene crate carries a name set that only the edit and eval crates interpret.
- The sampler is a second, narrower walk beside `Walk::node`; shared helpers and the tests above are what keep the two equal.

## Decisions

Each of the six questions left open for review was decided with answer A; answer B of each is the rejected alternative.

1. Part (a): should text, timing and the name be catalogue entries under `NodeField` keys (A), or should the catalogue list only `PropertyName` entries and document `update_text`, `modify_time_range` and `set_name` beside it (B)?
   Decided: A, they are catalogue entries under `NodeField` keys.
   Rejected: B, a catalogue of `PropertyName` entries alone.
2. Part (a): while the stroke is `null`, should `content.stroke.color` and `content.stroke.width` be left out, as `slot` reports them missing (A), or listed with `value` `null` and no operations (B)?
   Decided: A, they are left out while the stroke is `null`.
   Rejected: B, listing them with `value` `null` and no operations.
3. Part (b): should the sampler be the only addition (A), or should `EvaluatedNode` also gain the `own_opacity` field, accepting the breaking change to the struct and its JSON (B)?
   Decided: A, the sampler is the only addition and `EvaluatedNode` is unchanged.
   Rejected: B, the `own_opacity` field described under [The own-opacity field, a rejected alternative](#the-own-opacity-field-a-rejected-alternative).
4. Part (b): should `PropertyName` move to `eidorythm-scene` so the evaluator takes it directly (A), or should `eidorythm-eval` take the dotted `&str` name and the SDK wrap it with a `PropertyName`-typed function (B)?
   Decided: A, `PropertyName` is defined in `eidorythm-scene` and re-exported by `eidorythm-edit` and `eidorythm-sdk`.
   Rejected: B, a stringly-typed name in `eidorythm-eval`.
5. Part (b): should `instance_path` always be exact (A), or should an empty path be completed by search when the node occurs exactly once in the evaluated composition (B)?
   Decided: A, the path is always exact, and an empty or short path to a nested node is `unknown_node`.
   Rejected: B, completing the path by search.
6. Part (b): for a non-animatable property, should the sampler answer `unknown_property` (A), or return the stored value as JSON, which would widen `SampledValue` to every value type (B)?
   Decided: A, the sampler answers `unknown_property`, and the stored value is read from the catalogue.
   Rejected: B, widening `SampledValue` to every value type.
