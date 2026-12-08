//! The fixed probe scene, rendered by the `probe` example and the tests.
//!
//! The scene is designed on an 800x600 canvas and scaled uniformly to fit the
//! requested size, centered. It holds one of each item the renderers must
//! agree on: an opaque background, a rounded rectangle, an ellipse, a shape
//! confined by a clip, two overlapping semi-transparent shapes, a line of Inter
//! text and a procedurally generated raster image.

use std::fmt;
use std::sync::Arc;

use crate::draw::{Affine, Color, DrawCommand, DrawList, ImageData, ImageDataError, Rect, Shape};
use crate::renderer::{MAX_DIMENSION, MAX_PIXELS, is_valid_size};
use crate::text::{TextError, TextShaper};

/// Width of the design canvas the scene is laid out on.
pub const DESIGN_WIDTH: f64 = 800.0;
/// Height of the design canvas the scene is laid out on.
pub const DESIGN_HEIGHT: f64 = 600.0;

/// The opaque background color.
pub const BACKGROUND: Color = Color::rgb(244, 241, 234);
/// Fill of the rounded rectangle.
pub const ROUNDED_RECT_COLOR: Color = Color::rgb(37, 99, 235);
/// Fill of the ellipse.
pub const ELLIPSE_COLOR: Color = Color::rgb(234, 88, 12);
/// Fill of the shape drawn inside the clip.
pub const CLIPPED_COLOR: Color = Color::rgb(22, 163, 74);
/// Fill of the first, lower semi-transparent shape (a rectangle).
pub const OVERLAP_A_COLOR: Color = Color::rgba(220, 38, 38, 160);
/// Fill of the second, upper semi-transparent shape (an ellipse).
pub const OVERLAP_B_COLOR: Color = Color::rgba(37, 99, 235, 160);
/// Color of the text.
pub const TEXT_COLOR: Color = Color::rgb(17, 24, 39);
/// The line of text the scene shows.
pub const TEXT: &str = "Eidorythm renders Inter";

/// Side length of the generated raster image in pixels.
const IMAGE_SIZE: u32 = 64;
/// Text size on the design canvas, in pixels per em.
const DESIGN_FONT_SIZE: f64 = 48.0;

/// An error from building the probe scene.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SceneError {
    /// The canvas size is zero, has a side larger than [`MAX_DIMENSION`] or
    /// more than [`MAX_PIXELS`] pixels.
    InvalidSize {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
    /// Shaping the text failed.
    Text(TextError),
    /// Building the raster image failed.
    Image(ImageDataError),
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSize { width, height } => write!(
                f,
                "invalid scene size {width}x{height}: each side must be between 1 and {MAX_DIMENSION} pixels, with at most {MAX_PIXELS} pixels in total"
            ),
            Self::Text(err) => write!(f, "could not shape the scene text: {err}"),
            Self::Image(err) => write!(f, "could not build the scene image: {err}"),
        }
    }
}

impl std::error::Error for SceneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidSize { .. } => None,
            Self::Text(err) => Some(err),
            Self::Image(err) => Some(err),
        }
    }
}

impl From<TextError> for SceneError {
    fn from(err: TextError) -> Self {
        Self::Text(err)
    }
}

impl From<ImageDataError> for SceneError {
    fn from(err: ImageDataError) -> Self {
        Self::Image(err)
    }
}

/// Where the scene's items landed on the canvas, for tests and inspection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbeRegions {
    /// Bounds of the rounded rectangle.
    pub rounded_rect: Rect,
    /// Bounds of the ellipse.
    pub ellipse: Rect,
    /// Bounds of the clip region (a rounded rectangle).
    pub clip: Rect,
    /// Bounds of the shape drawn inside the clip; it extends past the clip.
    pub clipped_shape: Rect,
    /// A point inside both the clip and the clipped shape: painted.
    pub clip_inside_point: (f64, f64),
    /// A point inside the clipped shape but outside the clip: not painted.
    pub clip_outside_point: (f64, f64),
    /// Bounds of the lower semi-transparent rectangle.
    pub overlap_a: Rect,
    /// Bounds of the upper semi-transparent ellipse.
    pub overlap_b: Rect,
    /// A point covered by both semi-transparent shapes.
    pub overlap_point: (f64, f64),
    /// A point covered only by the lower semi-transparent rectangle.
    pub overlap_a_only_point: (f64, f64),
    /// A point covered only by the upper semi-transparent ellipse.
    pub overlap_b_only_point: (f64, f64),
    /// Layout box of the line of text.
    pub text: Rect,
    /// Destination rectangle of the raster image.
    pub image: Rect,
}

