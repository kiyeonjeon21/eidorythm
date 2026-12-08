//! Text shaping with Parley from the bundled Inter fonts.
//!
//! Text is shaped once, here, into [`GlyphRun`]s with absolute glyph positions.
//! Renderers only fill those glyphs, so every backend draws exactly the same
//! glyphs at exactly the same positions.
//!
//! Two static Inter 4.1 files are bundled: Regular ([`INTER_REGULAR_TTF`]) and
//! Semibold ([`INTER_SEMIBOLD_TTF`]); [`TextShaper::with_bundled`] picks one by
//! [`FontWeight`]. Each shaper's font collection holds exactly one font file
//! and never sees system fonts: it is created with system font discovery
//! disabled, so no family or weight matching happens and the output does not
//! depend on what is installed on the machine.
//!
//! Letter spacing is extra advance in pixels added by Parley after every
//! character, including the last one, so the line's layout width grows by the
//! spacing once per character. A spacing of exactly 0 is not passed to Parley
//! at all and gives the same layout as before letter spacing existed.

use std::fmt;

use eidorythm_scene::FontWeight;
use parley::fontique::{Collection, CollectionOptions};
use parley::{FontContext, FontFamily, LayoutContext, PositionedLayoutItem, StyleProperty};

use crate::draw::{Affine, Color, DrawCommand, Font, Glyph, GlyphRun, Rect};

/// The bytes of Inter Regular (Inter 4.1, SIL Open Font License 1.1), bundled
/// from `fixtures/fonts/Inter-Regular.ttf`.
pub const INTER_REGULAR_TTF: &[u8] = include_bytes!("../../../fixtures/fonts/Inter-Regular.ttf");

/// The bytes of Inter Semibold (Inter 4.1, SIL Open Font License 1.1),
/// bundled from `fixtures/fonts/Inter-SemiBold.ttf`.
pub const INTER_SEMIBOLD_TTF: &[u8] = include_bytes!("../../../fixtures/fonts/Inter-SemiBold.ttf");

/// The family name the bundled Regular font registers under.
pub const INTER_FAMILY: &str = "Inter";

/// The bytes of the bundled Inter file for `weight`.
#[must_use]
pub fn bundled_font_bytes(weight: FontWeight) -> &'static [u8] {
    match weight {
        FontWeight::Regular => INTER_REGULAR_TTF,
        FontWeight::Semibold => INTER_SEMIBOLD_TTF,
    }
}

/// An error from shaping text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextError {
    /// The bundled font bytes could not be registered as a font family.
    FontNotLoaded,
    /// The font size is not a finite positive number.
    InvalidFontSize,
    /// The letter spacing is not a finite number.
    InvalidLetterSpacing,
    /// The text is empty or produced no glyphs.
    NoGlyphs,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FontNotLoaded => f.write_str("the bundled font could not be loaded"),
            Self::InvalidFontSize => f.write_str("font size must be finite and positive"),
            Self::InvalidLetterSpacing => f.write_str("letter spacing must be finite"),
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

