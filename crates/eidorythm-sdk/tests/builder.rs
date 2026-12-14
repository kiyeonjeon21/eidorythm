//! The authoring API: building projects in code, inspecting them, changing
//! nodes by id, applying edits and patches, saving and loading, and
//! rendering. Every render runs on the CPU backend, and every file is
//! written under `CARGO_TARGET_TMPDIR`.

use std::fs;
use std::path::{Path, PathBuf};

use eidorythm_sdk::{
    Animatable, Backend, BackendChoice, BackendKind, ChangeKind, Duration, Easing, EditBatch,
    EditOperation, ErrorCode, ExportOptions, ExportRange, FontWeight, FrameRate, NodeBuilder,
    NodeContent, NodeInfo, OutputFormat, PathCommand, Project, ProjectBuilder, Timestamp, animate,
    apply_edits, apply_patch_str, composition_ids, find_node, list_nodes, load_project,
    modify_node, project_to_string, render_composition, render_frame_at, rgb, rgba, save_project,
    scene, size, vec2,
};

/// A fresh, empty scratch directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("eidorythm-sdk-builder")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The directory the asset paths of [`every_kind`] are relative to.
fn assets_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn time(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn cpu(width: u32, height: u32) -> Backend {
    let backend = Backend::select(BackendChoice::Cpu, width, height).unwrap();
    assert_eq!(backend.info().kind, BackendKind::Cpu);
    backend
}

/// A project with a node of every kind, an image and a font asset and a
/// nested composition, made with the builder only.
fn every_kind() -> ProjectBuilder {
    ProjectBuilder::new()
        .image_asset("checker", "golden/assets/checker.png")
        .font_asset("inter", "fonts/Inter-Regular.ttf")
        .composition("badge", 64, 64, FrameRate::FPS_30, Duration::from_secs(1))
        .node(
            "badge",
            NodeBuilder::rounded_rect("badge_plate", (64.0, 64.0), 12.0)
                .fill(rgb(0.95, 0.75, 0.2))
                .stroke(rgb(0.2, 0.1, 0.0), 3.0),
        )
        .composition("main", 320, 180, FrameRate::FPS_30, Duration::from_secs(2))
        .node(
            "main",
            NodeBuilder::rect("background", (320.0, 180.0)).fill(rgb(0.07, 0.08, 0.1)),
        )
        .node(
            "main",
            NodeBuilder::group("card")
                .position((16.0, 16.0))
                .opacity(animate([
                    (Timestamp::ZERO, 0.0, Easing::Linear),
                    (time("1/2"), 1.0, Easing::Linear),
                ]))
                .clip(vec2(0.0, 0.0), size(200.0, 140.0), 10.0)
                .child(
                    NodeBuilder::rounded_rect("panel", (200.0, 140.0), 10.0)
                        .fill(rgba(0.2, 0.3, 0.8, 0.9)),
                )
                .child(
                    NodeBuilder::text("title", "Builder", 24.0)
                        .position((12.0, 10.0))
                        .font_weight(FontWeight::Semibold)
                        .color(rgb(1.0, 1.0, 1.0)),
                ),
        )
        .node(
            "card",
            NodeBuilder::text("caption", "every kind", 14.0)
                .font("inter")
                .letter_spacing(0.5)
                .position((12.0, 44.0)),
        )
        .node(
            "main",
            NodeBuilder::ellipse("ball", (40.0, 40.0))
                .fill(rgb(0.95, 0.45, 0.2))
                .anchor((20.0, 20.0))
                .position(animate([
                    (Timestamp::ZERO, vec2(40.0, 150.0), Easing::Linear),
                    (
                        Timestamp::from_secs(2),
                        vec2(280.0, 150.0),
                        Easing::CubicBezier {
                            x1: 0.4,
                            y1: 0.0,
                            x2: 0.2,
                            y2: 1.0,
                        },
                    ),
                ])),
        )
        .node(
            "main",
            NodeBuilder::path(
                "arrow",
                [
                    PathCommand::MoveTo(vec2(0.0, 0.0)),
                    PathCommand::LineTo(vec2(30.0, 15.0)),
                    PathCommand::LineTo(vec2(0.0, 30.0)),
                    PathCommand::Close,
                ],
            )
            .position((230.0, 20.0))
            .rotation(15.0)
            .no_fill()
            .stroke(rgb(0.3, 0.9, 0.5), 2.0),
        )
        .node(
            "main",
            NodeBuilder::image("checker_image", "checker", (48.0, 48.0))
                .position((230.0, 70.0))
                .scale((1.5, 1.5)),
        )
        .node(
            "main",
            NodeBuilder::composition("badge_instance", "badge")
                .position((150.0, 20.0))
                .time_offset(Duration::from_secs(1))
                .repeat(Duration::from_secs(1), 2)
                .visible(Timestamp::ZERO, time("3/2")),
        )
}

#[test]
fn the_builder_makes_a_valid_project_with_every_node_kind() {
    let project = every_kind().build().unwrap();
    assert_eq!(project.version, scene::FORMAT_VERSION);
    assert_eq!(project.revision, 0);
    assert!(scene::validate(&project).is_empty());
    assert_eq!(composition_ids(&project), ["badge", "main"]);

    let kinds: Vec<(&str, &str)> = list_nodes(&project)
        .iter()
        .map(|info| (info.id, info.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("badge_plate", "rounded_rect"),
            ("background", "rect"),
            ("card", "group"),
            ("panel", "rounded_rect"),
            ("title", "text"),
            ("caption", "text"),
            ("ball", "ellipse"),
            ("arrow", "path"),
            ("checker_image", "image"),
            ("badge_instance", "composition"),
        ]
    );
    let caption = list_nodes(&project)
        .into_iter()
        .find(|info| info.id == "caption")
        .unwrap();
    assert_eq!(
        caption,
        NodeInfo {
            id: "caption",
            name: None,
            kind: "text",
            composition: "main",
            parent: "card",
            depth: 1,
        }
    );

    // The defaults and setters land where the format has them.
    let ball = find_node(&project, "ball").unwrap();
    assert_eq!(ball.opacity, Animatable::Static(1.0));
    assert_eq!(ball.clip, None);
    assert!(ball.visibility.is_empty());
    assert!(matches!(&ball.transform.position, Animatable::Keyframes(keys) if keys.len() == 2));
    let NodeContent::Path(arrow) = &find_node(&project, "arrow").unwrap().content else {
        panic!("arrow is a path");
    };
    assert_eq!(arrow.fill, None);
    assert!(arrow.stroke.is_some());
    let NodeContent::Text(caption) = &find_node(&project, "caption").unwrap().content else {
        panic!("caption is a text node");
    };
    assert_eq!(caption.font.as_deref(), Some("inter"));
}

#[test]
fn invalid_builder_input_is_reported_not_panicked() {
    let base = || {
        ProjectBuilder::new().composition("main", 64, 64, FrameRate::FPS_30, Duration::from_secs(1))
    };

    let duplicate = base()
        .node("main", NodeBuilder::rect("box", (10.0, 10.0)))
        .node("main", NodeBuilder::ellipse("box", (10.0, 10.0)))
        .build()
        .unwrap_err();
    assert_eq!(duplicate.len(), 1);
    assert_eq!(duplicate[0].code, ErrorCode::DuplicateId);
    assert_eq!(duplicate[0].node_id.as_deref(), Some("box"));

    let unsorted = base()
        .node(
            "main",
            NodeBuilder::rect("box", (10.0, 10.0)).opacity(animate([
                (time("1/2"), 1.0, Easing::Linear),
                (Timestamp::ZERO, 0.0, Easing::Linear),
            ])),
        )
        .build()
        .unwrap_err();
    assert!(
        unsorted
            .iter()
            .any(|diagnostic| diagnostic.code == ErrorCode::KeyframesUnsorted),
        "{unsorted:?}"
    );

    let empty_keys = base()
        .node(
            "main",
            NodeBuilder::rect("box", (10.0, 10.0)).opacity(animate(std::iter::empty::<(
                Timestamp,
                f64,
                Easing,
            )>())),
        )
        .build()
        .unwrap_err();
    assert_eq!(empty_keys[0].code, ErrorCode::EmptyKeyframes);

    let unknown_parent = base()
        .node("nowhere", NodeBuilder::rect("box", (10.0, 10.0)))
        .build()
        .unwrap_err();
    assert_eq!(unknown_parent.len(), 1);
    assert_eq!(unknown_parent[0].code, ErrorCode::UnknownNode);
    assert_eq!(unknown_parent[0].node_id.as_deref(), Some("box"));

    let not_a_group = base()
        .node("main", NodeBuilder::rect("box", (10.0, 10.0)))
        .node("box", NodeBuilder::rect("inner", (5.0, 5.0)))
        .build()
        .unwrap_err();
    assert_eq!(not_a_group[0].code, ErrorCode::WrongNodeKind);

    let wrong_setter = base()
        .node(
            "main",
            NodeBuilder::text("label", "hi", 12.0).fill(rgb(1.0, 0.0, 0.0)),
        )
        .build()
        .unwrap_err();
    assert_eq!(wrong_setter.len(), 1);
    assert_eq!(wrong_setter[0].code, ErrorCode::WrongNodeKind);
    assert_eq!(wrong_setter[0].node_id.as_deref(), Some("label"));
    assert!(
        NodeBuilder::rect("r", (1.0, 1.0))
            .child(NodeBuilder::rect("c", (1.0, 1.0)))
            .build()
            .is_err()
    );

    let missing_asset = base()
        .node("main", NodeBuilder::image("picture", "nope", (10.0, 10.0)))
        .build()
        .unwrap_err();
    assert_eq!(missing_asset[0].code, ErrorCode::DanglingAssetReference);

    let out_of_range = base()
        .node("main", NodeBuilder::rect("box", (10.0, 10.0)).opacity(2.0))
        .build()
        .unwrap_err();
    assert_eq!(out_of_range[0].code, ErrorCode::ValueOutOfRange);
}

#[test]
fn nodes_are_found_and_modified_by_id() {
    let mut project = every_kind().build().unwrap();
    assert!(find_node(&project, "no_such_node").is_none());
    assert_eq!(find_node(&project, "panel").unwrap().id, "panel");

    modify_node(&mut project, "title", |node| {
        if let NodeContent::Text(text) = &mut node.content {
            "Modified".clone_into(&mut text.text);
        }
        node.opacity = Animatable::Static(0.5);
    })
    .unwrap();
    let title = find_node(&project, "title").unwrap();
    assert_eq!(title.opacity, Animatable::Static(0.5));
    assert!(matches!(&title.content, NodeContent::Text(text) if text.text == "Modified"));
    assert_eq!(project.revision, 0);

    // A change that breaks the project is rolled back.
    let before = project.clone();
    let errors = modify_node(&mut project, "title", |node| {
        node.opacity = Animatable::Static(-1.0);
    })
    .unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::ValueOutOfRange);
    assert_eq!(project, before);
    let errors = modify_node(&mut project, "title", |node| {
        "ball".clone_into(&mut node.id);
    })
    .unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::DuplicateId);
    assert_eq!(project, before);

    let errors = modify_node(&mut project, "ghost", |_| {}).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::UnknownNode);
    assert_eq!(errors[0].node_id.as_deref(), Some("ghost"));
    assert_eq!(project, before);
}

