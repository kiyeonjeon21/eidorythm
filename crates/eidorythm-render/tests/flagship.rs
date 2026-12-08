//! The flagship project `examples/flagship.eido`: it is stored in canonical
//! form, and its frames, rendered through evaluate, asset loading, lowering
//! and the CPU backend, are not blank and change over the timeline the README
//! documents. No GPU is used.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use eidorythm_eval::{EvaluatedScene, evaluate};
use eidorythm_render::{CpuRenderer, Renderer, RgbaImage, load_assets, lower};
use eidorythm_scene::{Project, load_and_validate, to_canonical_string};
use eidorythm_time::{Duration, Timestamp};

/// The id of the flagship's only composition.
const COMPOSITION: &str = "flagship";

/// The bar chart grows from 3.5 s to 5.5 s, as the README timeline states.
const CHART_WINDOW: (&str, &str) = ("7/2", "11/2");

/// The ids of the chart's bars.
const BARS: [&str; 5] = [
    "chart_bar_1",
    "chart_bar_2",
    "chart_bar_3",
    "chart_bar_4",
    "chart_bar_5",
];

/// The size the frames are compared at, a quarter of the canvas.
const SMALL: (u32, u32) = (480, 270);

fn path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/flagship.eido")
}

fn source() -> String {
    let path = path();
    fs::read_to_string(&path).unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display()))
}

fn project() -> Project {
    load_and_validate(&source())
        .unwrap_or_else(|errors| panic!("the flagship is not a valid project: {errors:?}"))
}

fn time(seconds: &str) -> Timestamp {
    seconds.parse().unwrap()
}

fn scene(project: &Project, seconds: &str) -> EvaluatedScene {
    evaluate(project, COMPOSITION, time(seconds)).unwrap()
}

/// Renders the flagship at `seconds` on the CPU backend at `width` x
/// `height`.
fn render(project: &Project, seconds: &str, (width, height): (u32, u32)) -> RgbaImage {
    let scene = scene(project, seconds);
    let base_dir = path().parent().unwrap().to_path_buf();
    let assets = load_assets(project, &scene, &base_dir).unwrap();
    let list = lower(&scene, &assets, width, height).unwrap();
    CpuRenderer::new().render(&list, width, height).unwrap()
}

fn distinct_colors(image: &RgbaImage) -> usize {
    image
        .pixels
        .chunks_exact(4)
        .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]])
        .collect::<HashSet<_>>()
        .len()
}

/// The vertical scale of each bar at `seconds`, 0 for a bar that is hidden.
fn bar_heights(project: &Project, seconds: &str) -> Vec<f64> {
    let scene = scene(project, seconds);
    BARS.iter()
        .map(|id| {
            let node = scene
                .nodes
                .iter()
                .find(|node| node.id == *id)
                .unwrap_or_else(|| panic!("no node {id}"));
            if node.visible { node.scale.y } else { 0.0 }
        })
        .collect()
}

#[test]
fn flagship_is_canonical() {
    let source = source();
    let project = project();
    assert_eq!(
        to_canonical_string(&project).unwrap(),
        source,
        "examples/flagship.eido is not in canonical form"
    );
    assert!(
        project.assets.is_empty(),
        "the flagship needs no asset file"
    );
    assert_eq!(project.compositions.len(), 1);
    let composition = &project.compositions[0];
    assert_eq!(composition.id, COMPOSITION);
    assert_eq!((composition.width, composition.height), (1920, 1080));
    assert_eq!(composition.duration, "10".parse::<Duration>().unwrap());
    // 300 frames at 30 per second, the last one starting at 299/30 s.
    assert_eq!(
        composition.frame_rate.time_of_frame(299).unwrap(),
        time("299/30")
    );
}

#[test]
fn flagship_frames_are_non_blank_and_differ() {
    let project = project();
    let times = ["0", "9/2", "299/30"];
    let frames: Vec<RgbaImage> = times
        .iter()
        .map(|seconds| render(&project, seconds, SMALL))
        .collect();
    for (seconds, frame) in times.iter().zip(&frames) {
        assert_eq!((frame.width, frame.height), SMALL);
        assert!(
            distinct_colors(frame) > 1,
            "the frame at {seconds} s is blank"
        );
    }
    for i in 0..frames.len() {
        for j in i + 1..frames.len() {
            assert_ne!(
                frames[i].pixels, frames[j].pixels,
                "the frames at {} s and {} s are identical",
                times[i], times[j]
            );
        }
    }
}

#[test]
fn flagship_bars_grow_during_the_chart_window() {
    let project = project();
    let (start, end) = CHART_WINDOW;
    // Flat when the window opens, at full height when it closes.
    assert!(bar_heights(&project, start).iter().all(|h| *h == 0.0));
    assert!(bar_heights(&project, end).iter().all(|h| *h == 1.0));

    let early = bar_heights(&project, "4");
    let late = bar_heights(&project, "5");
    for ((id, before), after) in BARS.iter().zip(&early).zip(&late) {
        assert!(before <= after, "{id} shrinks from 4 s to 5 s");
    }
    assert!(
        early.iter().sum::<f64>() < late.iter().sum::<f64>(),
        "the bars do not grow from 4 s to 5 s: {early:?} then {late:?}"
    );
    assert_ne!(
        render(&project, "4", SMALL).pixels,
        render(&project, "5", SMALL).pixels,
        "the frames at 4 s and 5 s are identical"
    );
}

#[test]
fn flagship_renders_at_full_size() {
    let project = project();
    let frame = render(&project, "5/2", (1920, 1080));
    assert_eq!((frame.width, frame.height), (1920, 1080));
    assert_eq!(frame.pixels.len(), 1920 * 1080 * 4);
    assert!(distinct_colors(&frame) > 1, "the full-size frame is blank");
}
