//! The GPU backend against the CPU reference. Skips, with a message, when the
//! machine has no usable GPU adapter.
//!
//! The `project_cpu_gpu_` tests render whole projects (the golden fixtures and
//! the flagship) through evaluate, asset loading and lowering on both
//! backends. They are opt-in and use small canvases:
//!
//! ```sh
//! cargo test -p eidorythm-render --test gpu_compare -- --ignored project_cpu_gpu
//! ```

#![cfg(feature = "gpu")]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use eidorythm_eval::evaluate;
use eidorythm_scene::load_and_validate;
use eidorythm_time::Timestamp;

use eidorythm_render::tolerance::{
    MAX_CHANNEL_DIFF_TOLERANCE, MEAN_CHANNEL_DIFF_TOLERANCE, within_tolerance,
};
use eidorythm_render::{
    BackendKind, Color, CpuRenderer, DrawCommand, DrawList, GpuRenderer, MAX_DIMENSION, MAX_PIXELS,
    RenderError, Renderer, image_diff, is_valid_size, load_assets, lower, probe_draw_list,
};

/// Opens the GPU backend, or reports that `test` is skipped and returns `None`
/// when no usable adapter exists.
fn gpu_or_skip(test: &str) -> Option<GpuRenderer> {
    match GpuRenderer::new() {
        Ok(gpu) => Some(gpu),
        Err(err) => {
            // Written to the real stderr, not the captured test output, so the
            // skip is visible in a normal `cargo test` run.
            let _ = writeln!(std::io::stderr(), "SKIPPED {test}: GPU unavailable: {err}");
            None
        }
    }
}

/// Renders the probe scene at `width` x `height` on both backends and asserts
/// the documented tolerance.
fn assert_probe_within_tolerance(gpu: &mut GpuRenderer, width: u32, height: u32) {
    let list = probe_draw_list(width, height).unwrap();
    let expected = CpuRenderer::new().render(&list, width, height).unwrap();
    let actual = gpu.render(&list, width, height).unwrap();
    assert_eq!((actual.width, actual.height), (width, height));
    assert_eq!(actual.pixels.len(), expected.pixels.len());

    let stats = image_diff(&expected, &actual).unwrap();
    assert!(
        stats.max_channel_diff <= MAX_CHANNEL_DIFF_TOLERANCE,
        "{width}x{height}: max channel diff {} exceeds {MAX_CHANNEL_DIFF_TOLERANCE}",
        stats.max_channel_diff
    );
    assert!(
        stats.mean_channel_diff <= MEAN_CHANNEL_DIFF_TOLERANCE,
        "{width}x{height}: mean channel diff {} exceeds {MEAN_CHANNEL_DIFF_TOLERANCE}",
        stats.mean_channel_diff
    );
    assert!(within_tolerance(&stats));
}

/// One test creates the device and runs every default GPU check on it, so
/// parallel tests never create devices at the same time.
#[test]
fn cpu_gpu_within_tolerance() {
    let Some(mut gpu) = gpu_or_skip("cpu_gpu_within_tolerance") else {
        return;
    };
    assert_eq!(gpu.backend().name, "vello");
    assert_eq!(gpu.backend().kind, BackendKind::Gpu);
    let info = gpu.adapter_info();
    assert!(!info.name.is_empty(), "{info:?}");
    assert!(!info.backend.is_empty(), "{info:?}");
    assert!(!info.device_type.is_empty(), "{info:?}");

    for (width, height) in [(800, 600), (320, 240)] {
        assert_probe_within_tolerance(&mut gpu, width, height);
    }

    // Like the CPU backend, the GPU backend returns straight alpha.
    let translucent: DrawList = [DrawCommand::Background(Color::rgba(200, 100, 50, 128))]
        .into_iter()
        .collect();
    let image = gpu.render(&translucent, 4, 4).unwrap();
    let [r, g, b, a] = image.pixel(2, 2).unwrap();
    assert_eq!(a, 128);
    assert!(
        r.abs_diff(200) <= 2 && g.abs_diff(100) <= 2 && b.abs_diff(50) <= 2,
        "{:?}",
        [r, g, b, a]
    );

    // An empty list leaves the canvas transparent.
    let empty = gpu.render(&DrawList::new(), 3, 2).unwrap();
    assert_eq!(empty.pixels, vec![0; 3 * 2 * 4]);

    // Bad sizes are rejected before touching the GPU. Canvases with too many
    // pixels in total would otherwise hang the GPU, so they must never be
    // submitted.
    for (width, height) in [
        (0, 10),
        (MAX_DIMENSION + 1, 1),
        (4096, 4097),
        (6144, 6144),
        (MAX_DIMENSION, MAX_DIMENSION),
    ] {
        assert!(!is_valid_size(width, height));
        assert_eq!(
            gpu.render(&DrawList::new(), width, height),
            Err(RenderError::InvalidSize { width, height }),
            "{width}x{height}"
        );
    }
    assert!(u64::from(MAX_DIMENSION) * u64::from(MAX_DIMENSION) > MAX_PIXELS);
}

/// The largest canvas the size limits accept completes on the GPU and matches
/// the CPU. Opt-in, because it fills half of Vello's fixed command buffer, and
/// a GPU hang there cannot be cancelled; run it alone with `--ignored`.
#[test]
#[ignore = "renders 4096x4096 near Vello's command buffer limit; run with --ignored"]
fn cpu_gpu_within_tolerance_at_size_limit() {
    let Some(mut gpu) = gpu_or_skip("cpu_gpu_within_tolerance_at_size_limit") else {
        return;
    };
    assert_probe_within_tolerance(&mut gpu, 4096, 4096);
}

