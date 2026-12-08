//! The backend-independent draw command model.
//!
//! Conventions shared by every backend:
//!
//! - The origin is the top-left corner of the canvas and `y` grows downward.
//! - Coordinates and sizes are in pixels.
//! - Colors are 8-bit sRGB with straight (not premultiplied) alpha.
//! - Every command composites with source-over; no other blend mode exists.
//! - Every drawn item carries an [`Affine`] transform from its local
//!   coordinates to the canvas, with the convention `x' = a * x + c * y + e`
//!   and `y' = b * x + d * y + f`. An item whose transform has a determinant
//!   of 0 covers no area and draws nothing; a clip with such a transform
//!   hides everything until it is popped.
//! - Every drawn item carries an opacity from 0 to 1 that multiplies its
//!   alpha: the alpha of a fill, stroke or glyph color is multiplied by it and
//!   rounded once to 8 bits, and every pixel of an image is multiplied by it.
//!   An item with opacity 0 draws nothing.
//! - Shapes are filled with the non-zero fill rule.
//! - A stroke is centered on the outline of its shape. Its width is in local
//!   units, so the transform scales it with the shape; a width of 0 draws
//!   nothing.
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

/// An affine transform `[a, b, c, d, e, f]` mapping a point `(x, y)` to
/// `(a * x + c * y + e, b * x + d * y + f)`.
///
/// This is the order of the evaluated scene's node transforms and of
/// `kurbo::Affine::new`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub [f64; 6]);

impl Affine {
    /// The transform that maps every point to itself.
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// Creates a transform from its coefficients `[a, b, c, d, e, f]`.
    #[must_use]
    pub const fn new(coefficients: [f64; 6]) -> Self {
        Self(coefficients)
    }

    /// A translation by `(x, y)`.
    #[must_use]
    pub const fn translate(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// A scaling by `sx` horizontally and `sy` vertically about the origin.
    #[must_use]
    pub const fn scale(sx: f64, sy: f64) -> Self {
        Self([sx, 0.0, 0.0, sy, 0.0, 0.0])
    }

    /// The transform that applies `self` first and then `next`, that is
    /// `next * self`.
    #[must_use]
    pub fn then(self, next: Self) -> Self {
        next * self
    }

    /// The determinant `a * d - b * c`; 0 for a transform that collapses the
    /// plane onto a line or a point.
    #[must_use]
    pub fn determinant(self) -> f64 {
        let [a, b, c, d, _, _] = self.0;
        a * d - b * c
    }

    /// Whether every coefficient is finite.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.0.iter().all(|coefficient| coefficient.is_finite())
    }

