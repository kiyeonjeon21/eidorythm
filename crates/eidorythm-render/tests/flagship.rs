//! The flagship project `examples/flagship.eido`: it is stored in canonical
//! form, and its frames, rendered through evaluate, asset loading, lowering
//! and the CPU backend, are not blank and change over the timeline the README
//! documents. The design is checked on the loaded project too: the display
//! text is set in the bundled semibold Inter with tightened spacing and the
//! eyebrow is tracked out, the chart bars are clipped groups whose rounded
//! fill rises from the baseline, the axis has a `0` label, the end card shows
//! the tagline and keeps a subtle motion going until the last frame, and every
//! scene that leaves before the end fades out in small steps and has faded out
//! by its last visible frame. No GPU is used.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use eidorythm_eval::{EvaluatedContent, EvaluatedNode, EvaluatedScene, evaluate};
use eidorythm_render::text::TextShaper;
use eidorythm_render::{Color as DrawColor, CpuRenderer, Renderer, RgbaImage, load_assets, lower};
use eidorythm_scene::{
    Animatable, FontWeight, Node, NodeContent, Project, Text, load_and_validate,
    to_canonical_string,
};
use eidorythm_time::{Duration, FrameRate, Timestamp};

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

/// The canvas y of the chart's baseline, where every bar stands.
const BASELINE: f64 = 900.0;

/// The display text set in the heavier weight with tightened spacing.
const DISPLAY_TEXT: [&str; 4] = ["intro_title_1", "intro_title_2", "chart_title", "end_word"];

/// The first frame of the end card checked for motion (7.5 s) and the last
/// frame of the piece (299/30 s).
const END_CARD_FRAMES: (i64, i64) = (225, 299);

/// The highest accumulated opacity a node may have on the last frame before
/// it is hidden, so that it does not vanish in one frame.
const FADED_OUT: f64 = 0.005;

/// The largest change of accumulated opacity between two frames of an
/// outgoing fade, so that no single frame jumps.
const MAX_FADE_STEP: f64 = 0.25;

/// The highest opacity an outgoing fade may have on the frame before it
/// reaches [`FADED_OUT`], so that the final step into nothing is small too.
const MAX_LAST_STEP_FROM: f64 = 0.05;

/// The size the frames are compared at, a quarter of the canvas.
const SMALL: (u32, u32) = (480, 270);

/// The rows at the bottom of a [`SMALL`] frame that hold the progress line
/// (4 px at y 1076 on the full canvas, the last row at this size, plus one
/// row of margin for antialiasing).
const PROGRESS_ROWS: u32 = 2;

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
    scene_at(project, time(seconds))
}

fn scene_at(project: &Project, time: Timestamp) -> EvaluatedScene {
    evaluate(project, COMPOSITION, time).unwrap()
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

/// The pixels of a [`SMALL`] render above the progress line.
fn above_progress(image: &RgbaImage) -> &[u8] {
    let rows = (image.height - PROGRESS_ROWS) as usize;
    &image.pixels[..rows * image.width as usize * 4]
}

fn distinct_colors(image: &RgbaImage) -> usize {
    image
        .pixels
        .chunks_exact(4)
        .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]])
        .collect::<HashSet<_>>()
        .len()
}

/// The node `id` of the project tree, searched depth first.
fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
    nodes.iter().find_map(|node| {
        if node.id == id {
            return Some(node);
        }
        match &node.content {
            NodeContent::Group(group) => find(&group.children, id),
            _ => None,
        }
    })
}

/// The flagship node `id`.
fn node<'a>(project: &'a Project, id: &str) -> &'a Node {
    find(&project.compositions[0].nodes, id).unwrap_or_else(|| panic!("no node {id}"))
}

/// The text content of the flagship node `id`.
fn text<'a>(project: &'a Project, id: &str) -> &'a Text {
    match &node(project, id).content {
        NodeContent::Text(text) => text,
        other => panic!("{id} is not a text node: {other:?}"),
    }
}

/// The value of an animatable that must not change over time.
fn static_value<T: Copy + std::fmt::Debug>(id: &str, value: &Animatable<T>) -> T {
    match value {
        Animatable::Static(value) => *value,
        Animatable::Keyframes(_) => panic!("{id}: expected a static value, got {value:?}"),
    }
}

/// The ids of `node` and every node below it.
fn subtree_ids(node: &Node, ids: &mut Vec<String>) {
    ids.push(node.id.clone());
    if let NodeContent::Group(group) = &node.content {
        for child in &group.children {
            subtree_ids(child, ids);
        }
    }
}

/// The evaluated node `id`.
fn evaluated<'a>(scene: &'a EvaluatedScene, id: &str) -> &'a EvaluatedNode {
    scene
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap_or_else(|| panic!("no evaluated node {id}"))
}

