//! Batches: atomicity, the revision bump, revision conflicts, ordering,
//! determinism and the committed sample applied to the flagship.

mod common;

use common::{canonical, example_path, flagship, next, node, node_mut, op, sample, text_mut};
use eidorythm_edit::{EditBatch, apply_batch, parse_batch};
use eidorythm_scene::{Animatable, ErrorCode, NodeContent, Project};
use serde_json::{Value, json};

fn batch(base_revision: Option<u64>, operations: Vec<Value>) -> EditBatch {
    EditBatch {
        base_revision,
        operations: operations.into_iter().map(op).collect(),
    }
}

#[test]
fn a_bad_operation_after_good_ones_leaves_the_project_unchanged() {
    let project = sample();
    let before = canonical(&project);
    let good = vec![
        json!({"op": "update_text", "node_id": "card_title", "text": "Changed"}),
        json!({"op": "delete_node", "node_id": "badge"}),
    ];
    // The good operations alone would change the project.
    let changed = apply_batch(&project, &batch(None, good.clone())).unwrap();
    assert_ne!(changed, project);
    assert_ne!(canonical(&changed), before);

    let mut operations = good;
    operations.push(json!({"op": "update_text", "node_id": "badge", "text": "gone"}));
    let errors = apply_batch(&project, &batch(None, operations)).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::UnknownNode);
    assert_eq!(errors[0].path, "/operations/2");
    assert_eq!(errors[0].node_id.as_deref(), Some("badge"));

    assert_eq!(project, sample());
    assert_eq!(canonical(&project), before);
    assert_eq!(project.revision, 0);
}

#[test]
fn a_validation_failure_after_good_operations_is_attributed_to_its_operation() {
    let project = sample();
    let errors = apply_batch(
        &project,
        &batch(
            None,
            vec![
                json!({"op": "update_text", "node_id": "card_title", "text": "Changed"}),
                json!({"op": "set_property", "node_id": "badge", "property": "opacity", "value": {"static": -1.0}}),
            ],
        ),
    )
    .unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::ValueOutOfRange);
    assert_eq!(errors[0].path, "/operations/1");
    assert_eq!(errors[0].node_id.as_deref(), Some("badge"));
    assert!(
        errors[0].message.contains(
            "set_property would leave the project invalid at /compositions/0/nodes/2/opacity/static"
        ),
        "{}",
        errors[0]
    );
    assert_eq!(project, sample());
}

#[test]
fn a_bad_set_name_after_good_operations_leaves_the_project_unchanged() {
    let project = sample();
    let before = canonical(&project);
    let good = vec![
        json!({"op": "set_name", "node_id": "badge", "name": "Badge"}),
        json!({"op": "update_text", "node_id": "card_title", "text": "Changed"}),
    ];
    // The good operations alone would change the project.
    let changed = apply_batch(&project, &batch(None, good.clone())).unwrap();
    assert_eq!(node(&changed, "badge").name.as_deref(), Some("Badge"));

    let cases = [
        (
            json!({"op": "set_name", "node_id": "card_box", "name": ""}),
            ErrorCode::InvalidName,
            "card_box",
        ),
        (
            json!({"op": "set_name", "node_id": "nobody", "name": "Nobody"}),
            ErrorCode::UnknownNode,
            "nobody",
        ),
    ];
    for (bad, code, node_id) in cases {
        let mut operations = good.clone();
        operations.push(bad);
        let errors = apply_batch(&project, &batch(None, operations)).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].code, code);
        assert_eq!(errors[0].path, "/operations/2");
        assert_eq!(errors[0].node_id.as_deref(), Some(node_id));
        assert_eq!(project, sample());
        assert_eq!(canonical(&project), before);
    }
}

#[test]
fn a_batch_of_several_operations_raises_the_revision_by_one() {
    let mut project = sample();
    project.revision = 41;
    let edited = apply_batch(
        &project,
        &batch(
            None,
            vec![
                json!({"op": "update_text", "node_id": "card_title", "text": "One"}),
                json!({"op": "reorder_layer", "node_id": "badge", "index": 0}),
                json!({"op": "set_property", "node_id": "badge", "property": "opacity", "value": {"static": 0.5}}),
            ],
        ),
    )
    .unwrap();
    assert_eq!(edited.revision, 42);

    let mut expected = next(&project);
    text_mut(&mut expected, "card_title").text = "One".to_owned();
    let badge = expected.compositions[0].nodes.remove(2);
    expected.compositions[0].nodes.insert(0, badge);
    node_mut(&mut expected, "badge").opacity = Animatable::Static(0.5);
    assert_eq!(edited, expected);
}

#[test]
fn a_stale_base_revision_is_a_conflict_and_the_matching_one_applies() {
    let mut project = sample();
    project.revision = 7;
    let operations = vec![json!({"op": "update_text", "node_id": "card_title", "text": "Mine"})];

    for stale in [0, 6, 8] {
        let errors = apply_batch(&project, &batch(Some(stale), operations.clone())).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, ErrorCode::RevisionConflict);
        assert_eq!(errors[0].path, "/base_revision");
        assert_eq!(errors[0].node_id, None);
        assert!(errors[0].message.contains("revision 7"), "{}", errors[0]);
    }

    let edited = apply_batch(&project, &batch(Some(7), operations.clone())).unwrap();
    let mut expected = next(&project);
    text_mut(&mut expected, "card_title").text = "Mine".to_owned();
    assert_eq!(edited, expected);
    assert_eq!(edited.revision, 8);

    // Applying the same batch again is now a conflict.
    let errors = apply_batch(&edited, &batch(Some(7), operations)).unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::RevisionConflict);
}