    /// Where the point `(x, y)` lands.
    #[must_use]
    pub fn apply(self, (x, y): (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Whether the transform maps any area onto an area: its determinant is
    /// finite and not 0.
    pub(crate) fn has_area(self) -> bool {
        let determinant = self.determinant();
        determinant.is_finite() && determinant != 0.0
    }

    pub(crate) fn to_kurbo(self) -> kurbo::Affine {
        kurbo::Affine::new(self.0)
    }
}

impl Default for Affine {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl std::ops::Mul for Affine {
    type Output = Self;

    /// The transform that applies `rhs` first and then `self`.
    fn mul(self, rhs: Self) -> Self {
        let [a1, b1, c1, d1, e1, f1] = self.0;
        let [a2, b2, c2, d2, e2, f2] = rhs.0;
        Self([
            a1 * a2 + c1 * b2,
            b1 * a2 + d1 * b2,
            a1 * c2 + c1 * d2,
            b1 * c2 + d1 * d2,
            a1 * e2 + c1 * f2 + e1,
            b1 * e2 + d1 * f2 + f1,
        ])
    }
}

/// One element of a [`Shape::Path`], with points as `(x, y)` in local
/// coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathElement {
    /// Starts a new subpath at the point.
    MoveTo((f64, f64)),
    /// A straight line to the point.
    LineTo((f64, f64)),
    /// A quadratic Bezier curve.
    QuadTo {
        /// The control point.
        control: (f64, f64),
        /// The end point.
        to: (f64, f64),
    },
    /// A cubic Bezier curve.
    CubicTo {
        /// The first control point.
        control1: (f64, f64),
        /// The second control point.
        control2: (f64, f64),
        /// The end point.
        to: (f64, f64),
    },
    /// A straight line back to the start of the current subpath, which ends
    /// it.
    Close,
}

impl PathElement {
    /// The first point of the element, or `None` for [`PathElement::Close`].
    fn first_point(self) -> Option<(f64, f64)> {
        match self {
            Self::MoveTo(point) | Self::LineTo(point) => Some(point),
            Self::QuadTo { control, .. } => Some(control),
            Self::CubicTo { control1, .. } => Some(control1),
            Self::Close => None,
        }
    }

    /// Whether every coordinate is finite.
    pub(crate) fn is_finite(self) -> bool {
        let finite = |(x, y): (f64, f64)| x.is_finite() && y.is_finite();
        match self {
            Self::MoveTo(point) | Self::LineTo(point) => finite(point),
            Self::QuadTo { control, to } => finite(control) && finite(to),
            Self::CubicTo {
                control1,
                control2,
                to,
            } => finite(control1) && finite(control2) && finite(to),
            Self::Close => true,
        }
    }
}

/// A closed shape in local coordinates, filled, stroked or used as a clip.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// An axis-aligned rectangle.
    Rect(Rect),
    /// A rectangle with circular corners of the given radius, clamped to half
    /// the shorter side.
    RoundedRect {
        /// The bounding rectangle.
        rect: Rect,
        /// Corner radius in pixels.
        radius: f64,
    },
    /// The ellipse inscribed in the rectangle.
    Ellipse(Rect),
    /// An outline made of path elements.
    ///
    /// A curve or line before the first [`PathElement::MoveTo`] starts its
    /// subpath at its own first point, and a [`PathElement::Close`] with no
    /// open subpath does nothing.
    Path(Vec<PathElement>),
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
///
/// Every drawn item has a `transform` from its local coordinates to the canvas
/// and an `opacity` from 0 to 1 that multiplies its alpha; see the module
/// documentation for how both apply.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawCommand {
    /// Paints the whole canvas with a color (source-over, inside the active
    /// clip). Usually the first command of a list.
    Background(Color),
    /// Fills a shape with the non-zero fill rule.
    Fill {
        /// The shape, in local coordinates.
        shape: Shape,
        /// From local coordinates to the canvas.
        transform: Affine,
        /// Fill color.
        color: Color,
        /// Multiplies the alpha of `color`, from 0 to 1.
        opacity: f32,
    },
    /// Strokes the outline of a shape, centered on the outline.
    Stroke {
        /// The shape, in local coordinates.
        shape: Shape,
        /// Stroke width in local units; 0 draws nothing.
        width: f64,
        /// From local coordinates to the canvas; it also scales the width.
        transform: Affine,
        /// Stroke color.
        color: Color,
        /// Multiplies the alpha of `color`, from 0 to 1.
        opacity: f32,
    },
    /// Restricts all following commands to the inside of a shape, intersected
    /// with any clip already active, until the matching [`DrawCommand::PopClip`].
    PushClip {
        /// The clip shape, in local coordinates.
        shape: Shape,
        /// From local coordinates to the canvas.
        transform: Affine,
    },
    /// Removes the most recently pushed clip.
    PopClip,
    /// Fills a run of glyphs.
    GlyphRun {
        /// The glyphs, positioned in local coordinates.
        run: GlyphRun,
        /// From local coordinates to the canvas.
        transform: Affine,
        /// Multiplies the alpha of the run's color, from 0 to 1.
        opacity: f32,
    },
    /// Draws a raster image stretched to fill a destination rectangle, sampled
    /// bilinearly.
    Image {
        /// The image.
        image: ImageData,
        /// Where the image is drawn, in local coordinates.
        dst: Rect,
        /// From local coordinates to the canvas.
        transform: Affine,
        /// Multiplies the alpha of every image pixel, from 0 to 1.
        opacity: f32,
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

    /// The color with its alpha multiplied by `opacity` and rounded once to
    /// 8 bits, so every backend paints the same alpha.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the product is clamped to [0, 255] before the cast"
    )]
    pub(crate) fn with_opacity(self, opacity: f32) -> Self {
        let alpha = (f32::from(self.a) * opacity).round().clamp(0.0, 255.0);
        Self {
            a: alpha as u8,
            ..self
        }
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

impl Shape {
    /// Whether every coordinate is finite.
    pub(crate) fn is_finite(&self) -> bool {
        match self {
            Self::Rect(rect) | Self::Ellipse(rect) => rect.is_finite(),
            Self::RoundedRect { rect, radius } => rect.is_finite() && radius.is_finite(),
            Self::Path(elements) => elements.iter().all(|element| element.is_finite()),
        }
    }

    /// The outline of the shape; empty for a rectangle or ellipse that covers
    /// no area and for a path without elements.
    pub(crate) fn to_path(&self) -> kurbo::BezPath {
        use kurbo::Shape as _;
        match self {
            Self::Rect(rect) | Self::RoundedRect { rect, .. } | Self::Ellipse(rect)
                if rect.is_empty() =>
            {
                kurbo::BezPath::new()
            }
            Self::Rect(rect) => rect.to_kurbo().to_path(PATH_TOLERANCE),
            Self::RoundedRect { rect, radius } => rounded_rect_path(*rect, *radius),
            Self::Ellipse(rect) => ellipse_path(*rect),
            Self::Path(elements) => elements_path(elements),
        }
    }
}

/// The outline of path elements. An element before any subpath is open starts
/// one at its first point, so the result always begins with a move, as kurbo
/// requires.
fn elements_path(elements: &[PathElement]) -> kurbo::BezPath {
    use kurbo::PathEl;
    let point = |(x, y): (f64, f64)| kurbo::Point::new(x, y);
    let mut path = Vec::with_capacity(elements.len() + 1);
    for element in elements {
        if path.is_empty() && !matches!(element, PathElement::MoveTo(_)) {
            match element.first_point() {
                Some(start) => path.push(PathEl::MoveTo(point(start))),
                None => continue,
            }
        }
        path.push(match *element {
            PathElement::MoveTo(to) => PathEl::MoveTo(point(to)),
            PathElement::LineTo(to) => PathEl::LineTo(point(to)),
            PathElement::QuadTo { control, to } => PathEl::QuadTo(point(control), point(to)),
            PathElement::CubicTo {
                control1,
                control2,
                to,
            } => PathEl::CurveTo(point(control1), point(control2), point(to)),
            PathElement::Close => PathEl::ClosePath,
        });
    }
    kurbo::BezPath::from_vec(path)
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
    fn affine_composes_like_kurbo() {
        let scale = Affine::scale(2.0, 3.0);
        let translate = Affine::translate(5.0, 7.0);
        // `then` applies the receiver first.
        assert_eq!(scale.then(translate).apply((1.0, 1.0)), (7.0, 10.0));
        assert_eq!(translate.then(scale).apply((1.0, 1.0)), (12.0, 24.0));
        assert_eq!(scale.then(translate), translate * scale);
        let rotate = Affine::new([0.0, 1.0, -1.0, 0.0, 3.0, 4.0]);
        let product = rotate * scale.then(translate);
        assert_eq!(
            product.to_kurbo().as_coeffs(),
            (rotate.to_kurbo() * scale.to_kurbo().then_translate((5.0, 7.0).into())).as_coeffs()
        );
        assert_eq!(Affine::IDENTITY * rotate, rotate);
        assert_eq!(rotate.determinant(), 1.0);
        assert_eq!(scale.determinant(), 6.0);
        assert!(!Affine::scale(0.0, 4.0).has_area());
        assert!(!Affine::new([f64::MAX, 0.0, 0.0, f64::MAX, 0.0, 0.0]).has_area());
        assert!(!Affine::new([f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]).is_finite());
    }

    #[test]
    fn path_without_a_leading_move_starts_at_its_first_point() {
        use kurbo::PathEl;
        let path = Shape::Path(vec![
            PathElement::Close,
            PathElement::QuadTo {
                control: (1.0, 2.0),
                to: (3.0, 4.0),
            },
            PathElement::LineTo((5.0, 6.0)),
            PathElement::Close,
            PathElement::LineTo((7.0, 8.0)),
        ])
        .to_path();
        assert_eq!(
            path.elements(),
            [
                PathEl::MoveTo((1.0, 2.0).into()),
                PathEl::QuadTo((1.0, 2.0).into(), (3.0, 4.0).into()),
                PathEl::LineTo((5.0, 6.0).into()),
                PathEl::ClosePath,
                PathEl::LineTo((7.0, 8.0).into()),
            ]
        );
        let moved = Shape::Path(vec![
            PathElement::MoveTo((1.0, 1.0)),
            PathElement::LineTo((2.0, 1.0)),
        ])
        .to_path();
        assert_eq!(moved.elements().len(), 2);
        assert!(Shape::Path(Vec::new()).to_path().elements().is_empty());
        assert!(
            Shape::Path(vec![PathElement::Close])
                .to_path()
                .elements()
                .is_empty()
        );
        assert!(
            Shape::RoundedRect {
                rect: Rect::new(0.0, 0.0, 4.0, -1.0),
                radius: 2.0
            }
            .to_path()
            .elements()
            .is_empty()
        );
    }

    #[test]
    fn opacity_rounds_alpha_once() {
        let color = Color::rgba(10, 20, 30, 255);
        assert_eq!(color.with_opacity(0.5), Color::rgba(10, 20, 30, 128));
        assert_eq!(color.with_opacity(1.0), color);
        assert_eq!(color.with_opacity(0.0).a, 0);
        assert_eq!(Color::rgba(1, 1, 1, 100).with_opacity(0.25).a, 25);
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
