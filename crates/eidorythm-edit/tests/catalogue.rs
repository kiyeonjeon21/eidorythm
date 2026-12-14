//! The property catalogue: the listed names are exactly the names the edit
//! operations accept, the coverage and metadata of every node kind, the JSON
//! form and the lookup by id.

mod common;

use common::{apply, color, node_mut, op, sample};
use eidorythm_edit::{
    ChangeKind, EditOperation, NodeField, PropertyEntry, PropertyKey, PropertyName, diff,
    node_properties, properties_of,
};
use eidorythm_scene::{
    Animatable, Clip, ErrorCode, FontWeight, Node, NodeContent, Project, Size, Stroke, Vec2,
};
use serde_json::{Value, json};

const SET_ONLY: &[&str] = &["set_property"];
const KEYFRAMED: &[&str] = &[
    "set_property",
    "set_keyframe",
    "insert_keyframe",
    "remove_keyframe",
];

/// The table "Every entry and the operations that accept it" of ADR 0006:
/// key, `value_type`, `nullable`, `animatable` and operations. The row of
/// `content.fill` holds while the fill is not `null`.
const ENTRIES: &[(&str, &str, bool, bool, &[&str])] = &[
    ("transform.anchor", "vec2", false, true, KEYFRAMED),
    ("transform.position", "vec2", false, true, KEYFRAMED),
    ("transform.scale", "vec2", false, true, KEYFRAMED),
    ("transform.rotation", "number", false, true, KEYFRAMED),
    ("opacity", "number", false, true, KEYFRAMED),
    ("clip", "clip", true, false, SET_ONLY),
    ("content.size", "size", false, true, KEYFRAMED),
    ("content.corner_radius", "number", false, true, KEYFRAMED),
    ("content.fill", "color", true, true, KEYFRAMED),
    ("content.stroke", "stroke", true, false, SET_ONLY),
    ("content.stroke.color", "color", false, true, KEYFRAMED),
    ("content.stroke.width", "number", false, true, KEYFRAMED),
    ("content.commands", "path_commands", false, false, SET_ONLY),
    ("content.font", "asset_id", true, false, SET_ONLY),
    ("content.font_weight", "font_weight", false, false, SET_ONLY),
    ("content.font_size", "number", false, true, KEYFRAMED),
    ("content.letter_spacing", "number", false, true, KEYFRAMED),
    ("content.color", "color", false, true, KEYFRAMED),
    ("content.asset", "asset_id", false, false, SET_ONLY),
    (
        "content.composition",
        "composition_id",
        false,
        false,
        SET_ONLY,
    ),
    ("name", "string", true, false, &["set_name"]),
    ("content.text", "string", false, false, &["update_text"]),
    (
        "time_offset",
        "duration",
        false,
        false,
        &["modify_time_range"],
    ),
    (
        "visibility",
        "time_intervals",
        false,
        false,
        &["modify_time_range"],
    ),
    ("repeat", "repeat", true, false, &["modify_time_range"]),
];

/// The `PropertyName` entries every node kind lists, from the coverage table
/// of ADR 0006.
const COMMON: &[&str] = &[
    "transform.anchor",
    "transform.position",
    "transform.scale",
    "transform.rotation",
    "opacity",
    "clip",
];

/// The `NodeField` entries every node kind lists, from the coverage table of
/// ADR 0006.
const FIELDS: &[&str] = &["name", "time_offset", "visibility", "repeat"];

/// [`sample`] with every case the catalogue distinguishes: every node kind,
/// a shape with a `null` fill (`badge`), shapes with a `null` stroke
/// (`background`, `card_dot`, `badge`) and with a stroke (`card_box`,
/// `arrow`, `inner_box`), a named node, a font, a clip, a keyframed opacity,
/// a time offset, visibility intervals and a repetition.
fn fixture() -> Project {
    let mut project = sample();
    let stroke = || {
        Some(Stroke {
            color: Animatable::Static(color(0.0, 0.0, 0.0)),
            width: Animatable::Static(3.0),
        })
    };
    for id in ["arrow", "inner_box"] {
        match &mut node_mut(&mut project, id).content {
            NodeContent::Path(path) => path.stroke = stroke(),
            NodeContent::Rect(rect) => rect.stroke = stroke(),
            _ => unreachable!("{id:?} is a path or a rect"),
        }
    }
    let title = node_mut(&mut project, "card_title");
    title.name = Some("Card title".to_owned());
    let NodeContent::Text(text) = &mut title.content else {
        unreachable!("card_title is a text node");
    };
    text.font = Some("brand".to_owned());
    text.font_weight = FontWeight::Regular;
    node_mut(&mut project, "background").clip = Some(Clip {
        origin: Vec2 { x: 10.0, y: 20.0 },
        size: Size {
            width: 100.0,
            height: 50.0,
        },
        corner_radius: 4.0,
    });
    let card = node_mut(&mut project, "card");
    card.repeat = Some(serde_json::from_value(json!({"period": "2", "count": 2})).unwrap());
    card.visibility = serde_json::from_value(json!([{"start": "0", "end": "4"}])).unwrap();
    node_mut(&mut project, "arrow").time_offset = serde_json::from_value(json!("1/2")).unwrap();
    assert_eq!(eidorythm_scene::validate(&project), Vec::new());
    project
}

