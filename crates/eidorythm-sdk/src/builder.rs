//! Building projects in code: [`ProjectBuilder`] for the project, its assets
//! and compositions, and [`NodeBuilder`] for nodes.
//!
//! Builders never panic on what they are given. A setter that does not apply
//! to a node's kind, or a node added under a parent that does not exist, is
//! recorded and reported by [`ProjectBuilder::build`] together with every
//! problem [`eidorythm_scene::validate`] finds.

use eidorythm_scene::{
    Animatable, Asset, AssetKind, Clip, Color, Composition, CompositionRef, Diagnostic, Easing,
    Ellipse, ErrorCode, FORMAT_VERSION, FontWeight, Group, Image, Keyframe, Node, NodeContent,
    PathCommand, Project, Rect, Repeat, RoundedRect, Size, Stroke, Text, TimeInterval, Vec2,
    validate,
};
use eidorythm_time::{Duration, FrameRate, Timestamp};

use crate::inspect::find_node_mut;

/// A value a builder setter accepts for a property of type `T`: either one
/// value, which makes the property static, or an [`Animatable`], such as the
/// keyframes [`animate`] builds.
///
/// Points and sizes can also be given as `(f64, f64)` pairs.
pub trait IntoAnimatable<T> {
    /// The property value.
    fn into_animatable(self) -> Animatable<T>;
}

impl<T> IntoAnimatable<T> for Animatable<T> {
    fn into_animatable(self) -> Self {
        self
    }
}

impl IntoAnimatable<f64> for f64 {
    fn into_animatable(self) -> Animatable<f64> {
        Animatable::Static(self)
    }
}

impl IntoAnimatable<Vec2> for Vec2 {
    fn into_animatable(self) -> Animatable<Vec2> {
        Animatable::Static(self)
    }
}

impl IntoAnimatable<Vec2> for (f64, f64) {
    fn into_animatable(self) -> Animatable<Vec2> {
        Animatable::Static(vec2(self.0, self.1))
    }
}

impl IntoAnimatable<Size> for Size {
    fn into_animatable(self) -> Animatable<Size> {
        Animatable::Static(self)
    }
}

impl IntoAnimatable<Size> for (f64, f64) {
    fn into_animatable(self) -> Animatable<Size> {
        Animatable::Static(size(self.0, self.1))
    }
}

impl IntoAnimatable<Color> for Color {
    fn into_animatable(self) -> Animatable<Color> {
        Animatable::Static(self)
    }
}

/// A keyframed property from `(time, value, easing)` triples, in the order
/// given.
///
/// Times are exact [`Timestamp`]s on the node's local timeline, and each
/// easing says how the value moves from its keyframe to the next one. The
/// keyframes are kept as given: keyframes out of time order, two at the same
/// time or an empty list are reported by [`ProjectBuilder::build`].
///
/// ```
/// use eidorythm_sdk::{Animatable, Easing, Timestamp, animate};
///
/// let opacity = animate([
///     (Timestamp::ZERO, 0.0, Easing::Linear),
///     (Timestamp::from_secs(1), 1.0, Easing::Step),
/// ]);
/// assert!(matches!(opacity, Animatable::Keyframes(keyframes) if keyframes.len() == 2));
/// ```
pub fn animate<T>(keyframes: impl IntoIterator<Item = (Timestamp, T, Easing)>) -> Animatable<T> {
    Animatable::Keyframes(
        keyframes
            .into_iter()
            .map(|(time, value, easing)| Keyframe {
                time,
                value,
                easing,
            })
            .collect(),
    )
}

/// The point `(x, y)`.
#[must_use]
pub const fn vec2(x: f64, y: f64) -> Vec2 {
    Vec2 { x, y }
}

/// The size `width` x `height`.
#[must_use]
pub const fn size(width: f64, height: f64) -> Size {
    Size { width, height }
}

/// The opaque sRGB color `(r, g, b)`, each channel from 0 to 1.
#[must_use]
pub const fn rgb(r: f64, g: f64, b: f64) -> Color {
    Color { r, g, b, a: 1.0 }
}

