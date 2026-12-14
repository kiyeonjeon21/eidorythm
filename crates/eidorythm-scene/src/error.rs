//! Structured errors for loading a project.

use core::fmt;

use serde::Serialize;

/// What went wrong, as a stable machine-readable code.
///
/// [`ErrorCode::IoError`] is for callers that read the document from a file;
/// the next group of codes comes from loading ([`crate::load_str`]), the next
/// from semantic validation ([`crate::validate`]), the next four from
/// evaluating a project at a point in time (crate `eidorythm-eval`), the next
/// seven from rendering an evaluated scene to an image or exporting frames to a
/// video (the `eidorythm` command-line tool and the `eidorythm-sdk` crate),
/// and the last eleven from applying structured edits to a project (crate
/// `eidorythm-edit`). [`ErrorCode::UnknownNode`] and
/// [`ErrorCode::UnknownProperty`] also come from the property catalogue of
/// `eidorythm-edit` and the property sampler of `eidorythm-eval`.
///
/// Codes serialize as `snake_case` strings, the same text [`ErrorCode::as_str`]
/// returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// A file could not be read or written, for example because it does not
    /// exist or already exists. [`crate::load_str`] never returns it; tools
    /// that work with files do.
    IoError,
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
    /// Arrays and objects are nested deeper than [`crate::MAX_JSON_DEPTH`],
    /// nodes are nested deeper than [`crate::MAX_NESTING_DEPTH`], or nested
    /// compositions take nodes deeper than [`crate::MAX_TOTAL_NESTING_DEPTH`].
    LimitNestingDepth,
    /// An asset, composition or node has an empty id.
    EmptyId,
    /// A node has the id of an earlier node, a composition the id of an
    /// earlier composition, or an asset the id of an earlier asset.
    DuplicateId,
    /// A node refers to an asset id that does not exist or names an asset of
    /// the wrong kind.
    DanglingAssetReference,
    /// A `composition` node refers to a composition id that does not exist.
    DanglingCompositionReference,
    /// Compositions contain each other in a cycle, including a composition
    /// that contains itself.
    CompositionCycle,
    /// A keyframe's time is earlier than the time of the keyframe before it.
    KeyframesUnsorted,
    /// A keyframe's time equals the time of the keyframe before it.
    KeyframesDuplicateTime,
    /// A keyframed property has no keyframes.
    EmptyKeyframes,
    /// A number or time is outside the range its property allows.
    ValueOutOfRange,
    /// A number is NaN or infinite.
    NonFiniteNumber,
    /// An asset path is absolute, has a drive prefix or contains a backslash.
    AbsoluteAssetPath,
    /// An asset path climbs above the project directory with `..`.
    AssetPathEscapesProject,
    /// The project has more nodes than [`crate::MAX_NODES`].
    LimitNodeCount,
    /// A composition's canvas exceeds [`crate::MAX_CANVAS_DIMENSION`] or
    /// [`crate::MAX_CANVAS_PIXELS`].
    LimitCanvasSize,
    /// A composition has more frames than [`crate::MAX_FRAMES`].
    LimitFrameCount,
    /// A node's name is empty, contains a control character or is longer
    /// than [`crate::MAX_NAME_LENGTH`] characters.
    InvalidName,
    /// Evaluation was asked for a composition id that does not exist.
    UnknownComposition,
    /// Evaluation was asked for a time outside the composition's range
    /// `[0, duration)`.
    TimeOutOfRange,
    /// An exact time computed during evaluation does not fit in 64-bit
    /// integers.
    TimeOverflow,
    /// Evaluation produced a number that is NaN or infinite.
    NonFiniteResult,
    /// An asset file the rendered scene needs is missing, cannot be read or
    /// is too large.
    AssetUnreadable,
    /// An asset file was read but is not a usable image or font.
    AssetDecodeFailed,
    /// An evaluated scene could not be turned into an image, for example
    /// because its text could not be shaped or the renderer failed.
    RenderFailed,
    /// The requested rendering backend cannot be used, for example a GPU
    /// render asked of a build without the `gpu` feature or of a machine
    /// without a usable GPU adapter.
    BackendUnavailable,
    /// A video export needs the `ffmpeg` program and it was not found on
    /// `PATH`.
    FfmpegNotFound,
    /// The `ffmpeg` program could not be started, stopped accepting frames or
    /// exited with a failure status.
    FfmpegFailed,
    /// An export was stopped by its caller, whose progress callback asked to
    /// cancel it; what the export had written was removed.
    Cancelled,
    /// An edit batch was written against a base revision that is not the
    /// project's current revision, so nothing was applied.
    RevisionConflict,
    /// An edits document is not a valid edit batch: it is not the expected
    /// JSON shape, names an unknown operation or has an unknown member.
    InvalidEdit,
    /// An edit, a property catalogue lookup or a property sample names a node
    /// id, or an instance path, that is not reached in the project.
    UnknownNode,
    /// An edit names an asset id that does not exist in the project.
    UnknownAsset,
    /// An edit or a property sample names a property the target node does
    /// not have, that is not animatable where keyframes are needed, or whose
    /// value is null.
    UnknownProperty,
    /// An edit names a keyframe time that the target property has no
    /// keyframe at, or a property that is not keyframed.
    UnknownKeyframe,
    /// An edit needs a node of another kind, for example a text edit on a
    /// rectangle or a child added to a node that is not a group.
    WrongNodeKind,
    /// An edit gives a value of the wrong type or shape for its property.
    InvalidValue,
    /// An edit names an impossible place: an index out of range, a parent id
    /// that names both a composition and a node, or a move of a node into its
    /// own subtree.
    InvalidTarget,
    /// Undo was asked for with no applied batch left to undo.
    NothingToUndo,
    /// Redo was asked for with no undone batch left to redo.
    NothingToRedo,
}