/// Every node of the project, in every composition and at every depth.
fn all_nodes(project: &Project) -> Vec<&Node> {
    fn walk<'a>(nodes: &'a [Node], out: &mut Vec<&'a Node>) {
        for node in nodes {
            out.push(node);
            if let NodeContent::Group(group) = &node.content {
                walk(&group.children, out);
            }
        }
    }
    let mut out = Vec::new();
    for composition in &project.compositions {
        walk(&composition.nodes, &mut out);
    }
    out
}

/// The key of an entry as written in JSON.
fn key_json(entry: &PropertyEntry) -> Value {
    serde_json::to_value(entry.key).unwrap()
}

/// One keyframe value of an animatable value: the static value or the first
/// keyframe's value.
fn one_value(value: &Value) -> Value {
    if let Some(value) = value.get("static") {
        return value.clone();
    }
    value["keyframes"][0]["value"].clone()
}

/// The code of the single diagnostic of a rejected operation.
fn rejected_code(project: &Project, json: Value) -> ErrorCode {
    let errors = apply(project, json).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].path, "/operations/0", "{}", errors[0]);
    errors[0].code
}

/// The whole-value operation of an entry, built from its JSON form with the
/// entry's own key and value.
fn whole_value_operation(node_id: &str, entry: &PropertyEntry) -> EditOperation {
    let key = key_json(entry);
    let value = entry.value.clone();
    let operation = match entry.key {
        PropertyKey::Property(_) => op(json!({
            "op": "set_property",
            "node_id": node_id,
            "property": key,
            "value": value,
        })),
        PropertyKey::Field(NodeField::Name) => {
            op(json!({"op": "set_name", "node_id": node_id, "name": value}))
        }
        PropertyKey::Field(NodeField::ContentText) => {
            op(json!({"op": "update_text", "node_id": node_id, "text": value}))
        }
        PropertyKey::Field(NodeField::TimeOffset | NodeField::Visibility | NodeField::Repeat) => {
            let mut object = serde_json::Map::new();
            object.insert("op".to_owned(), json!("modify_time_range"));
            object.insert("node_id".to_owned(), json!(node_id));
            object.insert(entry.key.as_str().to_owned(), value);
            op(Value::Object(object))
        }
    };
    assert_eq!(
        entry.operations.first(),
        Some(&operation.name()),
        "{}",
        entry.key.as_str()
    );
    operation
}

