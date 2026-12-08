# Temporal model

This document describes how time is represented in the `.eido` Media IR, as implemented by the crates `eidorythm-time` and `eidorythm-scene`.
The rest of the format is described in `docs/MEDIA_IR.md`.

Everything here is stored data.
Evaluation is not implemented in this milestone: nothing in the code interpolates keyframes, applies easing, maps a parent time through a time offset or a repetition, decides whether a node is visible at a time, or samples a composition at a frame.
The crates load, validate and save these values, and the meanings below say what each value records, not behavior that runs today.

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
How these members combine when a node is evaluated at a given time is not specified yet; it will be defined together with evaluation.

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
The last keyframe also stores an easing, which has no following keyframe to apply to.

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
No conversion between the frame rates of nested compositions is performed in this milestone.
