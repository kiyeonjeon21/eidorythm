# Media IR: the `.eido` format

The Media IR is the stored form of an Eidorythm project.
It is defined and implemented by the crate `eidorythm-scene`, and this document describes that crate as built.
Time values inside the IR are covered in more depth in `docs/TEMPORAL_MODEL.md`.

The crate stores and checks projects.
It does not evaluate or render them, and it never opens the asset files a project refers to.
Structured edits, the revision bump, undo and redo, and diffs between projects are provided by the crate `eidorythm-edit` on top of this data model.

## Files

A project is one JSON document, UTF-8 encoded, conventionally saved with the `.eido` extension.
The loader reads the document text and does not look at the file name.
Asset paths inside the document are relative to the directory that contains the project file.

The crate's entry points are:

- `load_str` reads a document strictly and returns the project or exactly one diagnostic.
- `validate` checks a loaded project against the semantic rules and returns every diagnostic it finds.
- `load_and_validate` runs both, stopping after loading if loading fails.
- `to_canonical_string` writes a project in canonical form.
- `json_schema` and `json_schema_string` return the JSON Schema of the format.

## Version policy

The root object has a `version` member, and the only supported version is `1` (`FORMAT_VERSION`).
A document whose `version` is missing, is any other number, or is not an integer (including `1.0`) is rejected with `unsupported_version` at path `/version`.
The version is checked before anything else in the document is read, so a document from another version yields that one error instead of a cascade of field errors.
There is no migration between versions.

## Revision

The root object has a `revision` member right after `version`: a non-negative integer that counts the edit batches applied to the project.
A new project, such as the one `Project::starter` and `eidorythm init` create, has revision `0`, and every committed `.eido` file in the repository has revision `0`.
Each edit batch applied by `eidorythm-edit` raises the revision by exactly one, however many operations the batch contains.
An edit batch may name the revision it was written against, and a batch whose base revision is not the project's revision is rejected with `revision_conflict` and applies nothing.
The revision is not the format version: it changes with every applied edit, while `version` stays `1`.

Like every other member, `revision` is required.
A document without it, or whose `revision` is negative, fractional (including `1.0`), larger than 18446744073709551615 or not a number, is rejected with `invalid_structure`.
Loading and validation accept any other value; only editing compares it.

## Strictness

Every object at every level rejects members the format does not define, with `unknown_field`.
Every member is required, including members whose value may be `null` and lists that may be empty, so a member that may be absent is written as `null` rather than left out.
The one exception is a node's optional `name` (see [Node names](#node-names)): it is left out when the node has no name, and `null` is not accepted for it.
A value of the wrong type or shape, or a missing member, is `invalid_structure`.
Each value has exactly one accepted form, the one the schema describes: objects are never accepted as positional arrays, and `linear`, `step`, `close` and the asset kinds are accepted only as strings.
Object members may appear in any order on input; the canonical form fixes their order.

## Document structure

The smallest valid project is the fixture `fixtures/projects/valid/minimal.eido`, reproduced here byte for byte:

```json
{
  "version": 1,
  "revision": 0,
  "assets": [],
  "compositions": [
    {
      "id": "main",
      "width": 640,
      "height": 360,
      "frame_rate": "30",
      "duration": "1",
      "nodes": []
    }
  ]
}
```

`fixtures/projects/valid/comprehensive.eido` contains every node kind, all three easing types, a clip, a repetition, a time offset, a visibility interval and both asset kinds.