#[test]
fn a_named_node_keeps_its_name_and_lists_it() {
    let project = ProjectBuilder::new()
        .composition("main", 64, 64, FrameRate::FPS_30, Duration::from_secs(1))
        .node(
            "main",
            NodeBuilder::rect("bar_1", (10.0, 10.0)).name("Bar 1 fill"),
        )
        .node("main", NodeBuilder::ellipse("dot", (4.0, 4.0)))
        .build()
        .unwrap();

    assert_eq!(
        find_node(&project, "bar_1").unwrap().name.as_deref(),
        Some("Bar 1 fill")
    );
    assert_eq!(
        list_nodes(&project),
        [
            NodeInfo {
                id: "bar_1",
                name: Some("Bar 1 fill"),
                kind: "rect",
                composition: "main",
                parent: "main",
                depth: 0,
            },
            NodeInfo {
                id: "dot",
                name: None,
                kind: "ellipse",
                composition: "main",
                parent: "main",
                depth: 0,
            },
        ]
    );

    // An invalid name is reported when the project is built.
    let errors = ProjectBuilder::new()
        .composition("main", 64, 64, FrameRate::FPS_30, Duration::from_secs(1))
        .node("main", NodeBuilder::rect("bar_1", (10.0, 10.0)).name(""))
        .build()
        .unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::InvalidName);
    assert_eq!(errors[0].node_id.as_deref(), Some("bar_1"));
}