/// The sRGB color `(r, g, b)` with straight alpha `a`, each from 0 to 1.
#[must_use]
pub const fn rgba(r: f64, g: f64, b: f64, a: f64) -> Color {
    Color { r, g, b, a }
}

/// The fill and text color nodes get unless told otherwise: opaque white.
const WHITE: Color = rgb(1.0, 1.0, 1.0);

/// Builds a [`Project`]: assets, compositions and the nodes inside them.
///
/// The project starts at the current format version and revision 0, with
/// no assets and no compositions. Methods take and return the builder, so
/// calls chain; [`ProjectBuilder::build`] checks the result.
///
/// ```
/// use eidorythm_sdk::{Duration, FrameRate, NodeBuilder, ProjectBuilder, rgb};
///
/// let project = ProjectBuilder::new()
///     .composition("main", 320, 180, FrameRate::FPS_30, Duration::from_secs(2))
///     .node("main", NodeBuilder::group("card").position((40.0, 40.0)))
///     .node("card", NodeBuilder::rect("panel", (240.0, 100.0)).fill(rgb(0.2, 0.3, 0.8)))
///     .build()
///     .map_err(|errors| errors[0].clone())?;
/// assert_eq!(project.revision, 0);
/// assert_eq!(project.compositions[0].nodes[0].id, "card");
/// # Ok::<(), eidorythm_sdk::Diagnostic>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectBuilder {
    project: Project,
    errors: Vec<Diagnostic>,
}

impl Default for ProjectBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectBuilder {
    /// An empty project at revision 0.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            project: Project {
                version: FORMAT_VERSION,
                revision: 0,
                assets: Vec::new(),
                compositions: Vec::new(),
            },
            errors: Vec::new(),
        }
    }

    /// Adds an asset: a file of `kind` at `path`, relative to the directory
    /// the project file will be in, with `/` as the separator.
    #[must_use]
    pub fn asset(
        mut self,
        id: impl Into<String>,
        kind: AssetKind,
        path: impl Into<String>,
    ) -> Self {
        self.project.assets.push(Asset {
            id: id.into(),
            kind,
            path: path.into(),
        });
        self
    }

    /// Adds an image asset, for `image` nodes.
    #[must_use]
    pub fn image_asset(self, id: impl Into<String>, path: impl Into<String>) -> Self {
        self.asset(id, AssetKind::Image, path)
    }

    /// Adds a font asset, for `text` nodes.
    #[must_use]
    pub fn font_asset(self, id: impl Into<String>, path: impl Into<String>) -> Self {
        self.asset(id, AssetKind::Font, path)
    }

    /// Adds an empty composition: a `width` x `height` canvas whose timeline
    /// runs at `frame_rate` for `duration`.
    #[must_use]
    pub fn composition(
        mut self,
        id: impl Into<String>,
        width: u32,
        height: u32,
        frame_rate: FrameRate,
        duration: Duration,
    ) -> Self {
        self.project.compositions.push(Composition {
            id: id.into(),
            width,
            height,
            frame_rate,
            duration,
            nodes: Vec::new(),
        });
        self
    }

    /// Adds `node` in front of the nodes already under `parent`: the
    /// composition or `group` node with that id, which must have been added
    /// before.
    ///
    /// A parent that does not exist (`unknown_node`), is a node of another
    /// kind than `group` (`wrong_node_kind`) or names both a composition and
    /// a node (`invalid_target`) is reported by [`ProjectBuilder::build`],
    /// and the node is left out.
    #[must_use]
    pub fn node(mut self, parent: &str, node: impl Into<NodeBuilder>) -> Self {
        let NodeBuilder { node, errors } = node.into();
        self.errors.extend(errors);
        if let Err(diagnostic) = self.insert(parent, node) {
            self.errors.push(diagnostic);
        }
        self
    }

    /// Places `node` last among the nodes of `parent`.
    fn insert(&mut self, parent: &str, node: Node) -> Result<(), Diagnostic> {
        let id = node.id.clone();
        let unplaced = |code, message: String| {
            let mut diagnostic = Diagnostic::new(code, "", message);
            diagnostic.node_id = Some(id.clone());
            diagnostic
        };
        let composition = self
            .project
            .compositions
            .iter()
            .position(|composition| composition.id == parent);
        let group = find_node_mut(&mut self.project, parent);
        match (composition, group) {
            (Some(_), Some(_)) => Err(unplaced(
                ErrorCode::InvalidTarget,
                format!(
                    "cannot add node {id:?}: the parent id {parent:?} names both a composition and a node"
                ),
            )),
            (None, Some(group)) => match &mut group.content {
                NodeContent::Group(content) => {
                    content.children.push(node);
                    Ok(())
                }
                other => {
                    let kind = other.kind();
                    Err(unplaced(
                        ErrorCode::WrongNodeKind,
                        format!(
                            "cannot add node {id:?} under {parent:?}, which is a {kind} node; only compositions and group nodes hold nodes"
                        ),
                    ))
                }
            },
            (Some(index), None) => {
                if let Some(composition) = self.project.compositions.get_mut(index) {
                    composition.nodes.push(node);
                }
                Ok(())
            }
            (None, None) => Err(unplaced(
                ErrorCode::UnknownNode,
                format!("cannot add node {id:?}: no composition or node has the id {parent:?}"),
            )),
        }
    }

    /// Checks the project and returns it.
    ///
    /// # Errors
    ///
    /// Returns every problem found: first the setters and node additions the
    /// builders could not apply, in the order they were made, then every
    /// diagnostic of [`eidorythm_scene::validate`], such as `duplicate_id`
    /// or `keyframes_unsorted`.
    pub fn build(self) -> Result<Project, Vec<Diagnostic>> {
        let mut errors = self.errors;
        errors.extend(validate(&self.project));
        if errors.is_empty() {
            Ok(self.project)
        } else {
            Err(errors)
        }
    }
}