In the tables below, the members of each object are listed in canonical order.
`Animatable<T>` is a property that is either constant or keyframed (see [Animatable properties](#animatable-properties)).
`Rational string` is an exact time value such as `"5/2"` (see `docs/TEMPORAL_MODEL.md`).

### Project (the root object)

| Member | JSON shape | Meaning |
| --- | --- | --- |
| `version` | integer | The format version; must be `1`. |
| `revision` | integer | The edit revision: `0` for a new project, raised by one per applied edit batch (see [Revision](#revision)). |
| `assets` | array of Asset | External files the project refers to. |
| `compositions` | array of Composition | The compositions of the project. |

### Asset

| Member | JSON shape | Meaning |
| --- | --- | --- |
| `id` | string | The asset id, unique among assets. |
| `kind` | `"image"` or `"font"` | What the file contains. |
| `path` | string | The file path relative to the project file's directory, with `/` as the separator. |

### Composition

| Member | JSON shape | Meaning |
| --- | --- | --- |
| `id` | string | The composition id, unique among compositions. |
| `width` | integer | The canvas width in pixels, from 1 up to the canvas limits. |
| `height` | integer | The canvas height in pixels, from 1 up to the canvas limits. |
| `frame_rate` | rational string | Frames per second; must be positive. |
| `duration` | rational string | The length of the timeline in seconds; must be positive. |
| `nodes` | array of Node | The top-level nodes, back to front: later nodes are drawn over earlier ones. |

### Node

Every node has the same common members, and its kind-specific data lives in `content`.

| Member | JSON shape | Meaning |
| --- | --- | --- |
| `id` | string | The node id, unique among all nodes of the project. |
| `name` | string, optional | A human-readable name for the node, separate from its id; left out when the node has no name, and never `null` (see [Node names](#node-names)). |
| `transform` | Transform | The placement of the node relative to its parent. |
| `opacity` | `Animatable<number>` | The opacity of the node and its children, from 0 (transparent) to 1 (opaque). |
| `clip` | Clip or `null` | A clip shape in the node's local coordinates, or `null` for no clip. |
| `time_offset` | rational string | Where the node's local timeline starts on its parent's timeline, in seconds. |
| `repeat` | Repeat or `null` | Repetition of the node's local timeline, or `null` for none. |
| `visibility` | array of TimeInterval | The parent-time intervals in which the node is shown; an empty list means always shown. |
| `content` | object with a `kind` member | The node kind and its kind-specific members. |

### Transform

The origin is the top-left corner, `x` grows to the right and `y` grows downward.

| Member | JSON shape | Meaning |
| --- | --- | --- |
| `anchor` | `Animatable<Vec2>` | The point in local coordinates that scaling and rotation are about. |
| `position` | `Animatable<Vec2>` | Where the anchor lands in the parent's coordinates, in pixels. |
| `scale` | `Animatable<Vec2>` | The scale factors along `x` and `y`; 1 is unscaled. |
| `rotation` | `Animatable<number>` | The rotation in degrees, clockwise. |

### Value objects

| Object | Members, in order | Meaning |
| --- | --- | --- |
| Vec2 | `x`, `y` (numbers) | A point or vector. |
| Size | `width`, `height` (numbers) | A width and a height in pixels; neither may be negative. |
| Color | `r`, `g`, `b`, `a` (numbers) | An sRGB color with straight alpha (see [Colors](#colors)). |
| Clip | `origin` (Vec2), `size` (Size), `corner_radius` (number) | A rectangular clip with optional rounded corners; the radius may not be negative. |
| Repeat | `period` (rational string), `count` (integer) | Repetition of the local timeline: the period must be positive and the count at least 1. |
| TimeInterval | `start`, `end` (rational strings) | The half-open interval `[start, end)` in seconds; `end` must be after `start`. |
| Stroke | `color` (`Animatable<Color>`), `width` (`Animatable<number>`) | An outline drawn along a shape; the width may not be negative. |

Clip, Repeat and TimeInterval members are plain values, not animatable.

### Node kinds

The `content` object names its kind in the member `kind`, next to the kind's own members.
There are eight kinds.

| `kind` | Members after `kind`, in order | Meaning |
| --- | --- | --- |
| `group` | `children` (array of Node) | A container whose children are placed in the group's coordinates, back to front. |
| `rect` | `size` (`Animatable<Size>`), `fill` (`Animatable<Color>` or `null`), `stroke` (Stroke or `null`) | A rectangle from the local origin. |
| `rounded_rect` | `size` (`Animatable<Size>`), `corner_radius` (`Animatable<number>`), `fill` (`Animatable<Color>` or `null`), `stroke` (Stroke or `null`) | A rectangle from the local origin with rounded corners; the radius may not be negative. |
| `ellipse` | `size` (`Animatable<Size>`), `fill` (`Animatable<Color>` or `null`), `stroke` (Stroke or `null`) | The ellipse inscribed in a box from the local origin. |
| `path` | `commands` (array of path commands), `fill` (`Animatable<Color>` or `null`), `stroke` (Stroke or `null`) | An outline in local coordinates. |
| `text` | `text` (string), `font` (string or `null`), `font_weight` (`"regular"` or `"semibold"`), `font_size` (`Animatable<number>`), `letter_spacing` (`Animatable<number>`), `color` (`Animatable<Color>`) | One line of text whose top-left corner is at the local origin (see [Text](#text)). |
| `image` | `asset` (string), `size` (`Animatable<Size>`) | The `image` asset with the given id, drawn from the local origin at the given size. |
| `composition` | `composition` (string) | The composition with the given id, drawn from the local origin, its timeline running on the node's local timeline. |

Only `group` nodes have children.
A `composition` node places a whole composition; compositions must not contain themselves, directly or through other compositions.

A path command is the string `"close"` or an object with exactly one member naming the command:

| Command | JSON shape | Meaning |
| --- | --- | --- |
| `move_to` | `{"move_to": Vec2}` | Starts a new subpath at the point. |
| `line_to` | `{"line_to": Vec2}` | A straight line to the point. |
| `quad_to` | `{"quad_to": {"control": Vec2, "to": Vec2}}` | A quadratic Bezier curve. |
| `cubic_to` | `{"cubic_to": {"control1": Vec2, "control2": Vec2, "to": Vec2}}` | A cubic Bezier curve. |
| `close` | `"close"` | A straight line back to the start of the current subpath. |

This node, copied from `fixtures/projects/valid/comprehensive.eido` (the node with id `intro_instance`), shows the common members around a `composition` content:

```json
{
  "id": "intro_instance",
  "transform": {
    "anchor": {
      "static": {
        "x": 0.0,
        "y": 0.0
      }
    },
    "position": {
      "static": {
        "x": 640.0,
        "y": 360.0
      }
    },
    "scale": {
      "static": {
        "x": 1.0,
        "y": 1.0
      }
    },
    "rotation": {
      "static": 0.0
    }
  },
  "opacity": {
    "static": 1.0
  },
  "clip": null,
  "time_offset": "2",
  "repeat": null,
  "visibility": [],
  "content": {
    "kind": "composition",
    "composition": "intro"
  }
}
```

### Text

A `text` node draws one line of text whose top-left corner is at the local origin.

- `font` is the id of a `font` asset, or `null` for the built-in font, which is Inter bundled with the renderer.
- `font_weight` is a plain value, not animatable: `"regular"` or `"semibold"`.
  With `font` set to `null` it selects the bundled Inter weight, Inter Regular or Inter SemiBold.
  A font asset decides its own weight, so with a font asset `font_weight` must be `"regular"` (`value_out_of_range` at `.../content/font_weight`).
  Any other string is `invalid_structure` at `.../content/font_weight`.
- `font_size` is the font size in pixels in local units and may not be negative.
- `letter_spacing` is extra space added after every character, in pixels in local units, the same unit as `font_size`.
  A positive value widens the line, a negative value tightens it, and `0` is the font's default layout.
  It may be any finite number and can be keyframed.
- `color` is the text color.

This content, copied from `fixtures/projects/valid/comprehensive.eido` (the node with id `intro_title`), uses the semibold built-in font with a keyframed letter spacing that tightens from 6 to -1.5 pixels over the first second:

```json
{
  "kind": "text",
  "text": "Intro",
  "font": null,
  "font_weight": "semibold",
  "font_size": {
    "static": 48.0
  },
  "letter_spacing": {
    "keyframes": [
      {
        "time": "0",
        "value": 6.0,
        "easing": "linear"
      },
      {
        "time": "1",
        "value": -1.5,
        "easing": "linear"
      }
    ]
  },
  "color": {
    "static": {
      "r": 0.9,
      "g": 0.9,
      "b": 0.9,
      "a": 1.0
    }
  }
}
```

### Animatable properties

An `Animatable<T>` value is an object with exactly one member:

- `{"static": value}` holds the same value at every time.
- `{"keyframes": [...]}` holds a non-empty list of keyframes in strictly increasing time order.

A keyframe is an object with the members `time` (rational string), `value` (a `T`) and `easing`.
`easing` is `"linear"`, `"step"` or `{"cubic_bezier": {"x1": number, "y1": number, "x2": number, "y2": number}}`.
`x1` and `x2` must lie between 0 and 1, and `y1` and `y2` may be any finite number.
The meaning of keyframes and easing is described in `docs/TEMPORAL_MODEL.md`.

### Numbers

Geometry, opacity, colors, angles, font sizes, letter spacing and Bezier control points are JSON numbers read as 64-bit floats.
Every number must be finite (`non_finite_number`); JSON text cannot express NaN or infinity, so this only arises for a project built in code, and a number too large for a 64-bit float is `invalid_json`.
Opacity and color channels must lie between 0 and 1, sizes, radii, stroke widths and font sizes must not be negative, and any other number, letter spacing included, may take any finite value.
A number out of its range is `value_out_of_range`.
Canvas sizes, repeat counts, the version and the revision are integers.
Time values are never numbers: they are rational strings.

### Colors

A color is an sRGB color with straight alpha: the channels `r`, `g` and `b` are not premultiplied by `a`.
Each channel runs from 0 to 1, and `a` = 0 is transparent and `a` = 1 is opaque.
For example `{"r": 1.0, "g": 1.0, "b": 1.0, "a": 0.5}` is white at half opacity.

## Ids

Assets, compositions and nodes each have a string `id`.
Ids are stored in the document; they are never derived from a position, a name or any other content, so reordering or nesting elements does not change them.
An id must not be empty (`empty_id`), and otherwise may be any string.

- Node ids are unique across the whole project, over all compositions and all nesting levels.
- Composition ids are unique among compositions.
- Asset ids are unique among assets.

The three id spaces are separate, so a node may share its id with a composition or an asset.
A repeated id is reported as `duplicate_id` at the later occurrence.

References are by id:

- an `image` node's `asset` must name an `image` asset;
- a `text` node's `font` must be `null` or name a `font` asset, and a `text` node with a font asset must have `font_weight` `"regular"`;
- a `composition` node's `composition` must name a composition.

A missing asset or an asset of the wrong kind is `dangling_asset_reference`, a `font_weight` other than `"regular"` next to a font asset is `value_out_of_range`, a missing composition is `dangling_composition_reference`, and a composition that ends up inside itself is `composition_cycle`.

## Node names

A node may have a human-readable `name`, such as `"Bar 1 fill"`, which the canonical form writes right after its `id`.
The name is a label for people and tools; the id stays the node's only address, and edits, references and the diff match nodes by id only.

- The member is optional: a node without a name has no `name` member, and a missing member loads as no name.
- When present it must be a string; `null`, a number or any other type is `invalid_structure` at the node's `/name` pointer.
- A name must not be empty and must not contain control characters (the Unicode category Cc, U+0000 to U+001F and U+007F to U+009F, which includes tabs and line breaks).
- A name is at most `MAX_NAME_LENGTH` (256) Unicode scalar values long; non-ASCII text and spaces are allowed.
- Names need not be unique, and a name may equal any id, including the node's own.

A name that is empty, contains a control character or is too long is reported once as `invalid_name` at the name itself, such as `/compositions/0/nodes/0/name`, with the node's id as `node_id`, even if it breaks several of them.
Names are not trimmed or normalized: they are kept and written back exactly as read.

## Asset paths

Asset paths are checked lexically, as text.
The loader does not check that the file exists, does not read it and does not resolve symbolic links.

- A path must be relative and use `/` as the separator: a path that starts with `/`, contains a backslash or starts with a drive prefix such as `C:` is `absolute_asset_path`.
- Empty segments and `.` segments are ignored, and a `..` segment goes up one level; a `..` that would climb above the project directory is `asset_path_escapes_project`.
- After those steps the path must still name something below the project directory, so `""`, `"."` and `"a/.."` are `value_out_of_range`.

For example `fonts/Inter-Regular.ttf` and `assets/../logo.png` are accepted, and `../logo.png` and `assets/../../logo.png` are rejected.

## Loading and validation

`load_str` runs these steps in order and stops at the first that fails, so it reports exactly one diagnostic:

1. The input must be at most `MAX_INPUT_BYTES` long (`limit_input_size`).
2. Arrays and objects must nest at most `MAX_JSON_DEPTH` deep (`limit_nesting_depth`); this is checked by a scan of the raw text before any parsing.
3. The input must be well-formed JSON with nothing after the top-level value (`invalid_json`).
4. The top level must be an object (`invalid_structure`) whose `version` is `1` (`unsupported_version`).
5. The document must match the data model exactly (`unknown_field`, `invalid_structure`).
6. Every value must be written in its documented form (`invalid_structure`): an object never as a positional array, and a value without data such as `"linear"`, `"step"`, `"close"` or `"image"` only as a string, never as a one-member object such as `{"linear": null}`.

Loading checks structure only.
`validate` then checks ids, node names, references, the font weight of text with a font asset, composition cycles, keyframe order, number ranges, asset paths and the resource limits.
It never stops at the first problem: it reports every problem it finds, in document order, and never panics.

## Diagnostics

Every problem is reported as a diagnostic, which serializes as a JSON object with these members, in this order:

| Member | JSON shape | Meaning |
| --- | --- | --- |
| `code` | string | A stable error code from the table below. |
| `path` | string | An RFC 6901 JSON Pointer to the offending value or its containing object; `""` is the whole document. |
| `node_id` | string or `null` | The id of the innermost node containing the problem, or `null` if there is no such node or its id could not be read; validation also uses `null` for a node whose id is empty. |
| `message` | string | A human-readable explanation. |

Pointer segments escape `~` as `~0` and `/` as `~1`, as RFC 6901 requires.
An unknown member is reported at the member itself, for example `/compositions/0/extra`.
Problems with an id, the node count, the nesting depth of nodes, the canvas area or the frame count are reported at the object they concern; every other problem is reported at the offending value.

### Error codes

The codes below are exactly the variants of `ErrorCode` in `eidorythm-scene`, in the order of `ErrorCode::ALL`.

| Code | Reported by | Meaning |
| --- | --- | --- |
| `io_error` | command-line tool | A file could not be read or written, for example a missing project file, an existing file `init` would overwrite, a `frame` output path whose directory does not exist or that is a directory, a PNG sequence directory `render` cannot create (for example because a regular file is in its place), or a temporary directory `benchmark` cannot create for its MP4 measurement. |
| `invalid_json` | loading | The input is not well-formed JSON, has trailing content, or contains a number too large for a 64-bit float. |
| `unsupported_version` | loading | The document's `version` is missing or is not `1`. |
| `unknown_field` | loading | An object has a member the format does not define. |
| `invalid_structure` | loading | A value has the wrong type or shape, a required member is missing, the document is not an object, a string names no known value (such as a `font_weight` of `"heavy"`), or a time string is malformed (including a frame rate that is not positive). |
| `limit_input_size` | loading | The input is larger than `MAX_INPUT_BYTES`. |
| `limit_nesting_depth` | loading and validation | Arrays and objects nest deeper than `MAX_JSON_DEPTH`, nodes nest deeper than `MAX_NESTING_DEPTH`, or nested compositions take nodes deeper than `MAX_TOTAL_NESTING_DEPTH`. |
| `empty_id` | validation | An asset, composition or node has an empty id. |
| `duplicate_id` | validation | A node has the id of an earlier node, a composition the id of an earlier composition, or an asset the id of an earlier asset. |
| `dangling_asset_reference` | validation | A node refers to an asset id that does not exist or names an asset of the wrong kind. |
| `dangling_composition_reference` | validation | A `composition` node refers to a composition id that does not exist. |
| `composition_cycle` | validation | Compositions contain each other in a cycle, including a composition that contains itself. |
| `keyframes_unsorted` | validation | A keyframe's time is earlier than the time of the keyframe before it. |
| `keyframes_duplicate_time` | validation | A keyframe's time equals the time of the keyframe before it. |
| `empty_keyframes` | validation | A keyframed property has no keyframes. |
| `value_out_of_range` | validation and export | A number or time is outside the range its property allows, a canvas side is 0, an asset path names no file, or a `text` node with a font asset has a `font_weight` other than `"regular"`; in export, an MP4 output whose width or height is odd. |
| `non_finite_number` | validation | A number is NaN or infinite. |
| `absolute_asset_path` | validation | An asset path is absolute, has a drive prefix or contains a backslash. |
| `asset_path_escapes_project` | validation | An asset path climbs above the project directory with `..`. |
| `limit_node_count` | validation | The project has more nodes than `MAX_NODES`. |
| `limit_canvas_size` | validation and rendering | A composition's canvas, or a frame size requested from `frame`, `render` or `benchmark`, exceeds `MAX_CANVAS_DIMENSION` on a side or `MAX_CANVAS_PIXELS` in area, or has a side of 0. |
| `limit_frame_count` | validation | A composition has more frames than `MAX_FRAMES`. |
| `invalid_name` | validation | A node's `name` is empty, contains a control character or is longer than `MAX_NAME_LENGTH`. |
| `unknown_composition` | evaluation | Evaluation was asked for a composition id that does not exist. |
| `time_out_of_range` | evaluation | Evaluation was asked for a time below 0 or at or after the composition's duration. |
| `time_overflow` | evaluation | An exact time computed during evaluation does not fit in 64-bit integers. |
| `non_finite_result` | evaluation | Evaluation produced a number that is NaN or infinite. |
| `asset_unreadable` | rendering | An image or font file the rendered scene needs is missing, cannot be read or is larger than `MAX_ASSET_BYTES` (64 MiB, in `eidorythm-render`); the path is `/assets/<index>` of that asset. |
| `asset_decode_failed` | rendering | An asset file was read but is not a usable image or font: a PNG that does not decode or is larger than the renderer accepts, or a font that cannot be registered; the path is `/assets/<index>` of that asset. |
| `render_failed` | rendering | An evaluated scene could not be turned into an image, for example because its text could not be shaped or the renderer failed. |
| `backend_unavailable` | rendering and export | The requested rendering backend cannot be used: `--backend gpu` on a build without the `gpu` feature, or on a machine where no GPU adapter or device could be opened. |
| `ffmpeg_not_found` | export | An MP4 export needs the `ffmpeg` program and it was not found on `PATH`; no output file is written. |
| `ffmpeg_failed` | export | The `ffmpeg` program could not be started, stopped accepting frames or exited with a failure status; no output file is written. |
| `cancelled` | export | An export was cancelled by its caller, whose progress callback returned `ControlFlow::Break`; the files that export wrote were removed and an existing MP4 output is left as it was. |
| `revision_conflict` | editing | An edit batch was written against a base revision that is not the project's revision; nothing is applied. |
| `invalid_edit` | editing | An edits document is not a valid edit batch: it is not the expected JSON shape, names an unknown operation or has an unknown member. |
| `unknown_node` | editing | An edit names a node id that does not exist in the project. |
| `unknown_asset` | editing | An edit names an asset id that does not exist in the project. |
| `unknown_property` | editing | An edit names a property the target node does not have. |
| `unknown_keyframe` | editing | An edit names a keyframe time the target property has no keyframe at, or a property that is not keyframed. |
| `wrong_node_kind` | editing | An edit needs a node of another kind, for example a text edit on a rectangle or a child added to a node that is not a group. |
| `invalid_value` | editing | An edit gives a value of the wrong type or shape for its property. |
| `invalid_target` | editing | An edit names an impossible place: an index out of range, a parent id that names both a composition and a node, or a move of a node into its own subtree. |
| `nothing_to_undo` | editing | Undo was asked for with no applied batch left to undo. |
| `nothing_to_redo` | editing | Redo was asked for with no undone batch left to redo. |

The evaluation codes are returned by `evaluate` in `eidorythm-eval` (see `docs/TEMPORAL_MODEL.md`), never by loading or validation.
Evaluating a project that was not validated can also return `dangling_composition_reference`, `composition_cycle`, `empty_keyframes` or `limit_nesting_depth`.

The `eidorythm` command-line tool (crate `eidorythm-cli`) reports `io_error` when it cannot read or write a file.
The rendering codes come from its `frame` and `render` commands, which load the assets of the evaluated scene and render it; loading and validation never return them.
The export codes come from its `render` command and the export functions of the `eidorythm-sdk` crate.
`cancelled` comes only from the SDK export functions `export_png_sequence` and `export_mp4`, never from the command-line tool, which does not cancel a render.
The `benchmark` command does not fail for a missing or failing FFmpeg, or for an unusable GPU: it reports the MP4 measurement or the GPU sample as skipped, with the reason, instead of `ffmpeg_not_found`, `ffmpeg_failed` or `backend_unavailable`.
The editing codes come from the crate `eidorythm-edit`; loading and validation never return them.

## Resource limits

The limits keep every valid project small enough to load, walk and later render without exhausting memory or time.
The values are the constants in `crates/eidorythm-scene/src/limits.rs` and `crates/eidorythm-scene/src/load.rs`.

| Constant | Value | Checked by | Error code | Meaning |
| --- | --- | --- | --- | --- |
| `MAX_INPUT_BYTES` | 16777216 (16 MiB) | loading | `limit_input_size` | The largest document accepted, in bytes. |
| `MAX_JSON_DEPTH` | 120 | loading | `limit_nesting_depth` | The deepest nesting of JSON arrays and objects; the top-level object is depth 1. |
| `MAX_NODES` | 10000 | validation | `limit_node_count` | The most nodes in a project, counted over all compositions and nesting levels. |
| `MAX_NESTING_DEPTH` | 32 | validation | `limit_nesting_depth` | The deepest a node may be nested; a composition's top-level nodes are at depth 1. |
| `MAX_TOTAL_NESTING_DEPTH` | 128 | validation and evaluation | `limit_nesting_depth` | The deepest a node may end up through nested compositions: its depth in its own composition plus the depth of each `composition` node it is reached through. |
| `MAX_CANVAS_DIMENSION` | 8192 | validation | `limit_canvas_size` | The largest canvas width or height, in pixels. |
| `MAX_CANVAS_PIXELS` | 16777216 (4096 x 4096) | validation | `limit_canvas_size` | The largest canvas area, in pixels. |
| `MAX_FRAMES` | 216000 | validation | `limit_frame_count` | The most frames in a composition: two hours at 30 frames per second. |
| `MAX_NAME_LENGTH` | 256 | validation | `invalid_name` | The longest node name, in Unicode scalar values (not bytes). |

`MAX_JSON_DEPTH` sits below the recursion limit of 128 in `serde_json`, so overly deep input is reported before any recursive parsing starts.
A node at depth `k` is a JSON value at depth `3k + 2`, and the deepest value inside a node is 7 levels further down, so a document whose nodes nest exactly `MAX_NESTING_DEPTH` deep needs 105 of the 120 JSON levels.

`MAX_NODES` counts node objects in the document: a composition placed by several `composition` nodes is counted once.
Exceeding it is reported once, at the first node past the limit in document order.
Exceeding `MAX_NESTING_DEPTH` is reported at the first node of each branch that is deeper than the limit.

`MAX_TOTAL_NESTING_DEPTH` counts depth as if every `composition` node were replaced by the nodes of the composition it places, so the top-level nodes placed by a `composition` node at depth `d` are at depth `d + 1`.
Evaluation recurses once per level, and the limit keeps that recursion within the stack of any thread, including a spawned thread's default 2 MiB.
Exceeding it is reported at each `composition` node whose placed composition stays within the limit on its own but ends up past it from where it is placed; a placed composition already past the limit has the problem reported inside it.
Evaluation checks the same limit and fails with `limit_nesting_depth` at the first node past it, which only an unvalidated project can reach.

`MAX_CANVAS_PIXELS` equals the largest canvas the renderer in `eidorythm-render` accepts (its `MAX_PIXELS`), so every valid composition fits a render target.
Likewise `MAX_CANVAS_DIMENSION` equals the renderer's `MAX_DIMENSION`; why the renderers have these limits is recorded in [ADR 0002](adr/0002-canvas-size-limit-and-gpu-safety.md).
A side above `MAX_CANVAS_DIMENSION` is reported at that side (`/compositions/<i>/width` or `/compositions/<i>/height`); an area above `MAX_CANVAS_PIXELS` with both sides in range is reported at the composition.

A composition's frame count is `ceil(duration * frame_rate)`, computed with exact rational arithmetic, and a product too large to represent counts as over the limit.
The computation is described in `docs/TEMPORAL_MODEL.md`.

## Canonical form

`to_canonical_string` writes the one canonical form of a project:

- Object members appear in the order of the tables above, which is the declaration order of the data model, and every member is written, including `null` values and empty lists.
  The one exception is a node's `name`, which is written right after `id` when the node has a name and left out otherwise, so a document without names is saved exactly as before names existed.
- The document is pretty-printed with a two-space indent, one member or element per line, `": "` between a key and its value, and empty arrays as `[]`.
- The document ends with exactly one newline.
- Strings are written as UTF-8 without escaping non-ASCII characters; only the escapes JSON requires (`"`, `\` and control characters below U+0020) are used.
- Integers (`version`, `revision`, `width`, `height`, `count`) are written as plain integers.
- Other numbers are written in the shortest decimal form that reads back to the same 64-bit float: a whole number keeps a fractional `.0` (`1.0`, `1920.0`), and very large or very small magnitudes use an exponent (`1e+20`, `1e-7`).
- Time values are written as normalized rational strings, `n` for whole numbers and `n/d` otherwise, in lowest terms with a positive denominator (`"2"`, `"5/2"`, `"30000/1001"`).

Loading reads every saved float back bit for bit, so loading and saving a canonical document reproduces it byte for byte, and loading, saving and loading again yields an equal project.
Input that is valid but not canonical is accepted and normalized on save: for example members in another order, other whitespace, a whole number written as `1` for a float member, or a time written as `"2.50"` or `"4/2"`.
`to_canonical_string` refuses a project with a NaN or infinite number (`SaveError::NonFiniteNumber`) instead of writing it as `null`.

## JSON Schema

`json_schema` returns a JSON Schema (draft 2020-12) generated by `schemars` from the data model, so it always matches the structure the loader accepts.
Every object in it lists its members, requires all of them except a node's optional `name`, and forbids others with `additionalProperties: false`, and time values are strings with a pattern.
The node `name` is a string property that is not in `required`, so the schema accepts a node with or without a name and rejects `"name": null`.
The schema checks structure only: the version value, unique ids, the name rules, references, keyframe order, number ranges, asset paths and resource limits are checked by `load_str` and `validate`.
