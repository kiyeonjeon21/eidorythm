//! The generated JSON Schema accepts every valid document and rejects
//! unknown members.

use std::fs;
use std::path::PathBuf;

use eidorythm_scene::{Project, json_schema, json_schema_string, to_canonical_string};
use serde_json::Value;

fn validator() -> jsonschema::Validator {
    jsonschema::validator_for(&json_schema()).unwrap()
}

fn assert_valid(validator: &jsonschema::Validator, name: &str, instance: &Value) {
    let errors: Vec<String> = validator
        .iter_errors(instance)
        .map(|error| format!("{} at {}", error, error.instance_path()))
        .collect();
    assert!(
        errors.is_empty(),
        "{name} does not match the schema: {errors:#?}"
    );
}

#[test]
fn schema_declares_draft_2020_12() {
    let schema = json_schema();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert!(schema["$defs"].is_object());
    assert_eq!(
        serde_json::from_str::<Value>(&json_schema_string()).unwrap(),
        schema
    );
}

#[test]
fn every_valid_fixture_matches_the_schema() {
    let validator = validator();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects/valid");
    let mut count = 0;
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "eido") {
            continue;
        }
        let instance: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_valid(&validator, &path.display().to_string(), &instance);
        count += 1;
    }
    assert!(count >= 2, "expected fixtures in {}", dir.display());
}

#[test]
fn schema_has_letter_spacing_and_font_weight_on_text() {
    let schema = json_schema();
    let defs = &schema["$defs"];
    let text = defs["NodeContent"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|variant| variant["properties"]["kind"]["const"] == "text")
        .unwrap();
    let required: Vec<&str> = text["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    assert!(required.contains(&"letter_spacing"), "{text:#}");
    assert!(required.contains(&"font_weight"), "{text:#}");
    assert!(text["properties"]["letter_spacing"].is_object(), "{text:#}");

    let weight = defs["FontWeight"].to_string();
    assert!(weight.contains("\"regular\""), "{weight}");
    assert!(weight.contains("\"semibold\""), "{weight}");

    let validator = validator();
    let text = to_canonical_string(&Project::starter()).unwrap();
    let base: Value = serde_json::from_str(&text).unwrap();
    let content = |weight: &str| {
        let mut document = base.clone();
        document["compositions"][0]["nodes"][1]["content"]["font_weight"] = Value::from(weight);
        document
    };
    assert!(validator.is_valid(&content("semibold")));
    assert!(!validator.is_valid(&content("heavy")));
}

#[test]
fn schema_requires_a_non_negative_integer_revision() {
    let schema = json_schema();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    assert_eq!(required, ["version", "revision", "assets", "compositions"]);
    let revision = &schema["properties"]["revision"];
    assert_eq!(revision["type"], "integer", "{revision:#}");
    assert_eq!(revision["minimum"], 0, "{revision:#}");

    let validator = validator();
    let text = to_canonical_string(&Project::starter()).unwrap();
    let base: Value = serde_json::from_str(&text).unwrap();
    let with = |revision: Value| {
        let mut document = base.clone();
        document["revision"] = revision;
        document
    };
    assert!(validator.is_valid(&with(Value::from(7_u64))));
    assert!(!validator.is_valid(&with(Value::from(-1))));
    assert!(!validator.is_valid(&with(Value::from(1.5))));
    let mut missing = base;
    missing.as_object_mut().unwrap().remove("revision");
    assert!(!validator.is_valid(&missing));
}

#[test]
fn starter_matches_the_schema() {
    let text = to_canonical_string(&Project::starter()).unwrap();
    assert_valid(
        &validator(),
        "starter",
        &serde_json::from_str(&text).unwrap(),
    );
}

#[test]
fn unknown_members_fail_the_schema() {
    let validator = validator();
    let text = to_canonical_string(&Project::starter()).unwrap();
    let base: Value = serde_json::from_str(&text).unwrap();

    let mut root = base.clone();
    root["bogus"] = Value::Bool(true);
    assert!(!validator.is_valid(&root));

    let mut node = base.clone();
    node["compositions"][0]["nodes"][0]["bogus"] = Value::Bool(true);
    assert!(!validator.is_valid(&node));

    let mut content = base.clone();
    content["compositions"][0]["nodes"][0]["content"]["bogus"] = Value::Bool(true);
    assert!(!validator.is_valid(&content));

    let mut missing = base;
    missing["compositions"][0]["nodes"][0]
        .as_object_mut()
        .unwrap()
        .remove("clip");
    assert!(!validator.is_valid(&missing));
}

#[test]
fn schema_has_an_optional_string_name_on_nodes() {
    let schema = json_schema();
    let node = &schema["$defs"]["Node"];
    assert_eq!(node["properties"]["name"]["type"], "string", "{node:#}");
    let required: Vec<&str> = node["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    assert!(!required.contains(&"name"), "{node:#}");
    assert!(required.contains(&"id"), "{node:#}");
    assert!(required.contains(&"clip"), "{node:#}");
    assert_eq!(node["additionalProperties"], false, "{node:#}");

    let validator = validator();
    let text = to_canonical_string(&Project::starter()).unwrap();
    let base: Value = serde_json::from_str(&text).unwrap();
    assert_valid(&validator, "unnamed starter", &base);
    let with = |name: Value| {
        let mut document = base.clone();
        document["compositions"][0]["nodes"][1]["name"] = name;
        document
    };
    let named = with(Value::from("Bar 1 fill"));
    assert_valid(&validator, "named starter", &named);
    assert!(eidorythm_scene::load_str(&named.to_string()).is_ok());
    for invalid in [Value::Null, Value::from(1), Value::Bool(true)] {
        let document = with(invalid.clone());
        assert!(!validator.is_valid(&document), "{invalid}");
        assert!(
            eidorythm_scene::load_str(&document.to_string()).is_err(),
            "{invalid}"
        );
    }
}

/// Every object schema forbids members it does not list.
#[test]
fn every_object_schema_forbids_additional_properties() {
    fn walk(schema: &Value, at: &str, offenders: &mut Vec<String>) {
        match schema {
            Value::Object(map) => {
                if map.contains_key("properties")
                    && map.get("additionalProperties") != Some(&Value::Bool(false))
                {
                    offenders.push(at.to_owned());
                }
                for (key, value) in map {
                    walk(value, &format!("{at}/{key}"), offenders);
                }
            }
            Value::Array(items) => {
                for (index, value) in items.iter().enumerate() {
                    walk(value, &format!("{at}/{index}"), offenders);
                }
            }
            _ => {}
        }
    }

    let mut offenders = Vec::new();
    walk(&json_schema(), "", &mut offenders);
    assert!(offenders.is_empty(), "{offenders:#?}");
}