/// The probe draw list together with where its items are.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeScene {
    /// The commands to render.
    pub list: DrawList,
    /// Canvas positions of the items.
    pub regions: ProbeRegions,
}

/// Maps design coordinates onto the canvas: uniform scale, centered.
#[derive(Clone, Copy)]
struct Fit {
    scale: f64,
    dx: f64,
    dy: f64,
}

impl Fit {
    fn new(width: u32, height: u32) -> Self {
        let (w, h) = (f64::from(width), f64::from(height));
        let scale = (w / DESIGN_WIDTH).min(h / DESIGN_HEIGHT);
        Self {
            scale,
            dx: (w - DESIGN_WIDTH * scale) / 2.0,
            dy: (h - DESIGN_HEIGHT * scale) / 2.0,
        }
    }

    fn rect(self, x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect::new(
            self.dx + x * self.scale,
            self.dy + y * self.scale,
            width * self.scale,
            height * self.scale,
        )
    }

    fn point(self, x: f64, y: f64) -> (f64, f64) {
        (self.dx + x * self.scale, self.dy + y * self.scale)
    }

    fn length(self, value: f64) -> f64 {
        value * self.scale
    }
}

/// Builds the probe scene for a `width` x `height` canvas.
///
/// # Errors
///
/// Returns [`SceneError::InvalidSize`] for a zero or oversized canvas, and
/// [`SceneError::Text`] if the bundled font cannot shape the text.
pub fn probe_scene(width: u32, height: u32) -> Result<ProbeScene, SceneError> {
    if !is_valid_size(width, height) {
        return Err(SceneError::InvalidSize { width, height });
    }
    let fit = Fit::new(width, height);
    let mut list = DrawList::new();

    list.push(DrawCommand::Background(BACKGROUND));

    let rounded_rect = fit.rect(40.0, 40.0, 220.0, 150.0);
    list.push(fill(
        Shape::RoundedRect {
            rect: rounded_rect,
            radius: fit.length(28.0),
        },
        ROUNDED_RECT_COLOR,
    ));

    let ellipse = fit.rect(300.0, 40.0, 200.0, 150.0);
    list.push(fill(Shape::Ellipse(ellipse), ELLIPSE_COLOR));

    // A circle that extends past the top, right and bottom edges of the clip,
    // so the clip visibly cuts it on three sides.
    let clip = fit.rect(540.0, 40.0, 220.0, 150.0);
    let clipped_shape = fit.rect(600.0, 0.0, 260.0, 260.0);
    list.push(DrawCommand::PushClip {
        shape: Shape::RoundedRect {
            rect: clip,
            radius: fit.length(20.0),
        },
        transform: Affine::IDENTITY,
    });
    list.push(fill(Shape::Ellipse(clipped_shape), CLIPPED_COLOR));
    list.push(DrawCommand::PopClip);

    let overlap_a = fit.rect(60.0, 240.0, 220.0, 160.0);
    let overlap_b = fit.rect(180.0, 300.0, 220.0, 160.0);
    list.push(fill(Shape::Rect(overlap_a), OVERLAP_A_COLOR));
    list.push(fill(Shape::Ellipse(overlap_b), OVERLAP_B_COLOR));

    let image_rect = fit.rect(460.0, 240.0, 280.0, 180.0);
    list.push(DrawCommand::Image {
        image: generated_image()?,
        dst: image_rect,
        transform: Affine::IDENTITY,
        opacity: 1.0,
    });

    let (text_x, text_y) = fit.point(40.0, 480.0);
    let mut shaper = TextShaper::with_bundled_inter()?;
    let line = shaper.shape_line(
        TEXT,
        font_size(fit.length(DESIGN_FONT_SIZE)),
        0.0,
        text_x,
        text_y,
        TEXT_COLOR,
    )?;
    list.extend(line.commands());

    let regions = ProbeRegions {
        rounded_rect,
        ellipse,
        clip,
        clipped_shape,
        clip_inside_point: fit.point(700.0, 120.0),
        clip_outside_point: fit.point(730.0, 20.0),
        overlap_a,
        overlap_b,
        overlap_point: fit.point(240.0, 370.0),
        overlap_a_only_point: fit.point(100.0, 260.0),
        overlap_b_only_point: fit.point(350.0, 430.0),
        text: line.bounds,
        image: image_rect,
    };
    Ok(ProbeScene { list, regions })
}

