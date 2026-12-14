//! Canonical round-trips of the valid fixture projects and the starter.

use std::fs;
use std::path::PathBuf;

use eidorythm_scene::{Project, load_str, to_canonical_string};

fn valid_fixtures() -> Vec<(PathBuf, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects/valid");
    let mut files: Vec<(PathBuf, String)> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "eido"))
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            (path, text)
        })
        .collect();
    files.sort();
    assert!(files.len() >= 2, "expected fixtures in {}", dir.display());
    files
}

fn load(path: &std::path::Path, text: &str) -> Project {
    load_str(text).unwrap_or_else(|errors| panic!("{} failed to load: {errors:#?}", path.display()))
}

#[test]
fn valid_fixtures_save_back_byte_for_byte() {
    for (path, text) in valid_fixtures() {
        let saved = to_canonical_string(&load(&path, &text)).unwrap();
        assert!(
            saved == text,
            "{} is not in canonical form; canonical form:\n{saved}",
            path.display()
        );
    }
}

#[test]
fn valid_fixtures_reload_equal() {
    for (path, text) in valid_fixtures() {
        let project = load(&path, &text);
        let saved = to_canonical_string(&project).unwrap();
        assert_eq!(load(&path, &saved), project, "{}", path.display());
    }
}

#[test]
fn comprehensive_fixture_covers_every_node_kind() {
    let (path, text) = valid_fixtures()
        .into_iter()
        .find(|(path, _)| path.ends_with("comprehensive.eido"))
        .unwrap();
    let project = load(&path, &text);
    let mut kinds = Vec::new();
    let mut stack: Vec<&eidorythm_scene::Node> = project
        .compositions
        .iter()
        .flat_map(|composition| &composition.nodes)
        .collect();
    while let Some(node) = stack.pop() {
        let content = serde_json::to_value(&node.content).unwrap();
        kinds.push(content["kind"].as_str().unwrap().to_owned());
        if let eidorythm_scene::NodeContent::Group(group) = &node.content {
            stack.extend(&group.children);
        }
    }
    kinds.sort();
    kinds.dedup();
    assert_eq!(
        kinds,
        [
            "composition",
            "ellipse",
            "group",
            "image",
            "path",
            "rect",
            "rounded_rect",
            "text"
        ]
    );
    for easing in ["\"linear\"", "\"step\"", "\"cubic_bezier\""] {
        assert!(text.contains(easing), "no {easing} easing");
    }
}

#[test]
fn starter_is_canonical_and_loads() {
    let starter = Project::starter();
    let text = to_canonical_string(&starter).unwrap();
    let loaded = load_str(&text).unwrap();
    assert_eq!(loaded, starter);
    assert_eq!(to_canonical_string(&loaded).unwrap(), text);
    assert!(!starter.compositions.is_empty());
    assert!(!starter.compositions[0].nodes.is_empty());
}

#[test]
fn revision_is_written_after_the_version_and_round_trips() {
    let mut project = Project::starter();
    project.revision = 42;
    let text = to_canonical_string(&project).unwrap();
    assert!(
        text.starts_with("{\n  \"version\": 1,\n  \"revision\": 42,\n  \"assets\": "),
        "{text}"
    );
    let loaded = load_str(&text).unwrap();
    assert_eq!(loaded.revision, 42);
    assert_eq!(loaded, project);
    assert_eq!(to_canonical_string(&loaded).unwrap(), text);
}

#[test]
fn semibold_and_letter_spacing_round_trip_to_identical_bytes() {
    use eidorythm_scene::{
        Animatable, Color, Easing, FontWeight, Keyframe, Node, NodeContent, Text, validate,
    };
    use eidorythm_time::Timestamp;

    let text = |id: &str, letter_spacing: Animatable<f64>| {
        Node::new(
            id,
            NodeContent::Text(Text {
                text: "Form. Time.".to_owned(),
                font: None,
                font_weight: FontWeight::Semibold,
                font_size: Animatable::Static(64.0),
                letter_spacing,
                color: Animatable::Static(Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                }),
            }),
        )
    };
    let mut project = Project::starter();
    project.compositions[0]
        .nodes
        .push(text("tight", Animatable::Static(-2.25)));
    project.compositions[0].nodes.push(text(
        "tracking",
        Animatable::Keyframes(vec![
            Keyframe {
                time: Timestamp::ZERO,
                value: 12.0,
                easing: Easing::Linear,
            },
            Keyframe {
                time: Timestamp::from_secs(1),
                value: -0.5,
                easing: Easing::Step,
            },
        ]),
    ));
    assert_eq!(validate(&project), []);

    let saved = to_canonical_string(&project).unwrap();
    assert!(saved.contains(r#""font_weight": "semibold""#), "{saved}");
    assert!(saved.contains(r#""static": -2.25"#), "{saved}");
    let loaded = load_str(&saved).unwrap();
    assert_eq!(loaded, project);
    assert_eq!(to_canonical_string(&loaded).unwrap(), saved);
}

#[test]
fn a_named_node_round_trips_with_the_name_after_the_id() {
    let starter = to_canonical_string(&Project::starter()).unwrap();
    let input = starter.replacen(
        "\"id\": \"title\",\n",
        "\"id\": \"title\",\n          \"name\": \"Bar 1 fill \\u00fc\",\n",
        1,
    );
    assert_ne!(input, starter, "the starter has a node `title`");

    let project = load_str(&input).unwrap();
    let title = project.compositions[0]
        .nodes
        .iter()
        .find(|node| node.id == "title")
        .unwrap();
    assert_eq!(title.name.as_deref(), Some("Bar 1 fill \u{fc}"));
    assert!(
        project.compositions[0]
            .nodes
            .iter()
            .filter(|node| node.id != "title")
            .all(|node| node.name.is_none())
    );

    let saved = to_canonical_string(&project).unwrap();
    assert!(
        saved.contains("\"id\": \"title\",\n          \"name\": \"Bar 1 fill \u{fc}\",\n          \"transform\": "),
        "{saved}"
    );
    assert_eq!(saved.matches("\"name\"").count(), 1, "{saved}");
    let reloaded = load_str(&saved).unwrap();
    assert_eq!(reloaded, project);
    assert_eq!(to_canonical_string(&reloaded).unwrap(), saved);
}

#[test]
fn unnamed_nodes_are_saved_without_a_name_member() {
    let starter = Project::starter();
    assert!(
        starter.compositions[0]
            .nodes
            .iter()
            .all(|node| node.name.is_none())
    );
    let saved = to_canonical_string(&starter).unwrap();
    assert!(!saved.contains("\"name\""), "{saved}");

    let mut named = starter;
    named.compositions[0].nodes[0].name = Some("Background".to_owned());
    let saved = to_canonical_string(&named).unwrap();
    assert_eq!(saved.matches("\"name\"").count(), 1, "{saved}");
    named.compositions[0].nodes[0].name = None;
    let saved = to_canonical_string(&named).unwrap();
    assert!(!saved.contains("\"name\""), "{saved}");
}