#[test]
fn edit_batches_and_json_patches_apply_atomically() {
    let mut project = every_kind().build().unwrap();

    let batch = EditBatch::with_base_revision(
        0,
        vec![
            EditOperation::UpdateText {
                node_id: "title".to_owned(),
                text: "Edited".to_owned(),
            },
            EditOperation::ReorderLayer {
                node_id: "ball".to_owned(),
                index: 1,
            },
        ],
    );
    let changes = apply_edits(&mut project, &batch).unwrap();
    assert_eq!(project.revision, 1);
    let revision = changes
        .iter()
        .find(|change| change.path == "/revision")
        .unwrap();
    assert_eq!(
        (revision.before.as_u64(), revision.after.as_u64()),
        (Some(0), Some(1))
    );
    assert!(changes.iter().any(|change| {
        change.kind == ChangeKind::Changed
            && change.id.as_deref() == Some("title")
            && change.after == "Edited"
    }));
    assert!(
        changes
            .iter()
            .any(|change| change.kind == ChangeKind::Reordered
                && change.id.as_deref() == Some("ball"))
    );
    assert_eq!(project.compositions[1].nodes[1].id, "ball");

    let changes = apply_patch_str(
        &mut project,
        r#"{
            "base_revision": 1,
            "operations": [
                {"op": "set_property", "node_id": "background", "property": "content.fill",
                 "value": {"static": {"r": 0.5, "g": 0.1, "b": 0.1, "a": 1.0}}},
                {"op": "insert_keyframe", "node_id": "ball", "property": "opacity",
                 "time": "1", "value": 0.25, "easing": "step"}
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(project.revision, 2);
    let ids: Vec<Option<&str>> = changes.iter().map(|change| change.id.as_deref()).collect();
    assert_eq!(ids, [None, Some("background"), Some("ball")]);
    assert!(matches!(
        &find_node(&project, "ball").unwrap().opacity,
        Animatable::Keyframes(keys) if keys.len() == 1
    ));

    // A bad operation after a good one leaves the project as it was.
    let before = project.clone();
    let errors = apply_patch_str(
        &mut project,
        r#"{"operations": [
            {"op": "update_text", "node_id": "title", "text": "Lost"},
            {"op": "delete_node", "node_id": "ghost"}
        ]}"#,
    )
    .unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::UnknownNode);
    assert_eq!(errors[0].path, "/operations/1");
    assert_eq!(project, before);

    let errors = apply_patch_str(
        &mut project,
        r#"{"base_revision": 0, "operations": [
            {"op": "update_text", "node_id": "title", "text": "Late"}
        ]}"#,
    )
    .unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::RevisionConflict);
    assert_eq!(project, before);

    let errors =
        apply_patch_str(&mut project, r#"{"operations": [{"op": "explode"}]}"#).unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::InvalidEdit);
    assert_eq!(project, before);
}

