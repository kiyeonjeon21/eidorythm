//! Lowering evaluated scenes to draw lists, checked through pixels rendered on
//! the CPU backend. Every scene starts as a `.eido` document, goes through
//! `evaluate` and `lower`, and is rendered by `CpuRenderer`. No GPU is used.

#![expect(
    clippy::needless_pass_by_value,
    reason = "the scene builders take JSON values by value so nested calls read like the document"
)]

use std::path::Path;
use std::sync::Arc;

use eidorythm_eval::evaluate;
use eidorythm_render::{
    AssetError, Assets, Color, CpuRenderer, DrawCommand, DrawList, ImageData, LowerError, Renderer,
    RgbaImage, encode_png, load_assets, lower,
};
use eidorythm_scene::{Project, load_str};
use eidorythm_time::Timestamp;
use serde_json::{Value, json};

const WHITE: [f64; 4] = [1.0, 1.0, 1.0, 1.0];
const RED: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
const BLACK: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

const WHITE_PX: [u8; 4] = [255, 255, 255, 255];
const RED_PX: [u8; 4] = [255, 0, 0, 255];
const BLUE_PX: [u8; 4] = [0, 0, 255, 255];

// Scene building blocks, written as `.eido` JSON.

fn color([r, g, b, a]: [f64; 4]) -> Value {
    json!({"r": r, "g": g, "b": b, "a": a})
}

fn size(width: f64, height: f64) -> Value {
    json!({"static": {"width": width, "height": height}})
}

/// A node at the origin, unscaled, unrotated, opaque and always shown.
fn node(id: &str, content: Value) -> Value {
    json!({
        "id": id,
        "transform": {
            "anchor": {"static": {"x": 0.0, "y": 0.0}},
            "position": {"static": {"x": 0.0, "y": 0.0}},
            "scale": {"static": {"x": 1.0, "y": 1.0}},
            "rotation": {"static": 0.0}
        },
        "opacity": {"static": 1.0},
        "clip": null,
        "time_offset": "0",
        "repeat": null,
        "visibility": [],
        "content": content
    })
}

/// Replaces the member at the JSON pointer `pointer`.
fn set(mut node: Value, pointer: &str, value: Value) -> Value {
    *node.pointer_mut(pointer).unwrap() = value;
    node
}

fn at(node: Value, x: f64, y: f64) -> Value {
    set(
        node,
        "/transform/position",
        json!({"static": {"x": x, "y": y}}),
    )
}

fn clipped(node: Value, x: f64, y: f64, width: f64, height: f64) -> Value {
    set(
        node,
        "/clip",
        json!({
            "origin": {"x": x, "y": y},
            "size": {"width": width, "height": height},
            "corner_radius": 0.0
        }),
    )
}

fn rect(id: &str, width: f64, height: f64, fill: [f64; 4]) -> Value {
    node(
        id,
        json!({"kind": "rect", "size": size(width, height), "fill": {"static": color(fill)}, "stroke": null}),
    )
}

fn stroked(node: Value, stroke: [f64; 4], width: f64) -> Value {
    set(
        node,
        "/content/stroke",
        json!({"color": {"static": color(stroke)}, "width": {"static": width}}),
    )
}

fn group(id: &str, children: Vec<Value>) -> Value {
    node(id, json!({"kind": "group", "children": children}))
}

fn text(id: &str, text: &str, font: Option<&str>, font_size: f64) -> Value {
    node(
        id,
        json!({"kind": "text", "text": text, "font": font, "font_weight": "regular", "font_size": {"static": font_size}, "letter_spacing": {"static": 0.0}, "color": {"static": color(BLACK)}}),
    )
}

fn image(id: &str, asset: &str, width: f64, height: f64) -> Value {
    node(
        id,
        json!({"kind": "image", "asset": asset, "size": size(width, height)}),
    )
}

