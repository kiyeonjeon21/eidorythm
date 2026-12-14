# Editing model

This document describes how Eidorythm projects are changed through structured edits, how edits are checked, applied, undone and compared, and how the command-line tool exposes them.
The crate `eidorythm-edit` implements the model on top of the data model of `eidorythm-scene`; `eidorythm-sdk` re-exports its types, and the `eidorythm` tool adds the `patch`, `diff` and `schema --edits` commands.
The project format itself, including the `revision` member, is described in `docs/MEDIA_IR.md`, and exact time in `docs/TEMPORAL_MODEL.md`.
Why edits are typed operations addressed by id, applied in atomic batches and counted by revisions is recorded in [ADR 0004](adr/0004-structured-editing-model.md).

## Principles

- An edit is data: one typed operation that can be written to JSON, read back, checked and applied.
- Operations name nodes and assets by their stable `id`, never by their position, so an edit written for one version of a project still means the same thing after unrelated layers were added or reordered.
- Operations are grouped into a batch, and a batch is the unit that is applied: either every operation applies or none does.
- Every applied batch raises the project `revision` by exactly one.
- Times are exact rationals written as strings, such as `"11/10"` or `"2.5"`, as everywhere in the format; they never pass through a floating point number.
- A change the format cannot express has no operation; there are no placeholder operations.

## Edit batches

An edits document is one JSON object, an edit batch:

```json
{
  "base_revision": 0,
  "operations": [
    {"op": "update_text", "node_id": "intro_title_1", "text": "Every edit,"},
    {"op": "set_property", "node_id": "background", "property": "content.fill", "value": {"static": {"r": 0.1, "g": 0.05, "b": 0.12, "a": 1.0}}}
  ]
}
```

