//! The data model of a `.eido` project.
//!
//! Every type here maps one to one onto the JSON document: struct fields are
//! JSON object members in declaration order, and every object rejects members
//! it does not know.
//!
//! Every field is always written, including empty lists and absent optional
//! values (`null`), and every field is required on load, so a project has
//! exactly one canonical form. The one exception is a node's optional
//! [`Node::name`]: it is left out of the document when the node has none and
//! may be missing on load, but never `null`.
//!
//! Time is never a float: timestamps, durations and frame rates are exact
//! rationals from [`eidorythm_time`], written as strings such as `"5/2"`.
//! Geometry, colors and opacity are `f64`.
//!
//! The model only stores data. Keyframes, easing, repetition, time offsets
//! and visibility are evaluated at a point in time by the crate
//! `eidorythm-eval`.

use eidorythm_time::{Duration, FrameRate, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

/// The format version this crate reads and writes.
///
/// A document with any other `version` is rejected before anything else in it
/// is read.
pub const FORMAT_VERSION: u32 = 1;

/// A whole `.eido` project: its assets and its compositions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Eidorythm project")]
pub struct Project {
    /// The format version of the document; must equal [`FORMAT_VERSION`].
    pub version: u32,
    /// The edit revision of the document: a non-negative integer that starts
    /// at 0 for a new project and is raised by one for every applied edit
    /// batch (crate `eidorythm-edit`). Loading and validation accept any
    /// value; editing compares it with a batch's base revision to detect
    /// conflicting edits.
    pub revision: u64,
    /// External files the project refers to, such as images and fonts.
    pub assets: Vec<Asset>,
    /// The compositions of the project. A composition can be placed inside
    /// another one with a `composition` node.
    pub compositions: Vec<Composition>,
}

/// An external file referenced by id from nodes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    /// The project-unique id of the asset.
    pub id: String,
    /// What the file contains.
    pub kind: AssetKind,
    /// The file path, relative to the directory of the project file, with `/`
    /// as the separator.
    pub path: String,
}

/// The kind of file an [`Asset`] points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AssetKind {
    /// A raster image, drawn by `image` nodes.
    Image,
    /// A font file, used by `text` nodes.
    Font,
}

/// A canvas with its own timeline and a list of top-level nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Composition {
    /// The project-unique id of the composition.
    pub id: String,
    /// The canvas width in pixels.
    pub width: u32,
    /// The canvas height in pixels.
    pub height: u32,
    /// The frame rate in frames per second.
    pub frame_rate: FrameRate,
    /// The length of the timeline in seconds.
    pub duration: Duration,
    /// The top-level nodes, back to front: later nodes are drawn over earlier
    /// ones.
    pub nodes: Vec<Node>,
}

/// One element of a composition: common placement and timing data plus
/// kind-specific [`NodeContent`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// The project-unique id of the node.
    pub id: String,
    /// An optional human-readable name, separate from the stable `id`.
    ///
    /// It is the one member that is left out of the document when absent and
    /// may be missing on load; when present it must be a string, never
    /// `null`. Names need not be unique; validation only requires a present
    /// name to be non-empty, free of control characters and at most
    /// [`crate::MAX_NAME_LENGTH`] characters long.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_string"
    )]
    #[schemars(with = "String")]
    pub name: Option<String>,
    /// The placement of the node relative to its parent.
    pub transform: Transform,
    /// The opacity of the node and its children, from 0 (transparent) to 1
    /// (opaque).
    pub opacity: Animatable<f64>,
    /// A clip shape in the node's local coordinates, or `null` for no clip.
    #[serde(deserialize_with = "Option::deserialize")]
    pub clip: Option<Clip>,
    /// Where the node's local timeline starts on its parent's timeline, in
    /// seconds.
    pub time_offset: Duration,
    /// Repetition of the node's local timeline, or `null` for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub repeat: Option<Repeat>,
    /// The parent-time intervals in which the node is shown. An empty list
    /// means always shown.
    pub visibility: Vec<TimeInterval>,
    /// The kind of the node and its kind-specific data.
    pub content: NodeContent,
}

/// Reads a member that is present as a string, rejecting `null` and every
/// other type. A missing member is handled by `#[serde(default)]`.
fn present_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(Some)
}