/// Builds one [`Node`], made by one constructor per node kind.
///
/// A new node has an identity transform, opacity 1, no clip, no time
/// offset, no repetition and is always visible. Shapes are filled opaque
/// white without a stroke, and text is opaque white in the built-in font at
/// the regular weight with no extra letter spacing.
///
/// Setters chain. Those of a property that has keyframes in the format
/// accept either one value or the keyframes [`animate`] builds (see
/// [`IntoAnimatable`]). A setter that does not apply to the node's kind,
/// such as [`NodeBuilder::fill`] on a text node, changes nothing and is
/// reported as `wrong_node_kind` when the node is built.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeBuilder {
    node: Node,
    errors: Vec<Diagnostic>,
}

impl From<Node> for NodeBuilder {
    fn from(node: Node) -> Self {
        Self {
            node,
            errors: Vec::new(),
        }
    }
}

impl NodeBuilder {
    fn new(id: impl Into<String>, content: NodeContent) -> Self {
        Node::new(id, content).into()
    }

    /// A `group` node without children.
    #[must_use]
    pub fn group(id: impl Into<String>) -> Self {
        Self::new(
            id,
            NodeContent::Group(Group {
                children: Vec::new(),
            }),
        )
    }

    /// A `rect` node: a rectangle of `size` from the local origin.
    #[must_use]
    pub fn rect(id: impl Into<String>, size: impl IntoAnimatable<Size>) -> Self {
        Self::new(
            id,
            NodeContent::Rect(Rect {
                size: size.into_animatable(),
                fill: Some(Animatable::Static(WHITE)),
                stroke: None,
            }),
        )
    }

