//! Golden-image tests: one per primitive, each rendered from a `.eido` project
//! in `fixtures/golden/` and compared with the PNG committed beside it.
//!
//! Every golden goes through the same path a frame does: the project is
//! loaded and validated, its composition `main` is evaluated at
//! [`GOLDEN_TIME`], its assets are loaded relative to `fixtures/golden/`, and
//! the scene is lowered at the composition's own size and rendered by the CPU
//! backend. The render must stay within
//! [`GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE`] and
//! [`GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE`] of the golden.
//!
//! Normal runs only read the repository. With `EIDORYTHM_UPDATE_GOLDENS=1`
//! each test writes its render over the golden instead of comparing:
//!
//! ```sh
//! EIDORYTHM_UPDATE_GOLDENS=1 cargo test -p eidorythm-render --no-default-features --test golden
//! ```
//!
//! No GPU is used.

use std::fs;
use std::path::{Path, PathBuf};

use eidorythm_eval::evaluate;
use eidorythm_render::tolerance::{
    GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE, GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE, within_golden_tolerance,
};
use eidorythm_render::{
    CpuRenderer, Renderer, RgbaImage, decode_png, image_diff, load_assets, lower, write_png,
};
use eidorythm_scene::{load_and_validate, to_canonical_string};
use eidorythm_time::Timestamp;

/// The environment variable that switches the tests from comparing to
/// writing the goldens.
const UPDATE_SWITCH: &str = "EIDORYTHM_UPDATE_GOLDENS";

/// The command that regenerates every golden; `docs/RENDERING.md` states the
/// same.
const REGENERATE: &str =
    "EIDORYTHM_UPDATE_GOLDENS=1 cargo test -p eidorythm-render --no-default-features --test golden";

/// The time every golden composition is evaluated at, in seconds.
const GOLDEN_TIME: &str = "1/2";

/// The composition every golden project renders.
const COMPOSITION: &str = "main";

/// The largest side of a golden canvas.
const MAX_GOLDEN_SIDE: u32 = 256;

/// Every golden case, by file stem in `fixtures/golden/`.
const CASES: [&str; 9] = [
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

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden")
}

fn project_path(case: &str) -> PathBuf {
    golden_dir().join(format!("{case}.eido"))
}

fn golden_path(case: &str) -> PathBuf {
    golden_dir().join(format!("{case}.png"))
}

/// Renders the golden project `case` through evaluate, asset loading,
/// lowering and the CPU backend.
fn render_case(case: &str) -> RgbaImage {
    let path = project_path(case);
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display()));
    let project = load_and_validate(&source)
        .unwrap_or_else(|errors| panic!("{} is not a valid project: {errors:?}", path.display()));
    let time: Timestamp = GOLDEN_TIME.parse().unwrap();
    let scene = evaluate(&project, COMPOSITION, time).unwrap();
    let (width, height) = (scene.width, scene.height);
    assert!(
        width <= MAX_GOLDEN_SIDE && height <= MAX_GOLDEN_SIDE,
        "golden {case} is {width}x{height}; keep each side at most {MAX_GOLDEN_SIDE} pixels"
    );
    let assets = load_assets(&project, &scene, &golden_dir()).unwrap();
    let list = lower(&scene, &assets, width, height).unwrap();
    CpuRenderer::new().render(&list, width, height).unwrap()
}

fn read_golden(case: &str) -> RgbaImage {
    let path = golden_path(case);
    let bytes = fs::read(&path).unwrap_or_else(|err| {
        panic!(
            "cannot read the golden {}: {err}; generate it with `{REGENERATE}`",
            path.display()
        )
    });
    let image = decode_png(&bytes)
        .unwrap_or_else(|err| panic!("the golden {} does not decode: {err}", path.display()));
    RgbaImage {
        width: image.width(),
        height: image.height(),
        pixels: image.pixels().to_vec(),
    }
}

fn updating() -> bool {
    std::env::var(UPDATE_SWITCH).is_ok_and(|value| value == "1")
}