fn path(id: &str, commands: Value, fill: [f64; 4]) -> Value {
    node(
        id,
        json!({"kind": "path", "commands": commands, "fill": {"static": color(fill)}, "stroke": null}),
    )
}

fn composition(id: &str, width: u32, height: u32, nodes: Vec<Value>) -> Value {
    json!({
        "id": id,
        "width": width,
        "height": height,
        "frame_rate": "30",
        "duration": "1",
        "nodes": nodes
    })
}

/// A project whose composition `main` is `width` x `height` with a white
/// background node under `nodes`.
fn project_with(
    width: u32,
    height: u32,
    nodes: Vec<Value>,
    others: Vec<Value>,
    assets: Value,
) -> Project {
    let mut all = vec![rect(
        "background",
        f64::from(width),
        f64::from(height),
        WHITE,
    )];
    all.extend(nodes);
    let mut compositions = vec![composition("main", width, height, all)];
    compositions.extend(others);
    let document =
        json!({"version": 1, "revision": 0, "assets": assets, "compositions": compositions});
    load_str(&document.to_string()).unwrap()
}

fn canvas(width: u32, height: u32, nodes: Vec<Value>) -> Project {
    project_with(width, height, nodes, Vec::new(), json!([]))
}

fn lowered(project: &Project, assets: &Assets, width: u32, height: u32) -> DrawList {
    let scene = evaluate(project, "main", Timestamp::from_secs(0)).unwrap();
    lower(&scene, assets, width, height).unwrap()
}

fn render_list(list: &DrawList, width: u32, height: u32) -> RgbaImage {
    CpuRenderer::new().render(list, width, height).unwrap()
}

/// Evaluates `main` at 0 s, lowers it to `width` x `height` and renders it.
fn render(project: &Project, width: u32, height: u32) -> RgbaImage {
    render_list(
        &lowered(project, &Assets::new(), width, height),
        width,
        height,
    )
}

fn px(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    image.pixel(x, y).unwrap()
}

fn all_white(image: &RgbaImage) -> bool {
    image.pixels.chunks_exact(4).all(|p| p == WHITE_PX)
}

fn close(actual: [u8; 4], expected: [u8; 4], tolerance: u8) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(a, e)| a.abs_diff(e) <= tolerance)
}

/// Straight-alpha source-over of `top` onto an opaque `bottom`.
fn over(top: Color, bottom: [u8; 4]) -> [u8; 4] {
    let a = u32::from(top.a);
    let mix = |t: u8, b: u8| {
        let value = (u32::from(t) * a + u32::from(b) * (255 - a) + 127) / 255;
        u8::try_from(value).unwrap()
    };
    [
        mix(top.r, bottom[0]),
        mix(top.g, bottom[1]),
        mix(top.b, bottom[2]),
        255,
    ]
}

#[test]
fn an_invisible_node_draws_nothing() {
    let hidden = set(
        rect("hidden", 64.0, 64.0, RED),
        "/visibility",
        json!([{"start": "1/2", "end": "1"}]),
    );
    let project = canvas(64, 64, vec![hidden]);
    let list = lowered(&project, &Assets::new(), 64, 64);
    assert_eq!(list.len(), 1, "only the background: {list:?}");
    assert!(all_white(&render_list(&list, 64, 64)));

    // A hidden group hides its children, and its clip is not pushed.
    let hidden_group = set(
        clipped(
            group("box", vec![rect("child", 64.0, 64.0, RED)]),
            0.0,
            0.0,
            8.0,
            8.0,
        ),
        "/visibility",
        json!([{"start": "1/2", "end": "1"}]),
    );
    let project = canvas(64, 64, vec![hidden_group]);
    let list = lowered(&project, &Assets::new(), 64, 64);
    assert_eq!(list.len(), 1, "only the background: {list:?}");
}

