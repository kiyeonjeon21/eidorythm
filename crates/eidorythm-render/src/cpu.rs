//! The CPU reference backend, built on Vello CPU.
//!
//! This backend is always compiled. It is the correctness oracle for the GPU
//! backend and the fallback when no GPU adapter exists.

use std::sync::Arc;

use peniko::{Fill, ImageAlphaType};
use vello_cpu::{Image, ImageSource, PixelMetadata, Pixmap, RenderContext, Resources};

use crate::draw::{
    Affine, DrawCommand, DrawList, GlyphRun, ImageData, Rect, Shape, image_paint_transform,
    image_sampler,
};
use crate::renderer::{BackendInfo, BackendKind, RenderError, Renderer, RgbaImage, validate};

/// Renders draw lists on the CPU with Vello CPU.
#[derive(Debug, Default)]
pub struct CpuRenderer {
    resources: Resources,
}

impl CpuRenderer {
    /// The identity this backend reports.
    pub const BACKEND: BackendInfo = BackendInfo {
        name: "vello_cpu",
        kind: BackendKind::Cpu,
    };

    /// Creates a CPU renderer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Renderer for CpuRenderer {
    fn backend(&self) -> BackendInfo {
        Self::BACKEND
    }

    fn render(
        &mut self,
        list: &DrawList,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, RenderError> {
        validate(list, width, height)?;
        let w = to_u16(width).ok_or(RenderError::InvalidSize { width, height })?;
        let h = to_u16(height).ok_or(RenderError::InvalidSize { width, height })?;

        let mut ctx = RenderContext::new(w, h);
        ctx.set_fill_rule(Fill::NonZero);
        let canvas = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        for command in list.commands() {
            match command {
                DrawCommand::Background(color) => {
                    ctx.reset_transform();
                    ctx.set_paint(color.to_peniko());
                    ctx.fill_rect(&canvas.to_kurbo());
                }
                DrawCommand::Fill {
                    shape,
                    transform,
                    color,
                    opacity,
                } => {
                    if *opacity > 0.0 && transform.has_area() {
                        ctx.set_transform(transform.to_kurbo());
                        ctx.set_paint(color.with_opacity(*opacity).to_peniko());
                        fill_shape(&mut ctx, shape);
                    }
                }
                DrawCommand::Stroke {
                    shape,
                    width,
                    transform,
                    color,
                    opacity,
                } => {
                    if *opacity > 0.0 && *width > 0.0 && transform.has_area() {
                        ctx.set_transform(transform.to_kurbo());
                        ctx.set_paint(color.with_opacity(*opacity).to_peniko());
                        ctx.set_stroke(kurbo::Stroke::new(*width));
                        ctx.stroke_path(&shape.to_path());
                    }
                }
                DrawCommand::PushClip { shape, transform } => {
                    push_clip(&mut ctx, shape, *transform);
                }
                DrawCommand::PopClip => ctx.pop_layer(),
                DrawCommand::GlyphRun {
                    run,
                    transform,
                    opacity,
                } => {
                    if *opacity > 0.0 && transform.has_area() {
                        ctx.set_transform(transform.to_kurbo());
                        fill_glyphs(&mut ctx, &mut self.resources, run, *opacity)?;
                    }
                }
                DrawCommand::Image {
                    image,
                    dst,
                    transform,
                    opacity,
                } => {
                    if *opacity > 0.0 && transform.has_area() {
                        ctx.set_transform(transform.to_kurbo());
                        draw_image(&mut ctx, image, *dst, *opacity)?;
                    }
                }
            }
        }
        ctx.flush();

        let mut pixmap = Pixmap::new(w, h);
        ctx.render(&mut pixmap, &mut self.resources);
        Ok(RgbaImage {
            width,
            height,
            pixels: pixmap.take_rgba8(ImageAlphaType::Alpha),
        })
    }
}

fn to_u16(value: u32) -> Option<u16> {
    u16::try_from(value).ok()
}

/// Fills `shape` with the current paint and transform; a rectangle goes
/// through Vello CPU's rectangle path, everything else through its outline.
fn fill_shape(ctx: &mut RenderContext, shape: &Shape) {
    match shape {
        Shape::Rect(rect) => {
            if !rect.is_empty() {
                ctx.fill_rect(&rect.to_kurbo());
            }
        }
        Shape::RoundedRect { .. } | Shape::Ellipse(_) | Shape::Path(_) => {
            let path = shape.to_path();
            if !path.is_empty() {
                ctx.fill_path(&path);
            }
        }
    }
}

fn push_clip(ctx: &mut RenderContext, shape: &Shape, transform: Affine) {
    // An isolated clip layer, as Vello on the GPU composites clips, so both
    // backends antialias clip edges the same way. A transform without area
    // leaves nothing inside the clip: an empty clip path hides everything
    // until the matching pop, which keeps the layers balanced.
    if transform.has_area() {
        ctx.set_transform(transform.to_kurbo());
        ctx.push_clip_layer(&shape.to_path());
    } else {
        ctx.reset_transform();
        ctx.push_clip_layer(&kurbo::BezPath::new());
    }
}

fn fill_glyphs(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    run: &GlyphRun,
    opacity: f32,
) -> Result<(), RenderError> {
    ctx.set_paint(run.color.with_opacity(opacity).to_peniko());
    ctx.glyph_run(resources, run.font.font_data())
        .font_size(run.font_size)
        // Unhinted, as Vello on the GPU draws glyphs by default, so both
        // backends rasterize the same outlines.
        .hint(false)
        .normalized_coords(&run.normalized_coords)
        .fill_glyphs(run.glyphs.iter().map(|g| vello_cpu::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        }))
        .map_err(|err| RenderError::Backend(err.to_string()))
}