#[test]
fn every_listed_property_round_trips_through_its_operations() {
    let project = fixture();
    let nodes = all_nodes(&project);
    let kinds: Vec<&str> = nodes.iter().map(|node| node.content.kind()).collect();
    for kind in [
        "group",
        "rect",
        "ellipse",
        "rounded_rect",
        "path",
        "text",
        "image",
        "composition",
    ] {
        assert!(kinds.contains(&kind), "the fixture has no {kind} node");
    }

    for node in nodes {
        let id = node.id.as_str();
        let entries = node_properties(node);

        // 1. The whole-value operation with the entry's own value changes
        //    nothing but the revision.
        for entry in &entries {
            let operation = whole_value_operation(id, entry);
            if entry.key == PropertyKey::Field(NodeField::Repeat) && entry.value.is_null() {
                assert!(
                    matches!(
                        operation,
                        EditOperation::ModifyTimeRange {
                            time_offset: None,
                            visibility: None,
                            repeat: Some(None),
                            ..
                        }
                    ),
                    "{operation:?}"
                );
            }
            let edited = eidorythm_edit::apply_batch(
                &project,
                &eidorythm_edit::EditBatch::new(vec![operation]),
            )
            .unwrap_or_else(|errors| {
                panic!("{} of {id:?} was rejected: {errors:?}", entry.key.as_str())
            });
            let changes = diff(&project, &edited);
            assert_eq!(
                changes.len(),
                1,
                "{} of {id:?}: {changes:?}",
                entry.key.as_str()
            );
            assert_eq!(changes[0].kind, ChangeKind::Changed);
            assert_eq!(changes[0].path, "/revision", "{}", entry.key.as_str());
        }

        // 2. Every animatable entry accepts a keyframe at a time it has no
        //    keyframe at.
        for entry in entries.iter().filter(|entry| entry.animatable) {
            let edited = apply(
                &project,
                json!({
                    "op": "insert_keyframe",
                    "node_id": id,
                    "property": key_json(entry),
                    "time": "1/3",
                    "value": one_value(&entry.value),
                    "easing": "linear",
                }),
            );
            assert!(
                edited.is_ok(),
                "insert_keyframe on {} of {id:?}: {edited:?}",
                entry.key.as_str()
            );
        }

        let listed: Vec<PropertyName> = entries
            .iter()
            .filter_map(|entry| match entry.key {
                PropertyKey::Property(property) => Some(property),
                PropertyKey::Field(_) => None,
            })
            .collect();
        for &property in PropertyName::ALL {
            if listed.contains(&property) {
                // 4. A listed name that is not animatable takes no keyframes.
                let entry = entries
                    .iter()
                    .find(|entry| entry.key == PropertyKey::Property(property))
                    .unwrap();
                if !entry.animatable {
                    let code = rejected_code(
                        &project,
                        json!({
                            "op": "insert_keyframe",
                            "node_id": id,
                            "property": property,
                            "time": "1/3",
                            "value": 0.0,
                            "easing": "linear",
                        }),
                    );
                    assert_eq!(
                        code,
                        ErrorCode::UnknownProperty,
                        "insert_keyframe on {} of {id:?}",
                        property.as_str()
                    );
                }
            } else {
                // 3. An unlisted name is not a property of the node.
                let code = rejected_code(
                    &project,
                    json!({
                        "op": "set_property",
                        "node_id": id,
                        "property": property,
                        "value": null,
                    }),
                );
                assert_eq!(
                    code,
                    ErrorCode::UnknownProperty,
                    "set_property on {} of {id:?}",
                    property.as_str()
                );
            }
        }
    }
}

/// The exact keys of the node `id`, in order, and the metadata of every one
/// against [`ENTRIES`].
fn assert_entries(project: &Project, id: &str, properties: &[&str], fields: &[&str]) {
    let entries = properties_of(project, id).unwrap();
    let keys: Vec<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
    let expected: Vec<&str> = properties.iter().chain(fields).copied().collect();
    assert_eq!(keys, expected, "the keys of {id:?}");
    for entry in &entries {
        let key = entry.key.as_str();
        assert_eq!(key_json(entry), json!(key));
        let &(_, value_type, nullable, animatable, operations) = ENTRIES
            .iter()
            .find(|row| row.0 == key)
            .unwrap_or_else(|| panic!("{key} is not in the ADR table"));
        let (animatable, operations) = if key == "content.fill" && entry.value.is_null() {
            (false, SET_ONLY)
        } else {
            (animatable, operations)
        };
        assert_eq!(
            serde_json::to_value(entry.value_type).unwrap(),
            json!(value_type),
            "{key} of {id:?}"
        );
        assert_eq!(entry.nullable, nullable, "{key} of {id:?}");
        assert_eq!(entry.animatable, animatable, "{key} of {id:?}");
        assert_eq!(entry.operations, operations, "{key} of {id:?}");
    }
}

/// The entry `key` of the node `id`.
fn entry(project: &Project, id: &str, key: &str) -> Option<PropertyEntry> {
    properties_of(project, id)
        .unwrap()
        .into_iter()
        .find(|entry| entry.key.as_str() == key)
}

fn with(common: &[&'static str], extra: &[&'static str]) -> Vec<&'static str> {
    common.iter().chain(extra).copied().collect()
}

#[test]
fn a_group_lists_the_common_entries_only() {
    let project = fixture();
    assert_entries(&project, "card", COMMON, FIELDS);
    assert_entries(&project, "card_extras", COMMON, FIELDS);
}

#[test]
fn rects_and_ellipses_list_size_fill_and_stroke() {
    let project = fixture();
    let without_stroke = with(COMMON, &["content.size", "content.fill", "content.stroke"]);
    let with_stroke = with(
        &without_stroke,
        &["content.stroke.color", "content.stroke.width"],
    );
    assert_entries(&project, "background", &without_stroke, FIELDS);
    assert_entries(&project, "inner_box", &with_stroke, FIELDS);
    assert_entries(&project, "card_dot", &without_stroke, FIELDS);
    assert_entries(&project, "badge", &without_stroke, FIELDS);

    let mut stroked = project.clone();
    let NodeContent::Ellipse(ellipse) = &mut node_mut(&mut stroked, "card_dot").content else {
        unreachable!("card_dot is an ellipse");
    };
    ellipse.stroke = Some(Stroke {
        color: Animatable::Static(color(0.0, 0.0, 0.0)),
        width: Animatable::Static(1.0),
    });
    assert_entries(&stroked, "card_dot", &with_stroke, FIELDS);
}