/// The placement of a node relative to its parent.
///
/// The origin is the top-left corner, `x` grows to the right and `y` grows
/// downward.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Transform {
    /// The point in local coordinates that scaling and rotation are about.
    pub anchor: Animatable<Vec2>,
    /// Where the anchor lands in the parent's coordinates, in pixels.
    pub position: Animatable<Vec2>,
    /// The scale factors along `x` and `y`; 1 is unscaled.
    pub scale: Animatable<Vec2>,
    /// The rotation in degrees, clockwise.
    pub rotation: Animatable<f64>,
}

/// A two-dimensional point or vector.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Vec2 {
    /// The horizontal component.
    pub x: f64,
    /// The vertical component.
    pub y: f64,
}

/// A width and a height in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Size {
    /// The horizontal extent.
    pub width: f64,
    /// The vertical extent.
    pub height: f64,
}

/// An sRGB color with straight (not premultiplied) alpha; each channel runs
/// from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Color {
    /// The red channel.
    pub r: f64,
    /// The green channel.
    pub g: f64,
    /// The blue channel.
    pub b: f64,
    /// The alpha channel: 0 is transparent, 1 is opaque.
    pub a: f64,
}

/// A rectangular clip, optionally with rounded corners, in the node's local
/// coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    /// The top-left corner of the clip rectangle.
    pub origin: Vec2,
    /// The size of the clip rectangle.
    pub size: Size,
    /// The corner radius in pixels; 0 gives square corners.
    pub corner_radius: f64,
}

/// Repetition of a node's local timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Repeat {
    /// The length of one cycle of the local timeline, in seconds.
    pub period: Duration,
    /// How many cycles are played.
    pub count: u32,
}

/// A half-open time interval `[start, end)` in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimeInterval {
    /// The first instant inside the interval.
    pub start: Timestamp,
    /// The first instant after the interval.
    pub end: Timestamp,
}

/// A property value that is either constant or keyframed.
///
/// Written as `{"static": value}` or `{"keyframes": [...]}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "Animatable_{T}")]
pub enum Animatable<T> {
    /// The same value at every time.
    Static(T),
    /// Values at given times, in increasing time order.
    Keyframes(Vec<Keyframe<T>>),
}

/// A value at one point of a node's local timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Keyframe_{T}")]
pub struct Keyframe<T> {
    /// The local time of the keyframe in seconds.
    pub time: Timestamp,
    /// The value at that time.
    pub value: T,
    /// How the value moves from this keyframe to the next one.
    pub easing: Easing,
}

/// How a value moves from one keyframe to the next.
///
/// Written as `"linear"`, `"step"` or
/// `{"cubic_bezier": {"x1": .., "y1": .., "x2": .., "y2": ..}}`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Easing {
    /// Straight-line interpolation.
    Linear,
    /// Holds the value until the next keyframe.
    Step,
    /// A CSS-style cubic Bezier timing curve from (0, 0) to (1, 1) with the
    /// two given control points.
    CubicBezier {
        /// The `x` of the first control point.
        x1: f64,
        /// The `y` of the first control point.
        y1: f64,
        /// The `x` of the second control point.
        x2: f64,
        /// The `y` of the second control point.
        y2: f64,
    },
}

/// The kind of a node and its kind-specific data.
///
/// Written as an object whose `kind` member names the variant, next to the
/// variant's own members, for example `{"kind": "group", "children": []}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NodeContent {
    /// A container of child nodes.
    Group(Group),
    /// A rectangle.
    Rect(Rect),
    /// A rectangle with rounded corners.
    RoundedRect(RoundedRect),
    /// An ellipse.
    Ellipse(Ellipse),
    /// An arbitrary outline made of path commands.
    Path(Path),
    /// A line of text.
    Text(Text),
    /// A raster image asset.
    Image(Image),
    /// An instance of another composition.
    Composition(CompositionRef),
}

impl NodeContent {
    /// The kind as written in the `kind` member, such as `rounded_rect`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Group(_) => "group",
            Self::Rect(_) => "rect",
            Self::RoundedRect(_) => "rounded_rect",
            Self::Ellipse(_) => "ellipse",
            Self::Path(_) => "path",
            Self::Text(_) => "text",
            Self::Image(_) => "image",
            Self::Composition(_) => "composition",
        }
    }
}

