//! Lowering an [`EvaluatedScene`] to a [`DrawList`]; [`lower`] states the
//! rules.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;

use eidorythm_eval::{EvaluatedContent, EvaluatedNode, EvaluatedScene, EvaluatedStroke};
use eidorythm_scene::{Clip, FontWeight, PathCommand, Size};

use crate::assets::Assets;
use crate::draw::{Affine, Color, DrawCommand, DrawList, PathElement, Rect, Shape};
use crate::renderer::{MAX_DIMENSION, MAX_PIXELS, is_valid_size};
use crate::text::{TextError, TextShaper};

/// An error from [`lower`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LowerError {
    /// The requested output size is zero, has a side larger than
    /// [`MAX_DIMENSION`] or more than [`MAX_PIXELS`] pixels.
    InvalidSize {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
    /// A drawn `image` node refers to an asset that is not in the
    /// [`Assets`].
    MissingImage {
        /// The id of the node.
        node_id: String,
        /// The id of the asset.
        asset: String,
    },
    /// A drawn `text` node refers to a font asset that is not in the
    /// [`Assets`].
    MissingFont {
        /// The id of the node.
        node_id: String,
        /// The id of the asset.
        asset: String,
    },
    /// Shaping the text of a drawn `text` node failed for a reason other than
    /// the text having no glyphs.
    Text {
        /// The id of the node.
        node_id: String,
        /// Why shaping failed.
        error: TextError,
    },
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSize { width, height } => write!(
                f,
                "invalid render size {width}x{height}: each side must be between 1 and {MAX_DIMENSION} pixels, with at most {MAX_PIXELS} pixels in total"
            ),
            Self::MissingImage { node_id, asset } => write!(
                f,
                "node {node_id:?} draws image asset {asset:?}, which is not loaded"
            ),
            Self::MissingFont { node_id, asset } => write!(
                f,
                "node {node_id:?} uses font asset {asset:?}, which is not loaded"
            ),
            Self::Text { node_id, error } => {
                write!(f, "cannot shape the text of node {node_id:?}: {error}")
            }
        }
    }
}

impl std::error::Error for LowerError {}

/// Turns `scene` into the draw list of a `width` x `height` image, using the
/// images and fonts in `assets`.
///
/// The scene's canvas is scaled to the requested size, so a 1920 x 1080 scene
/// lowered at 960 x 540 draws everything at half size. The function is pure:
/// it reads no file, clock or random source, so the same scene, assets and
/// size always give the same list.
///
/// The rules:
///
/// - The output scale, from the scene's canvas to the requested size, is
///   applied after every node's own transform.
/// - Nodes are drawn in list order, so later nodes cover earlier ones.
/// - A hidden node, a node with opacity 0 and a node whose transform has
///   determinant 0 or is not finite draw nothing, and their clip is not
///   pushed. Hiding, opacity and degenerate transforms are inherited, so their
///   descendants draw nothing either.
/// - Each drawn item multiplies its alpha by the node's accumulated opacity;
///   there is no isolated group layer.
/// - A shape is filled first and then stroked on top, centered on its
///   outline; a rect, rounded rect or ellipse box starts at the local origin.
/// - Text is shaped as one line whose layout box starts at the local origin,
///   with its font asset or, without one, the bundled Inter file for its
///   `font_weight`, and its letter spacing added after every character.
///   Empty text, a font size of 0 or less and text without glyphs draw
///   nothing.
/// - An image is stretched over the box from the local origin to its size.
/// - A `group` or `composition` node draws nothing itself. Its clip stays open
///   for every following node that is deeper (its descendants); the clip of
///   any other node applies to that node only.
///
/// # Errors
///
/// Returns [`LowerError::InvalidSize`] for a size no renderer accepts,
/// [`LowerError::MissingImage`] or [`LowerError::MissingFont`] when a drawn
/// node refers to an asset `assets` lacks, and [`LowerError::Text`] when text
/// cannot be shaped.
pub fn lower(
    scene: &EvaluatedScene,
    assets: &Assets,
    width: u32,
    height: u32,
) -> Result<DrawList, LowerError> {
    if !is_valid_size(width, height) {
        return Err(LowerError::InvalidSize { width, height });
    }
    let output = Affine::scale(
        f64::from(width) / f64::from(scene.width),
        f64::from(height) / f64::from(scene.height),
    );
    let mut lowering = Lowering {
        assets,
        list: DrawList::new(),
        clips: Vec::new(),
        shapers: BTreeMap::new(),
    };
    for node in &scene.nodes {
        lowering.node(node, output)?;
    }
    lowering.pop_clips(0);
    Ok(lowering.list)
}

/// The state of one [`lower`] call.
struct Lowering<'a> {
    assets: &'a Assets,
    list: DrawList,
    /// The depths of the nodes whose clips are open, innermost last.
    clips: Vec<usize>,
    /// One shaper per font, keyed by font asset id (`None` for the bundled
    /// fonts) and the CSS weight of the node's `font_weight` ([`weight_key`]).
    shapers: BTreeMap<(Option<&'a str>, u16), TextShaper>,
}