/// Maps the local point `(x, y)` of `node` to the canvas.
fn to_canvas(node: &EvaluatedNode, x: f64, y: f64) -> (f64, f64) {
    let [a, b, c, d, e, f] = node.transform;
    (a * x + c * y + e, b * x + d * y + f)
}

/// The fraction of each bar that shows above the baseline at `seconds`, 0
/// for a bar that is hidden: its fill starts one bar height below the top of
/// the bar's clip and rises to the top.
fn bar_heights(project: &Project, seconds: &str) -> Vec<f64> {
    let scene = scene(project, seconds);
    BARS.iter()
        .map(|id| {
            let bar = evaluated(&scene, id);
            let fill = evaluated(&scene, &format!("{id}_fill"));
            let height = bar
                .clip
                .unwrap_or_else(|| panic!("{id} has no clip"))
                .size
                .height;
            if fill.visible {
                1.0 - fill.position.y / height
            } else {
                0.0
            }
        })
        .collect()
}

/// A visibility interval that ends before the composition does, with the
/// node it belongs to, its start and end and the time of the last frame
/// inside it.
struct Exit<'a> {
    node: &'a Node,
    start: Timestamp,
    end: Timestamp,
    last_frame: Timestamp,
}

/// Every visibility interval in `nodes` and below them that ends before
/// `duration`, with its start, its end and the start of the last frame of `frame_rate`
/// strictly inside it, both on the composition timeline. `offset` is where
/// the local timeline of `nodes`' parent starts on the composition timeline:
/// a node's intervals are on its parent's timeline.
fn exits<'a>(
    nodes: &'a [Node],
    offset: Duration,
    frame_rate: FrameRate,
    duration: Duration,
    out: &mut Vec<Exit<'a>>,
) {
    let composition_end = Timestamp::ZERO.checked_add(duration).unwrap();
    for node in nodes {
        for interval in &node.visibility {
            let start = interval.start.checked_add(offset).unwrap();
            let end = interval.end.checked_add(offset).unwrap();
            if end >= composition_end {
                continue;
            }
            let frame = frame_rate.frame_index(end).unwrap();
            let mut last_frame = frame_rate.time_of_frame(frame).unwrap();
            if last_frame == end {
                last_frame = frame_rate.time_of_frame(frame - 1).unwrap();
            }
            if last_frame >= start {
                out.push(Exit {
                    node,
                    start,
                    end,
                    last_frame,
                });
            }
        }
        if let NodeContent::Group(group) = &node.content {
            // A repeat makes the child timeline map back to many composition
            // times, so an interval end below it has no single exit frame.
            assert!(
                node.repeat.is_none() || !has_visibility(&group.children),
                "{} repeats and holds nodes with visibility intervals",
                node.id
            );
            let offset = offset.checked_add(node.time_offset).unwrap();
            exits(&group.children, offset, frame_rate, duration, out);
        }
    }
}

/// Whether any of `nodes` or the nodes below them has a visibility interval.
fn has_visibility(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| {
        !node.visibility.is_empty()
            || matches!(&node.content, NodeContent::Group(group) if has_visibility(&group.children))
    })
}