#[test]
fn a_zero_opacity_node_draws_nothing() {
    let transparent = set(
        rect("transparent", 64.0, 64.0, RED),
        "/opacity",
        json!({"static": 0.0}),
    );
    let faded_group = set(
        group("faded", vec![rect("child", 64.0, 64.0, BLUE)]),
        "/opacity",
        json!({"static": 0.0}),
    );
    let project = canvas(64, 64, vec![transparent, faded_group]);
    let list = lowered(&project, &Assets::new(), 64, 64);
    assert_eq!(list.len(), 1, "only the background: {list:?}");
    assert!(all_white(&render_list(&list, 64, 64)));
}

#[test]
fn a_later_node_covers_an_earlier_one() {
    let project = canvas(
        64,
        64,
        vec![
            at(rect("first", 32.0, 32.0, RED), 8.0, 8.0),
            at(rect("second", 32.0, 32.0, BLUE), 24.0, 24.0),
        ],
    );
    let image = render(&project, 64, 64);
    assert_eq!(px(&image, 12, 12), RED_PX);
    assert_eq!(
        px(&image, 30, 30),
        BLUE_PX,
        "the overlap shows the later node"
    );
    assert_eq!(px(&image, 50, 50), BLUE_PX);
    assert_eq!(px(&image, 60, 4), WHITE_PX);
}

#[test]
fn a_rotated_node_lands_where_its_transform_says() {
    // Rotating 90 degrees clockwise (y down) turns the local x axis downward
    // and the local y axis to the left: the 40 x 10 bar from (32, 32) covers
    // x 22..32 and y 32..72.
    let bar = set(
        at(rect("bar", 40.0, 10.0, RED), 32.0, 32.0),
        "/transform/rotation",
        json!({"static": 90.0}),
    );
    let image = render(&canvas(96, 96, vec![bar]), 96, 96);
    assert_eq!(px(&image, 27, 50), RED_PX);
    assert_eq!(px(&image, 27, 70), RED_PX);
    assert_eq!(px(&image, 50, 36), WHITE_PX, "the unrotated bar's place");
    assert_eq!(px(&image, 36, 50), WHITE_PX);
    assert_eq!(px(&image, 27, 76), WHITE_PX);
}

#[test]
fn a_scaled_node_lands_where_its_transform_says() {
    // Scaling by (3, 2) about the anchor (5, 5), placed at (20, 20): the
    // 10 x 10 square covers x 5..35 and y 10..30.
    let square = set(
        set(
            at(rect("square", 10.0, 10.0, RED), 20.0, 20.0),
            "/transform/scale",
            json!({"static": {"x": 3.0, "y": 2.0}}),
        ),
        "/transform/anchor",
        json!({"static": {"x": 5.0, "y": 5.0}}),
    );
    let image = render(&canvas(64, 64, vec![square]), 64, 64);
    assert_eq!(px(&image, 6, 11), RED_PX);
    assert_eq!(px(&image, 33, 28), RED_PX);
    assert_eq!(px(&image, 3, 20), WHITE_PX);
    assert_eq!(px(&image, 37, 20), WHITE_PX);
    assert_eq!(px(&image, 20, 8), WHITE_PX);
    assert_eq!(px(&image, 20, 32), WHITE_PX);
}

#[test]
fn half_opacity_blends_source_over() {
    let half = set(
        at(rect("half", 32.0, 32.0, RED), 16.0, 16.0),
        "/opacity",
        json!({"static": 0.5}),
    );
    // Opacity accumulates: a group at 0.5 holding a child at 0.5 draws the
    // child at 0.25.
    let quarter = set(
        at(
            group(
                "outer",
                vec![set(
                    rect("inner", 8.0, 8.0, BLUE),
                    "/opacity",
                    json!({"static": 0.5}),
                )],
            ),
            0.0,
            0.0,
        ),
        "/opacity",
        json!({"static": 0.5}),
    );
    let image = render(&canvas(64, 64, vec![half, quarter]), 64, 64);
    let expected = over(Color::rgba(255, 0, 0, 128), WHITE_PX);
    let actual = px(&image, 32, 32);
    assert!(close(actual, expected, 2), "{actual:?} vs {expected:?}");
    let expected = over(Color::rgba(0, 0, 255, 64), WHITE_PX);
    let actual = px(&image, 4, 4);
    assert!(close(actual, expected, 2), "{actual:?} vs {expected:?}");
}

