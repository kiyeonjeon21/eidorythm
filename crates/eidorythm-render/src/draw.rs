//! The backend-independent draw command model.
//!
//! Conventions shared by every backend:
//!
//! - The origin is the top-left corner of the canvas and `y` grows downward.
//! - Coordinates and sizes are in pixels.
//! - Colors are 8-bit sRGB with straight (not premultiplied) alpha.
//! - Every command composites with source-over; no other blend mode exists.
//!
//! Only types defined in this crate appear here, so a [`DrawList`] can be built
//! and inspected without knowing which renderer will consume it.

use std::fmt;
use std::sync::Arc;

use parley::FontData;
use peniko::Blob;

/// An 8-bit sRGB color with straight (not premultiplied) alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel, where 255 is fully opaque.
    pub a: u8,
}

impl Color {
    /// Creates a color from straight-alpha RGBA components.
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Creates a fully opaque color.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Returns the components as `[r, g, b, a]`.
    #[must_use]
    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// An axis-aligned rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width; a rectangle with a non-positive width covers nothing.
    pub width: f64,
    /// Height; a rectangle with a non-positive height covers nothing.
    pub height: f64,
}

impl Rect {
    /// Creates a rectangle from its top-left corner and size.
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Right edge (`x + width`).
    #[must_use]
    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    /// Bottom edge (`y + height`).
    #[must_use]
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    /// Center point as `(x, y)`.
    #[must_use]
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// Whether the point lies inside the half-open area
    /// `[x, right) x [y, bottom)`.
    #[must_use]
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Whether every coordinate is finite.
    #[must_use]
    pub fn is_finite(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }
}

/// A closed shape used as a clip region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipShape {
    /// An axis-aligned rectangle.
    Rect(Rect),
    /// A rectangle with circular corners of the given radius.
    RoundedRect {
        /// The bounding rectangle.
        rect: Rect,
        /// Corner radius in pixels.
        radius: f64,
    },
    /// The ellipse inscribed in the rectangle.
    Ellipse(Rect),
}

/// A font file shared between draw commands and renderers.
///
/// Cloning is cheap: the font bytes are reference counted, and every clone
/// keeps the identity backends use to cache glyph outlines.
#[derive(Clone)]
pub struct Font {
    data: FontData,
}

impl Font {
    /// Wraps the bytes of a font file (TrueType or OpenType) and the index of
    /// the face within it (0 for a single-face file).
    #[must_use]
    pub fn new(bytes: Arc<[u8]>, index: u32) -> Self {
        Self {
            data: FontData::new(Blob::new(Arc::new(bytes)), index),
        }
    }

    /// Wraps font bytes that live for the whole program, such as an
    /// `include_bytes!` constant, without copying them.
    #[must_use]
    pub fn from_static(bytes: &'static [u8], index: u32) -> Self {
        Self {
            data: FontData::new(Blob::new(Arc::new(bytes)), index),
        }
    }

    pub(crate) fn from_font_data(data: FontData) -> Self {
        Self { data }
    }

    /// The bytes of the font file.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.data.data.data()
    }

    /// The index of the face within the font file.
    #[must_use]
    pub fn index(&self) -> u32 {
        self.data.index
    }

    /// The shared font handle understood by the Linebender renderers.
    pub(crate) fn font_data(&self) -> &FontData {
        &self.data
    }
}

impl fmt::Debug for Font {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Font")
            .field("len", &self.bytes().len())
            .field("index", &self.index())
            .finish()
    }
}

impl PartialEq for Font {
    fn eq(&self, other: &Self) -> bool {
        self.index() == other.index()
            && (self.data.data == other.data.data || self.bytes() == other.bytes())
    }
}

/// One glyph placed on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// Glyph identifier within the font (not a Unicode code point).
    pub id: u32,
    /// Horizontal position of the glyph origin in pixels.
    pub x: f32,
    /// Vertical position of the glyph origin (on the baseline) in pixels.
    pub y: f32,
}

