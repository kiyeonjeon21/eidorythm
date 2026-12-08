//! Demo E: variations of one composition.
//!
//! One function, [`build`], makes the whole composition from a
//! [`Variation`]: its text, its colors and the data of its bar strip. It is
//! called for three variations, and each result is saved and rendered at the
//! same time.
//!
//! ```sh
//! cargo run -p eidorythm-sdk --example demo_e_variations [output-dir]
//! ```
//!
//! Writes `variation_1.png` to `variation_3.png` (all at 2 s) and
//! `variation_1.eido` to `variation_3.eido` to
//! `target/demos/demo_e_variations/`, or to the directory given as the first
//! argument.

mod common;

use eidorythm_sdk::{
    Color, Duration, Easing, FontWeight, FrameRate, NodeBuilder, Project, ProjectBuilder, Rational,
    Timestamp, animate, rgb, size, vec2,
};

use common::{Failure, at, cpu_backend, output_dir, render_png, save};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

/// Fast at first, settling gently: CSS `cubic-bezier(0.16, 1, 0.3, 1)`.
const EASE_OUT: Easing = Easing::CubicBezier {
    x1: 0.16,
    y1: 1.0,
    x2: 0.3,
    y2: 1.0,
};

/// What changes from one variation to the next.
struct Variation {
    /// The headline.
    title: &'static str,
    /// The line under the headline.
    subtitle: &'static str,
    /// The background color.
    background: Color,
    /// The color of the text.
    ink: Color,
    /// The color of the disc, the rule and the bars.
    accent: Color,
    /// The values of the bar strip, one bar each.
    values: &'static [f64],
}

/// How opaque the subtitle is over the background: the ink at this opacity,
/// so the line under the headline reads quieter than the headline itself.
const SUBTITLE_OPACITY: f64 = 0.75;

fn main() -> Result<(), Failure> {
    let dir = output_dir()?;
    let mut backend = cpu_backend(WIDTH, HEIGHT)?;

    let time = Timestamp::from_secs(2);
    for (number, variation) in (1..).zip(&variations()) {
        let project = build(variation)?;
        save(&project, &dir, &format!("variation_{number}.eido"))?;
        render_png(
            &project,
            time,
            &mut backend,
            &dir,
            &format!("variation_{number}.png"),
        )?;
    }
    Ok(())
}

/// The three variations: a light, a dark and a warm one. Each ink reaches
/// WCAG AA contrast (4.5:1) against its background, the subtitle at
/// [`SUBTITLE_OPACITY`] included.
fn variations() -> [Variation; 3] {
    [
        Variation {
            title: "Spring launch",
            subtitle: "Fresh picks for the season",
            background: rgb(0.97, 0.95, 0.9),
            ink: rgb(0.12, 0.16, 0.14),
            accent: rgb(0.18, 0.62, 0.42),
            values: &[3.0, 5.0, 4.0, 7.0, 9.0],
        },
        Variation {
            title: "Night shift",
            subtitle: "Seven nights, one dashboard",
            background: rgb(0.07, 0.06, 0.14),
            ink: rgb(0.94, 0.93, 1.0),
            accent: rgb(0.62, 0.5, 1.0),
            values: &[8.0, 6.0, 7.0, 4.0, 5.0, 3.0, 6.0],
        },
        Variation {
            title: "Quarterly report",
            subtitle: "Four quarters of steady growth",
            background: rgb(0.98, 0.52, 0.26),
            ink: rgb(0.14, 0.05, 0.03),
            accent: rgb(1.0, 0.93, 0.8),
            values: &[2.0, 4.0, 6.0, 9.0],
        },
    ]
}

