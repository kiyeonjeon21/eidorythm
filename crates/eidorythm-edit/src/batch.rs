//! Edit batches and their JSON form.

use eidorythm_scene::{Diagnostic, ErrorCode, MAX_INPUT_BYTES, Node, SaveError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_path_to_error::Segment;

use crate::operation::EditOperation;

/// An ordered list of operations applied together as one atomic edit.
///
/// Written as `{"base_revision": 3, "operations": [..]}`, where
/// `base_revision` may be left out. Unknown members are rejected.
///
/// See [`crate::apply_batch`] for how a batch is applied.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Eidorythm edit batch")]
pub struct EditBatch {
    /// The project revision the batch was written against. When given, the
    /// batch applies only to a project whose `revision` equals it, and is
    /// otherwise rejected with `revision_conflict`. When left out, the batch
    /// applies to any revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<u64>,
    /// The operations, applied in order. Must not be empty.
    pub operations: Vec<EditOperation>,
}

impl EditBatch {
    /// A batch of `operations` without a base revision.
    pub fn new(operations: Vec<EditOperation>) -> Self {
        Self {
            base_revision: None,
            operations,
        }
    }

    /// A batch of `operations` that applies only to the project revision
    /// `base_revision`.
    pub fn with_base_revision(base_revision: u64, operations: Vec<EditOperation>) -> Self {
        Self {
            base_revision: Some(base_revision),
            operations,
        }
    }
}

/// Reads an edit batch from its JSON text.
///
/// Parsing checks structure only: the operation names, their members and the
/// JSON shape of every member, including a whole node given to
/// `create_node`. A `set_property` or keyframe value is checked against its
/// property's type when the batch is applied, since the type depends on the
/// property.
///
/// # Errors
///
/// Returns one diagnostic: `limit_input_size` for input over
/// [`MAX_INPUT_BYTES`], `invalid_json` for text that is not well-formed JSON,
/// and `invalid_edit` for a document that is not an edit batch (a missing or
/// unknown member, an unknown operation name or a value of the wrong type),
/// with a JSON Pointer to the offending value.
pub fn parse_batch(input: &str) -> Result<EditBatch, Vec<Diagnostic>> {
    parse_inner(input).map_err(|diagnostic| vec![diagnostic])
}

fn parse_inner(input: &str) -> Result<EditBatch, Diagnostic> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(Diagnostic::new(
            ErrorCode::LimitInputSize,
            "",
            format!(
                "the edits document is {} bytes; the limit is {MAX_INPUT_BYTES} bytes",
                input.len()
            ),
        ));
    }
    let value: Value = serde_json::from_str(input)
        .map_err(|err| Diagnostic::new(ErrorCode::InvalidJson, "", err.to_string()))?;
    let batch: EditBatch = serde_path_to_error::deserialize(&value).map_err(|err| {
        structure_error(&value, path_segments(err.path()), err.inner().to_string())
    })?;

    let written = serde_json::to_value(&batch)
        .map_err(|err| Diagnostic::new(ErrorCode::InvalidEdit, "", err.to_string()))?;
    let mut segments = Vec::new();
    match shape_mismatch(&written, Some(&value), &mut segments) {
        None => Ok(batch),
        Some(message) => Err(Diagnostic::new(
            ErrorCode::InvalidEdit,
            pointer(&segments),
            message,
        )),
    }
}

/// The `invalid_edit` diagnostic for a deserialize error at `segments`.
fn structure_error(root: &Value, mut segments: Vec<String>, mut message: String) -> Diagnostic {
    // Operations are internally tagged, so serde buffers each one and the
    // reported path stops at the operation. For `create_node` the node is
    // the part most likely to be wrong, so it is read on its own to find the
    // exact location.
    if let [first, index] = segments.as_slice()
        && first == "operations"
    {
        let operation = root
            .get("operations")
            .and_then(|operations| operations.get(index.parse::<usize>().ok()?));
        let node = operation
            .filter(|operation| operation.get("op") == Some(&Value::from("create_node")))
            .and_then(|operation| operation.get("node"));
        if let Some(Err(err)) = node.map(serde_path_to_error::deserialize::<_, Node>) {
            segments.push("node".to_owned());
            segments.extend(path_segments(err.path()));
            message = err.inner().to_string();
        }
    }
    if let Some(field) = unknown_field_name(&message)
        && lookup(root, &segments)
            .and_then(Value::as_object)
            .is_some_and(|object| object.contains_key(field))
    {
        segments.push(field.to_owned());
    }
    Diagnostic::new(ErrorCode::InvalidEdit, pointer(&segments), message)
}

/// The member name in an "unknown field" message.
fn unknown_field_name(message: &str) -> Option<&str> {
    let rest = message.strip_prefix("unknown field `")?;
    rest.split('`').next()
}

/// The value at `segments` below `root`.
fn lookup<'a>(root: &'a Value, segments: &[String]) -> Option<&'a Value> {
    let mut value = root;
    for segment in segments {
        value = match value {
            Value::Object(object) => object.get(segment)?,
            Value::Array(array) => array.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(value)
}

/// Writes a batch as pretty-printed JSON (two-space indent) followed by one
/// newline, leaving out absent optional members.
///
/// [`parse_batch`] reads the text back to an equal batch.
///
/// # Errors
///
/// Returns [`SaveError::Serialize`] if the batch does not read back equal,
/// which happens when it holds a number that is NaN or infinite (JSON cannot
/// represent those), or if the serializer fails.
pub fn batch_to_string(batch: &EditBatch) -> Result<String, SaveError> {
    let mut out =
        serde_json::to_string_pretty(batch).map_err(|err| SaveError::Serialize(err.to_string()))?;
    out.push('\n');
    match parse_batch(&out) {
        Ok(read) if read == *batch => Ok(out),
        _ => Err(SaveError::Serialize(
            "the batch holds a number that is NaN or infinite, which JSON cannot represent"
                .to_owned(),
        )),
    }
}

/// The path as pointer segments, cut at the first segment that has no JSON
/// counterpart.
pub(crate) fn path_segments(path: &serde_path_to_error::Path) -> Vec<String> {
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

/// An RFC 6901 JSON Pointer from its segments.
pub(crate) fn pointer(segments: &[String]) -> String {
    let mut out = String::new();
    for segment in segments {
        out.push('/');
        out.push_str(&segment.replace('~', "~0").replace('/', "~1"));
    }
    out
}

/// Finds the first location where `input` differs in JSON type from
/// `expected`, leaving its path in `segments` and returning the message.
///
/// `expected` is a typed value written back to JSON, so this rejects forms a
/// derived deserialize tolerates but the format does not define, such as an
/// object written as a positional array or `"linear"` written as
/// `{"linear": null}`. Members of `input` that `expected` leaves out (absent
/// optional members) are not compared. Recursion is bounded by the depth of
/// `expected`, which `serde_json` caps when parsing.
pub(crate) fn shape_mismatch(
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
