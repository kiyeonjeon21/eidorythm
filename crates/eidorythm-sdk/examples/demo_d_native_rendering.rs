//! Demo D: native, headless rendering.
//!
//! Builds a project in memory and renders it to PNG files on the CPU, in
//! this process: no browser, no Node.js, no window and no FFmpeg. It reads
//! no environment variable and no file, so it runs with an empty
//! environment.
//!
//! ```sh
//! cargo run -p eidorythm-sdk --example demo_d_native_rendering [output-dir]
//! ```
//!
//! Writes `frame.png` (at 1 s), `frame_start.png` (at 0 s) and
//! `frame_end.png` (at 1.9 s) to `target/demos/demo_d_native_rendering/`,
//! or to the directory given as the first argument.

mod common;

use eidorythm_sdk::{
    Duration, Easing, FontWeight, FrameRate, NodeBuilder, Project, ProjectBuilder, Timestamp,
    animate, evaluate, render_frame, rgb, rgba, vec2, write_png_file,
};

use common::{Failure, at, cpu_backend, output_dir, wrote};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;

fn main() -> Result<(), Failure> {
    let dir = output_dir()?;
    let project = build()?;
    let mut backend = cpu_backend(WIDTH, HEIGHT)?;

    for (time, name) in [
        (at("1")?, "frame.png"),
        (Timestamp::ZERO, "frame_start.png"),
        (at("1.9")?, "frame_end.png"),
    ] {
        // Evaluate the composition at an exact time, rasterize the scene on
        // the CPU and encode the pixels as PNG, all in this process.
        let scene = evaluate(&project, Some("orbit"), time)?;
        let image = render_frame(&project, &dir, &scene, WIDTH, HEIGHT, &mut backend)?;
        let path = dir.join(name);
        write_png_file(&path, &image)?;
        wrote(&path);
    }
    Ok(())
}

/// A planet with a moon on an orbit, and a caption.
fn build() -> Result<Project, Failure> {
    let center = vec2(320.0, 170.0);
    let start = Timestamp::ZERO;
    let end = Timestamp::from_secs(2);
    let project = ProjectBuilder::new()
        .composition("orbit", WIDTH, HEIGHT, FrameRate::FPS_30, Duration::from_secs(2))
        .node(
            "orbit",
            NodeBuilder::rect("sky", (f64::from(WIDTH), f64::from(HEIGHT)))
                .fill(rgb(0.04, 0.05, 0.09)),
        )
        .node(
            "orbit",
            NodeBuilder::ellipse("orbit_path", (260.0, 260.0))
                .position(center)
                .anchor((130.0, 130.0))
                .no_fill()
                .stroke(rgba(1.0, 1.0, 1.0, 0.18), 2.0),
        )
        .node(
            "orbit",
            NodeBuilder::ellipse("halo", (170.0, 170.0))
                .position(center)
                .anchor((85.0, 85.0))
                .fill(rgba(0.98, 0.62, 0.26, 0.12)),
        )
        .node(
            "orbit",
            NodeBuilder::ellipse("planet", (120.0, 120.0))
                .position(center)
                .anchor((60.0, 60.0))
                .fill(rgb(0.98, 0.62, 0.26))
                .scale(animate([
                    (start, vec2(0.92, 0.92), Easing::Linear),
                    (at("1")?, vec2(1.0, 1.0), Easing::Linear),
                    (end, vec2(0.92, 0.92), Easing::Linear),
                ])),
        )
        // The arm turns about the planet's center and carries the moon at
        // its end, so the moon travels the orbit.
        .node(
            "orbit",
            NodeBuilder::group("arm")
                .position(center)
                .rotation(animate([
                    (start, 0.0, Easing::Linear),
                    (end, 360.0, Easing::Linear),
                ]))
                .child(
                    NodeBuilder::ellipse("moon", (34.0, 34.0))
                        .position((130.0, 0.0))
                        .anchor((17.0, 17.0))
                        .fill(rgb(0.55, 0.78, 1.0)),
                ),
        )
        .node(
            "orbit",
            NodeBuilder::text("caption", "Rendered natively, no browser", 22.0)
                .position((24.0, 316.0))
                .font_weight(FontWeight::Semibold)
                .color(rgba(1.0, 1.0, 1.0, 0.85)),
        )
        .build()?;
    Ok(project)
}