/// Shapes text with Parley using exactly one font file.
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
        Self::with_bundled(FontWeight::Regular)
    }

    /// Creates a shaper whose font collection holds only the bundled Inter
    /// file for `weight` ([`bundled_font_bytes`]).
    ///
    /// # Errors
    ///
    /// Returns [`TextError::FontNotLoaded`] if the bundled bytes do not
    /// register as a font family.
    pub fn with_bundled(weight: FontWeight) -> Result<Self, TextError> {
        Self::with_font(&Font::from_static(bundled_font_bytes(weight), 0))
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
    /// `letter_spacing` is extra advance in pixels after every character,
    /// the last one included: positive widens the line, negative tightens it,
    /// and 0 leaves the layout unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`TextError::InvalidFontSize`] for a non-finite or non-positive
    /// size, [`TextError::InvalidLetterSpacing`] for a non-finite spacing and
    /// [`TextError::NoGlyphs`] when nothing was shaped.
    pub fn shape_line(
        &mut self,
        text: &str,
        font_size: f32,
        letter_spacing: f32,
        x: f64,
        y: f64,
        color: Color,
    ) -> Result<ShapedLine, TextError> {
        if !font_size.is_finite() || font_size <= 0.0 {
            return Err(TextError::InvalidFontSize);
        }
        if !letter_spacing.is_finite() {
            return Err(TextError::InvalidLetterSpacing);
        }
        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::named(&self.family)));
        builder.push_default(StyleProperty::FontSize(font_size));
        // Pushed only when non-zero, so 0 takes exactly the unspaced path.
        if letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(letter_spacing));
        }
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
            .shape_line("Hello", 32.0, 0.0, 10.0, 20.0, Color::rgb(0, 0, 0))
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
            .shape_line("Eidorythm 0.1", 24.0, 0.0, 0.0, 0.0, color)
            .unwrap();
        let again = a
            .shape_line("Eidorythm 0.1", 24.0, 0.0, 0.0, 0.0, color)
            .unwrap();
        let other = b
            .shape_line("Eidorythm 0.1", 24.0, 0.0, 0.0, 0.0, color)
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(first, other);
    }

    #[test]
    fn shaping_rejects_bad_input() {
        let mut shaper = TextShaper::with_bundled_inter().unwrap();
        let black = Color::rgb(0, 0, 0);
        assert_eq!(
            shaper.shape_line("x", 0.0, 0.0, 0.0, 0.0, black),
            Err(TextError::InvalidFontSize)
        );
        assert_eq!(
            shaper.shape_line("x", f32::NAN, 0.0, 0.0, 0.0, black),
            Err(TextError::InvalidFontSize)
        );
        assert_eq!(
            shaper.shape_line("", 12.0, 0.0, 0.0, 0.0, black),
            Err(TextError::NoGlyphs)
        );
    }

    /// The family name and weight a font file's name and OS/2 tables declare.
    fn registered_face(bytes: &'static [u8]) -> (String, f32) {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        let registered =
            collection.register_fonts(Font::from_static(bytes, 0).font_data().data.clone(), None);
        assert_eq!(registered.len(), 1, "one family per file");
        let (family, fonts) = &registered[0];
        assert_eq!(fonts.len(), 1, "one face per file");
        let name = collection.family_name(*family).unwrap().to_owned();
        (name, fonts[0].weight().value())
    }

    #[test]
    fn bundled_files_are_inter_regular_and_semibold() {
        assert_eq!(
            registered_face(INTER_REGULAR_TTF),
            (INTER_FAMILY.to_owned(), 400.0)
        );
        assert_eq!(
            registered_face(INTER_SEMIBOLD_TTF),
            (INTER_FAMILY.to_owned(), 600.0)
        );
        assert_ne!(INTER_REGULAR_TTF, INTER_SEMIBOLD_TTF);
        assert_eq!(bundled_font_bytes(FontWeight::Regular), INTER_REGULAR_TTF);
        assert_eq!(bundled_font_bytes(FontWeight::Semibold), INTER_SEMIBOLD_TTF);
    }

    #[test]
    fn semibold_shaper_uses_the_semibold_file_and_is_wider() {
        let black = Color::rgb(0, 0, 0);
        let mut regular = TextShaper::with_bundled(FontWeight::Regular).unwrap();
        let mut semibold = TextShaper::with_bundled(FontWeight::Semibold).unwrap();
        let thin = regular
            .shape_line("Eidorythm", 48.0, 0.0, 0.0, 0.0, black)
            .unwrap();
        let heavy = semibold
            .shape_line("Eidorythm", 48.0, 0.0, 0.0, 0.0, black)
            .unwrap();
        for run in &thin.runs {
            assert_eq!(run.font.bytes(), INTER_REGULAR_TTF);
        }
        for run in &heavy.runs {
            assert_eq!(run.font.bytes(), INTER_SEMIBOLD_TTF);
            assert_ne!(run.font.bytes(), INTER_REGULAR_TTF);
        }
        assert!(heavy.bounds.width > thin.bounds.width);
    }

    fn glyph_xs(line: &ShapedLine) -> Vec<f32> {
        line.runs
            .iter()
            .flat_map(|r| &r.glyphs)
            .map(|g| g.x)
            .collect()
    }

    #[test]
    fn letter_spacing_widens_or_tightens_the_line() {
        let black = Color::rgb(0, 0, 0);
        let mut shaper = TextShaper::with_bundled_inter().unwrap();
        let plain = shaper
            .shape_line("Hello", 32.0, 0.0, 10.0, 20.0, black)
            .unwrap();
        let wide = shaper
            .shape_line("Hello", 32.0, 5.0, 10.0, 20.0, black)
            .unwrap();
        let tight = shaper
            .shape_line("Hello", 32.0, -2.0, 10.0, 20.0, black)
            .unwrap();
        let (plain_xs, wide_xs, tight_xs) = (glyph_xs(&plain), glyph_xs(&wide), glyph_xs(&tight));
        assert_eq!(plain_xs.len(), 5);
        assert_eq!(wide_xs.len(), 5);
        assert_eq!(tight_xs.len(), 5);
        // The first glyph stays at the origin; every later one moves by the
        // spacing once per character before it.
        assert!((wide_xs[0] - plain_xs[0]).abs() < f32::EPSILON);
        assert!((tight_xs[0] - plain_xs[0]).abs() < f32::EPSILON);
        for i in 1..5 {
            assert!(wide_xs[i] > plain_xs[i], "glyph {i} moves right");
            assert!(tight_xs[i] < plain_xs[i], "glyph {i} moves left");
            #[expect(clippy::cast_precision_loss, reason = "small index")]
            let n = i as f32;
            assert!((wide_xs[i] - plain_xs[i] - 5.0 * n).abs() < 1e-3);
            assert!((tight_xs[i] - plain_xs[i] + 2.0 * n).abs() < 1e-3);
        }
        assert!(wide.bounds.width > plain.bounds.width);
        assert!(tight.bounds.width < plain.bounds.width);
        assert_eq!(wide.bounds.height, plain.bounds.height);
    }

    #[test]
    fn letter_spacing_is_also_added_after_the_last_glyph() {
        // Parley adds the spacing to the advance of every character, the last
        // one included, so the layout width grows by one spacing per
        // character: 5 characters at 5 px give 25 px more.
        let black = Color::rgb(0, 0, 0);
        let mut shaper = TextShaper::with_bundled_inter().unwrap();
        let plain = shaper
            .shape_line("Hello", 32.0, 0.0, 0.0, 0.0, black)
            .unwrap();
        let wide = shaper
            .shape_line("Hello", 32.0, 5.0, 0.0, 0.0, black)
            .unwrap();
        let tight = shaper
            .shape_line("Hello", 32.0, -2.0, 0.0, 0.0, black)
            .unwrap();
        assert!((wide.bounds.width - plain.bounds.width - 25.0).abs() < 1e-3);
        assert!((tight.bounds.width - plain.bounds.width + 10.0).abs() < 1e-3);
    }

    #[test]
    fn zero_letter_spacing_keeps_the_unspaced_layout() {
        // Glyph ids and positions of "Hello" at 32 px from (10, 20), recorded
        // before letter spacing existed.
        let before: [(u32, f32, f32); 5] = [
            (161, 10.0, 51.0),
            (614, 33.781_25, 51.0),
            (736, 52.4375, 51.0),
            (736, 60.1875, 51.0),
            (790, 67.9375, 51.0),
        ];
        let black = Color::rgb(0, 0, 0);
        let mut a = TextShaper::with_bundled_inter().unwrap();
        let mut b = TextShaper::with_bundled_inter().unwrap();
        let zero = a.shape_line("Hello", 32.0, 0.0, 10.0, 20.0, black).unwrap();
        let glyphs: Vec<(u32, f32, f32)> = zero
            .runs
            .iter()
            .flat_map(|r| &r.glyphs)
            .map(|g| (g.id, g.x, g.y))
            .collect();
        assert_eq!(glyphs, before);
        assert!((zero.bounds.width - 77.125).abs() < f64::EPSILON);
        let negative_zero = b
            .shape_line("Hello", 32.0, -0.0, 10.0, 20.0, black)
            .unwrap();
        assert_eq!(zero, negative_zero);
    }

    #[test]
    fn non_finite_letter_spacing_is_rejected() {
        let mut shaper = TextShaper::with_bundled_inter().unwrap();
        let black = Color::rgb(0, 0, 0);
        for spacing in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                shaper.shape_line("x", 12.0, spacing, 0.0, 0.0, black),
                Err(TextError::InvalidLetterSpacing)
            );
        }
    }
}
