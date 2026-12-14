//! Strict loading of `.eido` documents.

use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_path_to_error::Segment;

use crate::error::{Diagnostic, ErrorCode};
use crate::model::{
    CompositionRef, Ellipse, FORMAT_VERSION, Group, Image, Path, Project, Rect, RoundedRect, Text,
};

/// The largest document [`load_str`] accepts, in bytes (16 MiB).
pub const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;

/// The deepest nesting of JSON arrays and objects [`load_str`] accepts.
///
/// The top-level object is depth 1. The cap sits below `serde_json`'s
/// recursion limit of 128, so documents that are too deep are reported as
/// [`ErrorCode::LimitNestingDepth`] before any recursive parsing starts.
pub const MAX_JSON_DEPTH: usize = 120;

/// Loads a project from the text of a `.eido` document.
///
/// The steps run in order and stop at the first that fails:
///
/// 1. the input must be at most [`MAX_INPUT_BYTES`] long;
/// 2. arrays and objects must nest at most [`MAX_JSON_DEPTH`] deep;
/// 3. the input must be well-formed JSON;
/// 4. the top level must be an object whose `version` is [`FORMAT_VERSION`],
///    so a document from another version yields only that one error;
/// 5. the document must match the data model exactly, with no unknown members
///    and every member present except a node's optional `name`, which may be
///    missing but is a string when present;
/// 6. every value must be written in its documented form: an object as an
///    object, never as a positional array, and a variant without data such as
///    `"linear"` as a string, never as `{"linear": null}`.
///
/// Loading checks structure only. It does not check that ids are unique, that
/// references resolve or that values are in range.
///
/// # Errors
///
/// Returns the diagnostic of the first failing step, with a JSON Pointer to
/// the offending value and, inside a node, the node's id.
pub fn load_str(input: &str) -> Result<Project, Vec<Diagnostic>> {
    load_inner(input).map_err(|diagnostic| vec![diagnostic])
}

fn load_inner(input: &str) -> Result<Project, Diagnostic> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(Diagnostic::new(
            ErrorCode::LimitInputSize,
            "",
            format!(
                "the document is {} bytes; the limit is {MAX_INPUT_BYTES} bytes",
                input.len()
            ),
        ));
    }
    check_depth(input)?;
    let value: Value = serde_json::from_str(input)
        .map_err(|err| Diagnostic::new(ErrorCode::InvalidJson, "", err.to_string()))?;
    check_version(&value)?;

    let mut deserializer = serde_json::Deserializer::from_str(input);
    let project: Project = serde_path_to_error::deserialize(&mut deserializer)
        .map_err(|err| structure_error(&value, err.path(), err.inner().to_string()))?;
    deserializer
        .end()
        .map_err(|err| Diagnostic::new(ErrorCode::InvalidJson, "", err.to_string()))?;
    check_shape(&project, &value)?;
    Ok(project)
}

/// Rejects input written in a form the typed deserialize tolerates but the
/// format does not define.
///
/// Derived `Deserialize` impls also accept an object as a positional array
/// and a unit variant such as `"linear"` as `{"linear": null}`. Saving the
/// loaded project gives the documented form of every value, so the input must
/// have the same JSON type as the saved value at every location.
fn check_shape(project: &Project, input: &Value) -> Result<(), Diagnostic> {
    let saved = serde_json::to_value(project)
        .map_err(|err| Diagnostic::new(ErrorCode::InvalidStructure, "", err.to_string()))?;
    let mut segments = Vec::new();
    match shape_mismatch(&saved, Some(input), &mut segments) {
        None => Ok(()),
        Some(message) => Err(Diagnostic {
            code: ErrorCode::InvalidStructure,
            node_id: node_id_at(input, &segments),
            path: pointer(&segments),
            message,
        }),
    }
}

