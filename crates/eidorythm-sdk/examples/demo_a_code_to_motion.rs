//! Demo A: code to motion.
//!
//! A short builder program that makes an animated title card: a background,
//! drifting color fields, a title and subtitle that rise into place with
//! eased motion, an accent line that grows under them and three tiles that
//! pop in and turn.
//!
//! ```sh
//! cargo run -p eidorythm-sdk --example demo_a_code_to_motion [output-dir]
//! ```
//!
//! Writes to `target/demos/demo_a_code_to_motion/`, or to the directory
//! given as the first argument: `project.eido`, `frame_early.png` (at
//! 0.4 s), `frame_late.png` (at 2.5 s), a PNG sequence of the whole
//! animation at 4 frames per second under `frames/`, and `demo_a.mp4` at
//! 24 frames per second when the `ffmpeg` program is on `PATH`. Without
//! FFmpeg it prints `skipped MP4: ffmpeg not found` and writes no video.

mod common;

use std::ops::ControlFlow;

use eidorythm_sdk::{
    Animatable, Color, Duration, Easing, ExportOptions, FontWeight, FrameRate, NodeBuilder,
    OutputFormat, Project, ProjectBuilder, Timestamp, animate, export_mp4, export_png_sequence,
    find_ffmpeg, plan_export, rgb, rgba, size, vec2,
};

use common::{Failure, at, cpu_backend, output_dir, render_png, save, say, wrote};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

/// Fast at first, settling gently: CSS `cubic-bezier(0.16, 1, 0.3, 1)`.
const EASE_OUT: Easing = Easing::CubicBezier {
    x1: 0.16,
    y1: 1.0,
    x2: 0.3,
    y2: 1.0,
};

/// Overshoots a little before settling, for the tiles popping in.
const EASE_OUT_BACK: Easing = Easing::CubicBezier {
    x1: 0.34,
    y1: 1.56,
    x2: 0.64,
    y2: 1.0,
};

/// Slow at both ends.
const EASE_IN_OUT: Easing = Easing::CubicBezier {
    x1: 0.65,
    y1: 0.0,
    x2: 0.35,
    y2: 1.0,
};

fn main() -> Result<(), Failure> {
    let dir = output_dir()?;
    let mut backend = cpu_backend(WIDTH, HEIGHT)?;
    let project = build()?;
    save(&project, &dir, "project.eido")?;

    render_png(&project, at("0.4")?, &mut backend, &dir, "frame_early.png")?;
    render_png(&project, at("2.5")?, &mut backend, &dir, "frame_late.png")?;

    // A short PNG sequence of the whole composition, at 4 frames per second.
    let frames_dir = dir.join("frames");
    let sequence = ExportOptions {
        frame_rate: Some(FrameRate::new(4, 1)?),
        ..ExportOptions::default()
    };
    let plan = plan_export(&project, &sequence, OutputFormat::PngSequence)?;
    export_png_sequence(
        &project,
        &dir,
        &plan,
        &mut backend,
        &frames_dir,
        |done, _| {
            let index = plan.first_frame() + done - 1;
            wrote(&frames_dir.join(format!("frame_{index:06}.png")));
            ControlFlow::Continue(())
        },
    )?;

    // The video, at the composition's own 24 frames per second.
    match find_ffmpeg() {
        Some(ffmpeg) => {
            let plan = plan_export(&project, &ExportOptions::default(), OutputFormat::Mp4)?;
            let video = dir.join("demo_a.mp4");
            export_mp4(
                &project,
                &dir,
                &plan,
                &mut backend,
                &ffmpeg,
                &video,
                |_, _| ControlFlow::Continue(()),
            )?;
            wrote(&video);
        }
        None => say("skipped MP4: ffmpeg not found"),
    }
    Ok(())
}

/// A keyframed value that holds `from` until `start`, then moves to `to`
/// over `length` with `easing`.
fn tween<T: Copy>(
    from: T,
    to: T,
    start: Timestamp,
    length: Duration,
    easing: Easing,
) -> Result<Animatable<T>, Failure> {
    let end = start.checked_add(length)?;
    Ok(animate([(start, from, easing), (end, to, Easing::Linear)]))
}