/// Compares the render of `case` with its golden, or writes the golden when
/// [`UPDATE_SWITCH`] is `1`.
fn check(case: &str) {
    let actual = render_case(case);
    if updating() {
        write_png(golden_path(case), &actual).unwrap();
        return;
    }
    let golden = read_golden(case);
    let stats = image_diff(&actual, &golden).unwrap_or_else(|err| {
        panic!("golden {case}: {err}; if the change is intended, regenerate with `{REGENERATE}`")
    });
    if !within_golden_tolerance(&stats) {
        // Keep the render for inspection, outside the repository.
        let actual_path =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("golden-{case}-actual.png"));
        write_png(&actual_path, &actual).unwrap();
        panic!(
            "golden {case} differs: max channel diff {} (limit {GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE}), \
             mean {:.5} (limit {GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE}); the render is at {}; \
             if the change is intended, regenerate with `{REGENERATE}`",
            stats.max_channel_diff,
            stats.mean_channel_diff,
            actual_path.display()
        );
    }
}

#[test]
fn shapes() {
    check("shapes");
}

#[test]
fn stroke() {
    check("stroke");
}

#[test]
fn clip() {
    check("clip");
}

#[test]
fn opacity() {
    check("opacity");
}

#[test]
fn layer_order() {
    check("layer_order");
}

#[test]
fn transform() {
    check("transform");
}

#[test]
fn text() {
    check("text");
}

#[test]
fn text_style() {
    check("text_style");
}

#[test]
fn image() {
    check("image");
}

#[test]
fn golden_projects_are_in_canonical_form() {
    for case in CASES {
        let path = project_path(case);
        let source = fs::read_to_string(&path).unwrap();
        let project = load_and_validate(&source).unwrap();
        assert_eq!(
            to_canonical_string(&project).unwrap(),
            source,
            "{} is not in canonical form",
            path.display()
        );
    }
}

#[test]
fn golden_comparison_rejects_out_of_tolerance_and_accepts_in_tolerance() {
    // While the goldens are being rewritten, the file may be missing or half
    // written by the `shapes` test running in parallel; its render is what
    // the file will hold.
    let golden = if updating() {
        render_case("shapes")
    } else {
        read_golden("shapes")
    };
    let stats = |perturbed: &RgbaImage| image_diff(perturbed, &golden).unwrap();
    assert!(within_golden_tolerance(&stats(&golden)));

    // Beyond the tolerance: invert a 16 x 16 block of color channels.
    let mut inverted = golden.clone();
    for y in 0..16 {
        for x in 0..16 {
            let start = ((y * golden.width + x) * 4) as usize;
            for channel in &mut inverted.pixels[start..start + 3] {
                *channel = 255 - *channel;
            }
        }
    }
    let beyond = stats(&inverted);
    assert!(
        beyond.max_channel_diff > GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE,
        "{beyond:?}"
    );
    assert!(!within_golden_tolerance(&beyond), "{beyond:?}");

    // Beyond the tolerance by the mean alone: every channel off by a few
    // levels, each within the maximum.
    let mut shifted = golden.clone();
    for channel in &mut shifted.pixels {
        *channel = if *channel >= 128 {
            *channel - 3
        } else {
            *channel + 3
        };
    }
    let spread = stats(&shifted);
    assert!(
        spread.max_channel_diff <= GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE,
        "{spread:?}"
    );
    assert!(!within_golden_tolerance(&spread), "{spread:?}");

    // Within the tolerance: +1 (or -1 at 255) on the red channel of a few
    // pixels.
    let mut nudged = golden.clone();
    for (x, y) in [(1, 1), (40, 20), (100, 60), (150, 100)] {
        let red = &mut nudged.pixels[((y * golden.width + x) * 4) as usize];
        *red = if *red == 255 { 254 } else { *red + 1 };
    }
    let within = stats(&nudged);
    assert_eq!(within.max_channel_diff, 1, "{within:?}");
    assert!(within_golden_tolerance(&within), "{within:?}");
}
