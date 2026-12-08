//! Error paths: every deliberately broken fixture fails with exactly the
//! expected diagnostic, and every valid document passes validation.

use std::fs;
use std::path::PathBuf;

use eidorythm_scene::{ErrorCode, Project, load_and_validate, to_canonical_string, validate};

/// Each invalid fixture with its one expected diagnostic: code, JSON Pointer
/// and node id.
fn expected() -> Vec<(&'static str, ErrorCode, String, Option<&'static str>)> {
    let table: [(&str, ErrorCode, &str, Option<&str>); 13] = [
        (
            "unknown_version",
            ErrorCode::UnsupportedVersion,
            "/version",
            None,
        ),
        (
            "unknown_field",
            ErrorCode::UnknownField,
            "/compositions/0/nodes/0/blend_mode",
            Some("background"),
        ),
        (
            "duplicate_id",
            ErrorCode::DuplicateId,
            "/compositions/0/nodes/1/content/children/1",
            Some("background"),
        ),
        (
            "dangling_reference",
            ErrorCode::DanglingAssetReference,
            "/compositions/0/nodes/1/content/asset",
            Some("logo_image"),
        ),
        (
            "composition_cycle",
            ErrorCode::CompositionCycle,
            "/compositions/1/nodes/0/content/composition",
            Some("main_instance"),
        ),
        (
            "unsorted_keyframes",
            ErrorCode::KeyframesUnsorted,
            "/compositions/0/nodes/1/opacity/keyframes/2/time",
            Some("title"),
        ),
        (
            "duplicate_keyframe_time",
            ErrorCode::KeyframesDuplicateTime,
            "/compositions/0/nodes/1/opacity/keyframes/2/time",
            Some("title"),
        ),
        (
            "invalid_range",
            ErrorCode::ValueOutOfRange,
            "/compositions/0/nodes/0/opacity/static",
            Some("background"),
        ),
        (
            "path_traversal",
            ErrorCode::AssetPathEscapesProject,
            "/assets/0/path",
            None,
        ),
        (
            "limit_node_count",
            ErrorCode::LimitNodeCount,
            "/compositions/0/nodes/10000",
            Some("n10000"),
        ),
        (
            "limit_nesting_depth",
            ErrorCode::LimitNestingDepth,
            // The 33rd group, 32 levels of `children` below the top-level node.
            "/compositions/0/nodes/0{children}",
            Some("g33"),
        ),
        (
            "limit_canvas_size",
            ErrorCode::LimitCanvasSize,
            "/compositions/0/width",
            None,
        ),
        (
            "limit_frame_count",
            ErrorCode::LimitFrameCount,
            "/compositions/0",
            None,
        ),
    ];
    table
        .into_iter()
        .map(|(name, code, path, node_id)| {
            let path = path.replace("{children}", &"/content/children/0".repeat(32));
            (name, code, path, node_id)
        })
        .collect()
}

fn fixture_dir(kind: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/projects")
        .join(kind)
}

fn fixture_names(kind: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(fixture_dir(kind))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn table_covers_every_invalid_fixture() {
    let mut expected: Vec<String> = expected()
        .iter()
        .map(|(name, ..)| format!("{name}.eido"))
        .collect();
    expected.sort();
    assert_eq!(fixture_names("invalid"), expected);
}

#[test]
fn every_invalid_fixture_fails_with_its_expected_diagnostic() {
    for (name, code, path, node_id) in expected() {
        let file = fixture_dir("invalid").join(format!("{name}.eido"));
        let text = fs::read_to_string(&file).unwrap();
        let errors = load_and_validate(&text)
            .err()
            .unwrap_or_else(|| panic!("{name} was accepted"));
        assert_eq!(errors.len(), 1, "{name}: {errors:#?}");
        let error = &errors[0];
        assert_eq!(error.code, code, "{name}: {error}");
        assert_eq!(error.path, path, "{name}: {error}");
        assert_eq!(error.node_id.as_deref(), node_id, "{name}: {error}");
        assert!(!error.message.is_empty(), "{name}");
    }
}

#[test]
fn limit_node_count_fixture_stays_small() {
    let file = fixture_dir("invalid").join("limit_node_count.eido");
    let bytes = fs::metadata(file).unwrap().len();
    assert!(
        bytes < 4 * 1024 * 1024,
        "limit_node_count.eido is {bytes} bytes"
    );
}

#[test]
fn every_valid_fixture_validates_without_errors() {
    let names = fixture_names("valid");
    assert!(names.len() >= 2, "{names:?}");
    for name in names {
        let text = fs::read_to_string(fixture_dir("valid").join(&name)).unwrap();
        if let Err(errors) = load_and_validate(&text) {
            panic!("{name} does not validate: {errors:#?}");
        }
    }
}

#[test]
fn starter_validates_without_errors() {
    let starter = Project::starter();
    assert_eq!(validate(&starter), []);
    let text = to_canonical_string(&starter).unwrap();
    assert_eq!(load_and_validate(&text).unwrap(), starter);
}