| Member | Type | Meaning |
| --- | --- | --- |
| `base_revision` | integer, optional | The project revision the batch was written against. When given, the batch applies only to a project at exactly that revision (see [Revisions and conflicts](#revisions-and-conflicts)). When left out, the batch applies to any revision. |
| `operations` | array | The operations, applied in order. It must not be empty. |

Each operation is an object whose `op` member names the operation, next to the operation's own members.
The operation names are `snake_case`.
Unknown members, in the batch or in an operation, and unknown operation names are rejected with `invalid_edit`.
Members marked optional below may be left out; every other member is required.

The sample edits file `examples/flagship-edit.json` is a batch of one `update_text` operation that changes the first title line of the flagship.

## Operations

There are twelve operations.
Every example below is one operation object, which wrapped in `{"operations": [..]}` applies to `examples/flagship.eido`, or a whole batch.
The `replace_asset` examples apply to `fixtures/projects/valid/comprehensive.eido` instead, because the flagship has no assets.

| `op` | What it does |
| --- | --- |
| `create_node` | Inserts a new node, with its whole subtree, into a composition or a group. |
| `delete_node` | Removes a node and its whole subtree. |
| `move_node` | Moves a node, with its subtree, to another composition or group, or to another place in the same one. |
| `set_property` | Replaces the whole value of one property of a node. |
| `set_keyframe` | Changes the value, the easing or both of the keyframe at an exact time. |
| `insert_keyframe` | Adds a keyframe at a time the property has no keyframe at. |
| `remove_keyframe` | Removes the keyframe at an exact time. |
| `reorder_layer` | Moves a node to another position among its siblings. |
| `replace_asset` | Re-points an asset at another file, or points an `image` or `text` node at another asset. |
| `update_text` | Sets the string a `text` node shows. |
| `modify_time_range` | Changes when a node is shown: its time offset, visibility intervals or repetition. |
| `set_name` | Sets or removes the human-readable name of a node. |

### create_node

| Member | Type | Meaning |
| --- | --- | --- |
| `parent` | string | The id of the composition or `group` node that receives the node. |
| `index` | integer | The position among the parent's nodes, back to front, from 0 to the number of nodes the parent has; the number of nodes appends. |
| `node` | object | The whole node, in exactly the form it has in a `.eido` document, with every member written. |

Every id in the new subtree must be unused in the project.
An id that names both a composition and a node is rejected as ambiguous with `invalid_target`.

```json
{
  "op": "create_node",
  "parent": "end_card",
  "index": 3,
  "node": {
    "id": "end_underline",
    "transform": {
      "anchor": {"static": {"x": 0.0, "y": 0.0}},
      "position": {"static": {"x": 760.0, "y": 640.0}},
      "scale": {"static": {"x": 1.0, "y": 1.0}},
      "rotation": {"static": 0.0}
    },
    "opacity": {"static": 1.0},
    "clip": null,
    "time_offset": "0",
    "repeat": null,
    "visibility": [],
    "content": {
      "kind": "rect",
      "size": {"static": {"width": 400.0, "height": 4.0}},
      "fill": {"static": {"r": 0.2, "g": 0.8, "b": 0.72, "a": 1.0}},
      "stroke": null
    }
  }
}
```

### delete_node

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node to remove, with its subtree. |

```json
{"op": "delete_node", "node_id": "intro_glow"}
```

### move_node

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node to move. |
| `parent` | string | The id of the composition or `group` node that receives it, resolved as for `create_node`; it may be in another composition. |
| `index` | integer | The position among the new parent's nodes once the node has left its old place, from 0 to the number of those nodes. |

A node cannot move into itself or its own subtree (`invalid_target`).

```json
{"op": "move_node", "node_id": "intro_dot", "parent": "flagship", "index": 4}
```

This takes the dot out of the `intro` group and places it among the top-level nodes of the composition `flagship`, just before `progress`.

### set_property

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node. |
| `property` | string | The property, by its dotted name (see [Property names](#property-names)). |
| `value` | any JSON | The new value, in exactly the JSON form the property has in a `.eido` document. |

The value replaces the whole property, so an animatable property takes `{"static": ..}` or `{"keyframes": [..]}`, and an optional property such as `content.fill` or `clip` takes `null` to remove it.

```json
{"op": "set_property", "node_id": "background", "property": "content.fill", "value": {"static": {"r": 0.1, "g": 0.05, "b": 0.12, "a": 1.0}}}
```

```json
{"op": "set_property", "node_id": "intro_title_1", "property": "opacity", "value": {"keyframes": [{"time": "0", "value": 0.0, "easing": "linear"}, {"time": "1", "value": 1.0, "easing": "linear"}]}}
```

### set_keyframe

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node. |
| `property` | string | An animatable property (see [Property names](#property-names)). |
| `time` | time string | The local time of the keyframe to change; it must equal a keyframe's time exactly. |
| `value` | any JSON, optional | The new value, in the JSON form of one value of the property, such as `{"x": 140.0, "y": 398.0}` for `transform.position`. |
| `easing` | easing, optional | The new easing towards the next keyframe: `"linear"`, `"step"` or `{"cubic_bezier": {"x1", "y1", "x2", "y2"}}`. |

At least one of `value` and `easing` must be given (`invalid_edit` otherwise).

```json
{"op": "set_keyframe", "node_id": "intro_title_1", "property": "transform.position", "time": "11/10", "value": {"x": 140.0, "y": 398.0}}
```

```json
{"op": "set_keyframe", "node_id": "intro_title_1", "property": "opacity", "time": "3/10", "easing": "linear"}
```

### insert_keyframe

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node. |
| `property` | string | An animatable property. |
| `time` | time string | The local time of the new keyframe; the property must have no keyframe at that time. |
| `value` | any JSON | The value at that time, in the JSON form of one value of the property. |
| `easing` | easing | How the value moves from this keyframe to the next one. |

The keyframes stay sorted by time.

```json
{"op": "insert_keyframe", "node_id": "intro_title_1", "property": "opacity", "time": "2", "value": 0.5, "easing": "linear"}
```

On a static property, `insert_keyframe` replaces the static value with a keyframe list that holds only the new keyframe (see [Keyframes](#keyframes)):

```json
{"op": "insert_keyframe", "node_id": "progress", "property": "opacity", "time": "0", "value": 0.6, "easing": "linear"}
```

### remove_keyframe

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node. |
| `property` | string | An animatable property. |
| `time` | time string | The local time of the keyframe to remove; it must equal a keyframe's time exactly. |

```json
{"op": "remove_keyframe", "node_id": "intro_dot", "property": "transform.position", "time": "6/5"}
```

Removing the only keyframe of a property is rejected with `empty_keyframes`, because a keyframed property needs at least one keyframe; `set_property` with a `{"static": ..}` value makes a property static instead.

### reorder_layer

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node. |
| `index` | integer | The new position among its siblings, back to front, from 0 to the number of siblings minus one. |

The node keeps its parent; only its drawing order among its siblings changes.

```json
{"op": "reorder_layer", "node_id": "intro_dot", "index": 0}
```

### replace_asset

| Member | Type | Meaning |
| --- | --- | --- |
| `asset_id` | string | The id of the asset to re-point, or of the asset the node should use. |
| `path` | string, optional | The new file path of the asset, relative to the project file. |
| `kind` | `"image"` or `"font"`, optional | The new kind of the asset; only together with `path`. |
| `node_id` | string, optional | The id of the `image` or `text` node that should use the asset. |

Exactly one of `path` and `node_id` must be given (`invalid_edit` otherwise), so the operation has two forms.
With `path`, the asset is re-pointed at another file and every node using it uses the new file; a changed kind must still suit every node that uses the asset.

```json
{"op": "replace_asset", "asset_id": "logo", "path": "assets/logo-dark.png"}
```

With `node_id`, an `image` node draws the image asset `asset_id` instead of its current one, or a `text` node uses the font asset `asset_id`.
A font asset decides its own weight, so a `text` node that uses one must have `font_weight` `"regular"`.
This batch therefore first sets the weight of `intro_title`, a semibold title in the built-in font, and then points it at the font asset `inter`; on its own, the second operation would leave the project invalid with `value_out_of_range`.

```json
{
  "operations": [
    {"op": "set_property", "node_id": "intro_title", "property": "content.font_weight", "value": "regular"},
    {"op": "replace_asset", "asset_id": "inter", "node_id": "intro_title"}
  ]
}
```

Editing never reads asset files, so a re-pointed path is checked only when the project is rendered (`asset_unreadable` if the file is missing then).

### update_text

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of a `text` node. |
| `text` | string | The new text. |

```json
{"op": "update_text", "node_id": "intro_title_1", "text": "Every edit,"}
```

### modify_time_range

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node. |
| `time_offset` | duration string, optional | Where the node's local timeline starts on its parent's timeline. |
| `visibility` | array, optional | The parent-time intervals `{"start", "end"}` in which the node is shown; an empty array means always shown. |
| `repeat` | object or `null`, optional | The repetition `{"period", "count"}` of the node's local timeline, or `null` to remove it. |

At least one of the three must be given (`invalid_edit` otherwise); members left out keep their value.
Leaving `repeat` out keeps the repetition, while writing `"repeat": null` removes it.

```json
{"op": "modify_time_range", "node_id": "progress", "visibility": [{"start": "0", "end": "9"}]}
```

```json
{"op": "modify_time_range", "node_id": "intro_dot", "time_offset": "1/2", "repeat": null}
```

### set_name

| Member | Type | Meaning |
| --- | --- | --- |
| `node_id` | string | The id of the node. |
| `name` | string or `null` | The new name, or `null` to remove the node's name. |

`name` is required, so removing a name is always written as `"name": null`, never by leaving the member out.
The name is only a label: the node keeps its id, every other member and its place, and later operations still address it by its id.
A name must follow the rules of `docs/MEDIA_IR.md`: not empty, no control characters, at most 256 Unicode scalar values, but not necessarily unique.
An invalid name, such as `""`, fails with `invalid_name`, and a node id that no node has with `unknown_node`, both at `/operations/<index>`.
Removing the name of a node that has none, or setting the name it already has, applies and leaves the node as it was, while the batch still raises the revision.

```json
{"op": "set_name", "node_id": "intro_title_1", "name": "Bar 1 fill"}
```

```json
{"op": "set_name", "node_id": "intro_title_1", "name": null}
```

## Property names

`set_property` and the keyframe operations address a property by its dotted name.
Each name maps to one field of the data model, and a value given for it is read as exactly that field's type, in the JSON form it has in a `.eido` document.
The `content.*` names exist only on the node kinds that have the field; on any other kind the operation fails with `unknown_property`.

| Name | Node kinds | Animatable | Value |
| --- | --- | --- | --- |
| `transform.anchor` | all | yes | `{"x", "y"}` |
| `transform.position` | all | yes | `{"x", "y"}` |
| `transform.scale` | all | yes | `{"x", "y"}` |
| `transform.rotation` | all | yes | degrees |
| `opacity` | all | yes | 0 to 1 |
| `clip` | all | no | `{"origin", "size", "corner_radius"}` or `null` |
| `content.size` | `rect`, `rounded_rect`, `ellipse`, `image` | yes | `{"width", "height"}` |
| `content.corner_radius` | `rounded_rect` | yes | number |
| `content.fill` | `rect`, `rounded_rect`, `ellipse`, `path` | yes, while not `null` | color or `null` |
| `content.stroke` | `rect`, `rounded_rect`, `ellipse`, `path` | no | `{"color", "width"}` or `null` |
| `content.stroke.color` | shapes whose stroke is not `null` | yes | color |
| `content.stroke.width` | shapes whose stroke is not `null` | yes | number |
| `content.commands` | `path` | no | the list of drawing commands |
| `content.font` | `text` | no | a font asset id or `null` |
| `content.font_weight` | `text` | no | `"regular"` or `"semibold"` |
| `content.font_size` | `text` | yes | number |
| `content.letter_spacing` | `text` | yes | number |
| `content.color` | `text` | yes | color |
| `content.asset` | `image` | no | an image asset id |
| `content.composition` | `composition` | no | a composition id |

A color is `{"r", "g", "b", "a"}` with each channel from 0 to 1.
For an animatable property, `set_property` takes the whole `{"static": ..}` or `{"keyframes": [..]}` value, while the keyframe operations take one bare value of the property's type.
`content.stroke.color` and `content.stroke.width` exist only while the stroke is not `null`; `set_property` on `content.stroke` sets the whole stroke first.
The text of a `text` node is changed with `update_text`, the time members of a node with `modify_time_range` and its name with `set_name`; they are not property names.
A name that is not in this table is rejected with `invalid_edit` when the batch is read.
The names a given node has are listed by its property catalogue, `node_properties` and `properties_of` (see [Library use](#library-use)).

## Keyframes

The keyframe operations address one keyframe by the node id, the property name and the keyframe's local time, which must be equal exactly as a rational: `"11/10"`, `"1.1"` and `"22/20"` name the same keyframe, and `"1.1000001"` names none.
A keyframe time is in the node's local time, the same time its keyframes are written in, so for a node with a `time_offset` it is not the composition time (see `docs/TEMPORAL_MODEL.md`).

- `set_keyframe` and `remove_keyframe` need a keyframe at exactly `time`, and fail with `unknown_keyframe` otherwise, also when the property is static and so has no keyframes.
- `insert_keyframe` needs no keyframe at `time`, and fails with `keyframes_duplicate_time` otherwise.
- `insert_keyframe` on a static property replaces the static value with a keyframe list holding only the new keyframe.
  A single keyframe holds its value at every time, so the property shows the inserted value everywhere until more keyframes are added; the old static value is not kept.
- `remove_keyframe` of the only keyframe fails with `empty_keyframes`.

## Validation

An operation is checked against the project as it is when the operation runs, so in a batch every operation sees the effects of the ones before it: a node created by the first operation can be edited by the second.

Applying a batch runs these steps in order and stops at the first that fails:

1. If the batch has a `base_revision`, it must equal the project's `revision` (`revision_conflict`).
2. The batch must have at least one operation (`invalid_edit`).
3. The project must pass validation; otherwise its own diagnostics are returned unchanged.
4. The operations run in order on a copy of the project, and after each one the copy must still pass the full validation of `docs/MEDIA_IR.md`.
5. The revision is raised by exactly one, however many operations the batch has.

So an operation can fail in two ways.
It can be impossible to run, for example because it names a node that does not exist; it then reports one diagnostic with an editing code.
Or it can run and leave the project invalid, for example a `create_node` whose node reuses an id, or a `set_property` with an opacity of 2; it then reports every validation problem it caused, each with the validation code, such as `duplicate_id` or `value_out_of_range`, and a message naming the location in the project.

Reading an edits document checks structure only: the operation names, their members and the JSON type of every member, including the whole node given to `create_node`.
The `value` of `set_property` and of the keyframe operations is checked against its property's type when the batch is applied, because the type depends on the property.

## Batches and atomicity

A batch is atomic.
If any operation fails, or leaves the project invalid, the whole batch is rejected: the input project is not changed, its revision is not raised, and no partial result is returned.
This holds for any position of the failing operation, also after operations that would on their own have applied.
The `patch` command builds on this and writes the project file only after the whole batch applied, so a rejected batch leaves the file byte for byte as it was.

## Errors

Every problem is a diagnostic with the same four members as every other error of the format: `code`, `path`, `node_id` and `message`.

The `path` is a JSON Pointer that says where the problem is:

| Path | When |
| --- | --- |
| `/operations/<index>` | An operation that cannot run, or that would leave the project invalid; `<index>` counts from 0 in the batch. |
| `/base_revision` | A `revision_conflict`, and a project already at the largest revision (`value_out_of_range`). |
| `/operations` | A batch with no operations (`invalid_edit`). |
| a pointer into the edits document | An edits document that is not an edit batch (`invalid_edit`), at the offending value where the parser can locate it, such as `/operations/0/op` for an unknown operation name or `/operations/0/color` for an unknown member, and otherwise at the operation, such as `/operations/0` for a missing member or an unknown property name. |
| empty | The whole edits document: `invalid_json`, `limit_input_size`, `io_error`, and `nothing_to_undo` and `nothing_to_redo`. |
| a pointer into the project | A project that is already invalid before the batch is applied; its own validation diagnostics are returned as they are. |

For an operation, `node_id` is the id of the node the operation concerns (for `create_node` the id of the new node; for `replace_asset` the node when it names one and the asset otherwise), or the more precise node a validation problem names; it is `null` for problems with the document or the batch as a whole.

The editing codes are:

| Code | When it occurs |
| --- | --- |
| `revision_conflict` | The batch has a `base_revision` that is not the project's `revision`; nothing is applied. |
| `invalid_edit` | The edits document is not an edit batch: a missing or unknown member, an unknown operation name, an unknown property name or a value of the wrong JSON type. Also a batch with no operations, `set_keyframe` without `value` and `easing`, `modify_time_range` without any of its three members, `set_name` without `name`, and `replace_asset` without exactly one of `path` and `node_id`, or with `kind` and `node_id`. |
| `unknown_node` | An operation names a node id, or a parent id, that no node (or composition) has. |
| `unknown_asset` | `replace_asset` names an asset id that does not exist. |
| `unknown_property` | The node's kind has no such property, the stroke is `null` for `content.stroke.color` or `content.stroke.width`, or a keyframe operation names a property that is not animatable, such as `clip`. |
| `unknown_keyframe` | `set_keyframe` or `remove_keyframe` names a time at which the property has no keyframe, or a static property. |
| `wrong_node_kind` | The operation needs another kind of node: `update_text` on a node that is not `text`, a parent that is not a composition or `group`, or `replace_asset` with a node that is neither `image` nor `text`. |
| `invalid_value` | A `set_property` or keyframe value does not have the property's type or JSON form. |
| `invalid_target` | An impossible place: an index out of range, a parent id that names both a composition and a node, or a move into the node's own subtree. |
| `nothing_to_undo` | Undo with no applied batch left to undo. |
| `nothing_to_redo` | Redo with no undone batch left to redo. |

Other codes of the format also occur while editing:

- `invalid_json`: the edits document is not well-formed JSON or not UTF-8 text.
- `limit_input_size`: the edits document is larger than the input limit of a project file.
- `io_error`: `patch` cannot read the edits file or write the project file.
- `keyframes_duplicate_time`: `insert_keyframe` at a time the property already has a keyframe at.
- `invalid_name`: `set_name`, or `create_node` with a named node, gives a name that is empty, contains a control character or is too long.
- Every validation code of `docs/MEDIA_IR.md`, for an operation that leaves the project invalid, such as `duplicate_id`, `empty_keyframes`, `dangling_asset_reference`, `dangling_composition_reference` or `value_out_of_range`.

The `patch` command prints a failure like this, here for a batch whose second operation is an `update_text` on the rectangle `background`:

```json
{
  "errors": [
    {
      "code": "wrong_node_kind",
      "path": "/operations/1",
      "node_id": "background",
      "message": "the node \"background\" at /compositions/0/nodes/0 is a rect node, not a text node"
    }
  ]
}
```

## Revisions and conflicts

Every project has a `revision`, a non-negative integer right after `version` in the file.
A new project has revision `0`, and each applied batch raises it by exactly one.

A batch may carry the `base_revision` it was written against.
Such a batch applies only to a project whose `revision` equals it, and is otherwise rejected with `revision_conflict` at `/base_revision` and applies nothing.
This is how a writer, such as an agent that read a project, makes sure its edit does not land on a project someone else has changed in the meantime: it reads the revision, writes the batch with that `base_revision`, and on `revision_conflict` reads the project again.
A batch without `base_revision` applies to any revision.
Conflict detection is this check only; there is no merging and no automatic resolution.

## Undo and redo

`EditHistory` keeps a current project together with an in-memory history of the batches applied to it.

- `EditHistory::new(project)` starts with nothing to undo or redo.
- `apply(&batch)` applies a batch with `apply_batch`, makes the result current, records the previous project for undo and clears everything that could be redone.
  A rejected batch leaves the history unchanged.
- `undo()` returns to the project as it was before the last applied or redone batch, and `redo()` restores exactly the project the last undone batch produced.
- `undo_len()` and `redo_len()` say how many steps are available, and `project()` and `into_project()` give the current project.
- Undo with nothing to undo returns `nothing_to_undo`, and redo with nothing to redo returns `nothing_to_redo`; both leave the history unchanged and never panic.

Each history entry is a whole copy of the project, so undo and redo restore exactly the earlier project, equal value for value and in canonical bytes, and never invert an operation.
Undo restores the earlier revision number too, so after an undo and a new edit two different projects may have had the same revision.
The cost is memory: the history holds one full project per step it can undo or redo, so it grows by the size of the project with every applied batch, and is released only when a new edit clears the redo steps or the history is dropped.
A long-running editor on large projects can drop the history from time to time with `into_project`.
The history lives in memory only; it is not saved with the project and the command-line tool has no undo command.

## Diff

`diff(before, after)` lists the structured differences between two projects.
Items are matched by their stable id, never by position: assets among assets, compositions among compositions, and nodes across the whole project, so a node that moves to another group or composition is one `moved` change rather than a removal and an addition.

Each change is written as `{"kind", "path", "id", "before", "after"}`:

| Member | Meaning |
| --- | --- |
| `kind` | `added`, `removed`, `moved`, `reordered` or `changed`. |
| `path` | The JSON Pointer of the changed value in the `after` project, or in the `before` project for a removal, such as `/compositions/0/nodes/2/opacity`. |
| `id` | The id of the node, asset or composition the change concerns, or `null` for `/version` and `/revision`. |
| `before` | The old value for `changed`, the whole item for `removed`, `{"parent": id, "index": n}` for a node that is `moved` or `reordered`, `{"index": n}` for a `reordered` asset or composition, and `null` for `added`. |
| `after` | The new value in the same forms, and `null` for `removed`. |

The granularity is the one the operations address:

- A difference in `version` or `revision` is one `changed` entry at `/version` or `/revision` with `id` `null`.
- An item only in `after` is `added`, with the whole item as `after`; an item only in `before` is `removed`, with the whole item as `before`.
  The nodes inside an added or removed subtree are part of that value and are not listed again, unless they are matched on the other side, in which case they are `moved`.
- A node whose parent, a composition or a `group`, differs is `moved`.
- A node with the same parent whose order relative to its matched siblings changed is `reordered`; the reordered nodes are the fewest that explain the new order, so moving one layer reports one node.
  Assets and compositions are reordered in the same way within their lists.
- Each property that differs on a matched node is one `changed` entry: `name`, `transform.anchor`, `transform.position`, `transform.scale`, `transform.rotation`, `opacity`, `clip`, `time_offset`, `repeat`, `visibility` and the `content` members of the node's kind, such as `content/text`.
  A `name` that differs is one `changed` entry at the node's `/name`, such as `/compositions/0/nodes/1/content/children/7/name`; a side on which the node has no name gives `null`, so setting a name on an unnamed node has `before` `null` and removing one has `after` `null`.
  A stroke present on both sides is compared as its color and width.
  A node whose kind changed has one `changed` entry for its whole `content`.
- The `width`, `height`, `frame_rate` and `duration` of a composition and the `kind` and `path` of an asset are compared the same way.

The order is deterministic: every change except removals in the document order of `after`, a node's own entry before its properties and both before its children, then every removal in the document order of `before`.
Equal projects give an empty list.
Values are written as in a `.eido` document, so numbers read back exactly.

For example, after the sample edit of the flagship the diff is the revision bump and the one changed text:

```json
{
  "changes": [
    {
      "kind": "changed",
      "path": "/revision",
      "id": null,
      "before": 0,
      "after": 1
    },
    {
      "kind": "changed",
      "path": "/compositions/0/nodes/1/content/children/7/content/text",
      "id": "intro_title_1",
      "before": "Every frame,",
      "after": "Every edit,"
    }
  ]
}
```

After the first `set_name` example on the flagship, the node's entry has `before` `null`, because the node had no name:

```json
{
  "kind": "changed",
  "path": "/compositions/0/nodes/1/content/children/7/name",
  "id": "intro_title_1",
  "before": null,
  "after": "Bar 1 fill"
}
```

Applying the second example then gives the same entry with `before` `"Bar 1 fill"` and `after` `null`.

## JSON Schema

`edit_json_schema()` returns the JSON Schema (draft 2020-12) of an edits document, and `edit_json_schema_string()` the same pretty-printed.
It is generated from the edit types, so it cannot drift from what the parser accepts:

- every object lists its members and forbids others with `additionalProperties: false`;
- each operation is one alternative selected by its `op` member, and the twelve names appear there;
- a node given to `create_node` is described by the project format's own definitions;
- optional members are not required;
- the `value` of `set_property` and the keyframe operations is any JSON value, since its type depends on the property and is checked when the batch is applied.

The command line prints it, so a tool or an agent can write edits without reading the source:

```sh
cargo run -p eidorythm-cli -- schema --edits
```

`eidorythm schema` without `--edits` still prints the schema of the `.eido` format.

## Command line

### patch

```sh
cargo run -p eidorythm-cli -- patch <project.eido> <edits.json> [--json]
```

`patch` loads and validates the project, reads the edits file, parses the batch and applies it atomically.
Only when all of that succeeded is the edited project written back to the same file, in canonical form, through a temporary file next to it that is then renamed onto it.
Any failure leaves the file byte for byte as it was.

With `--json`, success prints one JSON document with the keys:

- `file`: the patched project file, as given;
- `revision`: the revision after the edit;
- `changes`: the diff from the project before the edit to the one after, the `/revision` entry included, in the form of [Diff](#diff).

Without `--json`, success prints lines such as:

```text
patched copy.eido to revision 1, 2 changes
  changed /revision: 0 -> 1
  changed /compositions/0/nodes/1/content/children/7/content/text (id "intro_title_1"): "Every frame," -> "Every edit,"
```

A failure prints `{"errors": [..]}` with `--json`, and otherwise nothing on stdout and one `error[code] path (node "id"): message` line per problem on stderr, such as `error[unknown_node] /operations/0 (node "no_such_node"): no node has the id "no_such_node"`.

### diff

```sh
cargo run -p eidorythm-cli -- diff <before.eido> <after.eido> [--json]
```

`diff` loads and validates both files and prints their structured differences.
With `--json` it prints `{"changes": [..]}`, an empty array when the projects are equal.
Without `--json` it prints one line per change, with `before -> after` when both values are scalars, as in `changed /revision: 0 -> 1`, or `the projects are identical`.
When either file cannot be read or is invalid, it prints the errors of both files.

### Exit codes

Both commands exit:

- 0 on success; `diff` exits 0 whether or not the projects differ;
- 1 when a file cannot be read or written, a project is invalid, the edits file is not an edit batch, an operation cannot apply or would leave the project invalid, or the batch has a `base_revision` that is not the project's revision;
- 2 for bad arguments, such as a missing file argument.

### Edit latency

`eidorythm benchmark` measures what an edit costs end to end: it applies the batch of `examples/flagship-edit.json` to a fresh copy of the flagship, which validates the edited project after the operation, then evaluates the edited project at 1.5 s and renders that frame on the CPU.
It reports the per-sample total as `incremental_edit` and the means of the three parts as `apply_ms`, `evaluate_ms` and `render_ms` (see [ADR 0005](adr/0005-benchmark-methodology.md)).
Nothing is cached between an edit and the next render, so the figure is the cost of a full re-evaluation and re-render of one frame.

## Library use

In Rust the same model is available from `eidorythm-edit`, and through `eidorythm-sdk`, which re-exports its types:

- `EditOperation`, `EditBatch` (`EditBatch::new`, `EditBatch::with_base_revision`) and `PropertyName` are the typed operations.
  `PropertyName` is defined in `eidorythm-scene`, so the evaluator can name properties too, and `eidorythm-edit` and the SDK re-export it.
- `parse_batch` reads the JSON form and `batch_to_string` writes it; a batch read back is equal to the one written.
- `apply_batch(&project, &batch)` returns the edited project or the diagnostics, and never changes its input.
- `EditHistory` adds undo and redo.
- `diff(&before, &after)` returns the `Change` list.
- `node_properties(&node)` and `properties_of(&project, id)` return the property catalogue of one node: one `PropertyEntry` for every property an operation addresses on it, with its current value.
  The `key` of an entry is a `PropertyKey`, written as one string: a `PropertyName` of the table under [Property names](#property-names), or a `NodeField`, which is `name` (edited by `set_name`), `content.text` (by `update_text`, on `text` nodes only), or `time_offset`, `visibility` or `repeat` (by `modify_time_range`).
  The `PropertyName` entries come first, in `PropertyName::ALL` order, followed by the `NodeField` entries in `NodeField::ALL` order.
  A `PropertyName` is listed exactly when `set_property` on that node accepts it, because the listing and the edits resolve properties through one lookup; an unlisted name is `unknown_property`.
  `operations` names the operations that accept the key now: `set_property`, followed by `set_keyframe`, `insert_keyframe` and `remove_keyframe` when `animatable` is true, or the one operation of a `NodeField`.
  `nullable` says whether `null` is an accepted value, `value_type` names the type of one value, such as `vec2`, `color` or `duration`, and `value` is the current value in the JSON form it has in a `.eido` document, `null` for an absent optional value such as a missing name.
  `content.fill` that is `null` is listed with `animatable` false and `operations` `["set_property"]`, and while `content.stroke` is `null`, `content.stroke.color` and `content.stroke.width` are not listed.
  `properties_of` finds the node in any composition at any depth and fails with `unknown_node` when no node has the id.
- In the SDK, `sample_property` reads the own value of one animatable property of a node at a composition time, by the same `PropertyName`, in the JSON form `insert_keyframe` takes, so a value read can be written back as a keyframe (see [REFERENCE.md](REFERENCE.md#building-projects-in-code)).
  The own value is the property at the node's local time, after time offsets, repetition and easing, and is never combined with an ancestor, so it is defined under an ancestor of opacity 0.
  There `unknown_node` means that the node id or an element of the exact instance path is not reached, and `unknown_property` that the node has no animatable, non-`null` value under the name; `unknown_composition` and `time_out_of_range` come from the evaluated composition.
- In the SDK, `apply_edits(&mut project, &batch)` and `apply_patch_str(&mut project, json)` apply a batch in place and return the changes, and `modify_node(&mut project, id, ..)` changes one node directly by its id, keeping the change only when the project stays valid and leaving the revision as it is.