/// Draws `image` stretched to `dst` with the current transform. The GPU
/// backend draws images through this too, so both sample them alike.
pub(crate) fn draw_image(
    ctx: &mut RenderContext,
    image: &ImageData,
    dst: Rect,
    opacity: f32,
) -> Result<(), RenderError> {
    if dst.is_empty() {
        return Ok(());
    }
    let too_large = || {
        RenderError::Backend(format!(
            "image of {}x{} exceeds the limit of {} pixels per side",
            image.width(),
            image.height(),
            u16::MAX
        ))
    };
    let w = to_u16(image.width()).ok_or_else(too_large)?;
    let h = to_u16(image.height()).ok_or_else(too_large)?;
    let pixmap = Pixmap::from_parts(
        image.pixels().to_vec(),
        w,
        h,
        PixelMetadata::new(ImageAlphaType::Alpha, true),
    );
    let paint = Image {
        image: ImageSource::Pixmap(Arc::new(pixmap)),
        // Vello CPU multiplies every image pixel by the sampler's alpha.
        sampler: image_sampler().with_alpha(opacity),
    };
    ctx.set_paint(paint);
    ctx.set_paint_transform(image_paint_transform(image, dst));
    ctx.fill_rect(&dst.to_kurbo());
    ctx.reset_paint_transform();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{Color, PathElement};
    use crate::renderer::MAX_DIMENSION;

    #[test]
    fn rejects_invalid_sizes_without_panicking() {
        let mut renderer = CpuRenderer::new();
        let list = DrawList::new();
        for (w, h) in [(0, 10), (10, 0), (MAX_DIMENSION + 1, 1), (1, u32::MAX)] {
            assert_eq!(
                renderer.render(&list, w, h),
                Err(RenderError::InvalidSize {
                    width: w,
                    height: h
                })
            );
        }
    }

    #[test]
    fn empty_list_renders_transparent() {
        let image = CpuRenderer::new().render(&DrawList::new(), 3, 2).unwrap();
        assert_eq!(image.pixels, vec![0; 3 * 2 * 4]);
    }

    #[test]
    fn output_is_straight_alpha() {
        let list: DrawList = [DrawCommand::Background(Color::rgba(200, 100, 50, 128))]
            .into_iter()
            .collect();
        let image = CpuRenderer::new().render(&list, 2, 2).unwrap();
        let [r, g, b, a] = image.pixel(1, 1).unwrap();
        assert_eq!(a, 128);
        assert!(r.abs_diff(200) <= 2 && g.abs_diff(100) <= 2 && b.abs_diff(50) <= 2);
    }

    #[test]
    fn image_is_stretched_to_its_destination() {
        // A 2x1 image: red on the left, blue on the right.
        let pixels: Arc<[u8]> = Arc::from(vec![255, 0, 0, 255, 0, 0, 255, 255]);
        let image = ImageData::new(2, 1, pixels).unwrap();
        let list: DrawList = [DrawCommand::Image {
            image,
            dst: Rect::new(0.0, 0.0, 40.0, 10.0),
            transform: Affine::IDENTITY,
            opacity: 1.0,
        }]
        .into_iter()
        .collect();
        let out = CpuRenderer::new().render(&list, 40, 10).unwrap();
        assert_eq!(out.pixel(2, 5), Some([255, 0, 0, 255]));
        assert_eq!(out.pixel(37, 5), Some([0, 0, 255, 255]));
    }

    const WHITE: Color = Color::rgb(255, 255, 255);
    const RED: Color = Color::rgb(255, 0, 0);

    fn render(commands: Vec<DrawCommand>, width: u32, height: u32) -> RgbaImage {
        let list: DrawList = commands.into_iter().collect();
        CpuRenderer::new().render(&list, width, height).unwrap()
    }

    fn fill(shape: Shape, transform: Affine, color: Color, opacity: f32) -> DrawCommand {
        DrawCommand::Fill {
            shape,
            transform,
            color,
            opacity,
        }
    }

    fn near(actual: Option<[u8; 4]>, expected: [u8; 4], tolerance: u8) -> bool {
        actual.is_some_and(|actual| {
            actual
                .iter()
                .zip(expected)
                .all(|(a, e)| a.abs_diff(e) <= tolerance)
        })
    }

    #[test]
    fn stroke_paints_the_outline_band_not_the_interior() {
        // A 4 px stroke centered on the outline of a 20x20 square at (10, 10)
        // covers 8..12 and 28..32 on each axis.
        let out = render(
            vec![
                DrawCommand::Background(WHITE),
                DrawCommand::Stroke {
                    shape: Shape::Rect(Rect::new(10.0, 10.0, 20.0, 20.0)),
                    width: 4.0,
                    transform: Affine::IDENTITY,
                    color: RED,
                    opacity: 1.0,
                },
            ],
            40,
            40,
        );
        for (x, y) in [(9, 20), (11, 20), (20, 9), (20, 30), (30, 20), (29, 29)] {
            assert_eq!(out.pixel(x, y), Some([255, 0, 0, 255]), "({x}, {y})");
        }
        for (x, y) in [(20, 20), (14, 14), (6, 20), (34, 20), (20, 34)] {
            assert_eq!(out.pixel(x, y), Some([255, 255, 255, 255]), "({x}, {y})");
        }
    }

    #[test]
    fn stroke_width_scales_with_the_transform() {
        // A 2 px stroke scaled by 3 is 6 px wide: 3 px on each side of x = 30.
        let out = render(
            vec![
                DrawCommand::Background(WHITE),
                DrawCommand::Stroke {
                    shape: Shape::Rect(Rect::new(10.0, 10.0, 10.0, 10.0)),
                    width: 2.0,
                    transform: Affine::scale(3.0, 3.0),
                    color: RED,
                    opacity: 1.0,
                },
            ],
            80,
            80,
        );
        for x in [28, 31] {
            assert_eq!(out.pixel(x, 45), Some([255, 0, 0, 255]), "x {x}");
        }
        for x in [26, 34] {
            assert_eq!(out.pixel(x, 45), Some([255, 255, 255, 255]), "x {x}");
        }
    }

    #[test]
    fn transformed_fill_lands_where_the_transform_says() {
        // The unit square at the origin, scaled by (10, 5) and then moved by
        // (20, 30), covers [20, 30) x [30, 35).
        let transform = Affine::scale(10.0, 5.0).then(Affine::translate(20.0, 30.0));
        assert_eq!(transform.apply((1.0, 1.0)), (30.0, 35.0));
        let out = render(
            vec![
                DrawCommand::Background(WHITE),
                fill(
                    Shape::Rect(Rect::new(0.0, 0.0, 1.0, 1.0)),
                    transform,
                    RED,
                    1.0,
                ),
            ],
            50,
            50,
        );
        for (x, y) in [(20, 30), (29, 34), (25, 32)] {
            assert_eq!(out.pixel(x, y), Some([255, 0, 0, 255]), "({x}, {y})");
        }
        for (x, y) in [(19, 32), (30, 32), (25, 29), (25, 35), (0, 0), (5, 3)] {
            assert_eq!(out.pixel(x, y), Some([255, 255, 255, 255]), "({x}, {y})");
        }
    }

    #[test]
    fn half_opacity_blends_source_over() {
        let blue = Color::rgb(0, 0, 255);
        let out = render(
            vec![
                DrawCommand::Background(blue),
                fill(
                    Shape::Rect(Rect::new(0.0, 0.0, 8.0, 8.0)),
                    Affine::IDENTITY,
                    RED,
                    0.5,
                ),
            ],
            8,
            8,
        );
        // Opacity 0.5 makes red's alpha 128 (127.5 rounded), and source-over
        // on opaque blue gives 255 * 128 / 255 red and 255 * 127 / 255 blue.
        assert!(
            near(out.pixel(4, 4), [128, 0, 127, 255], 2),
            "{:?}",
            out.pixel(4, 4)
        );
    }

    #[test]
    fn opacity_multiplies_image_pixels() {
        let image = ImageData::new(1, 1, Arc::from(vec![255, 0, 0, 255])).unwrap();
        let out = render(
            vec![
                DrawCommand::Background(WHITE),
                DrawCommand::Image {
                    image,
                    dst: Rect::new(0.0, 0.0, 4.0, 4.0),
                    transform: Affine::IDENTITY,
                    opacity: 0.5,
                },
            ],
            4,
            4,
        );
        assert!(
            near(out.pixel(2, 2), [255, 128, 128, 255], 2),
            "{:?}",
            out.pixel(2, 2)
        );
    }

    #[test]
    fn path_fill_covers_its_triangle() {
        // A right triangle with its right angle at the bottom left; the path
        // is left open, and filling closes it.
        let out = render(
            vec![
                DrawCommand::Background(WHITE),
                fill(
                    Shape::Path(vec![
                        PathElement::MoveTo((0.0, 0.0)),
                        PathElement::LineTo((40.0, 40.0)),
                        PathElement::LineTo((0.0, 40.0)),
                    ]),
                    Affine::IDENTITY,
                    RED,
                    1.0,
                ),
            ],
            40,
            40,
        );
        for (x, y) in [(5, 30), (2, 10), (30, 38)] {
            assert_eq!(out.pixel(x, y), Some([255, 0, 0, 255]), "({x}, {y})");
        }
        for (x, y) in [(30, 5), (38, 10), (20, 2)] {
            assert_eq!(out.pixel(x, y), Some([255, 255, 255, 255]), "({x}, {y})");
        }
    }

    #[test]
    fn transform_without_area_draws_nothing() {
        let collapse = Affine::scale(0.0, 1.0);
        let unit = Shape::Rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        let out = render(
            vec![
                DrawCommand::Background(WHITE),
                fill(unit.clone(), collapse, RED, 1.0),
                DrawCommand::Stroke {
                    shape: unit.clone(),
                    width: 2.0,
                    transform: collapse,
                    color: RED,
                    opacity: 1.0,
                },
                // A clip with no area hides what it encloses, and its pop
                // stays balanced.
                DrawCommand::PushClip {
                    shape: unit.clone(),
                    transform: collapse,
                },
                fill(unit.clone(), Affine::IDENTITY, RED, 1.0),
                DrawCommand::PopClip,
                // Opacity 0 and an empty shape draw nothing either.
                fill(unit.clone(), Affine::IDENTITY, RED, 0.0),
                fill(Shape::Path(Vec::new()), Affine::IDENTITY, RED, 1.0),
                fill(
                    Shape::Ellipse(Rect::new(0.0, 0.0, 0.0, 10.0)),
                    Affine::IDENTITY,
                    RED,
                    1.0,
                ),
            ],
            10,
            10,
        );
        assert!(
            out.pixels
                .chunks_exact(4)
                .all(|pixel| pixel == [255, 255, 255, 255])
        );
    }

    #[test]
    fn clip_confines_later_commands_under_its_transform() {
        // The clip is the square [0, 10) scaled by 2: [0, 20).
        let out = render(
            vec![
                DrawCommand::Background(WHITE),
                DrawCommand::PushClip {
                    shape: Shape::Rect(Rect::new(0.0, 0.0, 10.0, 10.0)),
                    transform: Affine::scale(2.0, 2.0),
                },
                fill(
                    Shape::Rect(Rect::new(0.0, 0.0, 40.0, 40.0)),
                    Affine::IDENTITY,
                    RED,
                    1.0,
                ),
                DrawCommand::PopClip,
            ],
            40,
            40,
        );
        assert_eq!(out.pixel(18, 18), Some([255, 0, 0, 255]));
        assert_eq!(out.pixel(22, 10), Some([255, 255, 255, 255]));
        assert_eq!(out.pixel(10, 22), Some([255, 255, 255, 255]));
    }
}