/// Held by every `project_cpu_gpu_` test while it owns a GPU device, so the
/// opt-in tests never create devices at the same time even though the test
/// harness runs them in parallel.
static PROJECT_GPU: Mutex<()> = Mutex::new(());

/// The largest canvas a `project_cpu_gpu_` test renders, far inside the
/// validated size limits.
const MAX_PROJECT_CANVAS: (u32, u32) = (960, 540);

/// Every golden case, by file stem in `fixtures/golden/`, as in
/// `tests/golden.rs`.
const GOLDEN_CASES: [&str; 9] = [
    "shapes",
    "stroke",
    "clip",
    "opacity",
    "layer_order",
    "transform",
    "text",
    "text_style",
    "image",
];

/// The time and composition every golden project is rendered at, as in
/// `tests/golden.rs`.
const GOLDEN_TIME: &str = "1/2";
const GOLDEN_COMPOSITION: &str = "main";

/// The flagship's composition, the size it is compared at (a quarter of its
/// 1920x1080 canvas) and the times across its timeline: the intro, the title,
/// the chart and the end card.
const FLAGSHIP_COMPOSITION: &str = "flagship";
const FLAGSHIP_SIZE: (u32, u32) = (960, 540);
const FLAGSHIP_TIMES: [&str; 4] = ["1", "5/2", "9/2", "17/2"];

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Loads the project at `path`, evaluates `composition` at `time`, lowers it
/// once at `size` (or the composition's own size) and renders that one draw
/// list on the CPU and on `gpu`. Reports the measured difference of every
/// case on stderr, the numbers `docs/adr/0001-rendering-stack.md` records, and
/// returns a description of the case when it is outside the documented
/// tolerance.
fn compare_project(
    gpu: &mut GpuRenderer,
    path: &Path,
    composition: &str,
    time: &str,
    size: Option<(u32, u32)>,
) -> Option<String> {
    let case = path.file_name().unwrap().to_string_lossy();
    let source = std::fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display()));
    let project = load_and_validate(&source)
        .unwrap_or_else(|errors| panic!("{case} is not a valid project: {errors:?}"));
    let timestamp: Timestamp = time.parse().unwrap();
    let scene = evaluate(&project, composition, timestamp).unwrap();
    let (width, height) = size.unwrap_or((scene.width, scene.height));
    assert!(
        width <= MAX_PROJECT_CANVAS.0 && height <= MAX_PROJECT_CANVAS.1,
        "{case} at {time} s: a {width}x{height} canvas is larger than {}x{}",
        MAX_PROJECT_CANVAS.0,
        MAX_PROJECT_CANVAS.1
    );
    let assets = load_assets(&project, &scene, path.parent().unwrap()).unwrap();
    let list = lower(&scene, &assets, width, height).unwrap();

    let expected = CpuRenderer::new().render(&list, width, height).unwrap();
    let actual = gpu.render(&list, width, height).unwrap();
    assert_eq!((actual.width, actual.height), (width, height));
    let stats = image_diff(&expected, &actual).unwrap();
    // Written to the real stderr, so the numbers show without --nocapture.
    let _ = writeln!(
        std::io::stderr(),
        "{case} at {time} s, {width}x{height}: max channel diff {}, mean {:.5}",
        stats.max_channel_diff,
        stats.mean_channel_diff
    );
    (!within_tolerance(&stats)).then(|| {
        format!(
            "{case} at {time} s, {width}x{height}: max channel diff {} (limit \
             {MAX_CHANNEL_DIFF_TOLERANCE}), mean {:.5} (limit {MEAN_CHANNEL_DIFF_TOLERANCE})",
            stats.max_channel_diff, stats.mean_channel_diff
        )
    })
}

/// Fails with every case outside the tolerance, so one run reports them all.
fn assert_no_failures(test: &str, failures: &[String]) {
    assert!(
        failures.is_empty(),
        "{test}: {} case(s) outside the CPU-versus-GPU tolerance:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Every golden fixture, at its own size, on one GPU device.
#[test]
#[ignore = "opt-in GPU comparison of whole projects; run with --ignored project_cpu_gpu"]
fn project_cpu_gpu_golden_fixtures() {
    let _lock = PROJECT_GPU.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut gpu) = gpu_or_skip("project_cpu_gpu_golden_fixtures") else {
        return;
    };
    let dir = repository_root().join("fixtures/golden");
    let failures: Vec<String> = GOLDEN_CASES
        .iter()
        .filter_map(|case| {
            let path = dir.join(format!("{case}.eido"));
            compare_project(&mut gpu, &path, GOLDEN_COMPOSITION, GOLDEN_TIME, None)
        })
        .collect();
    assert_no_failures("project_cpu_gpu_golden_fixtures", &failures);
}

/// The flagship at a few times across its timeline, at a quarter of its
/// canvas, on one GPU device.
#[test]
#[ignore = "opt-in GPU comparison of whole projects; run with --ignored project_cpu_gpu"]
fn project_cpu_gpu_flagship() {
    let _lock = PROJECT_GPU.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut gpu) = gpu_or_skip("project_cpu_gpu_flagship") else {
        return;
    };
    // The adapter-only probe finds the adapter the renderer runs on.
    assert_eq!(
        GpuRenderer::probe_adapter().as_ref(),
        Ok(gpu.adapter_info())
    );
    let path = repository_root().join("examples/flagship.eido");
    let failures: Vec<String> = FLAGSHIP_TIMES
        .iter()
        .filter_map(|time| {
            compare_project(
                &mut gpu,
                &path,
                FLAGSHIP_COMPOSITION,
                time,
                Some(FLAGSHIP_SIZE),
            )
        })
        .collect();
    assert_no_failures("project_cpu_gpu_flagship", &failures);
}