/// One rounded tile that pops in at `start` and turns until the end.
fn tile(id: &str, x: f64, y: f64, color: Color, start: Timestamp) -> Result<NodeBuilder, Failure> {
    Ok(NodeBuilder::rounded_rect(id, (88.0, 88.0), 22.0)
        .fill(color)
        .anchor((44.0, 44.0))
        .position((x, y))
        .scale(tween(
            vec2(0.0, 0.0),
            vec2(1.0, 1.0),
            start,
            "0.7".parse()?,
            EASE_OUT_BACK,
        )?)
        .rotation(animate([
            (start, -45.0, EASE_IN_OUT),
            (Timestamp::from_secs(3), 45.0, Easing::Linear),
        ])))
}

fn build() -> Result<Project, Failure> {
    let zero = Timestamp::ZERO;
    let ink = rgb(0.96, 0.97, 1.0);
    let coral = rgb(1.0, 0.45, 0.42);
    let violet = rgb(0.49, 0.42, 1.0);
    let mint = rgb(0.32, 0.86, 0.72);

    let project = ProjectBuilder::new()
        .composition("main", WIDTH, HEIGHT, FrameRate::FPS_24, Duration::from_secs(3))
        .node(
            "main",
            NodeBuilder::rect("background", (f64::from(WIDTH), f64::from(HEIGHT)))
                .fill(rgb(0.05, 0.06, 0.11)),
        )
        // Two soft color fields drifting slowly behind everything.
        .node(
            "main",
            NodeBuilder::ellipse("glow_violet", (620.0, 620.0))
                .anchor((310.0, 310.0))
                .fill(rgba(0.49, 0.42, 1.0, 0.18))
                .position(tween(
                    vec2(760.0, 60.0),
                    vec2(700.0, 110.0),
                    zero,
                    Duration::from_secs(3),
                    EASE_IN_OUT,
                )?),
        )
        .node(
            "main",
            NodeBuilder::ellipse("glow_mint", (460.0, 460.0))
                .anchor((230.0, 230.0))
                .fill(rgba(0.32, 0.86, 0.72, 0.1))
                .position(tween(
                    vec2(80.0, 560.0),
                    vec2(140.0, 500.0),
                    zero,
                    Duration::from_secs(3),
                    EASE_IN_OUT,
                )?),
        )
        // The title block rises into place and fades in.
        .node(
            "main",
            NodeBuilder::group("title_block")
                .position(tween(
                    vec2(96.0, 236.0),
                    vec2(96.0, 196.0),
                    zero,
                    "1.2".parse()?,
                    EASE_OUT,
                )?)
                .opacity(tween(0.0, 1.0, zero, "0.8".parse()?, EASE_OUT)?)
                .child(
                    NodeBuilder::text("title", "Code to motion", 76.0)
                        .font_weight(FontWeight::Semibold)
                        .color(ink),
                )
                .child(
                    NodeBuilder::text("subtitle", "Built in a few lines of Rust", 28.0)
                        .position((2.0, 104.0))
                        .color(rgba(0.96, 0.97, 1.0, 0.7))
                        .opacity(tween(0.0, 1.0, at("0.5")?, "0.8".parse()?, EASE_OUT)?),
                ),
        )
        // The accent line grows under the title.
        .node(
            "main",
            NodeBuilder::rounded_rect("accent", (0.0, 6.0), 3.0)
                .position((98.0, 340.0))
                .fill(coral)
                .size(tween(
                    size(0.0, 6.0),
                    size(220.0, 6.0),
                    at("0.6")?,
                    "1".parse()?,
                    EASE_OUT,
                )?),
        )
        .node("main", tile("tile_coral", 772.0, 228.0, coral, at("0.8")?)?)
        .node("main", tile("tile_violet", 868.0, 304.0, violet, at("1")?)?)
        .node("main", tile("tile_mint", 790.0, 392.0, mint, at("1.2")?)?)
        .build()?;
    Ok(project)
}
