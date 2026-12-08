//! Text shaping with Parley from the bundled Inter font.
//!
//! Text is shaped once, here, into [`GlyphRun`]s with absolute glyph positions.
//! Renderers only fill those glyphs, so every backend draws exactly the same
//! glyphs at exactly the same positions.
//!
//! The font collection never sees system fonts: it is created with system
//! font discovery disabled and only the bundled font is registered, so the
//! output does not depend on what is installed on the machine.

use std::fmt;

use parley::fontique::{Collection, CollectionOptions};
use parley::{FontContext, FontFamily, LayoutContext, PositionedLayoutItem, StyleProperty};

use crate::draw::{Affine, Color, DrawCommand, Font, Glyph, GlyphRun, Rect};

/// The bytes of Inter Regular (Inter 4.1, SIL Open Font License 1.1), bundled
/// from `fixtures/fonts/Inter-Regular.ttf`.
pub const INTER_REGULAR_TTF: &[u8] = include_bytes!("../../../fixtures/fonts/Inter-Regular.ttf");

/// The family name the bundled font registers under.
pub const INTER_FAMILY: &str = "Inter";

/// An error from shaping text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextError {
    /// The bundled font bytes could not be registered as a font family.
    FontNotLoaded,
    /// The font size is not a finite positive number.
    InvalidFontSize,
    /// The text is empty or produced no glyphs.
    NoGlyphs,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FontNotLoaded => f.write_str("the bundled font could not be loaded"),
            Self::InvalidFontSize => f.write_str("font size must be finite and positive"),
            Self::NoGlyphs => f.write_str("the text produced no glyphs"),
        }
    }
}

impl std::error::Error for TextError {}

/// A single line of shaped text, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedLine {
    /// Glyph runs with absolute canvas positions.
    pub runs: Vec<GlyphRun>,
    /// The layout box of the line: from its origin, the advance width by the
    /// line height.
    pub bounds: Rect,
}

impl ShapedLine {
    /// The draw commands that fill this line's glyphs, untransformed and fully
    /// opaque.
    pub fn commands(&self) -> impl Iterator<Item = DrawCommand> + '_ {
        self.runs.iter().cloned().map(|run| DrawCommand::GlyphRun {
            run,
            transform: Affine::IDENTITY,
            opacity: 1.0,
        })
    }
}

/// Shapes text with Parley using only the bundled Inter font.
pub struct TextShaper {
    font_cx: FontContext,
    layout_cx: LayoutContext<()>,
    family: String,
}

impl fmt::Debug for TextShaper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextShaper")
            .field("family", &self.family)
            .finish_non_exhaustive()
    }
}

impl TextShaper {
    /// Creates a shaper whose font collection holds only the bundled Inter
    /// Regular.
    ///
    /// # Errors
    ///
    /// Returns [`TextError::FontNotLoaded`] if the bundled bytes do not
    /// register as a font family.
    pub fn with_bundled_inter() -> Result<Self, TextError> {
        Self::with_font(&Font::from_static(INTER_REGULAR_TTF, 0))
    }

    /// Creates a shaper whose font collection holds only `font`.
    ///
    /// # Errors
    ///
    /// Returns [`TextError::FontNotLoaded`] if the font does not register as a
    /// font family.
    pub fn with_font(font: &Font) -> Result<Self, TextError> {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        let registered = collection.register_fonts(font.font_data().data.clone(), None);
        let family_id = registered
            .first()
            .map(|(id, _)| *id)
            .ok_or(TextError::FontNotLoaded)?;
        let family = collection
            .family_name(family_id)
            .ok_or(TextError::FontNotLoaded)?
            .to_owned();
        Ok(Self {
            font_cx: FontContext {
                collection,
                source_cache: parley::fontique::SourceCache::default(),
            },
            layout_cx: LayoutContext::new(),
            family,
        })
    }

    /// The family name text is shaped with.
    #[must_use]
    pub fn family(&self) -> &str {
        &self.family
    }