#[test]
fn projects_save_and_load_canonically() {
    let dir = scratch("save_load");
    let project = every_kind().build().unwrap();
    let path = dir.join("every_kind.eido");
    save_project(&path, &project).unwrap();

    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text, project_to_string(&project).unwrap());
    assert_eq!(text, scene::to_canonical_string(&project).unwrap());
    let loaded = load_project(&path).unwrap();
    assert_eq!(loaded, project);
    assert_eq!(project_to_string(&loaded).unwrap(), text);
    // Only the file itself is left: the temporary file was renamed onto it.
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

    // An invalid project is never written, and an existing file stays.
    let mut broken = project.clone();
    broken.compositions[0].width = 0;
    let errors = save_project(&path, &broken).unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::ValueOutOfRange);
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    let mut infinite = project;
    infinite.compositions[0].nodes[0].opacity = Animatable::Static(f64::NAN);
    assert_eq!(
        project_to_string(&infinite).unwrap_err().code,
        ErrorCode::NonFiniteNumber
    );

    let errors = save_project(&dir.join("missing/dir/x.eido"), &loaded).unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::IoError);
}

#[test]
fn a_built_project_renders_a_frame_on_the_cpu() {
    let project = every_kind().build().unwrap();
    let mut backend = cpu(320, 180);
    let image = render_frame_at(
        &project,
        &assets_dir(),
        Some("main"),
        Timestamp::from_secs(1),
        None,
        &mut backend,
    )
    .unwrap();
    assert_eq!((image.width, image.height), (320, 180));
    let first = &image.pixels[..4];
    assert!(
        image.pixels.chunks_exact(4).any(|pixel| pixel != first),
        "the frame is one flat color"
    );

    // The composition defaults to the first one, and the size can differ
    // from the canvas.
    let badge = render_frame_at(
        &project,
        &assets_dir(),
        None,
        Timestamp::ZERO,
        Some((32, 32)),
        &mut backend,
    )
    .unwrap();
    assert_eq!((badge.width, badge.height), (32, 32));

    let error = render_frame_at(
        &project,
        &assets_dir(),
        Some("nope"),
        Timestamp::ZERO,
        None,
        &mut backend,
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::UnknownComposition);
    let error = render_frame_at(
        &project,
        &assets_dir(),
        Some("main"),
        Timestamp::from_secs(5),
        None,
        &mut backend,
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::TimeOutOfRange);
}

