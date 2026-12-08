//! Compares two PNG files channel by channel against the CPU-versus-GPU
//! tolerance, for example a frame rendered with `--backend cpu` and the same
//! frame rendered with `--backend gpu`.
//!
//! ```text
//! cargo run -p eidorythm-render --example png_diff -- <a.png> <b.png>
//! ```
//!
//! Only the CPU is used. Stdout carries exactly one JSON document when both
//! images could be compared; every other message goes to stderr:
//!
//! ```text
//! {
//!   "max_channel_diff": 0-255,
//!   "mean_channel_diff": float,
//!   "tolerance": {"max_channel_diff": int, "mean_channel_diff": float},
//!   "within_tolerance": bool
//! }
//! ```
//!
//! The tolerance is `eidorythm_render::tolerance::MAX_CHANNEL_DIFF_TOLERANCE`
//! and `MEAN_CHANNEL_DIFF_TOLERANCE`.
//!
//! Exit codes: 0 when the images are within the tolerance, 1 when they differ
//! by more than it allows (the JSON is still printed in that case), differ in
//! size, or a file cannot be read or decoded, 2 for a wrong number of
//! arguments.

use std::path::Path;
use std::process::ExitCode;

use eidorythm_render::tolerance::{
    MAX_CHANNEL_DIFF_TOLERANCE, MEAN_CHANNEL_DIFF_TOLERANCE, within_tolerance,
};
use eidorythm_render::{RgbaImage, decode_png, image_diff};
use serde_json::json;

const USAGE: &str = "usage: png_diff <a.png> <b.png>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [a, b] = args.as_slice() else {
        eprintln!("png_diff: expected two PNG files, got {}", args.len());
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(Path::new(a), Path::new(b)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("png_diff: the images differ by more than the tolerance");
            ExitCode::FAILURE
        }
        Err(message) => {
            eprintln!("png_diff: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Compares the images and prints the report. Returns whether they are
/// within tolerance.
fn run(a: &Path, b: &Path) -> Result<bool, String> {
    let left = read_image(a)?;
    let right = read_image(b)?;
    let stats = image_diff(&left, &right).map_err(|err| format!("cannot compare: {err}"))?;
    let within = within_tolerance(&stats);
    let report = json!({
        "max_channel_diff": stats.max_channel_diff,
        "mean_channel_diff": stats.mean_channel_diff,
        "tolerance": {
            "max_channel_diff": MAX_CHANNEL_DIFF_TOLERANCE,
            "mean_channel_diff": MEAN_CHANNEL_DIFF_TOLERANCE,
        },
        "within_tolerance": within,
    });
    let text = serde_json::to_string_pretty(&report)
        .map_err(|err| format!("cannot encode the report: {err}"))?;
    println!("{text}");
    Ok(within)
}

fn read_image(path: &Path) -> Result<RgbaImage, String> {
    let bytes =
        std::fs::read(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let image =
        decode_png(&bytes).map_err(|err| format!("cannot decode {}: {err}", path.display()))?;
    Ok(RgbaImage {
        width: image.width(),
        height: image.height(),
        pixels: image.pixels().to_vec(),
    })
}
