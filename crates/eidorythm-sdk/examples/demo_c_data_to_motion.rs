//! Demo C: data to motion.
//!
//! Reads the records of `examples/data/chart.json` and turns them into an
//! animated bar chart: one bar `bar_<i>` and one label `label_<i>` per
//! record, in record order from 0, growing in one after another. One y scale
//! places the bars, the gridlines `guide_<n>` and their value labels
//! `tick_<n>` (`tick_0` at the baseline): it runs from 0 to the first round
//! tick at or above the largest value, in at most five round steps (1, 2,
//! 2.5 or 5 times a power of ten), so a bar ends where the labels say its
//! value is. Change the data file and the chart and its scale follow.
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
use std::path::{Path, PathBuf};

use eidorythm_render::text::TextShaper;
use eidorythm_sdk::{
    Color, Duration, Easing, FontWeight, FrameRate, NodeBuilder, Project, ProjectBuilder, Rational,
    Timestamp, animate, rgb, rgba, size, vec2,
};
use serde::Deserialize;

use common::{Failure, at, cpu_backend, output_dir, render_png, save};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

/// The plot area: bars stand on `BASELINE` between `LEFT` and `RIGHT`, and
/// the top of the scale is `MAX_BAR` pixels above it. The tick labels stand
/// in the margin left of `LEFT`.
const LEFT: f64 = 72.0;
const RIGHT: f64 = 888.0;
const BASELINE: f64 = 440.0;
const MAX_BAR: f64 = 280.0;

/// The most gridlines above the baseline.
const MAX_TICKS: u32 = 5;

/// The tick labels: the flagship chart's tick style (Inter Regular 24 px in
/// a muted blue-grey on its 1920 x 1080 canvas) at half the size for this
/// 960 x 540 one, their right edge `TICK_GAP` pixels left of the plot.
const TICK_SIZE: f32 = 12.0;
const TICK_GAP: f64 = 12.0;
const TICK_COLOR: Color = rgb(0.6, 0.64, 0.75);

/// The thickness of a gridline and of the axis.
const GUIDE_THICKNESS: f64 = 1.0;
const AXIS_THICKNESS: f64 = 2.0;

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

    let project = build(&read_chart(&chart_path())?)?;
    save(&project, &dir, "chart.eido")?;
    render_png(&project, at("0.5")?, &mut backend, &dir, "early.png")?;
    render_png(&project, at("2.5")?, &mut backend, &dir, "late.png")?;
    Ok(())
}

/// The shipped data file, `examples/data/chart.json`.
fn chart_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/data/chart.json")
}

/// The chart in the data file at `path`.
fn read_chart(path: &Path) -> Result<Chart, Failure> {
    let text =
        fs::read_to_string(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(serde_json::from_str(&text)
        .map_err(|err| format!("{} is not a chart: {err}", path.display()))?)
}

/// The y scale shared by the bars, the gridlines and the tick labels: a
/// tick every `step` from 0 up to the top of the scale, `step * ticks`.
struct Scale {
    /// The value between two neighboring ticks: 1, 2, 2.5 or 5 times a power
    /// of ten.
    step: f64,
    /// How many ticks stand above 0, from 1 to [`MAX_TICKS`].
    ticks: u32,
    /// How many decimals a multiple of `step` needs to print exactly.
    decimals: usize,
}

impl Scale {
    /// The scale for values from 0 to `max`: the smallest round step that
    /// reaches `max` in at most [`MAX_TICKS`] steps.
    fn for_max(max: f64) -> Result<Self, Failure> {
        if !(max.is_finite() && max > 0.0) {
            return Err(Failure::from(format!(
                "a scale needs a finite largest value above 0, not {max}"
            )));
        }
        // The power of ten at or just below the smallest step that can work;
        // the round step is at least that and less than a hundred times it.
        let least = max / f64::from(MAX_TICKS);
        let mut exponent = 0_i32;
        while 10_f64.powi(exponent + 1) <= least {
            exponent += 1;
        }
        while 10_f64.powi(exponent) > least {
            exponent -= 1;
        }
        for exponent in exponent - 1..=exponent + 1 {
            for (mantissa, extra_decimal) in [(1.0, 0), (2.0, 0), (2.5, 1), (5.0, 0)] {
                let step = mantissa * 10_f64.powi(exponent);
                // The tolerance keeps a value that is a multiple of the step,
                // up to rounding, from getting a tick of its own above it.
                let reaches = |ticks: u32| step * f64::from(ticks) >= max * (1.0 - 1e-12);
                if let Some(ticks) = (1..=MAX_TICKS).find(|&ticks| reaches(ticks)) {
                    return Ok(Self {
                        step,
                        ticks,
                        decimals: usize::try_from(extra_decimal - exponent).unwrap_or(0),
                    });
                }
            }
        }
        Err(Failure::from(format!("no round scale fits {max}")))
    }

    /// The top of the scale: the value of the highest tick.
    fn top(&self) -> f64 {
        self.tick(self.ticks)
    }

    /// The value of tick `n`, 0 at the baseline.
    fn tick(&self, n: u32) -> f64 {
        self.step * f64::from(n)
    }

    /// The label of tick `n`: its value, with no trailing zeros or point.
    fn label(&self, n: u32) -> String {
        let text = format!("{:.*}", self.decimals, self.tick(n));
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        }
    }

    /// How tall a bar of `value` is.
    fn height(&self, value: f64) -> f64 {
        MAX_BAR * value / self.top()
    }
}