#[test]
fn a_built_composition_exports_as_a_png_sequence() {
    let dir = scratch("export");
    let project = every_kind().build().unwrap();
    let options = ExportOptions {
        composition: Some("main".to_owned()),
        size: Some((160, 90)),
        frame_rate: None,
        range: ExportRange::Frames { start: 0, end: 4 },
    };
    let mut backend = cpu(160, 90);
    let output = dir.join("frames");
    let plan =
        render_composition(&project, &assets_dir(), &options, &mut backend, &output).unwrap();
    assert_eq!(plan.format(), OutputFormat::PngSequence);
    assert_eq!(plan.frame_count(), 4);
    let mut names: Vec<String> = fs::read_dir(&output)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "frame_000000.png",
            "frame_000001.png",
            "frame_000002.png",
            "frame_000003.png"
        ]
    );

    let whole = render_composition(
        &project,
        &assets_dir(),
        &ExportOptions {
            composition: Some("badge".to_owned()),
            size: Some((16, 16)),
            ..ExportOptions::default()
        },
        &mut backend,
        &dir.join("badge"),
    )
    .unwrap();
    assert_eq!(whole.frame_count(), 30);
    assert_eq!(fs::read_dir(dir.join("badge")).unwrap().count(), 30);

    let error = render_composition(
        &project,
        &assets_dir(),
        &ExportOptions {
            range: ExportRange::Frames { start: 0, end: 0 },
            ..ExportOptions::default()
        },
        &mut backend,
        &dir.join("empty"),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::TimeOutOfRange);
    assert!(!dir.join("empty").exists());
}

#[test]
fn a_built_project_round_trips_through_the_project_type() {
    // The builder output is an ordinary project: the same value a
    // hand-assembled one would be.
    let built = ProjectBuilder::new()
        .composition("main", 8, 8, FrameRate::FPS_24, Duration::from_secs(1))
        .node("main", NodeBuilder::rect("r", (8.0, 8.0)))
        .build()
        .unwrap();
    let mut expected = Project {
        version: scene::FORMAT_VERSION,
        revision: 0,
        assets: Vec::new(),
        compositions: Vec::new(),
    };
    expected.compositions.push(scene::Composition {
        id: "main".to_owned(),
        width: 8,
        height: 8,
        frame_rate: FrameRate::FPS_24,
        duration: Duration::from_secs(1),
        nodes: vec![scene::Node::new(
            "r",
            NodeContent::Rect(scene::Rect {
                size: Animatable::Static(size(8.0, 8.0)),
                fill: Some(Animatable::Static(rgb(1.0, 1.0, 1.0))),
                stroke: None,
            }),
        )],
    });
    assert_eq!(built, expected);
}