    /// A `rounded_rect` node: a rectangle of `size` from the local origin
    /// with corners of radius `corner_radius`.
    #[must_use]
    pub fn rounded_rect(
        id: impl Into<String>,
        size: impl IntoAnimatable<Size>,
        corner_radius: impl IntoAnimatable<f64>,
    ) -> Self {
        Self::new(
            id,
            NodeContent::RoundedRect(RoundedRect {
                size: size.into_animatable(),
                corner_radius: corner_radius.into_animatable(),
                fill: Some(Animatable::Static(WHITE)),
                stroke: None,
            }),
        )
    }

    /// An `ellipse` node: the ellipse inscribed in a box of `size` from the
    /// local origin.
    #[must_use]
    pub fn ellipse(id: impl Into<String>, size: impl IntoAnimatable<Size>) -> Self {
        Self::new(
            id,
            NodeContent::Ellipse(Ellipse {
                size: size.into_animatable(),
                fill: Some(Animatable::Static(WHITE)),
                stroke: None,
            }),
        )
    }

    /// A `path` node drawing `commands` in local coordinates.
    #[must_use]
    pub fn path(id: impl Into<String>, commands: impl IntoIterator<Item = PathCommand>) -> Self {
        Self::new(
            id,
            NodeContent::Path(eidorythm_scene::Path {
                commands: commands.into_iter().collect(),
                fill: Some(Animatable::Static(WHITE)),
                stroke: None,
            }),
        )
    }

    /// A `text` node showing one line of `text` at `font_size` pixels, its
    /// top-left corner at the local origin.
    #[must_use]
    pub fn text(
        id: impl Into<String>,
        text: impl Into<String>,
        font_size: impl IntoAnimatable<f64>,
    ) -> Self {
        Self::new(
            id,
            NodeContent::Text(Text {
                text: text.into(),
                font: None,
                font_weight: FontWeight::Regular,
                font_size: font_size.into_animatable(),
                letter_spacing: Animatable::Static(0.0),
                color: Animatable::Static(WHITE),
            }),
        )
    }

    /// An `image` node drawing the image asset `asset` at `size` from the
    /// local origin.
    #[must_use]
    pub fn image(
        id: impl Into<String>,
        asset: impl Into<String>,
        size: impl IntoAnimatable<Size>,
    ) -> Self {
        Self::new(
            id,
            NodeContent::Image(Image {
                asset: asset.into(),
                size: size.into_animatable(),
            }),
        )
    }

    /// A `composition` node showing the composition `composition` from the
    /// local origin, its timeline running on the node's local timeline.
    #[must_use]
    pub fn composition(id: impl Into<String>, composition: impl Into<String>) -> Self {
        Self::new(
            id,
            NodeContent::Composition(CompositionRef {
                composition: composition.into(),
            }),
        )
    }

