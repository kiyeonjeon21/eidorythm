//! Renders the fixed probe scene on the CPU backend and, when possible, on the
//! GPU backend, writes both as PNGs and reports how far apart they are.
//!
//! ```text
//! cargo run -p eidorythm-render --example probe -- [--out-dir <dir>] [--width <px>] [--height <px>] [--force-no-gpu]
//! ```
//!
//! - `--out-dir <dir>`: where `cpu.png` and `gpu.png` go; created if missing.
//!   Defaults to `target/probe`, relative to the current directory.
//! - `--width <px>`, `--height <px>`: canvas size, 1 to 8192 each and at most
//!   16777216 pixels (4096 x 4096) in total. Defaults to 800 and 600.
//! - `--force-no-gpu`: skip the GPU backend as if no adapter existed.
//!
//! No window is ever opened. Stdout carries exactly one JSON document; every
//! other message goes to stderr:
//!
//! ```text
//! {
//!   "width": u32,
//!   "height": u32,
//!   "cpu": {"backend": "vello_cpu", "path": "<dir>/cpu.png"},
//!   "gpu": {"available": true, "backend": "vello", "path": "<dir>/gpu.png",
//!           "adapter": {"name": str, "backend": str, "device_type": str}}
//!       or {"available": false, "reason": str},
//!   "diff": null
//!       or {"max_channel_diff": 0-255, "mean_channel_diff": float,
//!           "tolerance": {"max_channel_diff": int, "mean_channel_diff": float},
//!           "within_tolerance": bool}
//! }
//! ```
//!
//! `gpu.adapter.backend` is the graphics API, such as `"Metal"`. When the GPU
//! is unavailable, `gpu.reason` contains `feature` (built without the `gpu`
//! cargo feature), `forced` (`--force-no-gpu`) or `adapter` (no adapter, or
//! it could not open a device), stderr gets a line starting with
//! `GPU unavailable:`, no `gpu.png` is left in the output directory, `diff` is
//! null, and the exit code is still 0.
//!
//! Exit codes: 0 on success, 1 when rendering or writing fails or the images
//! differ by more than `eidorythm_render::tolerance` allows (the JSON is still
//! printed in that case), 2 for bad arguments.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use eidorythm_render::tolerance::{
    MAX_CHANNEL_DIFF_TOLERANCE, MEAN_CHANNEL_DIFF_TOLERANCE, within_tolerance,
};
use eidorythm_render::{
    CpuRenderer, DrawList, MAX_DIMENSION, MAX_PIXELS, Renderer, RgbaImage, image_diff,
    is_valid_size, probe_draw_list, write_png,
};
use serde_json::{Value, json};

const USAGE: &str =
    "usage: probe [--out-dir <dir>] [--width <px>] [--height <px>] [--force-no-gpu]";
const DEFAULT_OUT_DIR: &str = "target/probe";

struct Args {
    out_dir: PathBuf,
    width: u32,
    height: u32,
    force_no_gpu: bool,
}