impl<'a> Lowering<'a> {
    fn node(&mut self, node: &'a EvaluatedNode, output: Affine) -> Result<(), LowerError> {
        // Clips of nodes that are not ancestors of this node end here.
        self.pop_clips(node.depth);
        if !node.visible || node.opacity.is_nan() || node.opacity <= 0.0 {
            return Ok(());
        }
        let transform = Affine::new(node.transform).then(output);
        if !transform.is_finite() || !transform.has_area() {
            return Ok(());
        }
        let opacity = to_opacity(node.opacity);

        if let Some(clip) = node.clip {
            self.list.push(DrawCommand::PushClip {
                shape: clip_shape(clip),
                transform,
            });
        }
        let container = matches!(
            node.content,
            EvaluatedContent::Group | EvaluatedContent::Composition(_)
        );
        self.content(node, transform, opacity)?;
        if node.clip.is_some() {
            if container {
                self.clips.push(node.depth);
            } else {
                self.list.push(DrawCommand::PopClip);
            }
        }
        Ok(())
    }

    /// Closes every open clip owned by a node at `depth` or deeper.
    fn pop_clips(&mut self, depth: usize) {
        while self.clips.last().is_some_and(|owner| *owner >= depth) {
            self.clips.pop();
            self.list.push(DrawCommand::PopClip);
        }
    }

    fn content(
        &mut self,
        node: &'a EvaluatedNode,
        transform: Affine,
        opacity: f32,
    ) -> Result<(), LowerError> {
        match &node.content {
            EvaluatedContent::Group | EvaluatedContent::Composition(_) => {}
            EvaluatedContent::Rect(shape) => self.shape(
                Shape::Rect(local_box(shape.size)),
                shape.fill,
                shape.stroke,
                transform,
                opacity,
            ),
            EvaluatedContent::RoundedRect(shape) => self.shape(
                Shape::RoundedRect {
                    rect: local_box(shape.size),
                    radius: shape.corner_radius,
                },
                shape.fill,
                shape.stroke,
                transform,
                opacity,
            ),
            EvaluatedContent::Ellipse(shape) => self.shape(
                Shape::Ellipse(local_box(shape.size)),
                shape.fill,
                shape.stroke,
                transform,
                opacity,
            ),
            EvaluatedContent::Path(path) => self.shape(
                Shape::Path(path.commands.iter().map(path_element).collect()),
                path.fill,
                path.stroke,
                transform,
                opacity,
            ),
            EvaluatedContent::Text(text) => {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "glyph sizes are f32 in every renderer"
                )]
                let font_size = text.font_size as f32;
                if text.text.is_empty() || font_size.is_nan() || font_size <= 0.0 {
                    return Ok(());
                }
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "glyph positions are f32 in every renderer"
                )]
                let letter_spacing = text.letter_spacing as f32;
                let shaper = self.shaper(node, text.font.as_deref(), text.font_weight)?;
                match shaper.shape_line(
                    &text.text,
                    font_size,
                    letter_spacing,
                    0.0,
                    0.0,
                    color_from_ir(text.color),
                ) {
                    Ok(line) => {
                        self.list
                            .extend(line.runs.into_iter().map(|run| DrawCommand::GlyphRun {
                                run,
                                transform,
                                opacity,
                            }));
                    }
                    Err(TextError::NoGlyphs) => {}
                    Err(error) => {
                        return Err(LowerError::Text {
                            node_id: node.id.clone(),
                            error,
                        });
                    }
                }
            }
            EvaluatedContent::Image(image) => {
                let data =
                    self.assets
                        .image(&image.asset)
                        .ok_or_else(|| LowerError::MissingImage {
                            node_id: node.id.clone(),
                            asset: image.asset.clone(),
                        })?;
                self.list.push(DrawCommand::Image {
                    image: data.clone(),
                    dst: local_box(image.size),
                    transform,
                    opacity,
                });
            }
        }
        Ok(())
    }

    /// Fills `shape` (if `fill`) and then strokes it (if `stroke` has a
    /// positive width).
    fn shape(
        &mut self,
        shape: Shape,
        fill: Option<eidorythm_scene::Color>,
        stroke: Option<EvaluatedStroke>,
        transform: Affine,
        opacity: f32,
    ) {
        let stroke = stroke.filter(|stroke| stroke.width > 0.0);
        if let Some(color) = fill {
            self.list.push(DrawCommand::Fill {
                shape: shape.clone(),
                transform,
                color: color_from_ir(color),
                opacity,
            });
        }
        if let Some(stroke) = stroke {
            self.list.push(DrawCommand::Stroke {
                shape,
                width: stroke.width,
                transform,
                color: color_from_ir(stroke.color),
                opacity,
            });
        }
    }

    /// The shaper for the font asset `font`, or for the bundled Inter file
    /// of `weight` when `None`, created on first use. A font asset decides
    /// its own weight, so `weight` only matters without one.
    fn shaper(
        &mut self,
        node: &EvaluatedNode,
        font: Option<&'a str>,
        weight: FontWeight,
    ) -> Result<&mut TextShaper, LowerError> {
        let assets = self.assets;
        let shaper = match self.shapers.entry((font, weight_key(weight))) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let shaper = match font {
                    None => TextShaper::with_bundled(weight),
                    Some(asset) => {
                        let data = assets.font(asset).ok_or_else(|| LowerError::MissingFont {
                            node_id: node.id.clone(),
                            asset: asset.to_owned(),
                        })?;
                        TextShaper::with_font(data)
                    }
                }
                .map_err(|error| LowerError::Text {
                    node_id: node.id.clone(),
                    error,
                })?;
                entry.insert(shaper)
            }
        };
        Ok(shaper)
    }
}