    /// The id of the node.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.node.id
    }

    /// The node, or the setters that could not be applied.
    ///
    /// # Errors
    ///
    /// Returns a `wrong_node_kind` diagnostic for every setter that does not
    /// apply to the node's kind, here or in a child. Project-level rules,
    /// such as unique ids, are checked by [`ProjectBuilder::build`].
    pub fn build(self) -> Result<Node, Vec<Diagnostic>> {
        if self.errors.is_empty() {
            Ok(self.node)
        } else {
            Err(self.errors)
        }
    }

    /// Records that `setter` does not apply to this node's kind.
    fn not_for_kind(mut self, setter: &str, applies_to: &str) -> Self {
        let kind = self.node.content.kind();
        let mut diagnostic = Diagnostic::new(
            ErrorCode::WrongNodeKind,
            "",
            format!(
                "`{setter}` does not apply to node {:?}, which is a {kind} node; it applies to {applies_to}",
                self.node.id
            ),
        );
        diagnostic.node_id = Some(self.node.id.clone());
        self.errors.push(diagnostic);
        self
    }

    /// A human-readable name for the node, separate from its id; it must be
    /// non-empty, free of control characters and at most
    /// [`eidorythm_scene::MAX_NAME_LENGTH`] characters long.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.node.name = Some(name.into());
        self
    }

    /// Where the anchor lands in the parent's coordinates, in pixels.
    #[must_use]
    pub fn position(mut self, position: impl IntoAnimatable<Vec2>) -> Self {
        self.node.transform.position = position.into_animatable();
        self
    }

    /// The point in local coordinates that scaling and rotation are about.
    #[must_use]
    pub fn anchor(mut self, anchor: impl IntoAnimatable<Vec2>) -> Self {
        self.node.transform.anchor = anchor.into_animatable();
        self
    }

    /// The scale factors along `x` and `y`; 1 is unscaled.
    #[must_use]
    pub fn scale(mut self, scale: impl IntoAnimatable<Vec2>) -> Self {
        self.node.transform.scale = scale.into_animatable();
        self
    }

    /// The clockwise rotation in degrees.
    #[must_use]
    pub fn rotation(mut self, degrees: impl IntoAnimatable<f64>) -> Self {
        self.node.transform.rotation = degrees.into_animatable();
        self
    }

    /// The opacity of the node and its children, from 0 to 1.
    #[must_use]
    pub fn opacity(mut self, opacity: impl IntoAnimatable<f64>) -> Self {
        self.node.opacity = opacity.into_animatable();
        self
    }

    /// Clips the node and its children to the rectangle at `origin` of
    /// `size`, in local coordinates, with corners of radius
    /// `corner_radius`.
    #[must_use]
    pub const fn clip(mut self, origin: Vec2, size: Size, corner_radius: f64) -> Self {
        self.node.clip = Some(Clip {
            origin,
            size,
            corner_radius,
        });
        self
    }

    /// Where the node's local timeline starts on its parent's timeline.
    #[must_use]
    pub const fn time_offset(mut self, offset: Duration) -> Self {
        self.node.time_offset = offset;
        self
    }

    /// Plays `count` cycles of the first `period` of the node's local
    /// timeline.
    #[must_use]
    pub const fn repeat(mut self, period: Duration, count: u32) -> Self {
        self.node.repeat = Some(Repeat { period, count });
        self
    }

    /// Adds the parent-time interval from `start` up to but not including
    /// `end` to the times the node is shown. A node without intervals is
    /// always shown.
    #[must_use]
    pub fn visible(mut self, start: Timestamp, end: Timestamp) -> Self {
        self.node.visibility.push(TimeInterval { start, end });
        self
    }

    /// Adds `child` in front of the children of this `group` node.
    #[must_use]
    pub fn child(mut self, child: impl Into<Self>) -> Self {
        let Self { node, errors } = child.into();
        self.errors.extend(errors);
        if let NodeContent::Group(group) = &mut self.node.content {
            group.children.push(node);
            self
        } else {
            self.not_for_kind("child", "group nodes")
        }
    }

    /// The size of a `rect`, `rounded_rect`, `ellipse` or `image` node.
    #[must_use]
    pub fn size(mut self, size: impl IntoAnimatable<Size>) -> Self {
        let size = size.into_animatable();
        match &mut self.node.content {
            NodeContent::Rect(Rect { size: slot, .. })
            | NodeContent::RoundedRect(RoundedRect { size: slot, .. })
            | NodeContent::Ellipse(Ellipse { size: slot, .. })
            | NodeContent::Image(Image { size: slot, .. }) => {
                *slot = size;
                self
            }
            _ => self.not_for_kind("size", "rect, rounded_rect, ellipse and image nodes"),
        }
    }

    /// The corner radius of a `rounded_rect` node, in pixels.
    #[must_use]
    pub fn corner_radius(mut self, radius: impl IntoAnimatable<f64>) -> Self {
        if let NodeContent::RoundedRect(content) = &mut self.node.content {
            content.corner_radius = radius.into_animatable();
            self
        } else {
            self.not_for_kind("corner_radius", "rounded_rect nodes")
        }
    }

    /// The fill slot of a shape, if the node is one.
    fn fill_slot(&mut self) -> Option<&mut Option<Animatable<Color>>> {
        match &mut self.node.content {
            NodeContent::Rect(Rect { fill, .. })
            | NodeContent::RoundedRect(RoundedRect { fill, .. })
            | NodeContent::Ellipse(Ellipse { fill, .. })
            | NodeContent::Path(eidorythm_scene::Path { fill, .. }) => Some(fill),
            _ => None,
        }
    }

    /// The stroke slot of a shape, if the node is one.
    fn stroke_slot(&mut self) -> Option<&mut Option<Stroke>> {
        match &mut self.node.content {
            NodeContent::Rect(Rect { stroke, .. })
            | NodeContent::RoundedRect(RoundedRect { stroke, .. })
            | NodeContent::Ellipse(Ellipse { stroke, .. })
            | NodeContent::Path(eidorythm_scene::Path { stroke, .. }) => Some(stroke),
            _ => None,
        }
    }

    /// The fill color of a `rect`, `rounded_rect`, `ellipse` or `path`
    /// node.
    #[must_use]
    pub fn fill(mut self, color: impl IntoAnimatable<Color>) -> Self {
        if let Some(fill) = self.fill_slot() {
            *fill = Some(color.into_animatable());
            self
        } else {
            self.not_for_kind("fill", "rect, rounded_rect, ellipse and path nodes")
        }
    }

    /// Removes the fill of a `rect`, `rounded_rect`, `ellipse` or `path`
    /// node, leaving only its stroke, if any.
    #[must_use]
    pub fn no_fill(mut self) -> Self {
        if let Some(fill) = self.fill_slot() {
            *fill = None;
            self
        } else {
            self.not_for_kind("no_fill", "rect, rounded_rect, ellipse and path nodes")
        }
    }

    /// Outlines a `rect`, `rounded_rect`, `ellipse` or `path` node in
    /// `color`, `width` pixels wide.
    #[must_use]
    pub fn stroke(
        mut self,
        color: impl IntoAnimatable<Color>,
        width: impl IntoAnimatable<f64>,
    ) -> Self {
        if let Some(stroke) = self.stroke_slot() {
            *stroke = Some(Stroke {
                color: color.into_animatable(),
                width: width.into_animatable(),
            });
            self
        } else {
            self.not_for_kind("stroke", "rect, rounded_rect, ellipse and path nodes")
        }
    }

    /// The text content of a `text` node, if the node is one.
    fn text_content(&mut self) -> Option<&mut Text> {
        match &mut self.node.content {
            NodeContent::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Draws a `text` node in the font asset `asset` instead of the built-in
    /// font.
    #[must_use]
    pub fn font(mut self, asset: impl Into<String>) -> Self {
        if let Some(text) = self.text_content() {
            text.font = Some(asset.into());
            self
        } else {
            self.not_for_kind("font", "text nodes")
        }
    }

    /// The weight of the built-in font of a `text` node.
    #[must_use]
    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        if let Some(text) = self.text_content() {
            text.font_weight = weight;
            self
        } else {
            self.not_for_kind("font_weight", "text nodes")
        }
    }

    /// The font size of a `text` node, in pixels.
    #[must_use]
    pub fn font_size(mut self, font_size: impl IntoAnimatable<f64>) -> Self {
        if let Some(text) = self.text_content() {
            text.font_size = font_size.into_animatable();
            self
        } else {
            self.not_for_kind("font_size", "text nodes")
        }
    }

    /// Extra space after every character of a `text` node, in pixels.
    #[must_use]
    pub fn letter_spacing(mut self, spacing: impl IntoAnimatable<f64>) -> Self {
        if let Some(text) = self.text_content() {
            text.letter_spacing = spacing.into_animatable();
            self
        } else {
            self.not_for_kind("letter_spacing", "text nodes")
        }
    }

    /// The color of a `text` node. Shapes take [`NodeBuilder::fill`].
    #[must_use]
    pub fn color(mut self, color: impl IntoAnimatable<Color>) -> Self {
        if let Some(text) = self.text_content() {
            text.color = color.into_animatable();
            self
        } else {
            self.not_for_kind("color", "text nodes; shapes take `fill`")
        }
    }
}