#[test]
fn a_clipped_group_confines_its_children_but_not_its_following_sibling() {
    let clipped_group = clipped(
        group(
            "box",
            vec![
                rect("child", 64.0, 64.0, RED),
                group(
                    "nested",
                    vec![at(rect("grandchild", 8.0, 8.0, BLUE), 40.0, 0.0)],
                ),
            ],
        ),
        0.0,
        0.0,
        32.0,
        32.0,
    );
    let sibling = at(rect("sibling", 20.0, 20.0, BLUE), 40.0, 40.0);
    let project = canvas(64, 64, vec![clipped_group, sibling]);
    let list = lowered(&project, &Assets::new(), 64, 64);
    let kinds: Vec<&str> = list
        .commands()
        .iter()
        .map(|command| match command {
            DrawCommand::PushClip { .. } => "push",
            DrawCommand::PopClip => "pop",
            _ => "draw",
        })
        .collect();
    assert_eq!(kinds, ["draw", "push", "draw", "draw", "pop", "draw"]);

    let image = render_list(&list, 64, 64);
    assert_eq!(px(&image, 16, 16), RED_PX);
    assert_eq!(px(&image, 31, 31), RED_PX);
    assert_eq!(px(&image, 48, 16), WHITE_PX, "the child is clipped");
    assert_eq!(px(&image, 16, 48), WHITE_PX, "the child is clipped");
    assert_eq!(px(&image, 44, 4), WHITE_PX, "the grandchild is clipped");
    assert_eq!(px(&image, 50, 50), BLUE_PX, "the sibling is not clipped");
}

#[test]
fn a_leaf_clip_confines_only_that_leaf() {
    let leaf = clipped(rect("leaf", 64.0, 64.0, RED), 0.0, 0.0, 32.0, 32.0);
    let next = at(rect("next", 20.0, 20.0, BLUE), 40.0, 40.0);
    let project = canvas(64, 64, vec![leaf, next]);
    let list = lowered(&project, &Assets::new(), 64, 64);
    assert!(matches!(
        list.commands(),
        [
            DrawCommand::Fill { .. },
            DrawCommand::PushClip { .. },
            DrawCommand::Fill { .. },
            DrawCommand::PopClip,
            DrawCommand::Fill { .. },
        ]
    ));
    let image = render_list(&list, 64, 64);
    assert_eq!(px(&image, 16, 16), RED_PX);
    assert_eq!(px(&image, 48, 16), WHITE_PX);
    assert_eq!(px(&image, 50, 50), BLUE_PX);
}

#[test]
fn a_nested_composition_is_placed_and_clipped_by_its_node() {
    let inner = composition(
        "inner",
        32,
        32,
        vec![rect("overflowing", 100.0, 100.0, RED)],
    );
    let instance = clipped(
        at(
            node(
                "instance",
                json!({"kind": "composition", "composition": "inner"}),
            ),
            16.0,
            16.0,
        ),
        0.0,
        0.0,
        32.0,
        32.0,
    );
    let after = at(rect("after", 8.0, 8.0, BLUE), 54.0, 54.0);
    let project = project_with(64, 64, vec![instance, after], vec![inner], json!([]));
    let image = render(&project, 64, 64);
    assert_eq!(px(&image, 18, 18), RED_PX);
    assert_eq!(px(&image, 46, 46), RED_PX);
    assert_eq!(px(&image, 10, 10), WHITE_PX, "placed at (16, 16)");
    assert_eq!(px(&image, 50, 30), WHITE_PX, "clipped to 32 x 32");
    assert_eq!(px(&image, 30, 50), WHITE_PX, "clipped to 32 x 32");
    assert_eq!(
        px(&image, 58, 58),
        BLUE_PX,
        "the clip ends with the instance"
    );
}