/// A run of glyphs sharing one font, size and color.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    /// The font the glyph identifiers refer to.
    pub font: Font,
    /// Font size in pixels per em.
    pub font_size: f32,
    /// Normalized variation coordinates (`F2Dot14` bits, one per axis) selecting
    /// the instance of a variable font; empty for a static font.
    pub normalized_coords: Vec<i16>,
    /// Fill color of the glyphs.
    pub color: Color,
    /// The glyphs with absolute canvas positions.
    pub glyphs: Vec<Glyph>,
}

/// Errors from constructing [`ImageData`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageDataError {
    /// Width or height is zero.
    Empty,
    /// The pixel buffer is not exactly `width * height * 4` bytes long.
    LengthMismatch {
        /// The length implied by the dimensions.
        expected: usize,
        /// The length of the buffer given.
        actual: usize,
    },
}

impl fmt::Display for ImageDataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("image width and height must be at least 1"),
            Self::LengthMismatch { expected, actual } => write!(
                f,
                "image buffer has {actual} bytes, but its dimensions need {expected}"
            ),
        }
    }
}

impl std::error::Error for ImageDataError {}

/// A raster image: straight-alpha sRGB RGBA8 pixels in row-major order.
///
/// The pixels are reference counted, so cloning is cheap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageData {
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
}

impl ImageData {
    /// Creates an image from `width * height * 4` bytes of straight-alpha
    /// RGBA8 pixels.
    ///
    /// # Errors
    ///
    /// Returns [`ImageDataError`] if a dimension is zero or the buffer length
    /// does not match the dimensions.
    pub fn new(width: u32, height: u32, pixels: Arc<[u8]>) -> Result<Self, ImageDataError> {
        if width == 0 || height == 0 {
            return Err(ImageDataError::Empty);
        }
        let expected =
            usize::try_from(u64::from(width) * u64::from(height) * 4).unwrap_or(usize::MAX);
        if pixels.len() != expected {
            return Err(ImageDataError::LengthMismatch {
                expected,
                actual: pixels.len(),
            });
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Width in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The straight-alpha RGBA8 pixels.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The pixel buffer as a shared handle, for backends that keep it without
    /// copying.
    #[cfg_attr(
        not(feature = "gpu"),
        expect(dead_code, reason = "only the GPU backend shares the buffer")
    )]
    pub(crate) fn shared_pixels(&self) -> Arc<[u8]> {
        Arc::clone(&self.pixels)
    }
}

/// One drawing operation.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawCommand {
    /// Paints the whole canvas with a color (source-over, inside the active
    /// clip). Usually the first command of a list.
    Background(Color),
    /// Fills an axis-aligned rectangle.
    FillRect {
        /// The rectangle.
        rect: Rect,
        /// Fill color.
        color: Color,
    },
    /// Fills a rectangle with circular corners.
    FillRoundedRect {
        /// The bounding rectangle.
        rect: Rect,
        /// Corner radius in pixels.
        radius: f64,
        /// Fill color.
        color: Color,
    },
    /// Fills the ellipse inscribed in a rectangle.
    FillEllipse {
        /// The bounding rectangle of the ellipse.
        rect: Rect,
        /// Fill color.
        color: Color,
    },
    /// Restricts all following commands to the inside of a shape, intersected
    /// with any clip already active, until the matching [`DrawCommand::PopClip`].
    PushClip(ClipShape),
    /// Removes the most recently pushed clip.
    PopClip,
    /// Fills a run of glyphs.
    GlyphRun(GlyphRun),
    /// Draws a raster image stretched to fill a destination rectangle, sampled
    /// bilinearly.
    Image {
        /// The image.
        image: ImageData,
        /// Where the image is drawn.
        dst: Rect,
    },
}

/// An ordered list of draw commands, painted first to last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawList {
    commands: Vec<DrawCommand>,
}

impl DrawList {
    /// Creates an empty list.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a command.
    pub fn push(&mut self, command: DrawCommand) {
        self.commands.push(command);
    }

    /// The commands in painting order.
    #[must_use]
    pub fn commands(&self) -> &[DrawCommand] {
        &self.commands
    }

