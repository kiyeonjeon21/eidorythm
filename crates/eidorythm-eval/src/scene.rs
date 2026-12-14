//! The result of evaluating a composition at one time.
//!
//! Every type serializes to JSON with its members in declaration order and
//! no maps, so equal scenes always serialize to the same bytes.
//! Times serialize as exact rational strings such as `"5/4"`, and optional
//! values as `null`, except a node's name, which is left out when absent.

use eidorythm_scene::{Clip, Color, FontWeight, PathCommand, Size, Vec2};
use eidorythm_time::Timestamp;
use serde::Serialize;

/// A composition evaluated at one time: every node it draws, flattened into
/// one back-to-front list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EvaluatedScene {
    /// The id of the evaluated composition.
    pub composition: String,
    /// The time the composition was evaluated at, on its own timeline.
    pub time: Timestamp,
    /// The canvas width in pixels.
    pub width: u32,
    /// The canvas height in pixels.
    pub height: u32,
    /// Every node, back to front: depth first in document order, each node
    /// before its children and a `composition` node before the content of the
    /// composition it places.
    /// Hidden nodes are included with [`EvaluatedNode::visible`] false.
    pub nodes: Vec<EvaluatedNode>,
}

/// One node at the evaluated time.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EvaluatedNode {
    /// The id of the node.
    pub id: String,
    /// The human-readable name of the node, or `None` when it has none; left
    /// out of the JSON when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The ids of the `composition` nodes this node was reached through,
    /// outermost first; empty for a node of the evaluated composition itself.
    ///
    /// A composition placed twice yields its nodes twice, told apart by this
    /// path.
    pub instance_path: Vec<String>,
    /// The index of the node in [`EvaluatedScene::nodes`]: later nodes are
    /// drawn over earlier ones.
    pub draw_order: usize,
    /// The nesting depth of the node: 1 for a top-level node of the evaluated
    /// composition, its parent's depth plus 1 otherwise, counting through
    /// `composition` nodes (the content of a placed composition is one deeper
    /// than the `composition` node that places it).
    ///
    /// The descendants of a node are exactly the nodes that follow it with a
    /// larger depth, up to the first following node whose depth is at most
    /// its own.
    pub depth: usize,
    /// Whether the node is shown: its own visibility intervals contain its
    /// parent's time, every ancestor is shown, and every enclosing nested
    /// composition is within its range.
    pub visible: bool,
    /// The node's own opacity times the opacity of every ancestor, including
    /// the `composition` nodes it was reached through.
    pub opacity: f64,
    /// The node's local time, after its time offset and repetition; its
    /// keyframes, its children and a nested composition are evaluated at this
    /// time.
    pub local_time: Timestamp,
    /// The resolved anchor in local coordinates.
    pub anchor: Vec2,
    /// The resolved position in the parent's coordinates.
    pub position: Vec2,
    /// The resolved scale factors.
    pub scale: Vec2,
    /// The resolved rotation in degrees, clockwise.
    pub rotation: f64,
    /// The affine transform from the node's local coordinates to the canvas
    /// of the evaluated composition, as `[a, b, c, d, e, f]` with
    /// `x' = a * x + c * y + e` and `y' = b * x + d * y + f`.
    pub transform: [f64; 6],
    /// The clip shape in local coordinates, as stored, or `None`.
    pub clip: Option<Clip>,
    /// The kind of the node and its resolved kind-specific values, written
    /// into the node object next to a `kind` member.
    #[serde(flatten)]
    pub content: EvaluatedContent,
}

/// The kind of an evaluated node and its kind-specific values.
///
/// Serialized like the `content` of a node in a `.eido` document, with a
/// `kind` member naming the variant.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EvaluatedContent {
    /// A container; its children follow it in the scene.
    Group,
    /// A rectangle from the local origin.
    Rect(EvaluatedShape),
    /// A rectangle with rounded corners from the local origin.
    RoundedRect(EvaluatedRoundedRect),
    /// The ellipse inscribed in a box from the local origin.
    Ellipse(EvaluatedShape),
    /// An outline made of path commands.
    Path(EvaluatedPath),
    /// A line of text.
    Text(EvaluatedText),
    /// A raster image asset.
    Image(EvaluatedImage),
    /// An instance of another composition; its content follows it in the
    /// scene.
    Composition(EvaluatedInstance),
}

/// The values of a `rect` or `ellipse` node.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EvaluatedShape {
    /// The size of the rectangle or of the ellipse's bounding box.
    pub size: Size,
    /// The fill color, or `None` for no fill.
    pub fill: Option<Color>,
    /// The outline, or `None` for none.
    pub stroke: Option<EvaluatedStroke>,
}

/// The values of a `rounded_rect` node.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EvaluatedRoundedRect {
    /// The size of the rectangle.
    pub size: Size,
    /// The corner radius in pixels.
    pub corner_radius: f64,
    /// The fill color, or `None` for no fill.
    pub fill: Option<Color>,
    /// The outline, or `None` for none.
    pub stroke: Option<EvaluatedStroke>,
}

/// The values of a `path` node.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EvaluatedPath {
    /// The path commands, as stored.
    pub commands: Vec<PathCommand>,
    /// The fill color, or `None` for no fill.
    pub fill: Option<Color>,
    /// The outline, or `None` for none.
    pub stroke: Option<EvaluatedStroke>,
}

/// A resolved outline.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct EvaluatedStroke {
    /// The stroke color.
    pub color: Color,
    /// The stroke width in pixels.
    pub width: f64,
}

/// The values of a `text` node.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EvaluatedText {
    /// The text, as stored.
    pub text: String,
    /// The id of the font asset, or `None` for the built-in font.
    pub font: Option<String>,
    /// The weight of the built-in font; always regular with a font asset.
    pub font_weight: FontWeight,
    /// The font size in pixels.
    pub font_size: f64,
    /// The extra space after every character in pixels: positive widens the
    /// line, negative tightens it.
    pub letter_spacing: f64,
    /// The text color.
    pub color: Color,
}

/// The values of an `image` node.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EvaluatedImage {
    /// The id of the image asset.
    pub asset: String,
    /// The size the image is drawn at.
    pub size: Size,
}

/// The values of a `composition` node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EvaluatedInstance {
    /// The id of the placed composition.
    pub composition: String,
}