/// What can change between two evaluations of a node, apart from its local
/// time.
fn appearance(node: &EvaluatedNode) -> (bool, f64, [f64; 6], &EvaluatedContent) {
    (node.visible, node.opacity, node.transform, &node.content)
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

#[test]
fn flagship_display_text_is_semibold_and_tight_and_the_eyebrow_is_tracked() {
    let project = project();
    for id in DISPLAY_TEXT {
        let text = text(&project, id);
        assert_eq!(text.font, None, "{id} uses the bundled Inter");
        assert_eq!(
            text.font_weight,
            FontWeight::Semibold,
            "{id} is not semibold"
        );
        let spacing = static_value(id, &text.letter_spacing);
        assert!(
            spacing < 0.0,
            "{id} has letter spacing {spacing}, not tightened"
        );
    }

    let eyebrow = text(&project, "intro_eyebrow");
    assert_eq!(eyebrow.text, "VECTOR MOTION, FRAME EXACT");
    assert_eq!(eyebrow.font_weight, FontWeight::Regular);
    let spacing = static_value("intro_eyebrow", &eyebrow.letter_spacing);
    assert!(
        spacing > 0.0,
        "the eyebrow has letter spacing {spacing}, not tracked out"
    );
}

#[test]
fn flagship_bars_are_clipped_on_the_baseline_with_rounded_fills() {
    let project = project();
    for seconds in ["4", "11/2"] {
        let scene = scene(&project, seconds);
        for id in BARS {
            let bar = node(&project, id);
            let NodeContent::Group(group) = &bar.content else {
                panic!("{id} is not a group");
            };
            let clip = bar.clip.unwrap_or_else(|| panic!("{id} has no clip"));
            let (_, bottom) = to_canvas(
                evaluated(&scene, id),
                clip.origin.x,
                clip.origin.y + clip.size.height,
            );
            assert!(
                (bottom - BASELINE).abs() < 1e-9,
                "the clip of {id} ends at y {bottom} at {seconds} s, not on the baseline"
            );
            let fill = format!("{id}_fill");
            let [child] = group.children.as_slice() else {
                panic!("{id} does not hold exactly one child");
            };
            assert_eq!(child.id, fill);
            let NodeContent::RoundedRect(shape) = &child.content else {
                panic!("{fill} is not a rounded_rect");
            };
            let radius = static_value(&fill, &shape.corner_radius);
            assert!(radius > 0.0, "{fill} has no rounded corners");
            // Taller than the clip by the radius, so the clip cuts the bottom
            // corners away and only the top ones show.
            let size = static_value(&fill, &shape.size);
            assert_eq!(size.width, clip.size.width);
            assert_eq!(size.height, clip.size.height + radius);
        }
    }
}

#[test]
fn flagship_chart_has_a_zero_label_beside_the_ten() {
    let project = project();
    let zero = text(&project, "chart_tick_0");
    let ten = text(&project, "chart_tick_10");
    assert_eq!(zero.text, "0");
    assert_eq!(zero.font, ten.font);
    assert_eq!(zero.font_weight, FontWeight::Regular);
    assert_eq!(zero.font_size, ten.font_size);
    assert_eq!(zero.letter_spacing, ten.letter_spacing);
    assert_eq!(zero.color, ten.color);
    assert_eq!(
        node(&project, "chart_tick_0").opacity,
        node(&project, "chart_tick_10").opacity
    );

    // Right-aligned with the 10, and centered on the baseline as the 10 is
    // on its grid line, 100 px higher.
    let scene = scene(&project, "6");
    let size = static_value("chart_tick_10", &ten.font_size);
    let mut shaper = TextShaper::with_bundled(FontWeight::Regular).unwrap();
    #[expect(clippy::cast_possible_truncation, reason = "a small font size")]
    let mut width = |text: &str| {
        shaper
            .shape_line(text, size as f32, 0.0, 0.0, 0.0, DrawColor::rgb(0, 0, 0))
            .unwrap()
            .bounds
            .width
    };
    let (zero_x, zero_y) = to_canvas(evaluated(&scene, "chart_tick_0"), width("0"), 0.0);
    let (ten_x, ten_y) = to_canvas(evaluated(&scene, "chart_tick_10"), width("10"), 0.0);
    assert!(
        (zero_x - ten_x).abs() < 1e-9,
        "right edges {zero_x} and {ten_x}"
    );
    assert!(
        (zero_y - ten_y - 100.0).abs() < 1e-9,
        "tops {zero_y} and {ten_y}"
    );
}

#[test]
fn flagship_end_card_tagline() {
    let project = project();
    assert_eq!(
        text(&project, "end_tagline").text,
        "Form. Time. Computation."
    );
}

#[test]
fn flagship_end_card_moves_on_every_frame() {
    let project = project();
    let composition = &project.compositions[0];
    let mut ids = Vec::new();
    subtree_ids(node(&project, "end_card"), &mut ids);
    assert!(!ids.iter().any(|id| id == "progress"));

    let (first, last) = END_CARD_FRAMES;
    let at = |frame: i64| {
        scene_at(
            &project,
            composition.frame_rate.time_of_frame(frame).unwrap(),
        )
    };
    let mut previous = at(first - 1);
    for frame in first..=last {
        let current = at(frame);
        let changed = ids
            .iter()
            .any(|id| appearance(evaluated(&previous, id)) != appearance(evaluated(&current, id)));
        assert!(
            changed,
            "nothing in the end card changes from frame {} to frame {frame}",
            frame - 1
        );
        previous = current;
    }

    let times = ["15/2", "8", "9", "299/30"];
    let frames: Vec<RgbaImage> = times
        .iter()
        .map(|seconds| render(&project, seconds, SMALL))
        .collect();
    for i in 0..frames.len() {
        for j in i + 1..frames.len() {
            assert_ne!(
                above_progress(&frames[i]),
                above_progress(&frames[j]),
                "the end card looks the same at {} s and {} s",
                times[i],
                times[j]
            );
        }
    }
}

#[test]
fn flagship_end_card_motion_is_subtle() {
    let project = project();
    let early = render(&project, "8", SMALL);
    let late = render(&project, "299/30", SMALL);
    let (early, late) = (above_progress(&early), above_progress(&late));
    let pixels = early.len() / 4;
    let changed = early
        .chunks_exact(4)
        .zip(late.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        changed * 20 < pixels,
        "{changed} of {pixels} pixels change from 8 s to the last frame"
    );

    // The wordmark and the tagline stay put and fully opaque once they are
    // in, from 8.5 s to the last frame.
    let composition = &project.compositions[0];
    let settled = scene(&project, "17/2");
    let first = composition.frame_rate.frame_index(time("17/2")).unwrap();
    for frame in first..=END_CARD_FRAMES.1 {
        let scene = scene_at(
            &project,
            composition.frame_rate.time_of_frame(frame).unwrap(),
        );
        for id in ["end_word", "end_tagline"] {
            let node = evaluated(&scene, id);
            assert!(node.visible, "{id} is hidden at frame {frame}");
            assert_eq!(node.opacity, 1.0, "{id} is not opaque at frame {frame}");
            let (x, y) = to_canvas(node, 0.0, 0.0);
            let (x0, y0) = to_canvas(evaluated(&settled, id), 0.0, 0.0);
            let moved = (x - x0).hypot(y - y0);
            assert!(moved <= 8.0, "{id} moves {moved} px by frame {frame}");
        }
    }
}

#[test]
fn flagship_outgoing_fades_reach_zero_before_their_interval_ends() {
    let project = project();
    let composition = &project.compositions[0];
    let mut found = Vec::new();
    exits(
        &composition.nodes,
        Duration::ZERO,
        composition.frame_rate,
        composition.duration,
        &mut found,
    );
    assert!(
        found.len() >= 2,
        "expected at least two visibility intervals ending before the composition does, found {}",
        found.len()
    );
    for exit in &found {
        let scene = scene_at(&project, exit.last_frame);
        let mut ids = Vec::new();
        subtree_ids(exit.node, &mut ids);
        for id in &ids {
            let node = evaluated(&scene, id);
            assert!(
                !node.visible || node.opacity <= FADED_OUT,
                "{id} is visible at opacity {} at {} s, the last frame before {} hides at {} s",
                node.opacity,
                exit.last_frame,
                exit.node.id,
                exit.end
            );
        }
    }
}

/// The highest accumulated opacity among the visible nodes of `exit`'s
/// subtree at `time`, 0 when none is visible.
fn shown_opacity(project: &Project, exit: &Exit, time: Timestamp) -> f64 {
    let scene = scene_at(project, time);
    let mut ids = Vec::new();
    subtree_ids(exit.node, &mut ids);
    ids.iter()
        .map(|id| evaluated(&scene, id))
        .filter(|node| node.visible)
        .map(|node| node.opacity)
        .fold(0.0, f64::max)
}

#[test]
fn flagship_outgoing_fades_step_down_in_small_steps() {
    let project = project();
    let composition = &project.compositions[0];
    let frame_rate = composition.frame_rate;
    let mut found = Vec::new();
    exits(
        &composition.nodes,
        Duration::ZERO,
        frame_rate,
        composition.duration,
        &mut found,
    );
    assert!(
        found.len() >= 2,
        "expected at least two visibility intervals ending before the composition does, found {}",
        found.len()
    );
    for exit in &found {
        let last = frame_rate.frame_index(exit.last_frame).unwrap();
        let mut first = frame_rate.frame_index(exit.start).unwrap();
        if frame_rate.time_of_frame(first).unwrap() < exit.start {
            first += 1;
        }
        // The opacity of every frame inside the interval, last frame first.
        let opacities: Vec<(Timestamp, f64)> = (first..=last)
            .rev()
            .map(|frame| {
                let time = frame_rate.time_of_frame(frame).unwrap();
                (time, shown_opacity(&project, exit, time))
            })
            .collect();
        // The fade is the run of frames, ending on the last frame, over which
        // the opacity never rises.
        let fade_len = opacities
            .windows(2)
            .take_while(|pair| pair[1].1 >= pair[0].1)
            .count()
            + 1;
        let fade = &opacities[..fade_len];
        assert!(
            fade.last().unwrap().1 > FADED_OUT,
            "{} never fades: it is at opacity {} throughout {} s to {} s",
            exit.node.id,
            fade.last().unwrap().1,
            exit.start,
            exit.end
        );
        for pair in fade.windows(2) {
            let ((later, after), (earlier, before)) = (pair[0], pair[1]);
            assert!(
                before - after <= MAX_FADE_STEP,
                "{} fades from opacity {before} at {earlier} s to {after} at {later} s, a step over {MAX_FADE_STEP}",
                exit.node.id
            );
            if after <= FADED_OUT && before > FADED_OUT {
                assert!(
                    before <= MAX_LAST_STEP_FROM,
                    "{} drops from opacity {before} at {earlier} s to {after} at {later} s, its final step into nothing starts above {MAX_LAST_STEP_FROM}",
                    exit.node.id
                );
            }
        }
    }
}