/// The chart project for `chart`; nothing is read or written.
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
    let scale = Scale::for_max(max)?;
    let mut shaper = TextShaper::with_bundled(FontWeight::Regular)
        .map_err(|err| format!("cannot measure the tick labels: {err}"))?;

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

    // A gridline at every tick above 0, then the axis at 0, and the value of
    // each, right-aligned in the margin and centered on its line.
    for n in 1..=scale.ticks {
        builder = builder.node(
            "chart",
            NodeBuilder::rect(format!("guide_{n}"), (RIGHT - LEFT, GUIDE_THICKNESS))
                .position((LEFT, BASELINE - scale.height(scale.tick(n))))
                .fill(rgba(1.0, 1.0, 1.0, 0.08)),
        );
    }
    builder = builder.node(
        "chart",
        NodeBuilder::rect("axis", (RIGHT - LEFT, AXIS_THICKNESS))
            .position((LEFT, BASELINE))
            .fill(rgba(1.0, 1.0, 1.0, 0.35)),
    );
    for n in 0..=scale.ticks {
        let (line, thickness) = if n == 0 {
            (BASELINE, AXIS_THICKNESS)
        } else {
            (BASELINE - scale.height(scale.tick(n)), GUIDE_THICKNESS)
        };
        let label = scale.label(n);
        let (width, height) = text_box(&mut shaper, &label, TICK_SIZE)?;
        builder = builder.node(
            "chart",
            NodeBuilder::text(format!("tick_{n}"), label.as_str(), f64::from(TICK_SIZE))
                .position((
                    LEFT - TICK_GAP - width,
                    line + thickness / 2.0 - height / 2.0,
                ))
                .color(TICK_COLOR),
        );
    }

    let slot = (RIGHT - LEFT) / f64::from(count);
    let bar_width = slot * 0.62;
    for ((i, record), step) in chart.records.iter().enumerate().zip(0_u32..) {
        let x = LEFT + slot * f64::from(step) + (slot - bar_width) / 2.0;
        let height = scale.height(record.value);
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

/// The width and height of the layout box of `text` in Inter Regular at
/// `font_size`, the box a text node's position places, measured with the
/// renderer's own shaper so that the labels line up exactly.
fn text_box(shaper: &mut TextShaper, text: &str, font_size: f32) -> Result<(f64, f64), Failure> {
    let line = shaper
        .shape_line(
            text,
            font_size,
            0.0,
            0.0,
            0.0,
            eidorythm_render::Color::rgb(0, 0, 0),
        )
        .map_err(|err| format!("cannot measure {text:?}: {err}"))?;
    Ok((line.bounds.width, line.bounds.height))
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

#[cfg(test)]
mod tests {
    use eidorythm_render::text::TextShaper;
    use eidorythm_sdk::{
        Animatable, FontWeight, Node, NodeContent, Project, Size, Vec2, find_node,
    };

    use super::{
        BASELINE, Chart, HEIGHT, LEFT, Record, TICK_SIZE, WIDTH, build, chart_path, read_chart,
        text_box,
    };

    /// The last value of `value`: where its animation settles.
    fn settled<T: Copy>(value: &Animatable<T>) -> T {
        match value {
            Animatable::Static(value) => *value,
            Animatable::Keyframes(keyframes) => keyframes.last().expect("a keyframe").value,
        }
    }

    fn node<'a>(project: &'a Project, id: &str) -> &'a Node {
        find_node(project, id).unwrap_or_else(|| panic!("no node {id}"))
    }

    fn position(project: &Project, id: &str) -> Vec2 {
        settled(&node(project, id).transform.position)
    }

    fn size(project: &Project, id: &str) -> Size {
        match &node(project, id).content {
            NodeContent::Rect(rect) => settled(&rect.size),
            NodeContent::RoundedRect(rect) => settled(&rect.size),
            other => panic!("{id} is a {} node", other.kind()),
        }
    }

    fn text(project: &Project, id: &str) -> String {
        match &node(project, id).content {
            NodeContent::Text(text) => text.text.clone(),
            other => panic!("{id} is a {} node", other.kind()),
        }
    }

    /// The final height of the bar a record of `value` gets in `chart`:
    /// the chart built with that record added. Such a record is never above
    /// the top tick, so it leaves the scale as it is.
    fn bar_height(chart: &Chart, value: f64) -> f64 {
        let mut records: Vec<Record> = chart
            .records
            .iter()
            .map(|record| Record {
                label: record.label.clone(),
                value: record.value,
            })
            .collect();
        records.push(Record {
            label: "probe".to_owned(),
            value,
        });
        let probe = Chart {
            title: chart.title.clone(),
            records,
        };
        let project = build(&probe).expect("the chart with the probe builds");
        size(&project, &format!("bar_{}", chart.records.len())).height
    }

    fn chart(values: &[f64]) -> Chart {
        Chart {
            title: "Test chart".to_owned(),
            records: values
                .iter()
                .zip(1..)
                .map(|(&value, n)| Record {
                    label: format!("R{n}"),
                    value,
                })
                .collect(),
        }
    }

    #[test]
    fn tick_labels_match_their_gridlines() {
        let charts = [
            read_chart(&chart_path()).expect("the shipped chart reads"),
            // A top tick with decimals (2.5 in steps of 0.5).
            chart(&[0.8, 2.4, 1.3]),
            // Four-digit labels (1250 in steps of 250).
            chart(&[640.0, 1240.0, 75.0, 980.0]),
        ];
        let mut shaper = TextShaper::with_bundled(FontWeight::Regular).expect("Inter loads");
        for chart in &charts {
            let project = build(chart).expect("the chart builds");
            let mut ticks = Vec::new();
            for n in 0_u32.. {
                if find_node(&project, &format!("tick_{n}")).is_none() {
                    break;
                }
                let id = format!("tick_{n}");
                let label = text(&project, &id);
                assert!(!label.ends_with(".0"), "{id} reads {label:?}");
                let value: f64 = label.parse().expect("a tick label is a number");
                let line = if n == 0 {
                    "axis"
                } else {
                    &format!("guide_{n}")
                };
                let line_y = position(&project, line).y;
                let expected = BASELINE - bar_height(chart, value);
                assert!(
                    (line_y - expected).abs() < 1e-9,
                    "{line} for {label} is at {line_y}, a bar of {value} ends at {expected}"
                );

                let corner = position(&project, &id);
                let (width, height) =
                    text_box(&mut shaper, &label, TICK_SIZE).expect("the label shapes");
                assert!(
                    corner.x >= 0.0 && corner.x + width < LEFT,
                    "{id} spans x {} to {}",
                    corner.x,
                    corner.x + width
                );
                assert!(
                    corner.y >= 0.0 && corner.y + height <= f64::from(HEIGHT),
                    "{id} spans y {} to {}",
                    corner.y,
                    corner.y + height
                );
                assert!(corner.x + width <= f64::from(WIDTH));
                ticks.push((n, value, line_y));
            }
            assert!(ticks.len() >= 2, "only {} ticks", ticks.len());
            assert_eq!(ticks[0].1, 0.0, "the first tick is 0");
            let lines = (1_u32..)
                .take_while(|n| find_node(&project, &format!("guide_{n}")).is_some())
                .count();
            assert_eq!(lines + 1, ticks.len(), "a gridline for every tick above 0");

            // The tallest bar ends where the scale puts its value: its height
            // over the top tick's is its value over the top tick's value.
            let (tallest, record) = chart
                .records
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.value.total_cmp(&b.1.value))
                .expect("a record");
            let &(_, top, top_y) = ticks.last().expect("a tick");
            let bar = size(&project, &format!("bar_{tallest}")).height;
            assert!(
                record.value <= top,
                "{} is above the top tick",
                record.value
            );
            assert!(
                (bar - (BASELINE - top_y) * record.value / top).abs() < 1e-9,
                "the tallest bar is {bar} pixels tall"
            );
        }
    }
}