/// The CSS weight of a bundled font weight, used as a shaper cache key.
fn weight_key(weight: FontWeight) -> u16 {
    match weight {
        FontWeight::Regular => 400,
        FontWeight::Semibold => 600,
    }
}

/// The box from the local origin with the given size.
fn local_box(size: Size) -> Rect {
    Rect::new(0.0, 0.0, size.width, size.height)
}

/// The shape of a clip: a rectangle, or a rounded rectangle when the corner
/// radius is positive.
fn clip_shape(clip: Clip) -> Shape {
    let rect = Rect::new(
        clip.origin.x,
        clip.origin.y,
        clip.size.width,
        clip.size.height,
    );
    if clip.corner_radius > 0.0 {
        Shape::RoundedRect {
            rect,
            radius: clip.corner_radius,
        }
    } else {
        Shape::Rect(rect)
    }
}

fn path_element(command: &PathCommand) -> PathElement {
    let point = |v: eidorythm_scene::Vec2| (v.x, v.y);
    match *command {
        PathCommand::MoveTo(to) => PathElement::MoveTo(point(to)),
        PathCommand::LineTo(to) => PathElement::LineTo(point(to)),
        PathCommand::QuadTo { control, to } => PathElement::QuadTo {
            control: point(control),
            to: point(to),
        },
        PathCommand::CubicTo {
            control1,
            control2,
            to,
        } => PathElement::CubicTo {
            control1: point(control1),
            control2: point(control2),
            to: point(to),
        },
        PathCommand::Close => PathElement::Close,
    }
}

/// A node opacity clamped to 0 to 1.
#[expect(
    clippy::cast_possible_truncation,
    reason = "an opacity between 0 and 1 needs no more than f32 precision"
)]
fn to_opacity(opacity: f64) -> f32 {
    opacity.clamp(0.0, 1.0) as f32
}

/// Converts a color of the evaluated scene (f64 channels from 0 to 1) to a
/// draw [`Color`] with 8 bits per channel.
///
/// Each straight-alpha channel is clamped to 0 to 1, multiplied by 255 and
/// rounded to the nearest integer (halves away from zero), so 0.5 becomes 128.
/// The color stays straight alpha and in sRGB; no gamma conversion happens.
#[must_use]
pub fn color_from_ir(color: eidorythm_scene::Color) -> Color {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the value is clamped to [0, 255] before the cast; NaN becomes 0"
    )]
    let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::rgba(
        channel(color.r),
        channel(color.g),
        channel(color.b),
        channel(color.a),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_clamp_and_round_to_nearest() {
        let color = |r, g, b, a| eidorythm_scene::Color { r, g, b, a };
        assert_eq!(
            color_from_ir(color(0.0, 1.0, 0.5, 0.2)),
            Color::rgba(0, 255, 128, 51)
        );
        assert_eq!(
            color_from_ir(color(-0.5, 2.0, f64::NAN, 1.0)),
            Color::rgba(0, 255, 0, 255)
        );
        // 0.498 * 255 = 126.99, 0.502 * 255 = 128.01.
        assert_eq!(
            color_from_ir(color(0.498, 0.502, 1.0 / 255.0, 0.0)),
            Color::rgba(127, 128, 1, 0)
        );
    }

    #[test]
    fn clips_map_to_rect_or_rounded_rect() {
        let clip = |corner_radius| Clip {
            origin: eidorythm_scene::Vec2 { x: 1.0, y: 2.0 },
            size: Size {
                width: 3.0,
                height: 4.0,
            },
            corner_radius,
        };
        assert_eq!(
            clip_shape(clip(0.0)),
            Shape::Rect(Rect::new(1.0, 2.0, 3.0, 4.0))
        );
        assert_eq!(
            clip_shape(clip(1.5)),
            Shape::RoundedRect {
                rect: Rect::new(1.0, 2.0, 3.0, 4.0),
                radius: 1.5
            }
        );
    }
}
