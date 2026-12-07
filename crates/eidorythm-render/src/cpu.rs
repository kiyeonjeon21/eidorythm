//! The CPU reference backend, built on Vello CPU.
//!
//! This backend is always compiled. It is the correctness oracle for the GPU
//! backend and the fallback when no GPU adapter exists.

use std::sync::Arc;

use kurbo::Affine;
use peniko::{ImageAlphaType, ImageQuality, ImageSampler};
use vello_cpu::{Image, ImageSource, PixelMetadata, Pixmap, RenderContext, Resources};

use crate::draw::{
    ClipShape, DrawCommand, DrawList, GlyphRun, ImageData, Rect, ellipse_path, rounded_rect_path,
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
        let canvas = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        for command in list.commands() {
            match command {
                DrawCommand::Background(color) => {
                    ctx.set_paint(color.to_peniko());
                    ctx.fill_rect(&canvas.to_kurbo());
                }
                DrawCommand::FillRect { rect, color } => {
                    if !rect.is_empty() {
                        ctx.set_paint(color.to_peniko());
                        ctx.fill_rect(&rect.to_kurbo());
                    }
                }
                DrawCommand::FillRoundedRect {
                    rect,
                    radius,
                    color,
                } => {
                    if !rect.is_empty() {
                        ctx.set_paint(color.to_peniko());
                        ctx.fill_path(&rounded_rect_path(*rect, *radius));
                    }
                }
                DrawCommand::FillEllipse { rect, color } => {
                    if !rect.is_empty() {
                        ctx.set_paint(color.to_peniko());
                        ctx.fill_path(&ellipse_path(*rect));
                    }
                }
                DrawCommand::PushClip(shape) => push_clip(&mut ctx, *shape),
                DrawCommand::PopClip => ctx.pop_layer(),
                DrawCommand::GlyphRun(run) => fill_glyphs(&mut ctx, &mut self.resources, run)?,
                DrawCommand::Image { image, dst } => draw_image(&mut ctx, image, *dst)?,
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

fn push_clip(ctx: &mut RenderContext, shape: ClipShape) {
    // An isolated clip layer, as Vello on the GPU composites clips, so both
    // backends antialias clip edges the same way.
    ctx.push_clip_layer(&shape.to_path());
}

fn fill_glyphs(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    run: &GlyphRun,
) -> Result<(), RenderError> {
    ctx.set_paint(run.color.to_peniko());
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

fn draw_image(ctx: &mut RenderContext, image: &ImageData, dst: Rect) -> Result<(), RenderError> {
    if dst.is_empty() {
        return Ok(());
    }
    let too_large = || {
        RenderError::Backend(format!(
            "image of {}x{} exceeds the CPU backend limit of {} pixels per side",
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
        sampler: ImageSampler::new().with_quality(ImageQuality::Medium),
    };
    // Map image pixel space onto the destination rectangle.
    let transform = Affine::translate((dst.x, dst.y))
        * Affine::scale_non_uniform(
            dst.width / f64::from(image.width()),
            dst.height / f64::from(image.height()),
        );
    ctx.set_paint(paint);
    ctx.set_paint_transform(transform);
    ctx.fill_rect(&dst.to_kurbo());
    ctx.reset_paint_transform();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Color;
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
        }]
        .into_iter()
        .collect();
        let out = CpuRenderer::new().render(&list, 40, 10).unwrap();
        assert_eq!(out.pixel(2, 5), Some([255, 0, 0, 255]));
        assert_eq!(out.pixel(37, 5), Some([0, 0, 255, 255]));
    }
}