/// Finds the first location where `input` differs in JSON type from
/// `expected`, leaving its path in `segments` and returning the message.
///
/// Recursion is bounded by [`MAX_JSON_DEPTH`], which the input has passed.
fn shape_mismatch(
    expected: &Value,
    input: Option<&Value>,
    segments: &mut Vec<String>,
) -> Option<String> {
    match (expected, input) {
        (Value::Object(expected), Some(Value::Object(input))) => {
            for (key, expected) in expected {
                segments.push(key.clone());
                if let Some(message) = shape_mismatch(expected, input.get(key), segments) {
                    return Some(message);
                }
                segments.pop();
            }
            None
        }
        (Value::Array(expected), Some(Value::Array(input))) => {
            if expected.len() != input.len() {
                return Some(format!(
                    "invalid length {}, expected {}",
                    input.len(),
                    expected.len()
                ));
            }
            for (index, (expected, input)) in expected.iter().zip(input).enumerate() {
                segments.push(index.to_string());
                if let Some(message) = shape_mismatch(expected, Some(input), segments) {
                    return Some(message);
                }
                segments.pop();
            }
            None
        }
        (Value::String(_), Some(Value::String(_)))
        | (Value::Number(_), Some(Value::Number(_)))
        | (Value::Bool(_), Some(Value::Bool(_)))
        | (Value::Null, Some(Value::Null)) => None,
        (expected, input) => Some(format!(
            "invalid type: {}, expected {}",
            json_type(input),
            json_type(Some(expected))
        )),
    }
}

/// The JSON type of a value, with an article, for messages.
fn json_type(value: Option<&Value>) -> &'static str {
    match value {
        None => "no value",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "a boolean",
        Some(Value::Number(_)) => "a number",
        Some(Value::String(_)) => "a string",
        Some(Value::Array(_)) => "an array",
        Some(Value::Object(_)) => "an object",
    }
}

/// A container the depth scan is inside, with its current position.
enum Frame {
    Array { index: usize },
    Object { key: Option<String>, in_key: bool },
}

/// Rejects input whose arrays and objects nest deeper than
/// [`MAX_JSON_DEPTH`], without recursion and before any parsing.
///
/// Malformed input is not an error here; the parser reports it next.
fn check_depth(input: &str) -> Result<(), Diagnostic> {
    let bytes = input.as_bytes();
    let mut stack: Vec<Frame> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                if let Some(Frame::Object { key, in_key: true }) = stack.last_mut() {
                    let end = (i + 1).min(bytes.len());
                    *key = input
                        .get(start..end)
                        .and_then(|raw| serde_json::from_str(raw).ok());
                }
            }
            open @ (b'{' | b'[') => {
                if stack.len() >= MAX_JSON_DEPTH {
                    return Err(Diagnostic::new(
                        ErrorCode::LimitNestingDepth,
                        depth_pointer(&stack),
                        format!(
                            "arrays and objects are nested more than {MAX_JSON_DEPTH} levels deep"
                        ),
                    ));
                }
                stack.push(if open == b'{' {
                    Frame::Object {
                        key: None,
                        in_key: true,
                    }
                } else {
                    Frame::Array { index: 0 }
                });
            }
            b'}' | b']' => {
                stack.pop();
            }
            b',' => match stack.last_mut() {
                Some(Frame::Array { index }) => *index += 1,
                Some(Frame::Object { in_key, .. }) => *in_key = true,
                None => {}
            },
            b':' => {
                if let Some(Frame::Object { in_key, .. }) = stack.last_mut() {
                    *in_key = false;
                }
            }
            _ => {}
        }
        i += 1;
    }
    Ok(())
}

/// The pointer to the value the depth scan is at, up to the first object
/// member whose key could not be read.
fn depth_pointer(stack: &[Frame]) -> String {
    let mut segments = Vec::with_capacity(stack.len());
    for frame in stack {
        match frame {
            Frame::Array { index } => segments.push(index.to_string()),
            Frame::Object { key: Some(key), .. } => segments.push(key.clone()),
            Frame::Object { key: None, .. } => break,
        }
    }
    pointer(&segments)
}