#[test]
fn a_smaller_output_scales_the_whole_scene() {
    let project = canvas(
        128,
        128,
        vec![at(rect("square", 32.0, 32.0, RED), 64.0, 64.0)],
    );
    let full = render(&project, 128, 128);
    let half = render(&project, 64, 64);
    assert_eq!((half.width, half.height), (64, 64));
    assert_eq!(px(&full, 80, 80), RED_PX);
    assert_eq!(px(&half, 40, 40), RED_PX);
    assert_eq!(px(&half, 33, 33), RED_PX);
    assert_eq!(px(&half, 46, 46), RED_PX);
    assert_eq!(px(&half, 30, 30), WHITE_PX);
    assert_eq!(px(&half, 49, 49), WHITE_PX);
    assert_eq!(px(&half, 63, 63), WHITE_PX);

    // Non-uniform: 128 x 128 into 64 x 128.
    let narrow = render(&project, 64, 128);
    assert_eq!(px(&narrow, 40, 80), RED_PX);
    assert_eq!(px(&narrow, 40, 60), WHITE_PX);
}

#[test]
fn degenerate_content_draws_nothing_without_error() {
    let nothing = vec![
        stroked(rect("zero", 0.0, 0.0, RED), RED, 4.0),
        set(
            rect("flat", 0.0, 20.0, RED),
            "/content/size",
            size(20.0, 0.0),
        ),
        stroked(path("empty-path", json!([]), RED), RED, 3.0),
        path("lone-close", json!(["close"]), RED),
        text("empty-text", "", None, 24.0),
        text("no-size", "Hi", None, 0.0),
        set(
            rect("collapsed", 64.0, 64.0, RED),
            "/transform/scale",
            json!({"static": {"x": 0.0, "y": 1.0}}),
        ),
        clipped(
            set(
                group("collapsed-group", vec![rect("inside", 64.0, 64.0, RED)]),
                "/transform/scale",
                json!({"static": {"x": 1.0, "y": 0.0}}),
            ),
            0.0,
            0.0,
            64.0,
            64.0,
        ),
        stroked(rect("unstroked", 0.0, 0.0, RED), BLUE, 0.0),
    ];
    let project = canvas(64, 64, nothing);
    assert!(all_white(&render(&project, 64, 64)));
}

#[test]
fn shapes_fill_then_stroke() {
    let square = stroked(at(rect("square", 32.0, 32.0, RED), 16.0, 16.0), BLUE, 8.0);
    let ellipse = node(
        "ellipse",
        json!({"kind": "ellipse", "size": size(64.0, 64.0), "fill": {"static": color(RED)}, "stroke": null}),
    );
    let triangle = path(
        "triangle",
        json!([
            {"move_to": {"x": 64.0, "y": 0.0}},
            {"line_to": {"x": 128.0, "y": 0.0}},
            {"line_to": {"x": 64.0, "y": 64.0}},
            "close"
        ]),
        BLUE,
    );
    let project = canvas(128, 64, vec![at(ellipse, 0.0, 0.0), square, triangle]);
    let list = lowered(&project, &Assets::new(), 128, 64);
    assert!(matches!(
        &list.commands()[2..4],
        [
            DrawCommand::Fill { .. },
            DrawCommand::Stroke { width, .. },
        ] if *width == 8.0
    ));
    let image = render_list(&list, 128, 64);
    assert_eq!(px(&image, 32, 32), RED_PX, "fill inside the stroke");
    assert_eq!(px(&image, 17, 32), BLUE_PX, "stroke centered on the edge");
    assert_eq!(px(&image, 14, 32), BLUE_PX, "stroke centered on the edge");
    assert_eq!(px(&image, 2, 2), WHITE_PX, "outside the ellipse");
    assert_eq!(px(&image, 70, 4), BLUE_PX, "inside the triangle");
    assert_eq!(px(&image, 120, 50), WHITE_PX, "outside the triangle");
}