#[test]
fn a_rounded_rect_lists_its_corner_radius() {
    let project = fixture();
    let properties = with(
        COMMON,
        &[
            "content.size",
            "content.corner_radius",
            "content.fill",
            "content.stroke",
            "content.stroke.color",
            "content.stroke.width",
        ],
    );
    assert_entries(&project, "card_box", &properties, FIELDS);
}

#[test]
fn a_path_lists_fill_stroke_and_commands() {
    let project = fixture();
    let properties = with(
        COMMON,
        &[
            "content.fill",
            "content.stroke",
            "content.stroke.color",
            "content.stroke.width",
            "content.commands",
        ],
    );
    assert_entries(&project, "arrow", &properties, FIELDS);

    let without_stroke = with(
        COMMON,
        &["content.fill", "content.stroke", "content.commands"],
    );
    assert_entries(&sample(), "arrow", &without_stroke, FIELDS);
}

#[test]
fn only_a_text_node_lists_its_text() {
    let project = fixture();
    let properties = with(
        COMMON,
        &[
            "content.font",
            "content.font_weight",
            "content.font_size",
            "content.letter_spacing",
            "content.color",
        ],
    );
    let fields = [
        "name",
        "content.text",
        "time_offset",
        "visibility",
        "repeat",
    ];
    assert_entries(&project, "card_title", &properties, &fields);
    assert_eq!(
        entry(&project, "card_title", "content.text").unwrap().value,
        json!("Card")
    );
    for node in all_nodes(&project) {
        let has_text = entry(&project, &node.id, "content.text").is_some();
        assert_eq!(has_text, node.content.kind() == "text", "{:?}", node.id);
    }
}

#[test]
fn an_image_and_a_composition_node_list_their_references() {
    let project = fixture();
    assert_entries(
        &project,
        "card_logo",
        &with(COMMON, &["content.size", "content.asset"]),
        FIELDS,
    );
    assert_entries(
        &project,
        "instance",
        &with(COMMON, &["content.composition"]),
        FIELDS,
    );
    assert_eq!(
        entry(&project, "card_logo", "content.asset").unwrap().value,
        json!("logo")
    );
    assert_eq!(
        entry(&project, "instance", "content.composition")
            .unwrap()
            .value,
        json!("inner")
    );
}

#[test]
fn a_null_fill_is_listed_without_keyframe_operations() {
    let project = fixture();
    let fill = entry(&project, "badge", "content.fill").unwrap();
    assert_eq!(fill.value, Value::Null);
    assert!(fill.nullable);
    assert!(!fill.animatable);
    assert_eq!(fill.operations, SET_ONLY);

    let fill = entry(&project, "background", "content.fill").unwrap();
    assert_eq!(
        fill.value,
        json!({"static": {"r": 0.1, "g": 0.1, "b": 0.1, "a": 1.0}})
    );
    assert!(fill.animatable);
    assert_eq!(fill.operations, KEYFRAMED);
}

#[test]
fn a_null_stroke_is_listed_without_its_sub_properties() {
    let project = fixture();
    assert_eq!(
        entry(&project, "badge", "content.stroke").unwrap().value,
        Value::Null
    );
    assert!(entry(&project, "badge", "content.stroke.color").is_none());
    assert!(entry(&project, "badge", "content.stroke.width").is_none());

    assert_eq!(
        entry(&project, "card_box", "content.stroke").unwrap().value,
        json!({
            "color": {"static": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}},
            "width": {"static": 2.0},
        })
    );
    assert_eq!(
        entry(&project, "card_box", "content.stroke.width")
            .unwrap()
            .value,
        json!({"static": 2.0})
    );
}