/// What the GPU side of the probe produced.
#[cfg_attr(
    not(feature = "gpu"),
    expect(dead_code, reason = "only the GPU backend renders an image")
)]
enum GpuOutcome {
    Rendered {
        image: RgbaImage,
        backend: &'static str,
        adapter: Value,
    },
    Unavailable(String),
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("probe: {message}");
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("probe: the CPU and GPU images differ by more than the tolerance");
            ExitCode::FAILURE
        }
        Err(message) => {
            eprintln!("probe: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Parses the arguments; `Ok(None)` means help was requested.
fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut parsed = Args {
        out_dir: PathBuf::from(DEFAULT_OUT_DIR),
        width: 800,
        height: 600,
        force_no_gpu: false,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out-dir" => {
                let value = args.next().ok_or("--out-dir needs a directory")?;
                if value.is_empty() {
                    return Err("--out-dir needs a directory".to_owned());
                }
                parsed.out_dir = PathBuf::from(value);
            }
            "--width" => parsed.width = parse_size("--width", args.next())?,
            "--height" => parsed.height = parse_size("--height", args.next())?,
            "--force-no-gpu" => parsed.force_no_gpu = true,
            "-h" | "--help" => return Ok(None),
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    if !is_valid_size(parsed.width, parsed.height) {
        return Err(format!(
            "a {}x{} canvas has more than {MAX_PIXELS} pixels",
            parsed.width, parsed.height
        ));
    }
    Ok(Some(parsed))
}

fn parse_size(flag: &str, value: Option<String>) -> Result<u32, String> {
    let value = value.ok_or_else(|| format!("{flag} needs a number of pixels"))?;
    match value.parse::<u32>() {
        Ok(size) if (1..=MAX_DIMENSION).contains(&size) => Ok(size),
        _ => Err(format!(
            "{flag} must be a whole number from 1 to {MAX_DIMENSION}, not `{value}`"
        )),
    }
}

/// Renders, writes the images and prints the report. Returns whether the
/// images are within tolerance (always true without a GPU image).
fn run(args: &Args) -> Result<bool, String> {
    let Args {
        out_dir,
        width,
        height,
        force_no_gpu,
    } = args;
    let (width, height) = (*width, *height);

    std::fs::create_dir_all(out_dir)
        .map_err(|err| format!("cannot create {}: {err}", out_dir.display()))?;
    let cpu_path = out_dir.join("cpu.png");
    let gpu_path = out_dir.join("gpu.png");
    // A gpu.png from an earlier run must not pass for this run's output.
    remove_if_present(&gpu_path)?;

    let list =
        probe_draw_list(width, height).map_err(|err| format!("cannot build the scene: {err}"))?;

    let mut cpu = CpuRenderer::new();
    let cpu_image = cpu
        .render(&list, width, height)
        .map_err(|err| format!("CPU render failed: {err}"))?;
    write_png(&cpu_path, &cpu_image)
        .map_err(|err| format!("cannot write {}: {err}", cpu_path.display()))?;

    let (gpu_json, diff_json, within) = match render_gpu(&list, width, height, *force_no_gpu)? {
        GpuOutcome::Rendered {
            image,
            backend,
            adapter,
        } => {
            write_png(&gpu_path, &image)
                .map_err(|err| format!("cannot write {}: {err}", gpu_path.display()))?;
            let stats = image_diff(&cpu_image, &image)
                .map_err(|err| format!("cannot compare the images: {err}"))?;
            let within = within_tolerance(&stats);
            let gpu = json!({
                "available": true,
                "backend": backend,
                "path": gpu_path.display().to_string(),
                "adapter": adapter,
            });
            let diff = json!({
                "max_channel_diff": stats.max_channel_diff,
                "mean_channel_diff": stats.mean_channel_diff,
                "tolerance": {
                    "max_channel_diff": MAX_CHANNEL_DIFF_TOLERANCE,
                    "mean_channel_diff": MEAN_CHANNEL_DIFF_TOLERANCE,
                },
                "within_tolerance": within,
            });
            (gpu, diff, within)
        }
        GpuOutcome::Unavailable(reason) => {
            eprintln!("GPU unavailable: {reason}");
            eprintln!("probe: rendered on the CPU backend only");
            let gpu = json!({ "available": false, "reason": reason });
            (gpu, Value::Null, true)
        }
    };

    let report = json!({
        "width": width,
        "height": height,
        "cpu": {
            "backend": cpu.backend().name,
            "path": cpu_path.display().to_string(),
        },
        "gpu": gpu_json,
        "diff": diff_json,
    });
    let text = serde_json::to_string_pretty(&report)
        .map_err(|err| format!("cannot encode the report: {err}"))?;
    println!("{text}");
    Ok(within)
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("cannot remove stale {}: {err}", path.display())),
    }
}

#[cfg(feature = "gpu")]
fn render_gpu(
    list: &DrawList,
    width: u32,
    height: u32,
    force_no_gpu: bool,
) -> Result<GpuOutcome, String> {
    use eidorythm_render::{GpuRenderer, RenderError};

    if force_no_gpu {
        return Ok(GpuOutcome::Unavailable(
            "GPU use was forced off with --force-no-gpu".to_owned(),
        ));
    }
    let mut gpu = match GpuRenderer::new() {
        Ok(gpu) => gpu,
        // The message of `NoAdapter` names the adapter as the cause.
        Err(err @ RenderError::NoAdapter(_)) => {
            return Ok(GpuOutcome::Unavailable(err.to_string()));
        }
        Err(err) => return Err(format!("GPU backend failed to start: {err}")),
    };
    let info = gpu.adapter_info();
    let adapter = json!({
        "name": info.name,
        "backend": info.backend,
        "device_type": info.device_type,
    });
    let image = gpu
        .render(list, width, height)
        .map_err(|err| format!("GPU render failed: {err}"))?;
    Ok(GpuOutcome::Rendered {
        image,
        backend: gpu.backend().name,
        adapter,
    })
}

#[cfg(not(feature = "gpu"))]
fn render_gpu(
    _list: &DrawList,
    _width: u32,
    _height: u32,
    _force_no_gpu: bool,
) -> Result<GpuOutcome, String> {
    Ok(GpuOutcome::Unavailable(
        "built without the `gpu` cargo feature".to_owned(),
    ))
}
