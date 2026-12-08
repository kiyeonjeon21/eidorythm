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

fn main() -> Result<(), Failure> {
    let dir = output_dir()?;
    let mut backend = cpu_backend(WIDTH, HEIGHT)?;

    let variations = [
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
            ink: rgb(1.0, 0.98, 0.95),
            accent: rgb(0.16, 0.1, 0.24),
            values: &[2.0, 4.0, 6.0, 9.0],
        },
    ];

    let time = Timestamp::from_secs(2);
    for (number, variation) in (1..).zip(&variations) {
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
                        .opacity(0.75),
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
