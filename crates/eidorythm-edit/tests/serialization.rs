//! The JSON form of edit batches: round trips, strictness and the generated
//! JSON Schema.

mod common;

use common::{example_path, sample};
use eidorythm_edit::{
    EditBatch, EditOperation, PropertyName, batch_to_string, edit_json_schema,
    edit_json_schema_string, parse_batch,
};
use eidorythm_scene::{
    AssetKind, Clip, Easing, ErrorCode, Node, Repeat, SaveError, Size, TimeInterval, Vec2,
};
use eidorythm_time::{Duration, Rational, Timestamp};
use serde_json::{Value, json};

const OPERATION_NAMES: [&str; 12] = [
    "create_node",
    "delete_node",
    "move_node",
    "set_property",
    "set_keyframe",
    "insert_keyframe",
    "remove_keyframe",
    "reorder_layer",
    "replace_asset",
    "update_text",
    "modify_time_range",
    "set_name",
];

fn third() -> Timestamp {
    Timestamp::new(Rational::new(1, 3).unwrap())
}

/// A batch with every operation, each with non-trivial members.
fn every_operation() -> EditBatch {
    let mut node = sample().compositions[0].nodes[1].clone();
    node.id = "copy".to_owned();
    node.name = Some("Copied card".to_owned());
    node.clip = Some(Clip {
        origin: Vec2 { x: 0.1, y: -2.5 },
        size: Size {
            width: 0.3,
            height: 1e-7,
        },
        corner_radius: 1.0 / 3.0,
    });
    EditBatch {
        base_revision: Some(12),
        operations: vec![
            EditOperation::CreateNode {
                parent: "main".to_owned(),
                index: 2,
                node: Box::new(node),
            },
            EditOperation::DeleteNode {
                node_id: "badge".to_owned(),
            },
            EditOperation::MoveNode {
                node_id: "card_logo".to_owned(),
                parent: "inner".to_owned(),
                index: 0,
            },
            EditOperation::SetProperty {
                node_id: "card_box".to_owned(),
                property: PropertyName::ContentStroke,
                value: json!({"color": {"static": {"r": 0.1, "g": 0.2, "b": 0.3, "a": 1.0}}, "width": {"static": 2.5}}),
            },
            EditOperation::SetKeyframe {
                node_id: "card_title".to_owned(),
                property: PropertyName::Opacity,
                time: Timestamp::from_secs(1),
                value: Some(json!(0.125)),
                easing: Some(Easing::CubicBezier {
                    x1: 0.25,
                    y1: 0.1,
                    x2: 0.25,
                    y2: 1.0,
                }),
            },
            EditOperation::InsertKeyframe {
                node_id: "card_title".to_owned(),
                property: PropertyName::TransformPosition,
                time: third(),
                value: json!({"x": 1.5, "y": -3.0}),
                easing: Easing::Step,
            },
            EditOperation::RemoveKeyframe {
                node_id: "card_title".to_owned(),
                property: PropertyName::Opacity,
                time: Timestamp::ZERO,
            },
            EditOperation::ReorderLayer {
                node_id: "arrow".to_owned(),
                index: 0,
            },
            EditOperation::ReplaceAsset {
                asset_id: "logo".to_owned(),
                path: Some("assets/other.png".to_owned()),
                kind: Some(AssetKind::Image),
                node_id: None,
            },
            EditOperation::UpdateText {
                node_id: "card_title".to_owned(),
                text: "Ünïcode \"quoted\" \\ text".to_owned(),
            },
            EditOperation::ModifyTimeRange {
                node_id: "arrow".to_owned(),
                time_offset: Some(Duration::new(Rational::new(-1001, 500).unwrap())),
                visibility: Some(vec![TimeInterval {
                    start: Timestamp::ZERO,
                    end: third(),
                }]),
                repeat: Some(None),
            },
            EditOperation::SetName {
                node_id: "card_box".to_owned(),
                name: Some("Bar 1 fill \u{e4}".to_owned()),
            },
        ],
    }
}