/// The composition for one variation: a background, a disc, the headline
/// and subtitle rising into place, a rule and a strip of bars, one per
/// value, as tall as the value relative to the largest one.
fn build(variation: &Variation) -> Result<Project, Failure> {
    let zero = Timestamp::ZERO;
    let settle = at("1.2")?;
    let max = variation.values.iter().copied().fold(0.0, f64::max);
    if max <= 0.0 {
        return Err(Failure::from(format!(
            "the variation {:?} needs a value above 0",
            variation.title
        )));
    }

    let mut builder = ProjectBuilder::new()
        .composition(
            "card",
            WIDTH,
            HEIGHT,
            FrameRate::FPS_30,
            Duration::from_secs(3),
        )
        .node(
            "card",
            NodeBuilder::rect("background", (f64::from(WIDTH), f64::from(HEIGHT)))
                .fill(variation.background),
        )
        .node(
            "card",
            NodeBuilder::ellipse("disc", (300.0, 300.0))
                .anchor((150.0, 150.0))
                .position((820.0, 130.0))
                .fill(variation.accent)
                .opacity(0.9)
                .scale(animate([
                    (zero, vec2(0.6, 0.6), EASE_OUT),
                    (settle, vec2(1.0, 1.0), Easing::Linear),
                ])),
        )
        .node(
            "card",
            NodeBuilder::group("headline")
                .position(animate([
                    (zero, vec2(80.0, 170.0), EASE_OUT),
                    (settle, vec2(80.0, 130.0), Easing::Linear),
                ]))
                .opacity(animate([
                    (zero, 0.0, EASE_OUT),
                    (at("0.8")?, 1.0, Easing::Linear),
                ]))
                .child(
                    NodeBuilder::text("title", variation.title, 64.0)
                        .font_weight(FontWeight::Semibold)
                        .color(variation.ink),
                )
                .child(
                    NodeBuilder::text("subtitle", variation.subtitle, 26.0)
                        .position((2.0, 88.0))
                        .color(variation.ink)
                        .opacity(SUBTITLE_OPACITY),
                ),
        )
        .node(
            "card",
            NodeBuilder::rect("rule", (0.0, 4.0))
                .position((82.0, 272.0))
                .fill(variation.accent)
                .size(animate([
                    (at("0.4")?, size(0.0, 4.0), EASE_OUT),
                    (settle, size(160.0, 4.0), Easing::Linear),
                ])),
        );

    // The bar strip: bars of equal width standing on one line, growing in
    // one after another.
    let baseline = 470.0;
    let tallest = 130.0;
    let bar_width = 36.0;
    let gap = 14.0;
    for (step, value) in (0_u32..).zip(variation.values) {
        let x = 80.0 + f64::from(step) * (bar_width + gap);
        let height = tallest * value / max;
        let start = Timestamp::new(Rational::new(5 + i64::from(step), 10)?);
        let end = start.checked_add("0.8".parse()?)?;
        builder = builder.node(
            "card",
            NodeBuilder::rounded_rect(format!("bar_{step}"), (bar_width, height), 4.0)
                .fill(variation.accent)
                .size(animate([
                    (start, size(bar_width, 0.0), EASE_OUT),
                    (end, size(bar_width, height), Easing::Linear),
                ]))
                .position(animate([
                    (start, vec2(x, baseline), EASE_OUT),
                    (end, vec2(x, baseline - height), Easing::Linear),
                ])),
        );
    }
    Ok(builder.build()?)
}

#[cfg(test)]
mod tests {
    use eidorythm_sdk::Color;

    use super::{SUBTITLE_OPACITY, variations};

    /// The WCAG 2.x contrast ratio of two opaque colors, from 1 (none) to 21
    /// (black on white).
    fn contrast(a: Color, b: Color) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// The WCAG relative luminance of an sRGB color: each channel through
    /// the sRGB transfer function to linear light, then weighted.
    fn luminance(color: Color) -> f64 {
        let linear = |c: f64| {
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    }

    /// `ink` drawn at `opacity` over `background`, blended in non-linear
    /// sRGB as the renderer blends.
    fn over(ink: Color, background: Color, opacity: f64) -> Color {
        let blend = |fg: f64, bg: f64| opacity * fg + (1.0 - opacity) * bg;
        Color {
            r: blend(ink.r, background.r),
            g: blend(ink.g, background.g),
            b: blend(ink.b, background.b),
            a: 1.0,
        }
    }

    #[test]
    fn every_variation_meets_wcag_aa_contrast() {
        for variation in variations() {
            let title = contrast(variation.ink, variation.background);
            let subtitle = contrast(
                over(variation.ink, variation.background, SUBTITLE_OPACITY),
                variation.background,
            );
            assert!(
                title >= 4.5,
                "{:?}: the title contrast is {title:.2}:1",
                variation.title
            );
            assert!(
                subtitle >= 4.5,
                "{:?}: the subtitle contrast is {subtitle:.2}:1",
                variation.title
            );
        }
    }
}
