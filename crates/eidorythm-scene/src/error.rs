//! Structured errors for loading a project.

use core::fmt;

use serde::Serialize;

/// What went wrong, as a stable machine-readable code.
///
/// Codes serialize as `snake_case` strings, the same text [`ErrorCode::as_str`]
/// returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The input is not well-formed JSON.
    InvalidJson,
    /// The document's `version` is missing or is not [`crate::FORMAT_VERSION`].
    UnsupportedVersion,
    /// An object has a member the format does not define.
    UnknownField,
    /// A value has the wrong type or shape, or a required member is missing.
    InvalidStructure,
    /// The input is larger than [`crate::MAX_INPUT_BYTES`].
    LimitInputSize,
    /// Arrays and objects are nested deeper than [`crate::MAX_JSON_DEPTH`].
    LimitNestingDepth,
}

impl ErrorCode {
    /// Every code, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::InvalidJson,
        Self::UnsupportedVersion,
        Self::UnknownField,
        Self::InvalidStructure,
        Self::LimitInputSize,
        Self::LimitNestingDepth,
    ];

    /// The code as written in JSON output, for example `"unknown_field"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidJson => "invalid_json",
            Self::UnsupportedVersion => "unsupported_version",
            Self::UnknownField => "unknown_field",
            Self::InvalidStructure => "invalid_structure",
            Self::LimitInputSize => "limit_input_size",
            Self::LimitNestingDepth => "limit_nesting_depth",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One problem found in a document, with its location.
///
/// Serializes as `{"code", "path", "node_id", "message"}`; `node_id` is
/// always present and `null` when the problem is not inside a node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// What went wrong.
    pub code: ErrorCode,
    /// Where, as an RFC 6901 JSON Pointer into the document (`""` is the whole
    /// document, `"/compositions/0/nodes/1"` the second node of the first
    /// composition).
    pub path: String,
    /// The id of the innermost node containing the problem, if there is one
    /// and its id could be read.
    pub node_id: Option<String>,
    /// A human-readable explanation.
    pub message: String,
}

impl Diagnostic {
    /// Creates a diagnostic that is not tied to a node.
    pub fn new(code: ErrorCode, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            path: path.into(),
            node_id: None,
            message: message.into(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = if self.path.is_empty() {
            "(document)"
        } else {
            &self.path
        };
        write!(f, "{} at {path}", self.code)?;
        if let Some(node_id) = &self.node_id {
            write!(f, " (node {node_id:?})")?;
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for Diagnostic {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_serialize_as_their_str() {
        for code in ErrorCode::ALL {
            let json = serde_json::to_string(code).unwrap();
            assert_eq!(json, format!("\"{}\"", code.as_str()));
        }
    }

    #[test]
    fn diagnostic_always_emits_node_id() {
        let diagnostic = Diagnostic::new(ErrorCode::InvalidJson, "", "bad");
        let json = serde_json::to_value(&diagnostic).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "code": "invalid_json",
                "path": "",
                "node_id": null,
                "message": "bad",
            })
        );
    }
}
