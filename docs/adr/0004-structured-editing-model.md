# ADR 0004: Structured editing model

- Status: Accepted
- Date: 2026-12-08

## Context

A project is meant to be changed by code, by command-line tools and by coding agents, and eventually by a visual editor, and every one of them must leave a project the others can read and change again.
An editor that kept its own state beside the file, or a change described by text positions or array indices, would break that: the next writer could not tell what the change meant, and a change written for one version of the project could land on the wrong object in another.

Three questions had to be answered:

- How is a change described, so that it can be stored, sent, checked and applied without running the program that made it?
- What happens when a change is only partly valid?
- How does a writer know that the project did not change under it between reading and writing?

## Decision

The model is implemented by the crate `eidorythm-edit` on top of the data model of `eidorythm-scene`; [EDITING_MODEL.md](../EDITING_MODEL.md) documents every operation and code.

### Edits are typed data addressed by stable id

- A change is one of eleven typed operations (`EditOperation`): `create_node`, `delete_node`, `move_node`, `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe`, `reorder_layer`, `replace_asset`, `update_text` and `modify_time_range`.
- Operations name nodes, assets and compositions by the `id` stored in the document, never by position, so an edit still means the same thing after unrelated nodes were added, removed or reordered.
- Properties are addressed by a closed set of dotted names (`PropertyName`), such as `transform.position` or `content.fill`; a name outside the set is rejected when the batch is read.
- Keyframes are addressed by their exact rational local time, never by index or by a float.
- The JSON form is strict: unknown operations and unknown members are `invalid_edit`, and a JSON Schema generated from the types (`edit_json_schema`, `eidorythm schema --edits`) describes it.
- A change the format cannot express has no operation; there are no placeholder operations.

Positional patch formats such as JSON Patch (RFC 6902) were not used, because their paths are array indices that change meaning when the document changes.

### A batch is atomic and validated after every operation

- Operations are applied as an `EditBatch`, in order, on a copy of the project (`apply_batch` in `crates/eidorythm-edit/src/apply.rs`).
- Each operation sees the effects of the ones before it, and after each one the copy must pass the full validation of the format.
- If any operation cannot run or leaves the project invalid, the whole batch is rejected: the input project is unchanged and the diagnostics name the failing operation as `/operations/<index>`.
- Validation is the same function loading uses, so an edit can never produce a project that would not load.

### Revisions detect conflicts

- Every project stores a `revision`, a non-negative integer, and every applied batch raises it by exactly one, however many operations it holds.
- A batch may carry the `base_revision` it was written against; it then applies only to a project at exactly that revision and is otherwise `revision_conflict` with nothing applied.
- A writer reads the project and its revision, writes its batch against that revision, and on a conflict reads again.
  There is no merging and no automatic resolution.

### Undo and redo keep whole snapshots

`EditHistory` records the whole previous project for every applied batch, instead of computing an inverse operation.
Undo and redo therefore restore exactly the earlier project, value for value and in canonical bytes, including its revision number.
The history lives in memory only and is not saved with the project.

### Diffs match by id

`diff(before, after)` matches assets, compositions and nodes by id across the whole project, so a node moved to another group is one `moved` change, and reports each changed property as one entry at the granularity the operations address.
The SDK's `apply_edits` returns this diff for every applied batch, and the `patch` command prints it.

### Saving is canonical

An edited project is written with `to_canonical_string`, the one canonical form of the format, so the same project always gives the same bytes and diffs of `.eido` files in version control show only real changes.
The `patch` command writes through a temporary file renamed onto the original, so a rejected batch or a failed write leaves the file byte for byte as it was.

## Consequences

- An agent, a script and a future visual editor share one vocabulary of changes, and every change can be logged, replayed, reviewed or sent as JSON.
- An edit cannot leave a project half-changed or invalid, at the cost of validating the whole project after every operation; `eidorythm benchmark` reports this cost as `incremental_edit.apply_ms` (see [ADR 0005](0005-benchmark-methodology.md)).
- Concurrent writers are detected, not reconciled; merging and collaborative editing would need a new decision.
- Undo history costs one full project copy per step, which is simple and exact but grows with project size and history length.
- The history is not persisted, and the command-line tool has no undo command.
- Source-level edits, such as rewriting the Rust code that built a project, are not part of this model; edits apply to the Media IR only.