impl ErrorCode {
    /// Every code, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::IoError,
        Self::InvalidJson,
        Self::UnsupportedVersion,
        Self::UnknownField,
        Self::InvalidStructure,
        Self::LimitInputSize,
        Self::LimitNestingDepth,
        Self::EmptyId,
        Self::DuplicateId,
        Self::DanglingAssetReference,
        Self::DanglingCompositionReference,
        Self::CompositionCycle,
        Self::KeyframesUnsorted,
        Self::KeyframesDuplicateTime,
        Self::EmptyKeyframes,
        Self::ValueOutOfRange,
        Self::NonFiniteNumber,
        Self::AbsoluteAssetPath,
        Self::AssetPathEscapesProject,
        Self::LimitNodeCount,
        Self::LimitCanvasSize,
        Self::LimitFrameCount,
        Self::InvalidName,
        Self::UnknownComposition,
        Self::TimeOutOfRange,
        Self::TimeOverflow,
        Self::NonFiniteResult,
        Self::AssetUnreadable,
        Self::AssetDecodeFailed,
        Self::RenderFailed,
        Self::BackendUnavailable,
        Self::FfmpegNotFound,
        Self::FfmpegFailed,
        Self::Cancelled,
        Self::RevisionConflict,
        Self::InvalidEdit,
        Self::UnknownNode,
        Self::UnknownAsset,
        Self::UnknownProperty,
        Self::UnknownKeyframe,
        Self::WrongNodeKind,
        Self::InvalidValue,
        Self::InvalidTarget,
        Self::NothingToUndo,
        Self::NothingToRedo,
    ];

    /// The code as written in JSON output, for example `"unknown_field"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IoError => "io_error",
            Self::InvalidJson => "invalid_json",
            Self::UnsupportedVersion => "unsupported_version",
            Self::UnknownField => "unknown_field",
            Self::InvalidStructure => "invalid_structure",
            Self::LimitInputSize => "limit_input_size",
            Self::LimitNestingDepth => "limit_nesting_depth",
            Self::EmptyId => "empty_id",
            Self::DuplicateId => "duplicate_id",
            Self::DanglingAssetReference => "dangling_asset_reference",
            Self::DanglingCompositionReference => "dangling_composition_reference",
            Self::CompositionCycle => "composition_cycle",
            Self::KeyframesUnsorted => "keyframes_unsorted",
            Self::KeyframesDuplicateTime => "keyframes_duplicate_time",
            Self::EmptyKeyframes => "empty_keyframes",
            Self::ValueOutOfRange => "value_out_of_range",
            Self::NonFiniteNumber => "non_finite_number",
            Self::AbsoluteAssetPath => "absolute_asset_path",
            Self::AssetPathEscapesProject => "asset_path_escapes_project",
            Self::LimitNodeCount => "limit_node_count",
            Self::LimitCanvasSize => "limit_canvas_size",
            Self::LimitFrameCount => "limit_frame_count",
            Self::InvalidName => "invalid_name",
            Self::UnknownComposition => "unknown_composition",
            Self::TimeOutOfRange => "time_out_of_range",
            Self::TimeOverflow => "time_overflow",
            Self::NonFiniteResult => "non_finite_result",
            Self::AssetUnreadable => "asset_unreadable",
            Self::AssetDecodeFailed => "asset_decode_failed",
            Self::RenderFailed => "render_failed",
            Self::BackendUnavailable => "backend_unavailable",
            Self::FfmpegNotFound => "ffmpeg_not_found",
            Self::FfmpegFailed => "ffmpeg_failed",
            Self::Cancelled => "cancelled",
            Self::RevisionConflict => "revision_conflict",
            Self::InvalidEdit => "invalid_edit",
            Self::UnknownNode => "unknown_node",
            Self::UnknownAsset => "unknown_asset",
            Self::UnknownProperty => "unknown_property",
            Self::UnknownKeyframe => "unknown_keyframe",
            Self::WrongNodeKind => "wrong_node_kind",
            Self::InvalidValue => "invalid_value",
            Self::InvalidTarget => "invalid_target",
            Self::NothingToUndo => "nothing_to_undo",
            Self::NothingToRedo => "nothing_to_redo",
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
    fn all_lists_every_code_once() {
        let mut codes = ErrorCode::ALL.to_vec();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), ErrorCode::ALL.len());
        // A new variant must be added to `ALL`: this match fails to compile
        // until it is handled, and the count below must then be raised.
        let _ = |code: ErrorCode| match code {
            ErrorCode::IoError
            | ErrorCode::InvalidJson
            | ErrorCode::UnsupportedVersion
            | ErrorCode::UnknownField
            | ErrorCode::InvalidStructure
            | ErrorCode::LimitInputSize
            | ErrorCode::LimitNestingDepth
            | ErrorCode::EmptyId
            | ErrorCode::DuplicateId
            | ErrorCode::DanglingAssetReference
            | ErrorCode::DanglingCompositionReference
            | ErrorCode::CompositionCycle
            | ErrorCode::KeyframesUnsorted
            | ErrorCode::KeyframesDuplicateTime
            | ErrorCode::EmptyKeyframes
            | ErrorCode::ValueOutOfRange
            | ErrorCode::NonFiniteNumber
            | ErrorCode::AbsoluteAssetPath
            | ErrorCode::AssetPathEscapesProject
            | ErrorCode::LimitNodeCount
            | ErrorCode::LimitCanvasSize
            | ErrorCode::LimitFrameCount
            | ErrorCode::InvalidName
            | ErrorCode::UnknownComposition
            | ErrorCode::TimeOutOfRange
            | ErrorCode::TimeOverflow
            | ErrorCode::NonFiniteResult
            | ErrorCode::AssetUnreadable
            | ErrorCode::AssetDecodeFailed
            | ErrorCode::RenderFailed
            | ErrorCode::BackendUnavailable
            | ErrorCode::FfmpegNotFound
            | ErrorCode::FfmpegFailed
            | ErrorCode::Cancelled
            | ErrorCode::RevisionConflict
            | ErrorCode::InvalidEdit
            | ErrorCode::UnknownNode
            | ErrorCode::UnknownAsset
            | ErrorCode::UnknownProperty
            | ErrorCode::UnknownKeyframe
            | ErrorCode::WrongNodeKind
            | ErrorCode::InvalidValue
            | ErrorCode::InvalidTarget
            | ErrorCode::NothingToUndo
            | ErrorCode::NothingToRedo => {}
        };
        assert_eq!(ErrorCode::ALL.len(), 45);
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