    /// Number of commands.
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// Whether the list has no commands.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

impl Extend<DrawCommand> for DrawList {
    fn extend<I: IntoIterator<Item = DrawCommand>>(&mut self, iter: I) {
        self.commands.extend(iter);
    }
}

impl FromIterator<DrawCommand> for DrawList {
    fn from_iter<I: IntoIterator<Item = DrawCommand>>(iter: I) -> Self {
        Self {
            commands: iter.into_iter().collect(),
        }
    }
}

// Conversions into the Linebender geometry and color types. They are shared by
// every backend so all of them rasterize exactly the same outlines.

/// Flattening tolerance, in pixels, when curved shapes become paths.
const PATH_TOLERANCE: f64 = 0.1;

impl Color {
    pub(crate) fn to_peniko(self) -> peniko::Color {
        peniko::Color::from_rgba8(self.r, self.g, self.b, self.a)
    }
}

impl Rect {
    /// Whether the rectangle covers no area.
    pub(crate) fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    pub(crate) fn to_kurbo(self) -> kurbo::Rect {
        kurbo::Rect::new(self.x, self.y, self.right(), self.bottom())
    }
}

/// The outline of a rounded rectangle, with the radius clamped to fit.
pub(crate) fn rounded_rect_path(rect: Rect, radius: f64) -> kurbo::BezPath {
    use kurbo::Shape as _;
    let radius = radius.clamp(0.0, rect.width.min(rect.height) / 2.0);
    kurbo::RoundedRect::from_rect(rect.to_kurbo(), radius).to_path(PATH_TOLERANCE)
}

/// The outline of the ellipse inscribed in `rect`.
pub(crate) fn ellipse_path(rect: Rect) -> kurbo::BezPath {
    use kurbo::Shape as _;
    kurbo::Ellipse::from_rect(rect.to_kurbo()).to_path(PATH_TOLERANCE)
}

/// The paint transform that maps image pixel space onto `dst`.
pub(crate) fn image_paint_transform(image: &ImageData, dst: Rect) -> kurbo::Affine {
    kurbo::Affine::translate((dst.x, dst.y))
        * kurbo::Affine::scale_non_uniform(
            dst.width / f64::from(image.width()),
            dst.height / f64::from(image.height()),
        )
}

/// How every backend samples images: bilinearly, clamped at the edges.
pub(crate) fn image_sampler() -> peniko::ImageSampler {
    peniko::ImageSampler::new().with_quality(peniko::ImageQuality::Medium)
}

impl ClipShape {
    /// The bounding rectangle of the shape.
    pub(crate) fn rect(self) -> Rect {
        match self {
            Self::Rect(rect) | Self::RoundedRect { rect, .. } | Self::Ellipse(rect) => rect,
        }
    }

    /// The outline of the shape; empty for a shape that covers no area.
    pub(crate) fn to_path(self) -> kurbo::BezPath {
        use kurbo::Shape as _;
        if self.rect().is_empty() {
            return kurbo::BezPath::new();
        }
        match self {
            Self::Rect(rect) => rect.to_kurbo().to_path(PATH_TOLERANCE),
            Self::RoundedRect { rect, radius } => rounded_rect_path(rect, radius),
            Self::Ellipse(rect) => ellipse_path(rect),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_data_rejects_bad_buffers() {
        assert_eq!(
            ImageData::new(0, 1, Arc::from(Vec::new())),
            Err(ImageDataError::Empty)
        );
        assert_eq!(
            ImageData::new(2, 2, Arc::from(vec![0_u8; 15])),
            Err(ImageDataError::LengthMismatch {
                expected: 16,
                actual: 15
            })
        );
        let image = ImageData::new(2, 2, Arc::from(vec![7_u8; 16])).unwrap();
        assert_eq!((image.width(), image.height()), (2, 2));
    }

    #[test]
    fn rect_contains_is_half_open() {
        let rect = Rect::new(10.0, 20.0, 5.0, 5.0);
        assert!(rect.contains(10.0, 20.0));
        assert!(!rect.contains(15.0, 22.0));
        assert!(!rect.contains(12.0, 25.0));
        assert_eq!(rect.center(), (12.5, 22.5));
    }
}