fn check_version(value: &Value) -> Result<(), Diagnostic> {
    let Some(root) = value.as_object() else {
        return Err(Diagnostic::new(
            ErrorCode::InvalidStructure,
            "",
            "the document must be a JSON object",
        ));
    };
    match root.get("version") {
        Some(version) if version.as_u64() == Some(u64::from(FORMAT_VERSION)) => Ok(()),
        Some(version) => Err(Diagnostic::new(
            ErrorCode::UnsupportedVersion,
            "/version",
            format!("format version {version} is not supported; expected {FORMAT_VERSION}"),
        )),
        None => Err(Diagnostic::new(
            ErrorCode::UnsupportedVersion,
            "/version",
            format!("the document has no `version`; expected {FORMAT_VERSION}"),
        )),
    }
}

/// Turns a typed deserialize error into a diagnostic with an exact location.
fn structure_error(root: &Value, path: &serde_path_to_error::Path, message: String) -> Diagnostic {
    let mut segments = path_segments(path);
    let mut message = message;

    // Node content is internally tagged, so serde buffers it before reading
    // the variant and the reported path stops at `content`. Deserializing the
    // variant on its own finds the exact location, one nested content at a
    // time.
    while segments.last().is_some_and(|last| last == "content") {
        let Some(inner) = lookup(root, &segments).and_then(content_error) else {
            break;
        };
        segments.extend(path_segments(inner.path()));
        message = inner.inner().to_string();
    }

    let code = if message.starts_with("unknown field") {
        ErrorCode::UnknownField
    } else {
        ErrorCode::InvalidStructure
    };
    if code == ErrorCode::UnknownField {
        let object = lookup(root, &segments).and_then(Value::as_object);
        if let Some(field) = object.and_then(|object| unknown_field_name(&message, object)) {
            segments.push(field);
        }
    }

    Diagnostic {
        code,
        node_id: node_id_at(root, &segments),
        path: pointer(&segments),
        message,
    }
}

/// The path as pointer segments, cut at the first segment that has no JSON
/// counterpart.
fn path_segments(path: &serde_path_to_error::Path) -> Vec<String> {
    let mut segments = Vec::new();
    for segment in path {
        match segment {
            Segment::Seq { index } => segments.push(index.to_string()),
            Segment::Map { key } => segments.push(key.clone()),
            Segment::Enum { variant } => segments.push(variant.clone()),
            Segment::Unknown => break,
        }
    }
    segments
}

/// Deserializes node content as its tagged variant, returning the error if
/// there is one.
fn content_error(content: &Value) -> Option<serde_path_to_error::Error<serde_json::Error>> {
    fn variant<T: DeserializeOwned>(
        fields: &Value,
    ) -> Option<serde_path_to_error::Error<serde_json::Error>> {
        serde_path_to_error::deserialize::<_, T>(fields).err()
    }

    let mut fields = content.as_object()?.clone();
    let kind = fields.remove("kind")?;
    let fields = Value::Object(fields);
    match kind.as_str()? {
        "group" => variant::<Group>(&fields),
        "rect" => variant::<Rect>(&fields),
        "rounded_rect" => variant::<RoundedRect>(&fields),
        "ellipse" => variant::<Ellipse>(&fields),
        "path" => variant::<Path>(&fields),
        "text" => variant::<Text>(&fields),
        "image" => variant::<Image>(&fields),
        "composition" => variant::<CompositionRef>(&fields),
        _ => None,
    }
}

/// Reads the field name out of serde's "unknown field `name`, ..." message,
/// accepting it only if the object really has that member.
fn unknown_field_name(message: &str, object: &serde_json::Map<String, Value>) -> Option<String> {
    let rest = message.strip_prefix("unknown field `")?;
    rest.match_indices("`,")
        .map(|(end, _)| &rest[..end])
        .find(|name| object.contains_key(*name))
        .map(str::to_owned)
}

fn lookup<'a>(root: &'a Value, segments: &[String]) -> Option<&'a Value> {
    segments
        .iter()
        .try_fold(root, |value, segment| match value {
            Value::Object(map) => map.get(segment),
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?),
            _ => None,
        })
}

