//! The GPU backend against the CPU reference. Skips, with a message, when the
//! machine has no usable GPU adapter.

#![cfg(feature = "gpu")]

use std::io::Write as _;

use eidorythm_render::tolerance::{
    MAX_CHANNEL_DIFF_TOLERANCE, MEAN_CHANNEL_DIFF_TOLERANCE, within_tolerance,
};
use eidorythm_render::{
    BackendKind, Color, CpuRenderer, DrawCommand, DrawList, GpuRenderer, MAX_DIMENSION, MAX_PIXELS,
    RenderError, Renderer, image_diff, is_valid_size, probe_draw_list,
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