fn validator() -> jsonschema::Validator {
    jsonschema::validator_for(&edit_json_schema()).unwrap()
}

fn schema_errors(validator: &jsonschema::Validator, instance: &Value) -> Vec<String> {
    validator
        .iter_errors(instance)
        .map(|error| format!("{} at {}", error, error.instance_path()))
        .collect()
}

fn parse_error(input: &str) -> eidorythm_scene::Diagnostic {
    let errors = parse_batch(input).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    errors.into_iter().next().unwrap()
}

#[test]
fn every_operation_is_in_the_round_trip_batch() {
    let batch = every_operation();
    let names: Vec<&str> = batch.operations.iter().map(EditOperation::name).collect();
    assert_eq!(names, OPERATION_NAMES);
}

#[test]
fn a_batch_with_every_operation_round_trips() {
    let batch = every_operation();
    let text = batch_to_string(&batch).unwrap();
    assert_eq!(parse_batch(&text).unwrap(), batch);
    assert_eq!(batch_to_string(&parse_batch(&text).unwrap()).unwrap(), text);

    let value = serde_json::to_value(&batch).unwrap();
    assert_eq!(
        serde_json::from_value::<EditBatch>(value.clone()).unwrap(),
        batch
    );
    for (operation, name) in value["operations"]
        .as_array()
        .unwrap()
        .iter()
        .zip(OPERATION_NAMES)
    {
        assert_eq!(operation["op"], name);
    }
    // `repeat: Some(None)` is written as `null`, and absent members are left
    // out.
    assert_eq!(value["operations"][10]["repeat"], Value::Null);
    assert_eq!(value["operations"][0]["node"]["name"], "Copied card");
    assert_eq!(value["operations"][11]["name"], "Bar 1 fill \u{e4}");
    assert!(value["operations"][8].get("node_id").is_none());
    assert!(value.get("base_revision").is_some());
    let without_base = EditBatch::new(batch.operations.clone());
    let text = batch_to_string(&without_base).unwrap();
    assert!(!text.contains("base_revision"));
    assert_eq!(parse_batch(&text).unwrap(), without_base);
}

#[test]
fn optional_members_distinguish_missing_from_null() {
    let missing = parse_batch(
        r#"{"operations": [{"op": "modify_time_range", "node_id": "a", "time_offset": "1"}]}"#,
    )
    .unwrap();
    let null = parse_batch(
        r#"{"operations": [{"op": "modify_time_range", "node_id": "a", "repeat": null}]}"#,
    )
    .unwrap();
    let EditOperation::ModifyTimeRange { repeat, .. } = &missing.operations[0] else {
        panic!("wrong operation");
    };
    assert_eq!(*repeat, None);
    let EditOperation::ModifyTimeRange { repeat, .. } = &null.operations[0] else {
        panic!("wrong operation");
    };
    assert_eq!(*repeat, Some(None));
    let set = parse_batch(
        r#"{"operations": [{"op": "modify_time_range", "node_id": "a", "repeat": {"period": "1/2", "count": 3}}]}"#,
    )
    .unwrap();
    let EditOperation::ModifyTimeRange { repeat, .. } = &set.operations[0] else {
        panic!("wrong operation");
    };
    assert_eq!(
        *repeat,
        Some(Some(Repeat {
            period: Duration::new(Rational::new(1, 2).unwrap()),
            count: 3
        }))
    );
}

#[test]
fn set_name_round_trips_with_a_name_and_with_null() {
    for (name, written) in [
        (Some("Bar 1 fill"), json!("Bar 1 fill")),
        (None, Value::Null),
    ] {
        let batch = EditBatch::new(vec![EditOperation::SetName {
            node_id: "card_box".to_owned(),
            name: name.map(str::to_owned),
        }]);
        let value = serde_json::to_value(&batch).unwrap();
        // The member is always written, as `null` when clearing.
        assert_eq!(
            value["operations"][0],
            json!({"op": "set_name", "node_id": "card_box", "name": written})
        );
        let text = batch_to_string(&batch).unwrap();
        assert_eq!(parse_batch(&text).unwrap(), batch);
        assert_eq!(batch_to_string(&parse_batch(&text).unwrap()).unwrap(), text);
        assert_eq!(
            parse_batch(&json!({"operations": [value["operations"][0]]}).to_string()).unwrap(),
            batch
        );
    }
}