/// The id of the innermost node on the path: an element of a `nodes` or
/// `children` array with a string `id`.
fn node_id_at(root: &Value, segments: &[String]) -> Option<String> {
    let mut value = root;
    let mut array_key: Option<&str> = None;
    let mut node_id = None;
    for segment in segments {
        match value {
            Value::Object(map) => {
                let Some(next) = map.get(segment) else { break };
                value = next;
                array_key = Some(segment);
            }
            Value::Array(items) => {
                let Some(next) = segment.parse::<usize>().ok().and_then(|i| items.get(i)) else {
                    break;
                };
                value = next;
                if matches!(array_key, Some("nodes" | "children"))
                    && let Some(id) = value.get("id").and_then(Value::as_str)
                {
                    node_id = Some(id.to_owned());
                }
                array_key = None;
            }
            _ => break,
        }
    }
    node_id
}

/// Joins segments into an RFC 6901 JSON Pointer.
fn pointer(segments: &[String]) -> String {
    let mut out = String::new();
    for segment in segments {
        out.push('/');
        out.push_str(&segment.replace('~', "~0").replace('/', "~1"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NodeContent;

    fn errors(input: &str) -> Vec<Diagnostic> {
        load_str(input).unwrap_err()
    }

    fn only_error(input: &str) -> Diagnostic {
        let mut errors = errors(input);
        assert_eq!(errors.len(), 1, "{errors:?}");
        errors.remove(0)
    }

    /// A minimal valid document with `extra` spliced into the given place.
    fn document(root_extra: &str, composition_extra: &str, node_extra: &str) -> String {
        format!(
            r#"{{
  "version": 1,
  "revision": 0,
  "assets": [],
  "compositions": [
    {{
      "id": "main",
      "width": 64,
      "height": 32,
      "frame_rate": "30",
      "duration": "2",
      "nodes": [
        {{
          "id": "outer",
          "transform": {TRANSFORM},
          "opacity": {{"static": 1.0}},
          "clip": null,
          "time_offset": "0",
          "repeat": null,
          "visibility": [],
          "content": {{
            "kind": "group",
            "children": [
              {{
                "id": "inner",
                "transform": {TRANSFORM},
                "opacity": {{"keyframes": [
                  {{"time": "0", "value": 0.0, "easing": "linear"}},
                  {{"time": "1", "value": 1.0, "easing": "step"}}
                ]}},
                "clip": null,
                "time_offset": "0",
                "repeat": null,
                "visibility": [],
                "content": {{"kind": "composition", "composition": "main"}}{node_extra}
              }}
            ]
          }}
        }}
      ]{composition_extra}
    }}
  ]{root_extra}
}}"#
        )
    }

    const TRANSFORM: &str = r#"{
      "anchor": {"static": {"x": 0.0, "y": 0.0}},
      "position": {"static": {"x": 0.0, "y": 0.0}},
      "scale": {"static": {"x": 1.0, "y": 1.0}},
      "rotation": {"static": 0.0}
    }"#;

    #[test]
    fn base_document_loads() {
        let project = load_str(&document("", "", "")).unwrap();
        assert_eq!(project.compositions[0].nodes[0].id, "outer");
    }

    #[test]
    fn unknown_version_reports_only_the_version() {
        // Everything else in the document is wrong too.
        let error = only_error(r#"{"version": 2, "bogus": true, "compositions": 7}"#);
        assert_eq!(error.code, ErrorCode::UnsupportedVersion);
        assert_eq!(error.path, "/version");
        assert_eq!(error.node_id, None);

        for input in [
            r#"{"assets": []}"#,
            r#"{"version": "1"}"#,
            r#"{"version": 1.5}"#,
            r#"{"version": -1}"#,
        ] {
            let error = only_error(input);
            assert_eq!(error.code, ErrorCode::UnsupportedVersion, "{input}");
            assert_eq!(error.path, "/version", "{input}");
        }
    }

    #[test]
    fn any_revision_loads() {
        for revision in ["0", "1", "18446744073709551615"] {
            let input = document("", "", "").replacen(
                r#""revision": 0"#,
                &format!(r#""revision": {revision}"#),
                1,
            );
            let project = load_str(&input).unwrap();
            assert_eq!(project.revision.to_string(), revision);
        }
    }

    #[test]
    fn missing_revision_is_invalid_structure() {
        let input = document("", "", "").replacen(r#""revision": 0,"#, "", 1);
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(error.path, "");
        assert_eq!(error.node_id, None);
        assert!(error.message.contains("revision"), "{}", error.message);
    }

    #[test]
    fn revision_that_is_not_a_non_negative_integer_is_invalid_structure() {
        for revision in [
            "-1",
            "1.5",
            "1.0",
            "1e3",
            r#""1""#,
            "null",
            "18446744073709551616",
        ] {
            let input = document("", "", "").replacen(
                r#""revision": 0"#,
                &format!(r#""revision": {revision}"#),
                1,
            );
            let error = only_error(&input);
            assert_eq!(error.code, ErrorCode::InvalidStructure, "{revision}");
            assert_eq!(error.path, "/revision", "{revision}");
            assert_eq!(error.node_id, None, "{revision}");
        }
    }

    #[test]
    fn non_object_root_is_invalid_structure() {
        for input in ["[]", "1", "null", "\"x\""] {
            let error = only_error(input);
            assert_eq!(error.code, ErrorCode::InvalidStructure, "{input}");
            assert_eq!(error.path, "");
        }
    }

    #[test]
    fn unknown_field_at_root() {
        let error = only_error(&document(r#", "bogus": 1"#, "", ""));
        assert_eq!(error.code, ErrorCode::UnknownField);
        assert_eq!(error.path, "/bogus");
        assert_eq!(error.node_id, None);
    }

    #[test]
    fn unknown_field_in_composition() {
        let error = only_error(&document("", r#", "fps": 30"#, ""));
        assert_eq!(error.code, ErrorCode::UnknownField);
        assert_eq!(error.path, "/compositions/0/fps");
        assert_eq!(error.node_id, None);
    }

    #[test]
    fn unknown_field_in_nested_node() {
        let error = only_error(&document("", "", r#", "colour": "red""#));
        assert_eq!(error.code, ErrorCode::UnknownField);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/content/children/0/colour"
        );
        assert_eq!(error.node_id.as_deref(), Some("inner"));
    }

    #[test]
    fn unknown_field_in_keyframe() {
        let input = document("", "", "").replacen(
            r#""easing": "step"}"#,
            r#""easing": "step", "hold": true}"#,
            1,
        );
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::UnknownField);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/content/children/0/opacity/keyframes/1/hold"
        );
        assert_eq!(error.node_id.as_deref(), Some("inner"));
    }

    #[test]
    fn unknown_field_in_node_content() {
        let input = document("", "", "").replacen(
            r#""composition": "main"}"#,
            r#""composition": "main", "loop": true}"#,
            1,
        );
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::UnknownField);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/content/children/0/content/loop"
        );
        assert_eq!(error.node_id.as_deref(), Some("inner"));
    }

    #[test]
    fn unknown_field_name_needing_escapes() {
        let error = only_error(&document(r#", "a/b~c": 1"#, "", ""));
        assert_eq!(error.code, ErrorCode::UnknownField);
        assert_eq!(error.path, "/a~1b~0c");
    }

    #[test]
    fn wrong_types_are_invalid_structure() {
        let error =
            only_error(&document("", "", "").replacen(r#""width": 64"#, r#""width": "64""#, 1));
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(error.path, "/compositions/0/width");

        let input = document("", "", "").replacen(r#""value": 0.0"#, r#""value": "zero""#, 1);
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/content/children/0/opacity/keyframes/0/value"
        );
        assert_eq!(error.node_id.as_deref(), Some("inner"));

        let input =
            document("", "", "").replacen(r#""frame_rate": "30""#, r#""frame_rate": "0""#, 1);
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(error.path, "/compositions/0/frame_rate");

        let input = document("", "", "").replacen(r#""kind": "group""#, r#""kind": "blob""#, 1);
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(error.path, "/compositions/0/nodes/0/content/kind");
        assert_eq!(error.node_id.as_deref(), Some("outer"));
    }

    #[test]
    fn missing_field_is_invalid_structure() {
        let input = document("", "", "").replacen(r#""time_offset": "0","#, "", 1);
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(error.path, "/compositions/0/nodes/0");
        assert!(error.message.contains("time_offset"), "{}", error.message);

        // Optional values are written as `null` and must be present too.
        let input = document("", "", "").replacen(r#""clip": null,"#, "", 1);
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(error.path, "/compositions/0/nodes/0");
        assert!(error.message.contains("clip"), "{}", error.message);
    }

    #[test]
    fn node_name_is_optional_and_a_string() {
        let project = load_str(&document("", "", "")).unwrap();
        assert_eq!(project.compositions[0].nodes[0].name, None);

        let input = document("", "", r#", "name": "Inner \u00fc""#).replacen(
            r#""id": "outer","#,
            r#""id": "outer", "name": "Outer","#,
            1,
        );
        let project = load_str(&input).unwrap();
        let outer = &project.compositions[0].nodes[0];
        assert_eq!(outer.name.as_deref(), Some("Outer"));
        let NodeContent::Group(group) = &outer.content else {
            panic!("the outer node is a group");
        };
        assert_eq!(group.children[0].name.as_deref(), Some("Inner \u{fc}"));
    }

    #[test]
    fn node_name_that_is_not_a_string_is_invalid_structure() {
        for value in ["null", "1", "true", "[]", r#"{"text": "a"}"#] {
            let input = document("", "", "").replacen(
                r#""id": "outer","#,
                &format!(r#""id": "outer", "name": {value},"#),
                1,
            );
            let error = only_error(&input);
            assert_eq!(error.code, ErrorCode::InvalidStructure, "{value}");
            assert_eq!(error.path, "/compositions/0/nodes/0/name", "{value}");
            assert_eq!(error.node_id.as_deref(), Some("outer"), "{value}");

            // A node nested in a group's children goes through the content
            // re-read and still gets the exact path.
            let error = only_error(&document("", "", &format!(r#", "name": {value}"#)));
            assert_eq!(error.code, ErrorCode::InvalidStructure, "{value}");
            assert_eq!(
                error.path, "/compositions/0/nodes/0/content/children/0/name",
                "{value}"
            );
            assert_eq!(error.node_id.as_deref(), Some("inner"), "{value}");
        }
    }

    #[test]
    fn positional_array_for_an_object_is_invalid_structure() {
        let error = only_error(
            r#"{"version":1,"revision":0,"assets":[],"compositions":[["main",640,360,"30","1",[]]]}"#,
        );
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(error.path, "/compositions/0");
        assert_eq!(error.node_id, None);
        assert_eq!(error.message, "invalid type: an array, expected an object");

        let input = document("", "", "").replacen(
            r#""position": {"static": {"x": 0.0, "y": 0.0}}"#,
            r#""position": {"static": [160.0, 460.0]}"#,
            1,
        );
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/transform/position/static"
        );
        assert_eq!(error.node_id.as_deref(), Some("outer"));
    }

    #[test]
    fn positional_array_inside_node_content_is_invalid_structure() {
        // Node content is buffered by serde, which has its own tolerant
        // deserializer, so the shape check must reach inside it too.
        let scale = r#""scale": {"static": {"x": 1.0, "y": 1.0}}"#;
        let mut input = document("", "", "");
        let inner_scale = input.match_indices(scale).nth(1).unwrap().0;
        input.replace_range(
            inner_scale..inner_scale + scale.len(),
            r#""scale": {"static": [1.0, 1.0]}"#,
        );
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/content/children/0/transform/scale/static"
        );
        assert_eq!(error.node_id.as_deref(), Some("inner"));

        // The content itself as a positional array, tag first.
        let input = document("", "", "").replacen(
            r#"{"kind": "composition", "composition": "main"}"#,
            r#"["composition", "main"]"#,
            1,
        );
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/content/children/0/content"
        );
        assert_eq!(error.node_id.as_deref(), Some("inner"));
    }

    #[test]
    fn unit_variant_written_as_a_map_is_invalid_structure() {
        for (easing, index) in [("linear", 0), ("step", 1)] {
            let input = document("", "", "").replacen(
                &format!(r#""easing": "{easing}""#),
                &format!(r#""easing": {{"{easing}": null}}"#),
                1,
            );
            let error = only_error(&input);
            assert_eq!(error.code, ErrorCode::InvalidStructure, "{easing}");
            assert_eq!(
                error.path,
                format!(
                    "/compositions/0/nodes/0/content/children/0/opacity/keyframes/{index}/easing"
                )
            );
            assert_eq!(error.node_id.as_deref(), Some("inner"));
            assert_eq!(error.message, "invalid type: an object, expected a string");
        }
    }

    #[test]
    fn close_command_written_as_a_map_is_invalid_structure() {
        let path = |close: &str| {
            document("", "", "").replacen(
                r#"{"kind": "composition", "composition": "main"}"#,
                &format!(
                    r#"{{"kind": "path", "commands": [{{"move_to": {{"x": 0.0, "y": 0.0}}}}, {close}], "fill": null, "stroke": null}}"#
                ),
                1,
            )
        };
        assert!(load_str(&path(r#""close""#)).is_ok());

        let error = only_error(&path(r#"{"close": null}"#));
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/content/children/0/content/commands/1"
        );
        assert_eq!(error.node_id.as_deref(), Some("inner"));
    }

    #[test]
    fn asset_kind_written_as_a_map_is_invalid_structure() {
        let input = document("", "", "").replacen(
            r#""assets": []"#,
            r#""assets": [{"id": "a", "kind": {"image": null}, "path": "a.png"}]"#,
            1,
        );
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(error.path, "/assets/0/kind");
        assert_eq!(error.node_id, None);
    }

    #[test]
    fn unknown_font_weight_is_invalid_structure() {
        let text = r#""content": {
                  "kind": "text",
                  "text": "Hi",
                  "font": null,
                  "font_weight": "WEIGHT",
                  "font_size": {"static": 24.0},
                  "letter_spacing": {"static": 0.0},
                  "color": {"static": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}
                }"#;
        let base = document("", "", "").replacen(
            r#""content": {"kind": "composition", "composition": "main"}"#,
            text,
            1,
        );
        assert!(load_str(&base.replacen("WEIGHT", "semibold", 1)).is_ok());

        let error = only_error(&base.replacen("WEIGHT", "heavy", 1));
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert_eq!(
            error.path,
            "/compositions/0/nodes/0/content/children/0/content/font_weight"
        );
        assert_eq!(error.node_id.as_deref(), Some("inner"));
    }

    #[test]
    fn integers_for_floats_keep_loading() {
        // `1` and `1.0` are both JSON numbers; only the type matters.
        let input = document("", "", "").replacen(r#""value": 1.0"#, r#""value": 1"#, 1);
        assert!(load_str(&input).is_ok());
    }

    #[test]
    fn duplicate_member_is_rejected() {
        let error = only_error(&document(r#", "version": 1"#, "", ""));
        assert_eq!(error.code, ErrorCode::InvalidStructure);
        assert!(
            error.message.contains("duplicate field"),
            "{}",
            error.message
        );
    }

    #[test]
    fn truncated_json_is_invalid_json() {
        let full = document("", "", "");
        for cut in [0, 1, full.len() / 2, full.len() - 1] {
            let error = only_error(&full[..cut]);
            assert_eq!(error.code, ErrorCode::InvalidJson, "cut at {cut}");
            assert_eq!(error.path, "");
        }
        let error = only_error(&format!("{full} {{}}"));
        assert_eq!(error.code, ErrorCode::InvalidJson);
    }

    #[test]
    fn depth_bomb_is_rejected_without_recursion() {
        let error = only_error(&"[".repeat(100_000));
        assert_eq!(error.code, ErrorCode::LimitNestingDepth);
        assert_eq!(error.path, "/0".repeat(MAX_JSON_DEPTH));

        let error = only_error(&"{\"a\":".repeat(100_000));
        assert_eq!(error.code, ErrorCode::LimitNestingDepth);
        assert_eq!(error.path, "/a".repeat(MAX_JSON_DEPTH));
    }

    #[test]
    fn depth_scan_ignores_brackets_in_strings() {
        let deep_string = format!(r#"{{"version": 1, "s": "{}\"[{{"}}"#, "[".repeat(1000));
        let error = only_error(&deep_string);
        assert_ne!(error.code, ErrorCode::LimitNestingDepth);
    }

    #[test]
    fn depth_at_the_limit_is_accepted_by_the_scan() {
        let at_limit = format!(
            r#"{{"version": 1, "x": {}{}}}"#,
            "[".repeat(MAX_JSON_DEPTH - 1),
            "]".repeat(MAX_JSON_DEPTH - 1)
        );
        assert_eq!(check_depth(&at_limit).map_err(|d| d.code), Ok(()));
        let error = only_error(&at_limit);
        assert_eq!(error.code, ErrorCode::UnknownField);

        let over = format!(
            r#"{{"version": 1, "x": {}{}}}"#,
            "[".repeat(MAX_JSON_DEPTH),
            "]".repeat(MAX_JSON_DEPTH)
        );
        let error = only_error(&over);
        assert_eq!(error.code, ErrorCode::LimitNestingDepth);
        assert!(error.path.starts_with("/x/0/0"), "{}", error.path);
    }

    #[test]
    fn deeply_nested_groups_load() {
        // Each group level adds three JSON levels: the node, its content and
        // the children array.
        let levels = (MAX_JSON_DEPTH - 12) / 3;
        let mut node = String::from(
            r#"{"kind": "rect", "size": {"static": {"width": 1.0, "height": 1.0}}, "fill": null, "stroke": null}"#,
        );
        for level in 0..levels {
            let wrapped = format!(
                r#"{{"id": "n{level}", "transform": {TRANSFORM}, "opacity": {{"static": 1.0}}, "clip": null, "time_offset": "0", "repeat": null, "visibility": [], "content": {node}}}"#
            );
            node = format!(r#"{{"kind": "group", "children": [{wrapped}]}}"#);
        }
        let input = format!(
            r#"{{"version": 1, "revision": 0, "assets": [], "compositions": [{{"id": "c", "width": 1, "height": 1, "frame_rate": "1", "duration": "1", "nodes": [{{"id": "top", "transform": {TRANSFORM}, "opacity": {{"static": 1.0}}, "clip": null, "time_offset": "0", "repeat": null, "visibility": [], "content": {node}}}]}}]}}"#
        );
        assert!(load_str(&input).is_ok());

        // An unknown field at the bottom is still located exactly.
        let input = input.replacen(r#""fill": null"#, r#""fill": null, "z": 0"#, 1);
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::UnknownField);
        assert!(error.path.ends_with("/content/z"), "{}", error.path);
        assert_eq!(error.node_id.as_deref(), Some("n0"));
    }

    #[test]
    fn oversized_input_is_rejected_first() {
        let input = " ".repeat(MAX_INPUT_BYTES + 1);
        let error = only_error(&input);
        assert_eq!(error.code, ErrorCode::LimitInputSize);
        assert_eq!(error.path, "");
    }

    #[test]
    fn pointer_escapes_tilde_and_slash() {
        assert_eq!(pointer(&[]), "");
        assert_eq!(
            pointer(&["a/b".to_owned(), "~".to_owned(), "0".to_owned()]),
            "/a~1b/~0/0"
        );
    }
}
