//! Demo C: data to motion.
//!
//! Reads the records of `examples/data/chart.json` and turns them into an
//! animated bar chart: one bar `bar_<i>` and one label `label_<i>` per
//! record, in record order from 0, each bar as tall as its value relative to
//! the largest one, growing in one after another. Change the data file and
//! the chart follows.
//!
//! ```sh
//! cargo run -p eidorythm-sdk --example demo_c_data_to_motion [output-dir]
//! ```
//!
//! Writes `chart.eido`, `early.png` (at 0.5 s) and `late.png` (at 2.5 s)
//! to `target/demos/demo_c_data_to_motion/`, or to the directory given as
//! the first argument.

mod common;

use std::fs;
use std::path::Path;

use eidorythm_sdk::{
    Color, Duration, Easing, FontWeight, FrameRate, NodeBuilder, Project, ProjectBuilder, Rational,
    Timestamp, animate, rgb, rgba, size, vec2,
};
use serde::Deserialize;

use common::{Failure, at, cpu_backend, output_dir, render_png, save};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

/// The plot area: bars stand on `BASELINE` between `LEFT` and `RIGHT`, and
/// the largest value is `MAX_BAR` pixels tall.
const LEFT: f64 = 72.0;
const RIGHT: f64 = 888.0;
const BASELINE: f64 = 440.0;
const MAX_BAR: f64 = 280.0;

/// How wide a character of the built-in font is, roughly, per pixel of font
/// size; used to center a label under its bar.
const CHAR_WIDTH: f64 = 0.6;

/// The bar colors for the smallest and the largest value.
const LOW: Color = rgb(0.36, 0.5, 1.0);
const HIGH: Color = rgb(0.32, 0.86, 0.72);

/// Fast at first, settling gently: CSS `cubic-bezier(0.16, 1, 0.3, 1)`.
const EASE_OUT: Easing = Easing::CubicBezier {
    x1: 0.16,
    y1: 1.0,
    x2: 0.3,
    y2: 1.0,
};

/// The data file: a chart title and its records.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chart {
    title: String,
    records: Vec<Record>,
}

/// One bar of the chart.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    label: String,
    value: f64,
}

fn main() -> Result<(), Failure> {
    let dir = output_dir()?;
    let mut backend = cpu_backend(WIDTH, HEIGHT)?;

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/data/chart.json");
    let text = fs::read_to_string(&path)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let chart: Chart = serde_json::from_str(&text)
        .map_err(|err| format!("{} is not a chart: {err}", path.display()))?;

    let project = build(&chart)?;
    save(&project, &dir, "chart.eido")?;
    render_png(&project, at("0.5")?, &mut backend, &dir, "early.png")?;
    render_png(&project, at("2.5")?, &mut backend, &dir, "late.png")?;
    Ok(())
}

fn build(chart: &Chart) -> Result<Project, Failure> {
    let count = u32::try_from(chart.records.len())
        .ok()
        .filter(|&count| count > 0)
        .ok_or_else(|| format!("the chart needs 1 to {} records", u32::MAX))?;
    let max = chart
        .records
        .iter()
        .map(|record| record.value)
        .fold(0.0, f64::max);
    if max <= 0.0 || chart.records.iter().any(|record| record.value < 0.0) {
        return Err(Failure::from(
            "the chart needs values of 0 or more, at least one above 0".to_owned(),
        ));
    }

    let ink = rgb(0.95, 0.96, 1.0);
    let mut builder = ProjectBuilder::new()
        .composition(
            "chart",
            WIDTH,
            HEIGHT,
            FrameRate::FPS_30,
            Duration::from_secs(3),
        )
        .node(
            "chart",
            NodeBuilder::rect("background", (f64::from(WIDTH), f64::from(HEIGHT)))
                .fill(rgb(0.06, 0.07, 0.11)),
        )
        .node(
            "chart",
            NodeBuilder::text("title", chart.title.as_str(), 36.0)
                .position((LEFT, 52.0))
                .font_weight(FontWeight::Semibold)
                .color(ink),
        );

    // Guide lines at a quarter, half, three quarters and all of the largest
    // value, then the axis.
    for quarter in 1..=4_u32 {
        let y = BASELINE - MAX_BAR * f64::from(quarter) / 4.0;
        builder = builder.node(
            "chart",
            NodeBuilder::rect(format!("guide_{quarter}"), (RIGHT - LEFT, 1.0))
                .position((LEFT, y))
                .fill(rgba(1.0, 1.0, 1.0, 0.08)),
        );
    }
    builder = builder.node(
        "chart",
        NodeBuilder::rect("axis", (RIGHT - LEFT, 2.0))
            .position((LEFT, BASELINE))
            .fill(rgba(1.0, 1.0, 1.0, 0.35)),
    );

    let slot = (RIGHT - LEFT) / f64::from(count);
    let bar_width = slot * 0.62;
    for ((i, record), step) in chart.records.iter().enumerate().zip(0_u32..) {
        let x = LEFT + slot * f64::from(step) + (slot - bar_width) / 2.0;
        let height = MAX_BAR * record.value / max;
        let center = x + bar_width / 2.0;

        // Bar `i` starts growing at (2 + i) / 10 s and takes 0.9 s; its top
        // rises as it grows, so its foot stays on the baseline.
        let start = Timestamp::new(Rational::new(2 + i64::from(step), 10)?);
        let end = start.checked_add("0.9".parse()?)?;
        builder = builder
            .node(
                "chart",
                NodeBuilder::rounded_rect(format!("bar_{i}"), (bar_width, height), 6.0)
                    .fill(mix(LOW, HIGH, record.value / max))
                    .size(animate([
                        (start, size(bar_width, 0.0), EASE_OUT),
                        (end, size(bar_width, height), Easing::Linear),
                    ]))
                    .position(animate([
                        (start, vec2(x, BASELINE), EASE_OUT),
                        (end, vec2(x, BASELINE - height), Easing::Linear),
                    ])),
            )
            .node(
                "chart",
                NodeBuilder::text(format!("label_{i}"), record.label.as_str(), 20.0)
                    .position((centered(center, &record.label, 20.0), BASELINE + 16.0))
                    .color(rgba(0.95, 0.96, 1.0, 0.7)),
            );

        // The value appears above the bar once it has grown.
        let value = format!("{}", record.value);
        builder = builder.node(
            "chart",
            NodeBuilder::text(format!("value_{i}"), value.as_str(), 20.0)
                .position((centered(center, &value, 20.0), BASELINE - height - 32.0))
                .font_weight(FontWeight::Semibold)
                .color(ink)
                .opacity(animate([
                    (end.checked_sub("0.3".parse()?)?, 0.0, Easing::Linear),
                    (end, 1.0, Easing::Linear),
                ])),
        );
    }
    Ok(builder.build()?)
}

/// The color `t` of the way from `a` to `b`.
fn mix(a: Color, b: Color, t: f64) -> Color {
    let lerp = |from: f64, to: f64| from + (to - from) * t;
    Color {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
}

/// The left edge that roughly centers `text` at `font_size` on `center`.
fn centered(center: f64, text: &str, font_size: f64) -> f64 {
    let chars = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    center - f64::from(chars) * font_size * CHAR_WIDTH / 2.0
}