#[test]
fn text_is_drawn_from_the_node_origin() {
    let label = at(text("label", "Hi", None, 32.0), 8.0, 8.0);
    let image = render(&canvas(64, 64, vec![label]), 64, 64);
    let dark = |x: u32, y: u32| px(&image, x, y)[0] < 128;
    let mut inside = 0;
    for y in 0..64 {
        for x in 0..64 {
            if dark(x, y) {
                assert!(x >= 8 && y >= 8, "ink at ({x}, {y}) before the origin");
                inside += 1;
            }
        }
    }
    assert!(inside > 20, "only {inside} dark pixels");
}

/// The glyph runs of the lowered draw list, in order.
fn glyph_runs(list: &DrawList) -> Vec<&eidorythm_render::GlyphRun> {
    list.commands()
        .iter()
        .filter_map(|command| match command {
            DrawCommand::GlyphRun { run, .. } => Some(run),
            _ => None,
        })
        .collect()
}

#[test]
fn font_weight_picks_the_bundled_inter_file() {
    let regular = text("regular", "Weight", None, 24.0);
    let semibold = set(
        at(text("semibold", "Weight", None, 24.0), 0.0, 32.0),
        "/content/font_weight",
        json!("semibold"),
    );
    let project = canvas(128, 64, vec![regular, semibold]);
    let list = lowered(&project, &Assets::new(), 128, 64);
    let runs = glyph_runs(&list);
    assert_eq!(runs.len(), 2, "one run per line: {list:?}");
    assert_eq!(
        runs[0].font.bytes(),
        eidorythm_render::text::INTER_REGULAR_TTF
    );
    assert_eq!(
        runs[1].font.bytes(),
        eidorythm_render::text::INTER_SEMIBOLD_TTF
    );
}

#[test]
fn letter_spacing_moves_the_lowered_glyphs() {
    let runs = |spacing: f64| -> Vec<eidorythm_render::GlyphRun> {
        let label = set(
            text("label", "Spacing", None, 24.0),
            "/content/letter_spacing",
            json!({"static": spacing}),
        );
        let list = lowered(&canvas(256, 64, vec![label]), &Assets::new(), 256, 64);
        glyph_runs(&list).into_iter().cloned().collect()
    };
    let xs = |runs: &[eidorythm_render::GlyphRun]| -> Vec<f32> {
        runs.iter()
            .flat_map(|run| &run.glyphs)
            .map(|glyph| glyph.x)
            .collect()
    };

    // At 0 the draw list holds exactly the shaper's unspaced line.
    let unspaced = eidorythm_render::text::TextShaper::with_bundled_inter()
        .unwrap()
        .shape_line("Spacing", 24.0, 0.0, 0.0, 0.0, Color::rgb(0, 0, 0))
        .unwrap()
        .runs;
    assert_eq!(runs(0.0), unspaced);
    assert_eq!(runs(-0.0), unspaced);

    let (plain, wide, tight) = (xs(&unspaced), xs(&runs(3.0)), xs(&runs(-1.5)));
    assert_eq!(plain.len(), 7);
    assert_eq!((wide.len(), tight.len()), (7, 7));
    assert!((wide[0] - plain[0]).abs() < f32::EPSILON);
    assert!((tight[0] - plain[0]).abs() < f32::EPSILON);
    for i in 1..plain.len() {
        assert!(
            wide[i] > plain[i],
            "glyph {i} is later with positive spacing"
        );
        assert!(
            tight[i] < plain[i],
            "glyph {i} is earlier with negative spacing"
        );
    }
}