#[test]
fn set_name_needs_its_name_member_and_nothing_else() {
    let error = parse_error(r#"{"operations": [{"op": "set_name", "node_id": "a"}]}"#);
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert!(error.path.starts_with("/operations/0"), "{error}");
    assert!(error.message.contains("name"), "{error}");

    let error = parse_error(
        r#"{"operations": [{"op": "set_name", "node_id": "a", "name": "b", "label": "c"}]}"#,
    );
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/operations/0/label");
    assert!(error.message.contains("unknown field"), "{error}");

    // Operations are buffered, so a wrong type is reported at the operation.
    let error = parse_error(r#"{"operations": [{"op": "set_name", "node_id": "a", "name": 1}]}"#);
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/operations/0");
    assert!(error.message.contains("invalid type"), "{error}");
}

#[test]
fn unknown_members_are_rejected() {
    let error = parse_error(r#"{"operations": [], "author": "someone"}"#);
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/author");

    let error = parse_error(
        r#"{"operations": [{"op": "update_text", "node_id": "a", "text": "b"}, {"op": "update_text", "node_id": "a", "text": "b", "font": "x"}]}"#,
    );
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/operations/1/font");
    assert!(error.message.contains("unknown field"), "{error}");

    let mut node = serde_json::to_value(Node::clone(&sample().compositions[0].nodes[0])).unwrap();
    node["blend_mode"] = json!("multiply");
    let input =
        json!({"operations": [{"op": "create_node", "parent": "main", "index": 0, "node": node}]});
    let error = parse_error(&input.to_string());
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/operations/0/node/blend_mode");
}

#[test]
fn unknown_operations_and_properties_are_rejected() {
    let error = parse_error(r#"{"operations": [{"op": "rename_node", "node_id": "a"}]}"#);
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/operations/0/op");
    assert!(error.message.contains("rename_node"), "{error}");

    let error = parse_error(r#"{"operations": [{"node_id": "a", "text": "b"}]}"#);
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/operations/0");

    let error = parse_error(
        r#"{"operations": [{"op": "set_property", "node_id": "a", "property": "content.blur", "value": 1}]}"#,
    );
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert!(error.message.contains("content.blur"), "{error}");
}

#[test]
fn malformed_and_misshapen_documents_are_rejected() {
    let error = parse_error(r#"{"operations": ["#);
    assert_eq!(error.code, ErrorCode::InvalidJson);
    assert_eq!(error.path, "");

    let error = parse_error(r#"{"base_revision": 1}"#);
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert!(error.message.contains("operations"), "{error}");

    let error = parse_error(r#"{"base_revision": -1, "operations": []}"#);
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/base_revision");

    let error = parse_error(r#"[{"op": "delete_node", "node_id": "a"}]"#);
    assert_eq!(error.code, ErrorCode::InvalidEdit);

    // A time must be an exact rational string, never a float.
    let error = parse_error(
        r#"{"operations": [{"op": "remove_keyframe", "node_id": "a", "property": "opacity", "time": 0.5}]}"#,
    );
    assert_eq!(error.code, ErrorCode::InvalidEdit);

    // An easing written in a form the format does not define.
    let error = parse_error(
        r#"{"operations": [{"op": "set_keyframe", "node_id": "a", "property": "opacity", "time": "0", "easing": {"linear": null}}]}"#,
    );
    assert_eq!(error.code, ErrorCode::InvalidEdit);
    assert_eq!(error.path, "/operations/0/easing");
}

#[test]
fn every_property_name_round_trips() {
    for property in PropertyName::ALL {
        let json = serde_json::to_value(property).unwrap();
        assert_eq!(json, json!(property.as_str()));
        assert_eq!(
            serde_json::from_value::<PropertyName>(json).unwrap(),
            *property
        );
    }
    assert_eq!(PropertyName::ALL.len(), 20);
}

#[test]
fn a_batch_with_a_non_finite_number_is_not_written() {
    let mut batch = every_operation();
    batch.operations[4] = EditOperation::SetKeyframe {
        node_id: "card_title".to_owned(),
        property: PropertyName::Opacity,
        time: Timestamp::ZERO,
        value: None,
        easing: Some(Easing::CubicBezier {
            x1: f64::NAN,
            y1: 0.0,
            x2: 1.0,
            y2: 1.0,
        }),
    };
    assert!(matches!(
        batch_to_string(&batch),
        Err(SaveError::Serialize(_))
    ));
}

#[test]
fn the_schema_is_draft_2020_12_and_names_every_operation() {
    let schema = edit_json_schema();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&edit_json_schema_string()).unwrap(),
        schema
    );
    assert!(edit_json_schema_string().ends_with("}\n"));
    let operations = schema["$defs"]["EditOperation"]["oneOf"]
        .as_array()
        .unwrap();
    let names: Vec<&str> = operations
        .iter()
        .map(|operation| operation["properties"]["op"]["const"].as_str().unwrap())
        .collect();
    assert_eq!(names, OPERATION_NAMES);
    assert_eq!(schema["required"], json!(["operations"]));
    // A node given to `create_node` may carry a name.
    assert_eq!(
        schema["$defs"]["Node"]["properties"]["name"]["type"],
        "string"
    );
}

#[test]
fn the_schema_accepts_every_operation_and_the_committed_sample() {
    let validator = validator();
    let batch = serde_json::to_value(every_operation()).unwrap();
    let errors = schema_errors(&validator, &batch);
    assert!(errors.is_empty(), "{errors:#?}");

    let text = std::fs::read_to_string(example_path("flagship-edit.json")).unwrap();
    let sample: Value = serde_json::from_str(&text).unwrap();
    let errors = schema_errors(&validator, &sample);
    assert!(errors.is_empty(), "{errors:#?}");
    // The sample is written the way `batch_to_string` writes batches.
    assert_eq!(batch_to_string(&parse_batch(&text).unwrap()).unwrap(), text);
}

#[test]
fn the_schema_accepts_set_name_with_a_name_or_null_only() {
    let validator = validator();
    for name in [json!("Bar 1 fill"), Value::Null] {
        let instance =
            json!({"operations": [{"op": "set_name", "node_id": "card_box", "name": name}]});
        let errors = schema_errors(&validator, &instance);
        assert!(errors.is_empty(), "{errors:#?}");
    }
    for instance in [
        json!({"operations": [{"op": "set_name", "node_id": "card_box"}]}),
        json!({"operations": [{"op": "set_name", "node_id": "card_box", "name": 1}]}),
        json!({"operations": [{"op": "set_name", "node_id": "card_box", "name": "a", "label": "b"}]}),
    ] {
        assert!(
            !schema_errors(&validator, &instance).is_empty(),
            "{instance} should not match"
        );
    }
}

#[test]
fn the_schema_rejects_unknown_operations_and_members() {
    let validator = validator();
    for instance in [
        json!({"operations": [{"op": "rename_node", "node_id": "a"}]}),
        json!({"operations": [{"op": "update_text", "node_id": "a", "text": "b", "extra": 1}]}),
        json!({"operations": [], "author": "someone"}),
        json!({"operations": [{"op": "update_text", "node_id": "a"}]}),
        json!({"base_revision": "3", "operations": []}),
    ] {
        assert!(
            !schema_errors(&validator, &instance).is_empty(),
            "{instance} should not match"
        );
    }
}
