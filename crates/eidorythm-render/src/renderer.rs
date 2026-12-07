//! The [`Renderer`] trait and the types it exchanges with callers.

use std::fmt;

use crate::draw::{ClipShape, DrawCommand, DrawList};

/// The largest width or height, in pixels, any renderer accepts.
///
/// A canvas must also stay within [`MAX_PIXELS`] in total. Both the CPU and
/// the GPU backend handle every size within both limits, so a draw list that
/// renders on one renders on the other.
pub const MAX_DIMENSION: u32 = 8192;

/// The largest total pixel count (`width * height`) any renderer accepts,
/// 4096 x 4096.
///
/// The GPU backend needs this bound: Vello lays out a fixed-size command
/// buffer with one slot per 16 x 16 tile, and a larger canvas leaves no room
/// for, or overruns, those slots, which makes the GPU submission never
/// complete. At this limit about half of that buffer stays free.
pub const MAX_PIXELS: u64 = 4096 * 4096;

/// Whether `width` x `height` is a canvas size every renderer accepts.
#[must_use]
pub fn is_valid_size(width: u32, height: u32) -> bool {
    width >= 1
        && height >= 1
        && width <= MAX_DIMENSION
        && height <= MAX_DIMENSION
        && u64::from(width) * u64::from(height) <= MAX_PIXELS
}

/// A rendered image: straight-alpha sRGB RGBA8 pixels in row-major order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, one `[r, g, b, a]` group per pixel.
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    /// The `[r, g, b, a]` value of the pixel at `(x, y)`, or `None` outside
    /// the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index =
            usize::try_from((u64::from(y) * u64::from(self.width) + u64::from(x)) * 4).ok()?;
        let px = self.pixels.get(index..index + 4)?;
        Some([px[0], px[1], px[2], px[3]])
    }
}

/// Whether a backend runs on the CPU or the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackendKind {
    /// Rasterizes on the CPU.
    Cpu,
    /// Rasterizes on a GPU.
    Gpu,
}

/// Identifies the backend that produced an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BackendInfo {
    /// Short stable name of the rasterizer, such as `"vello_cpu"`.
    pub name: &'static str,
    /// Where the rasterizer runs.
    pub kind: BackendKind,
}

/// An error from rendering a draw list.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderError {
    /// The requested output size is zero, has a side larger than
    /// [`MAX_DIMENSION`] or more than [`MAX_PIXELS`] pixels.
    InvalidSize {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
    /// The draw list is malformed, for example a `PopClip` without a matching
    /// `PushClip`, or a clip left open at the end.
    InvalidDrawList(String),
    /// The backend failed while rendering.
    Backend(String),
    /// No usable GPU adapter exists: none was found, or the one found could
    /// not open a device. Only the GPU backend reports this; callers fall back
    /// to the CPU backend.
    NoAdapter(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSize { width, height } => write!(
                f,
                "invalid render size {width}x{height}: each side must be between 1 and {MAX_DIMENSION} pixels, with at most {MAX_PIXELS} pixels in total"
            ),
            Self::InvalidDrawList(reason) => write!(f, "invalid draw list: {reason}"),
            Self::Backend(reason) => write!(f, "render backend failed: {reason}"),
            Self::NoAdapter(reason) => write!(f, "no usable GPU adapter: {reason}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Turns a [`DrawList`] into pixels.
pub trait Renderer {
    /// Which backend this renderer uses.
    fn backend(&self) -> BackendInfo;

    /// Renders `list` onto a transparent `width` x `height` canvas.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::InvalidSize`] for a zero or oversized canvas,
    /// [`RenderError::InvalidDrawList`] for unbalanced clips, and
    /// [`RenderError::Backend`] when the backend itself fails.
    fn render(
        &mut self,
        list: &DrawList,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, RenderError>;
}

/// Checks the preconditions every backend shares: the canvas size and that
/// clips are balanced.
pub(crate) fn validate(list: &DrawList, width: u32, height: u32) -> Result<(), RenderError> {
    if !is_valid_size(width, height) {
        return Err(RenderError::InvalidSize { width, height });
    }
    let mut depth: usize = 0;
    for (index, command) in list.commands().iter().enumerate() {
        if !is_finite(command) {
            return Err(RenderError::InvalidDrawList(format!(
                "command {index} has a non-finite coordinate or size"
            )));
        }
        match command {
            DrawCommand::PushClip(_) => depth += 1,
            DrawCommand::PopClip => {
                depth = depth.checked_sub(1).ok_or_else(|| {
                    RenderError::InvalidDrawList(format!(
                        "command {index} pops a clip that was never pushed"
                    ))
                })?;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(RenderError::InvalidDrawList(format!(
            "{depth} clip(s) pushed but never popped"
        )));
    }
    Ok(())
}

/// Whether every number in the command is finite.
fn is_finite(command: &DrawCommand) -> bool {
    match command {
        DrawCommand::Background(_) | DrawCommand::PopClip => true,
        DrawCommand::FillRect { rect, .. }
        | DrawCommand::FillEllipse { rect, .. }
        | DrawCommand::PushClip(ClipShape::Rect(rect) | ClipShape::Ellipse(rect))
        | DrawCommand::Image { dst: rect, .. } => rect.is_finite(),
        DrawCommand::FillRoundedRect { rect, radius, .. }
        | DrawCommand::PushClip(ClipShape::RoundedRect { rect, radius }) => {
            rect.is_finite() && radius.is_finite()
        }
        DrawCommand::GlyphRun(run) => {
            run.font_size.is_finite()
                && run
                    .glyphs
                    .iter()
                    .all(|g| g.x.is_finite() && g.y.is_finite())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    #[test]
    fn validate_rejects_bad_sizes_and_unbalanced_clips() {
        let empty = DrawList::new();
        assert!(validate(&empty, 1, 1).is_ok());
        assert!(matches!(
            validate(&empty, 0, 10),
            Err(RenderError::InvalidSize { .. })
        ));
        assert!(matches!(
            validate(&empty, MAX_DIMENSION + 1, 10),
            Err(RenderError::InvalidSize { .. })
        ));
        // Every side within MAX_DIMENSION, but too many pixels in total.
        assert!(validate(&empty, 4096, 4096).is_ok());
        assert!(validate(&empty, MAX_DIMENSION, 2048).is_ok());
        assert!(matches!(
            validate(&empty, 4096, 4097),
            Err(RenderError::InvalidSize { .. })
        ));
        assert!(matches!(
            validate(&empty, MAX_DIMENSION, MAX_DIMENSION),
            Err(RenderError::InvalidSize { .. })
        ));

        let pop_only: DrawList = [DrawCommand::PopClip].into_iter().collect();
        assert!(matches!(
            validate(&pop_only, 4, 4),
            Err(RenderError::InvalidDrawList(_))
        ));

        let open: DrawList = [DrawCommand::PushClip(ClipShape::Rect(Rect::new(
            0.0, 0.0, 1.0, 1.0,
        )))]
        .into_iter()
        .collect();
        assert!(matches!(
            validate(&open, 4, 4),
            Err(RenderError::InvalidDrawList(_))
        ));
    }

    #[test]
    fn pixel_lookup_is_bounds_checked() {
        let image = RgbaImage {
            width: 2,
            height: 1,
            pixels: vec![1, 2, 3, 4, 5, 6, 7, 8],
        };
        assert_eq!(image.pixel(1, 0), Some([5, 6, 7, 8]));
        assert_eq!(image.pixel(2, 0), None);
        assert_eq!(image.pixel(0, 1), None);
    }
}