#[test]
fn the_conflict_check_comes_before_the_operations() {
    let errors = apply_batch(
        &sample(),
        &batch(
            Some(3),
            vec![json!({"op": "update_text", "node_id": "missing", "text": "x"})],
        ),
    )
    .unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::RevisionConflict);
}

#[test]
fn later_operations_see_the_effects_of_earlier_ones() {
    let project = sample();
    let edited = apply_batch(
        &project,
        &batch(
            None,
            vec![
                json!({"op": "create_node", "parent": "main", "index": 5, "node": {
                    "id": "caption",
                    "transform": {
                        "anchor": {"static": {"x": 0.0, "y": 0.0}},
                        "position": {"static": {"x": 10.0, "y": 20.0}},
                        "scale": {"static": {"x": 1.0, "y": 1.0}},
                        "rotation": {"static": 0.0}
                    },
                    "opacity": {"static": 1.0},
                    "clip": null,
                    "time_offset": "0",
                    "repeat": null,
                    "visibility": [],
                    "content": {
                        "kind": "text", "text": "draft", "font": null, "font_weight": "regular",
                        "font_size": {"static": 20.0}, "letter_spacing": {"static": 0.0},
                        "color": {"static": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}
                    }
                }}),
                json!({"op": "update_text", "node_id": "caption", "text": "final"}),
                json!({"op": "move_node", "node_id": "caption", "parent": "card", "index": 0}),
            ],
        ),
    )
    .unwrap();
    let NodeContent::Text(text) = &node(&edited, "caption").content else {
        panic!("caption is not text");
    };
    assert_eq!(text.text, "final");
    let NodeContent::Group(card) = &node(&edited, "card").content else {
        panic!("card is not a group");
    };
    assert_eq!(card.children[0].id, "caption");
    assert_eq!(edited.revision, 1);

    // The reverse order fails at the first operation: the node does not
    // exist yet.
    let errors = apply_batch(
        &project,
        &batch(
            None,
            vec![json!({"op": "update_text", "node_id": "caption", "text": "final"})],
        ),
    )
    .unwrap_err();
    assert_eq!(errors[0].path, "/operations/0");
    assert_eq!(errors[0].code, ErrorCode::UnknownNode);
}

#[test]
fn an_empty_batch_is_rejected() {
    let errors = apply_batch(&sample(), &EditBatch::new(Vec::new())).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::InvalidEdit);
    assert_eq!(errors[0].path, "/operations");
}

#[test]
fn an_invalid_project_is_rejected_with_its_own_diagnostics() {
    let mut project = sample();
    project.compositions[0].nodes[0].opacity = Animatable::Static(3.0);
    let errors = apply_batch(
        &project,
        &batch(
            None,
            vec![json!({"op": "update_text", "node_id": "card_title", "text": "x"})],
        ),
    )
    .unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::ValueOutOfRange);
    assert_eq!(errors[0].path, "/compositions/0/nodes/0/opacity/static");
}

#[test]
fn the_last_revision_cannot_be_raised() {
    let mut project = sample();
    project.revision = u64::MAX;
    let errors = apply_batch(
        &project,
        &batch(
            None,
            vec![json!({"op": "update_text", "node_id": "card_title", "text": "x"})],
        ),
    )
    .unwrap_err();
    assert_eq!(errors[0].code, ErrorCode::ValueOutOfRange);
    assert_eq!(project.revision, u64::MAX);
}

#[test]
fn applying_is_deterministic() {
    let project = flagship();
    let edits = batch(
        Some(project.revision),
        vec![
            json!({"op": "update_text", "node_id": "intro_title_1", "text": "Same"}),
            json!({"op": "insert_keyframe", "node_id": "intro_dot", "property": "opacity", "time": "7/3",
                   "value": 0.5, "easing": {"cubic_bezier": {"x1": 0.1, "y1": 0.2, "x2": 0.3, "y2": 0.4}}}),
            json!({"op": "reorder_layer", "node_id": "progress", "index": 0}),
        ],
    );
    let first = canonical(&apply_batch(&project, &edits).unwrap());
    for _ in 0..3 {
        assert_eq!(canonical(&apply_batch(&project, &edits).unwrap()), first);
    }
}

#[test]
fn the_sample_edit_changes_only_the_flagship_title_text_and_revision() {
    let project = flagship();
    let NodeContent::Text(text) = &node(&project, "intro_title_1").content else {
        panic!("intro_title_1 is not text");
    };
    assert_eq!(text.text, "Every frame,");

    let sample = std::fs::read_to_string(example_path("flagship-edit.json")).unwrap();
    let edits = parse_batch(&sample).unwrap();
    assert_eq!(edits.base_revision, None);
    assert_eq!(edits.operations.len(), 1);
    let edited = apply_batch(&project, &edits).unwrap();

    let mut expected: Project = project.clone();
    expected.revision = project.revision + 1;
    let NodeContent::Text(text) = &node(&edited, "intro_title_1").content else {
        panic!("intro_title_1 is not text");
    };
    assert_ne!(text.text, "Every frame,");
    text_mut(&mut expected, "intro_title_1")
        .text
        .clone_from(&text.text);
    assert_eq!(edited, expected);

    // Only two lines of the canonical text differ: the revision and the text.
    let before = canonical(&project);
    let after = canonical(&edited);
    let changed: Vec<(&str, &str)> = before
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(before.lines().count(), after.lines().count());
    assert_eq!(changed.len(), 2, "{changed:?}");
    assert!(changed[0].0.contains("\"revision\""));
    assert!(changed[1].0.contains("Every frame,"));
}