/// An untransformed, fully opaque fill.
fn fill(shape: Shape, color: Color) -> DrawCommand {
    DrawCommand::Fill {
        shape,
        transform: Affine::IDENTITY,
        color,
        opacity: 1.0,
    }
}

/// Builds the probe draw list for a `width` x `height` canvas.
///
/// # Errors
///
/// See [`probe_scene`].
pub fn probe_draw_list(width: u32, height: u32) -> Result<DrawList, SceneError> {
    probe_scene(width, height).map(|scene| scene.list)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "font sizes are f32 in the text stack; the value is at most a few hundred"
)]
fn font_size(value: f64) -> f32 {
    value as f32
}

/// A 64x64 opaque image: a red/green gradient over a blue base with a
/// darkened 8x8 checkerboard, so sampling and orientation are both visible.
fn generated_image() -> Result<ImageData, ImageDataError> {
    let mut pixels = Vec::new();
    for y in 0..64_u8 {
        for x in 0..64_u8 {
            let dark = ((x / 8) + (y / 8)) % 2 == 1;
            let (r, g, b) = (x * 4, y * 4, 200);
            if dark {
                pixels.extend_from_slice(&[r / 2, g / 2, b / 2, 255]);
            } else {
                pixels.extend_from_slice(&[r, g, b, 255]);
            }
        }
    }
    ImageData::new(IMAGE_SIZE, IMAGE_SIZE, Arc::from(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_scales_and_centers() {
        let scene = probe_scene(1600, 1400).unwrap();
        // Scale 2, letterboxed vertically by (1400 - 1200) / 2.
        assert_eq!(
            scene.regions.rounded_rect,
            Rect::new(80.0, 180.0, 440.0, 300.0)
        );
    }

    #[test]
    fn scene_has_every_item() {
        let scene = probe_scene(800, 600).unwrap();
        let commands = scene.list.commands();
        assert!(matches!(commands[0], DrawCommand::Background(c) if c.a == 255));
        let count = |f: fn(&DrawCommand) -> bool| commands.iter().filter(|c| f(c)).count();
        assert_eq!(
            count(|c| matches!(
                c,
                DrawCommand::Fill {
                    shape: Shape::RoundedRect { .. },
                    ..
                }
            )),
            1
        );
        assert_eq!(
            count(|c| matches!(
                c,
                DrawCommand::Fill {
                    shape: Shape::Ellipse(_),
                    ..
                }
            )),
            3
        );
        assert_eq!(count(|c| matches!(c, DrawCommand::PushClip { .. })), 1);
        assert_eq!(count(|c| matches!(c, DrawCommand::PopClip)), 1);
        assert_eq!(count(|c| matches!(c, DrawCommand::Image { .. })), 1);
        assert!(count(|c| matches!(c, DrawCommand::GlyphRun { .. })) >= 1);
    }

    #[test]
    fn scene_rejects_invalid_sizes() {
        assert_eq!(
            probe_draw_list(0, 600),
            Err(SceneError::InvalidSize {
                width: 0,
                height: 600
            })
        );
        assert!(probe_draw_list(MAX_DIMENSION + 1, 600).is_err());
        assert!(probe_draw_list(MAX_DIMENSION, MAX_DIMENSION).is_err());
    }
}