#[test]
fn images_stretch_over_their_box() {
    let pixels: Vec<u8> = [RED_PX, BLUE_PX, BLUE_PX, RED_PX].concat();
    let mut assets = Assets::new();
    assets.insert_image("checker", ImageData::new(2, 2, Arc::from(pixels)).unwrap());
    let project = project_with(
        64,
        64,
        vec![at(image("picture", "checker", 32.0, 32.0), 16.0, 16.0)],
        Vec::new(),
        json!([{"id": "checker", "kind": "image", "path": "checker.png"}]),
    );
    let image = render_list(&lowered(&project, &assets, 64, 64), 64, 64);
    assert_eq!(px(&image, 18, 18), RED_PX);
    assert_eq!(px(&image, 45, 18), BLUE_PX);
    assert_eq!(px(&image, 18, 45), BLUE_PX);
    assert_eq!(px(&image, 45, 45), RED_PX);
    assert_eq!(px(&image, 8, 8), WHITE_PX);
}

#[test]
fn a_missing_asset_is_a_lower_error() {
    let scene_of = |nodes| {
        let project = canvas(64, 64, nodes);
        evaluate(&project, "main", Timestamp::from_secs(0)).unwrap()
    };
    let scene = scene_of(vec![image("picture", "logo", 8.0, 8.0)]);
    let err = lower(&scene, &Assets::new(), 64, 64).unwrap_err();
    assert_eq!(
        err,
        LowerError::MissingImage {
            node_id: "picture".into(),
            asset: "logo".into()
        }
    );
    assert!(err.to_string().contains("\"picture\""));
    assert!(err.to_string().contains("\"logo\""));

    let scene = scene_of(vec![text("label", "Hi", Some("face"), 12.0)]);
    assert_eq!(
        lower(&scene, &Assets::new(), 64, 64),
        Err(LowerError::MissingFont {
            node_id: "label".into(),
            asset: "face".into()
        })
    );

    // A hidden node needs no asset.
    let scene = scene_of(vec![set(
        image("picture", "logo", 8.0, 8.0),
        "/opacity",
        json!({"static": 0.0}),
    )]);
    assert!(lower(&scene, &Assets::new(), 64, 64).is_ok());
}

#[test]
fn an_invalid_output_size_is_a_lower_error() {
    let scene = evaluate(&canvas(64, 64, Vec::new()), "main", Timestamp::from_secs(0)).unwrap();
    for (width, height) in [(0, 64), (64, 0), (8193, 1), (4097, 4096)] {
        assert_eq!(
            lower(&scene, &Assets::new(), width, height),
            Err(LowerError::InvalidSize { width, height })
        );
    }
}

#[test]
fn renders_are_deterministic() {
    let scene_nodes = vec![
        set(
            at(rect("tilted", 40.0, 24.0, RED), 30.0, 20.0),
            "/transform/rotation",
            json!({"static": 17.0}),
        ),
        clipped(
            at(
                group(
                    "card",
                    vec![
                        node(
                            "disc",
                            json!({"kind": "ellipse", "size": size(50.0, 40.0), "fill": {"static": color([0.2, 0.6, 0.3, 0.8])}, "stroke": null}),
                        ),
                        at(text("caption", "Eidorythm", None, 14.0), 4.0, 20.0),
                    ],
                ),
                40.0,
                60.0,
            ),
            0.0,
            0.0,
            60.0,
            40.0,
        ),
        set(
            stroked(
                path(
                    "curve",
                    json!([
                        {"move_to": {"x": 4.0, "y": 120.0}},
                        {"cubic_to": {"control1": {"x": 40.0, "y": 60.0}, "control2": {"x": 80.0, "y": 140.0}, "to": {"x": 124.0, "y": 100.0}}},
                        {"quad_to": {"control": {"x": 60.0, "y": 70.0}, "to": {"x": 4.0, "y": 120.0}}},
                        "close"
                    ]),
                    BLUE,
                ),
                BLACK,
                2.5,
            ),
            "/opacity",
            json!({"static": 0.6}),
        ),
    ];
    let project = canvas(128, 128, scene_nodes);
    let scene = evaluate(&project, "main", Timestamp::from_secs(0)).unwrap();
    let first = lower(&scene, &Assets::new(), 128, 128).unwrap();
    let second = lower(&scene, &Assets::new(), 128, 128).unwrap();
    assert_eq!(first, second);
    let a = CpuRenderer::new().render(&first, 128, 128).unwrap();
    let b = CpuRenderer::new().render(&second, 128, 128).unwrap();
    assert!(a.pixels.chunks_exact(4).any(|p| p != WHITE_PX));
    assert_eq!(a.pixels, b.pixels);
}