    /// Lays out `text` as one unwrapped line whose layout box starts at
    /// `(x, y)` (top-left), and returns its glyph runs with absolute positions.
    ///
    /// # Errors
    ///
    /// Returns [`TextError::InvalidFontSize`] for a non-finite or non-positive
    /// size and [`TextError::NoGlyphs`] when nothing was shaped.
    pub fn shape_line(
        &mut self,
        text: &str,
        font_size: f32,
        x: f64,
        y: f64,
        color: Color,
    ) -> Result<ShapedLine, TextError> {
        if !font_size.is_finite() || font_size <= 0.0 {
            return Err(TextError::InvalidFontSize);
        }
        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::named(&self.family)));
        builder.push_default(StyleProperty::FontSize(font_size));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);

        let mut runs = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let run = glyph_run.run();
                let glyphs: Vec<Glyph> = glyph_run
                    .positioned_glyphs()
                    .map(|g| Glyph {
                        id: g.id,
                        x: offset(x, g.x),
                        y: offset(y, g.y),
                    })
                    .collect();
                if glyphs.is_empty() {
                    continue;
                }
                runs.push(GlyphRun {
                    font: Font::from_font_data(run.font().clone()),
                    font_size: run.font_size(),
                    normalized_coords: run
                        .normalized_coords()
                        .iter()
                        .map(|c| c.to_bits())
                        .collect(),
                    color,
                    glyphs,
                });
            }
        }
        if runs.is_empty() {
            return Err(TextError::NoGlyphs);
        }
        Ok(ShapedLine {
            runs,
            bounds: Rect::new(x, y, f64::from(layout.width()), f64::from(layout.height())),
        })
    }
}

/// Adds a layout-relative glyph coordinate to an absolute origin.
#[expect(
    clippy::cast_possible_truncation,
    reason = "glyph positions are f32 in every renderer; canvas coordinates are far below f32 precision limits"
)]
fn offset(origin: f64, value: f32) -> f32 {
    (origin + f64::from(value)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_inter_registers_as_inter() {
        let shaper = TextShaper::with_bundled_inter().unwrap();
        assert_eq!(shaper.family(), INTER_FAMILY);
    }

    #[test]
    fn shaping_produces_positioned_glyphs_from_the_bundled_font() {
        let mut shaper = TextShaper::with_bundled_inter().unwrap();
        let line = shaper
            .shape_line("Hello", 32.0, 10.0, 20.0, Color::rgb(0, 0, 0))
            .unwrap();
        let glyphs: Vec<&Glyph> = line.runs.iter().flat_map(|r| &r.glyphs).collect();
        assert_eq!(glyphs.len(), 5);
        assert!(glyphs.iter().all(|g| g.id != 0), "no .notdef glyphs");
        assert!(glyphs.windows(2).all(|w| w[0].x < w[1].x), "advancing pen");
        for run in &line.runs {
            assert_eq!(run.font.bytes(), INTER_REGULAR_TTF);
            assert!((run.font_size - 32.0).abs() < f32::EPSILON);
            assert!(run.normalized_coords.is_empty(), "static font");
        }
        let first = glyphs[0];
        assert!(f64::from(first.x) >= 10.0);
        assert!(f64::from(first.y) > 20.0 && f64::from(first.y) < line.bounds.bottom());
        assert!(line.bounds.width > 0.0 && line.bounds.height > 0.0);
    }

    #[test]
    fn shaping_is_deterministic() {
        let mut a = TextShaper::with_bundled_inter().unwrap();
        let mut b = TextShaper::with_bundled_inter().unwrap();
        let color = Color::rgb(10, 20, 30);
        let first = a
            .shape_line("Eidorythm 0.1", 24.0, 0.0, 0.0, color)
            .unwrap();
        let again = a
            .shape_line("Eidorythm 0.1", 24.0, 0.0, 0.0, color)
            .unwrap();
        let other = b
            .shape_line("Eidorythm 0.1", 24.0, 0.0, 0.0, color)
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(first, other);
    }

    #[test]
    fn shaping_rejects_bad_input() {
        let mut shaper = TextShaper::with_bundled_inter().unwrap();
        let black = Color::rgb(0, 0, 0);
        assert_eq!(
            shaper.shape_line("x", 0.0, 0.0, 0.0, black),
            Err(TextError::InvalidFontSize)
        );
        assert_eq!(
            shaper.shape_line("x", f32::NAN, 0.0, 0.0, black),
            Err(TextError::InvalidFontSize)
        );
        assert_eq!(
            shaper.shape_line("", 12.0, 0.0, 0.0, black),
            Err(TextError::NoGlyphs)
        );
    }
}