#[test]
fn values_are_written_in_their_document_form() {
    let project = fixture();
    assert_eq!(
        entry(&project, "card_dot", "name").unwrap().value,
        Value::Null
    );
    assert_eq!(
        entry(&project, "card_title", "name").unwrap().value,
        json!("Card title")
    );
    assert_eq!(
        entry(&project, "card_title", "content.font").unwrap().value,
        json!("brand")
    );
    assert_eq!(
        entry(&project, "card_dot", "clip").unwrap().value,
        Value::Null
    );
    assert_eq!(
        entry(&project, "background", "clip").unwrap().value,
        json!({
            "origin": {"x": 10.0, "y": 20.0},
            "size": {"width": 100.0, "height": 50.0},
            "corner_radius": 4.0,
        })
    );
    assert_eq!(
        entry(&project, "arrow", "time_offset").unwrap().value,
        json!("1/2")
    );
    assert_eq!(
        entry(&project, "card", "visibility").unwrap().value,
        json!([{"start": "0", "end": "4"}])
    );
    assert_eq!(
        entry(&project, "card", "repeat").unwrap().value,
        json!({"period": "2", "count": 2})
    );
    assert_eq!(
        entry(&project, "card_dot", "repeat").unwrap().value,
        Value::Null
    );
}

#[test]
fn the_starter_title_entries_match_the_adr_example() {
    let project = Project::starter();
    let entries = properties_of(&project, "title").unwrap();
    let keys: Vec<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
    let mut expected: Vec<&str> = PropertyName::ALL
        .iter()
        .filter(|property| {
            COMMON.contains(&property.as_str())
                || matches!(
                    property,
                    PropertyName::ContentFont
                        | PropertyName::ContentFontWeight
                        | PropertyName::ContentFontSize
                        | PropertyName::ContentLetterSpacing
                        | PropertyName::ContentColor
                )
        })
        .map(|property| property.as_str())
        .collect();
    expected.extend(NodeField::ALL.iter().map(|field| field.as_str()));
    assert_eq!(keys, expected);

    let opacity = entries
        .iter()
        .find(|entry| entry.key == PropertyKey::Property(PropertyName::Opacity))
        .unwrap();
    assert_eq!(
        serde_json::to_value(opacity).unwrap(),
        json!({
            "key": "opacity",
            "operations": ["set_property", "set_keyframe", "insert_keyframe", "remove_keyframe"],
            "animatable": true,
            "nullable": false,
            "value_type": "number",
            "value": {
                "keyframes": [
                    { "time": "0", "value": 0.0, "easing": "linear" },
                    { "time": "1", "value": 1.0, "easing": "linear" }
                ]
            }
        })
    );
    let text = entries
        .iter()
        .find(|entry| entry.key == PropertyKey::Field(NodeField::ContentText))
        .unwrap();
    assert_eq!(
        serde_json::to_value(text).unwrap(),
        json!({
            "key": "content.text",
            "operations": ["update_text"],
            "animatable": false,
            "nullable": false,
            "value_type": "string",
            "value": "Hello, Eidorythm"
        })
    );
    assert_eq!(
        serde_json::to_string(text).unwrap(),
        r#"{"key":"content.text","operations":["update_text"],"animatable":false,"nullable":false,"value_type":"string","value":"Hello, Eidorythm"}"#
    );

    let written = serde_json::to_string(opacity).unwrap();
    let positions: Vec<usize> = [
        "\"key\":",
        "\"operations\":",
        "\"animatable\":",
        "\"nullable\":",
        "\"value_type\":",
        "\"value\":",
    ]
    .iter()
    .map(|member| written.find(member).unwrap())
    .collect();
    assert!(positions.is_sorted(), "{written}");
}

#[test]
fn keys_read_back_from_their_json_form() {
    for &property in PropertyName::ALL {
        let key = PropertyKey::Property(property);
        let written = serde_json::to_value(key).unwrap();
        assert_eq!(written, json!(property.as_str()));
        assert_eq!(serde_json::from_value::<PropertyKey>(written).unwrap(), key);
    }
    for &field in NodeField::ALL {
        let key = PropertyKey::Field(field);
        let written = serde_json::to_value(key).unwrap();
        assert_eq!(written, json!(field.as_str()));
        assert_eq!(serde_json::from_value::<PropertyKey>(written).unwrap(), key);
    }
}

#[test]
fn properties_of_finds_nested_nodes_and_reports_unknown_ids() {
    let project = fixture();
    let nested = properties_of(&project, "card_dot").unwrap();
    assert_eq!(nested, node_properties(common::node(&project, "card_dot")));
    let second = properties_of(&project, "inner_box").unwrap();
    assert_eq!(second, node_properties(common::node(&project, "inner_box")));
    assert!(
        second
            .iter()
            .any(|entry| entry.key.as_str() == "content.stroke.color")
    );

    let error = properties_of(&project, "missing").unwrap_err();
    assert_eq!(error.code, ErrorCode::UnknownNode);
    assert_eq!(error.code.as_str(), "unknown_node");
    assert_eq!(error.path, "");
    assert_eq!(error.node_id.as_deref(), Some("missing"));
}