// Asset loading. Files are written only under the target's temporary
// directory.

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn load_assets_names_the_id_and_path_of_a_missing_file() {
    let project = project_with(
        8,
        8,
        vec![image("picture", "logo", 8.0, 8.0)],
        Vec::new(),
        json!([{"id": "logo", "kind": "image", "path": "missing/logo.png"}]),
    );
    let scene = evaluate(&project, "main", Timestamp::from_secs(0)).unwrap();
    let base = scratch("assets-missing");
    let err = load_assets(&project, &scene, &base).unwrap_err();
    let expected = base.join("missing/logo.png");
    assert!(matches!(err, AssetError::Unreadable { .. }), "{err:?}");
    assert_eq!(err.id(), "logo");
    assert_eq!(err.path(), expected);
    let message = err.to_string();
    assert!(message.contains("\"logo\""), "{message}");
    assert!(
        message.contains(&expected.display().to_string()),
        "{message}"
    );
}

#[test]
fn load_assets_decodes_referenced_files_and_reports_bad_ones() {
    let dir = scratch("assets-load");
    let picture = RgbaImage {
        width: 2,
        height: 2,
        pixels: vec![9; 16],
    };
    let mut png = Vec::new();
    encode_png(&mut png, &picture).unwrap();
    std::fs::write(dir.join("ok.png"), png).unwrap();
    std::fs::write(dir.join("bad.png"), b"not a png").unwrap();
    std::fs::write(
        dir.join("inter.ttf"),
        eidorythm_render::text::INTER_REGULAR_TTF,
    )
    .unwrap();
    std::fs::write(dir.join("bad.ttf"), b"not a font").unwrap();

    let load = |image_path: &str, font_path: &str| {
        let project = project_with(
            8,
            8,
            vec![
                image("picture", "pic", 8.0, 8.0),
                // Hidden nodes count: a transparent label still loads its font.
                set(
                    text("label", "a", Some("face"), 8.0),
                    "/opacity",
                    json!({"static": 0.0}),
                ),
                image("again", "pic", 4.0, 4.0),
            ],
            Vec::new(),
            json!([
                {"id": "pic", "kind": "image", "path": image_path},
                {"id": "face", "kind": "font", "path": font_path},
                {"id": "unused", "kind": "image", "path": "nowhere.png"}
            ]),
        );
        let scene = evaluate(&project, "main", Timestamp::from_secs(0)).unwrap();
        load_assets(&project, &scene, &dir)
    };

    // The unused asset is not loaded, so its missing file is no error.
    let assets = load("ok.png", "inter.ttf").unwrap();
    assert_eq!(assets.image("pic").unwrap().pixels(), &picture.pixels[..]);
    assert!(assets.font("face").is_some());
    assert!(assets.image("unused").is_none());

    let err = load("bad.png", "inter.ttf").unwrap_err();
    assert!(matches!(err, AssetError::Decode { .. }), "{err:?}");
    assert_eq!(
        (err.id(), err.path()),
        ("pic", dir.join("bad.png").as_path())
    );

    let err = load("ok.png", "bad.ttf").unwrap_err();
    assert!(matches!(err, AssetError::Decode { .. }), "{err:?}");
    assert_eq!(
        (err.id(), err.path()),
        ("face", dir.join("bad.ttf").as_path())
    );
}
