# Temporal model

This document describes how time is represented in the `.eido` Media IR and how a project is evaluated at a point in time.
The crates `eidorythm-time` and `eidorythm-scene` represent, load, validate and save the time values, and the crate `eidorythm-eval` evaluates them; the rules of evaluation are in the section [Evaluation](#evaluation).
The rest of the format is described in `docs/MEDIA_IR.md`.

## Exact rational time

Time is never a floating point number.
Every time value is a `Rational` from `eidorythm-time`: an exact fraction with 64-bit integer numerator and denominator, always kept in lowest terms with a positive denominator, and zero stored as `0/1`.
Arithmetic on rationals is checked and reports overflow instead of wrapping or rounding.

The IR uses three time types built on `Rational`, all measured in seconds or frames per second:

| Type | Used for | Allowed values |
| --- | --- | --- |
| `Timestamp` | a point in time: keyframe times, visibility interval bounds | any rational, including negative values |
| `Duration` | a length of time: composition duration, time offset, repeat period | any rational on load; validation requires some to be positive (see below) |
| `FrameRate` | frames per second of a composition | a positive rational |

### String encoding

In JSON, every time value is a string, never a JSON number, so it stays exact.
A JSON number where a time value is expected is `invalid_structure`.

On input, a time string may be:

- an integer, such as `"30"`, `"-2"` or `"+12"`;
- a fraction `numerator/denominator`, such as `"30000/1001"` or `"-5/2"`, where only the numerator may carry a sign;
- an exact decimal, such as `"2.5"` or `"-0.04"`, with at least one digit on each side of the point.

Decimals are converted with integer arithmetic only, so `"2.5"` is exactly 5/2 and `"0.1"` is exactly 1/10.
Whitespace, exponents (`"1e3"`), a zero denominator and values whose reduced form does not fit in 64-bit parts are rejected with `invalid_structure`.

On output, a value is always written normalized: `"n"` when it is a whole number and `"n/d"` otherwise, in lowest terms with the sign on the numerator.
So `"2.50"` is saved as `"5/2"`, `"4/2"` as `"2"`, and `"-0"` as `"0"`.

## Compositions

A composition has its own timeline, starting at 0 seconds.

- `frame_rate` is the number of frames per second, a positive rational string such as `"24"` or `"30000/1001"` (exactly the NTSC rate, about 29.97 frames per second).
  A rate of zero or below is rejected on load with `invalid_structure`.
- `duration` is the length of the timeline in seconds and must be positive; a duration of zero or below is `value_out_of_range`.

### Frame count

The frame count of a composition is `ceil(duration * frame_rate)`, computed exactly with rational arithmetic, so a final partial frame counts as a whole frame.
It is used only for the `MAX_FRAMES` limit of 216000 frames (two hours at 30 frames per second); a composition with more frames is `limit_frame_count`.
If the product is too large to represent, the composition also counts as over the limit.
The count is computed only when the duration is positive.

For example, in `fixtures/projects/valid/comprehensive.eido` the composition `main` lasts `"10"` seconds at `"30000/1001"`, which is 300000/1001 (about 299.7) and so 300 frames, and the composition `intro` lasts `"3"` seconds at `"24"`, which is 72 frames.

## Node timing

Each node carries three timing members next to its other properties.
Keyframe times are on the node's local timeline, and visibility intervals are on its parent's timeline, which for a top-level node is the composition's timeline.
How they combine when a node is evaluated is described in [Node timing during evaluation](#node-timing-during-evaluation).

### Time offset

`time_offset` is a `Duration` string that records where the node's local timeline starts on its parent's timeline, in seconds.
`"0"` means the local timeline starts with the parent's.
Any value is accepted, including a negative one.

### Repetition

`repeat` is `null` for no repetition, or an object with two members:

- `period`, a `Duration` string: the length of one cycle of the local timeline, which must be positive;
- `count`, an integer: how many cycles are played, which must be at least 1.

A period of zero or below, or a count of 0, is `value_out_of_range`.
In `fixtures/projects/valid/comprehensive.eido`, the node `dot` has `"repeat": {"period": "1", "count": 3}`.

### Visibility intervals

`visibility` is a list of intervals on the parent's timeline in which the node is shown.
An empty list means the node is always shown.
Each interval is an object `{"start": ..., "end": ...}` of two `Timestamp` strings and is half-open, `[start, end)`: `start` is the first instant inside the interval and `end` the first instant after it.
An interval must not be empty, so `end` must be after `start`; otherwise it is `value_out_of_range`.
Intervals in one list are not required to be sorted or disjoint.

This list is the `visibility` of the node `caption` in `fixtures/projects/valid/comprehensive.eido`, which shows the node from 1 second up to, but not including, 4.5 seconds:

```json
[
  {
    "start": "1",
    "end": "9/2"
  }
]
```

### Fading out before an interval ends

Because an interval is half-open, `end` itself is never shown: the last frame inside `[start, end)` is the one at `end - 1/fps`, for an interval that ends on a frame boundary.
A node that fades out and then hides must therefore reach opacity 0 on or before that last frame, at `end - 1/fps` or earlier.
A fade whose last keyframe sits exactly at `end` is never seen to finish: on the last shown frame the node is still partly visible, and on the next frame it disappears at once, a visible pop.
The easing matters as much as the timing.
A `cubic_bezier` whose `x2` is 1 has a vertical tangent at its end, so the value changes fastest on the last frames: a fade-out with such a curve still drops from a visible opacity straight to 0 wherever its keyframes sit, and moving the keyframes only moves the pop.
A fade-out should use a curve that is flat at its end, such as the ease-in-out `cubic_bezier(0.4, 0, 0.2, 1)` or an ease-out, and last long enough that every frame-to-frame step is small.

The flagship shows the rule at 30 frames per second, where the last frame before 3 seconds is at 89/30 seconds:

- `intro` is visible on `[0, 3)` and its opacity keyframes go from 1 at 5/2 seconds to 0 at 89/30 seconds with `cubic_bezier(0.4, 0, 0.2, 1)`, so the frame at 89/30 seconds is the first frame at opacity 0 and the change at 3 seconds hides a node that is already invisible.
- `chart` is visible on `[3, 7)` of the composition and has a `time_offset` of `"3"`, so its keyframes are in local time: its opacity goes from 1 at 7/2 to 0 at 119/30 local seconds with the same curve, which ends at 209/30 seconds of the composition, the last frame before 7 seconds.
- Over these 14 frames the opacity changes by at most about 0.19 per frame, and its last visible values are 0.029, 0.012 and 0.003 before 0.

The test `flagship_outgoing_fades_reach_zero_before_their_interval_ends` in `crates/eidorythm-render/tests/flagship.rs` checks this for the flagship: it walks every node of the composition, groups included, maps each visibility interval onto the composition timeline through the time offsets of the enclosing groups, evaluates the last frame inside each interval that ends before the composition does, and requires the accumulated opacity of the node and its visible descendants to be at most 0.005.
`flagship_outgoing_fades_step_down_in_small_steps` in the same file walks each such interval frame by frame and bounds the fade itself: no frame-to-frame step of the highest visible opacity may exceed 0.25, and the frame before it reaches 0.005 may be at most 0.05.
`eidorythm inspect examples/flagship.eido --time 89/30 --json` shows the same: `intro` has `opacity` 0 there.

## Keyframes

Any `Animatable` property (see `docs/MEDIA_IR.md`) is either `{"static": value}` or `{"keyframes": [...]}`.
A keyframe records a value at one point of the node's local timeline:

| Member | JSON shape | Meaning |
| --- | --- | --- |
| `time` | `Timestamp` string | The local time of the keyframe, in seconds. |
| `value` | the property's value type | The value at that time. |
| `easing` | easing | How the value moves from this keyframe to the next one. |

A keyframe list must not be empty (`empty_keyframes`), and keyframe times must be strictly increasing.
Each keyframe is compared with the one before it: an earlier time is `keyframes_unsorted` and an equal time is `keyframes_duplicate_time`, reported at that keyframe's `time`.
Keyframe times may be negative and may lie outside the composition's duration; validation does not compare them with it.
The last keyframe also stores an easing, which has no following keyframe to apply to; evaluation ignores it.

This value is the `opacity` of the node `caption` in `fixtures/projects/valid/comprehensive.eido`, fading from 0 at 1 second to 1 at 1.5 seconds:

```json
{
  "keyframes": [
    {
      "time": "1",
      "value": 0.0,
      "easing": "linear"
    },
    {
      "time": "3/2",
      "value": 1.0,
      "easing": "linear"
    }
  ]
}
```

## Easing

Each keyframe's `easing` is one of three types:

| JSON | Type | Meaning |
| --- | --- | --- |
| `"linear"` | linear | Straight-line interpolation to the next keyframe. |
| `"step"` | step | The value holds until the next keyframe. |
| `{"cubic_bezier": {"x1": .., "y1": .., "x2": .., "y2": ..}}` | cubic Bezier | A CSS-style timing curve from (0, 0) to (1, 1) with the control points (`x1`, `y1`) and (`x2`, `y2`). |

The cubic Bezier control points are JSON numbers.
`x1` and `x2` must lie between 0 and 1, both included, and `y1` and `y2` may be any finite number, which allows overshoot.
A control point out of range is `value_out_of_range`, and a non-finite one is `non_finite_number`.

This value is the `position` of the node `stage` in `fixtures/projects/valid/comprehensive.eido`, whose first keyframe uses the cubic Bezier ease-in-out curve:

```json
{
  "keyframes": [
    {
      "time": "0",
      "value": {
        "x": 560.0,
        "y": 540.0
      },
      "easing": {
        "cubic_bezier": {
          "x1": 0.42,
          "y1": 0.0,
          "x2": 0.58,
          "y2": 1.0
        }
      }
    },
    {
      "time": "2",
      "value": {
        "x": 960.0,
        "y": 540.0
      },
      "easing": "linear"
    }
  ]
}
```

## Nested compositions

A `composition` node places another composition, named by its id, inside the node.
The nested composition keeps its own `frame_rate` and `duration`, and its timeline runs on the node's local timeline.
The node's `time_offset`, `repeat` and `visibility` are stored like those of any other node, so they record where the nested timeline starts, how it repeats and when it is shown on the parent's timeline.
In `fixtures/projects/valid/comprehensive.eido`, the node `intro_instance` in the composition `main` at `"30000/1001"` frames per second places the composition `intro` at `"24"` frames per second with a `time_offset` of `"2"`.

A composition must not contain itself, directly or through other compositions (`composition_cycle`), and a reference to a missing composition is `dangling_composition_reference`.
Placed compositions must not take any node deeper than `MAX_TOTAL_NESTING_DEPTH` (128) levels, counting the depth of each `composition` node it is reached through (`limit_nesting_depth`).
How a nested composition is evaluated is described in [Nested compositions during evaluation](#nested-compositions-during-evaluation).

## Evaluation

The function `evaluate(project, composition, time)` in `eidorythm-eval` evaluates one composition at one exact time on its own timeline and returns an evaluated scene.
It is a pure function of its inputs: it keeps no state, cache, clock or random source, so the same project, composition and time always give the same scene, in any order of calls.

### Composition range and errors

A composition is defined on the half-open range `[0, duration)`.
Time 0 and every time before the duration can be evaluated, including the start of the last frame; the duration itself and every later time cannot.
For example, `main` in `fixtures/projects/valid/comprehensive.eido` lasts 10 seconds at 30000/1001 frames per second, so its last frame starts at 299299/30000 seconds, which evaluates, and 10 seconds does not.

Evaluation never panics.
It returns one of these errors instead:

| Code | When |
| --- | --- |
| `unknown_composition` | No composition has the requested id. |
| `time_out_of_range` | The requested time is below 0 or at or after the composition's duration. |
| `time_overflow` | An exact time computed for a node, such as its local time, does not fit in 64-bit integers. |
| `non_finite_result` | A resolved value, world transform or opacity is NaN or infinite, for example when scales multiply past the largest `f64`. |

A project that validation rejects is still evaluated without panicking, and can also fail with `dangling_composition_reference`, `composition_cycle`, `empty_keyframes` or `limit_nesting_depth` (a node nested deeper than `MAX_TOTAL_NESTING_DEPTH`, counting through nested compositions).

### Node timing during evaluation

Every node is evaluated with its parent's time: the requested time for a top-level node, and otherwise the local time of its group or `composition` node.
The steps are, in order:

1. Visibility is tested on the parent's time.
   The node is shown when its `visibility` list is empty or when at least one interval contains the parent's time, with the start included and the end excluded.
2. The local time is the parent's time minus `time_offset`.
   A positive offset starts the local timeline later, a negative one earlier.
3. If the node has a `repeat`, the local time is mapped through it:
   - a local time before 0 passes through unchanged;
   - a local time in `[0, period * count)` becomes `local mod period`, so every seam `k * period` maps to local time 0, and the instant just before a seam maps to just before `period`;
   - a local time at or after `period * count` holds at `period`, the end of the last cycle.
4. The node's keyframes, its children and the composition it places are all evaluated at this local time.

All of these steps use exact rational arithmetic, so a seam or an interval bound is hit exactly at any frame rate.

A node that is hidden, because of its own visibility, a hidden ancestor or the range of an enclosing nested composition, stays in the scene with `visible` false, and all its values are still evaluated.

In `fixtures/projects/valid/comprehensive.eido`, `caption` is shown from 1 second up to, but not including, 4.5 seconds, and `dot` repeats a one-second cycle three times, so at 5/4 seconds its local time is 1/4 and from 3 seconds on it holds at 1.

### Keyframe sampling

A property with a `static` value has that value at every time.
A keyframed property is sampled at the node's local time `t`:

- at or before the first keyframe's time, the value is the first keyframe's value;
- at or after the last keyframe's time, the value is the last keyframe's value;
- exactly at a keyframe's time, the value is that keyframe's value, bit for bit;
- otherwise `t` lies between keyframe `k` and keyframe `k + 1`, and the value moves from value `k` toward value `k + 1` by the easing of keyframe `k`.

The interpolation parameter is `u = (t - t_k) / (t_k+1 - t_k)`, computed as an exact rational and converted to a floating point number once, at the very end.
This is the only place where a quantity derived from time becomes a float: local times, offsets, repetition, visibility and the composition range never do.

With the easing's weight `w`, a number moves to `(1 - w) * a + w * b`.
When `w` is between 0 and 1, the result is kept between `a` and `b`, so rounding never leaves the interval.
A `Vec2`, a `Size` and a `Color` move component by component; colors blend in sRGB with straight alpha.

An overshooting cubic Bezier can carry a value outside the range validation allows for its property.
The result is then limited to that range: opacity and color channels to 0 through 1, and sizes, corner radii, stroke widths and font sizes to 0 or more.
Positions, anchors, scales and rotations are not limited.

### Easing during evaluation

The easing of keyframe `k` turns `u` into the weight `w`:

- `linear`: `w = u`.
- `step`: `w = 0`, so the value of keyframe `k` holds until the instant of keyframe `k + 1`, where that keyframe's value takes over.
- `cubic_bezier`: the curve from (0, 0) through the control points (`x1`, `y1`) and (`x2`, `y2`) to (1, 1), with `x(s) = 3 (1 - s)^2 s x1 + 3 (1 - s) s^2 x2 + s^3` and `y(s)` likewise with `y1` and `y2`.
  The weight is `y(s)` for the curve parameter `s` with `x(s) = u`.
  The solver tries at most 8 Newton steps from `s = u` until `x(s)` is within 1e-14 of `u`, and otherwise bisects `[0, 1]` 64 times, which is deterministic because `x(s)` never decreases when `x1` and `x2` are between 0 and 1.
  The weight is exactly 0 at `u = 0` and exactly 1 at `u = 1`, and a curve with `x1 = y1` and `x2 = y2` is exactly linear.
  `y1` and `y2` may lie outside 0 to 1, which makes the value overshoot.

The easing stored on the last keyframe is never used.

In `fixtures/projects/valid/comprehensive.eido`, the position of `stage` eases from x 560 at 0 seconds to x 960 at 2 seconds with the symmetric curve (0.42, 0, 0.58, 1), so at 1 second it is at x 760, and the corner radius of `card` steps from 0 to 24 at 1 second.

### Nested compositions during evaluation

A `composition` node is a node like any other: its time offset, repetition and visibility give its local time, and its transform and opacity apply to everything it places.
The nested composition is evaluated with the node's local time as its own time, so its top-level nodes test their visibility on it and subtract their own offsets from it.

The nested content is shown only while that local time is within the nested composition's range `[0, duration)`; before 0 and from the duration on it is hidden but still listed.
The nested composition's `frame_rate` does not quantize its time: it is evaluated at the exact local time, whatever frame rate either composition has.

In `fixtures/projects/valid/comprehensive.eido`, `intro_instance` places `intro` with a time offset of 2 seconds in `main` at 30000/1001 frames per second.
Frame 59 of `main` starts at 59059/30000 seconds, before the offset, so `intro_title` is hidden; frame 60 starts at 1001/500 seconds, so the local time of `intro` is exactly 1/500 seconds and `intro_title` is shown.
`intro` lasts 3 seconds, so its content is hidden again from 5 seconds of `main`.

### Transforms, opacity and draw order

The transform of a node maps its local coordinates to its parent's as

```text
translate(position) * rotate(rotation) * scale(scale) * translate(-anchor)
```

applied right to left: the anchor moves to the origin, the node is scaled and rotated about it, and the anchor lands on `position`.
The rotation is in degrees and clockwise on the canvas, whose `y` grows downward.

A transform is written as six numbers `[a, b, c, d, e, f]`, meaning `x' = a * x + c * y + e` and `y' = b * x + d * y + f`.
For a rotation `r`, `a = cos(r) * scale.x`, `b = sin(r) * scale.x`, `c = -sin(r) * scale.y` and `d = cos(r) * scale.y`.
The world transform of a node, from its local coordinates to the canvas of the evaluated composition, is its parent's world transform times its own, through groups and `composition` nodes alike.

The resolved opacity of a node is its own opacity times the resolved opacity of its parent, again through groups and `composition` nodes.

The evaluated scene lists every node back to front: depth first in document order, each node before its children, and a `composition` node before the content it places.
Later nodes are drawn over earlier ones.
A composition placed twice lists its nodes twice; each entry records the ids of the `composition` nodes it was reached through, outermost first.

Each entry also records its depth: 1 for a top-level node of the evaluated composition, and its parent's depth plus 1 otherwise.
Depth counts through `composition` nodes, so the content of a placed composition is one deeper than the `composition` node that places it.
Because the list is depth first, the descendants of a node are exactly the entries that follow it with a larger depth, up to the first following entry whose depth is at most its own.
This is how a consumer of the flat list finds the nodes that a clip on a group or `composition` node confines.