/// The data of a `group` node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// The child nodes, back to front, placed in the group's coordinates.
    pub children: Vec<Node>,
}

/// The data of a `rect` node: a rectangle from the local origin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    /// The size of the rectangle.
    pub size: Animatable<Size>,
    /// The fill color, or `null` for no fill.
    #[serde(deserialize_with = "Option::deserialize")]
    pub fill: Option<Animatable<Color>>,
    /// The outline, or `null` for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub stroke: Option<Stroke>,
}

/// The data of a `rounded_rect` node: a rectangle from the local origin with
/// rounded corners.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoundedRect {
    /// The size of the rectangle.
    pub size: Animatable<Size>,
    /// The corner radius in pixels.
    pub corner_radius: Animatable<f64>,
    /// The fill color, or `null` for no fill.
    #[serde(deserialize_with = "Option::deserialize")]
    pub fill: Option<Animatable<Color>>,
    /// The outline, or `null` for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub stroke: Option<Stroke>,
}

/// The data of an `ellipse` node: the ellipse inscribed in a box from the
/// local origin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ellipse {
    /// The size of the bounding box.
    pub size: Animatable<Size>,
    /// The fill color, or `null` for no fill.
    #[serde(deserialize_with = "Option::deserialize")]
    pub fill: Option<Animatable<Color>>,
    /// The outline, or `null` for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub stroke: Option<Stroke>,
}

/// The data of a `path` node: an outline in local coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Path {
    /// The commands that draw the outline, in order.
    pub commands: Vec<PathCommand>,
    /// The fill color, or `null` for no fill.
    #[serde(deserialize_with = "Option::deserialize")]
    pub fill: Option<Animatable<Color>>,
    /// The outline, or `null` for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub stroke: Option<Stroke>,
}

/// One drawing command of a [`Path`].
///
/// Written as `"close"` or as an object with one member naming the command,
/// for example `{"line_to": {"x": 10.0, "y": 0.0}}`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PathCommand {
    /// Starts a new subpath at the point.
    MoveTo(Vec2),
    /// A straight line to the point.
    LineTo(Vec2),
    /// A quadratic Bezier curve.
    QuadTo {
        /// The control point.
        control: Vec2,
        /// The end point.
        to: Vec2,
    },
    /// A cubic Bezier curve.
    CubicTo {
        /// The first control point.
        control1: Vec2,
        /// The second control point.
        control2: Vec2,
        /// The end point.
        to: Vec2,
    },
    /// A straight line back to the start of the current subpath.
    Close,
}

/// An outline drawn along a shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    /// The stroke color.
    pub color: Animatable<Color>,
    /// The stroke width in pixels.
    pub width: Animatable<f64>,
}

/// The data of a `text` node: one line of text whose top-left corner is at
/// the local origin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Text {
    /// The text to show.
    pub text: String,
    /// The id of a `font` asset, or `null` for the built-in font.
    #[serde(deserialize_with = "Option::deserialize")]
    pub font: Option<String>,
    /// The weight of the built-in font. A font asset decides its own weight,
    /// so with a font asset this must be `regular`.
    pub font_weight: FontWeight,
    /// The font size in pixels.
    pub font_size: Animatable<f64>,
    /// Extra space added after every character, in pixels in the node's
    /// local units: positive widens the line, negative tightens it, and `0`
    /// is the font's default layout.
    pub letter_spacing: Animatable<f64>,
    /// The text color.
    pub color: Animatable<Color>,
}

/// The weight of the built-in font of a `text` node.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FontWeight {
    /// The regular weight of the bundled Inter.
    Regular,
    /// The semibold weight of the bundled Inter.
    Semibold,
}

/// The data of an `image` node: an image asset drawn from the local origin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Image {
    /// The id of an `image` asset.
    pub asset: String,
    /// The size the image is drawn at.
    pub size: Animatable<Size>,
}

/// The data of a `composition` node: another composition drawn from the
/// local origin, its timeline running on the node's local timeline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompositionRef {
    /// The id of the composition to show.
    pub composition: String,
}
