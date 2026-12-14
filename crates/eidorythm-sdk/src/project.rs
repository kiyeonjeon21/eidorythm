//! Loading and saving project files, evaluating their compositions and
//! sampling the own value of a node property.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use eidorythm_eval::{EvaluatedScene, SampledValue};
use eidorythm_scene::{
    Composition, Diagnostic, ErrorCode, MAX_INPUT_BYTES, Project, PropertyName, SaveError,
    load_and_validate, to_canonical_string, validate,
};
use eidorythm_time::Timestamp;

use crate::frame::write_replacing;

/// Reads, loads and validates a project file.
///
/// # Errors
///
/// A file that cannot be read is an [`ErrorCode::IoError`] at the document
/// root, bytes that are not UTF-8 are [`ErrorCode::InvalidJson`], and a file
/// larger than [`MAX_INPUT_BYTES`] is [`ErrorCode::LimitInputSize`] without
/// being read to the end. Otherwise the diagnostics are every problem
/// loading and validation found.
pub fn load_project(path: &Path) -> Result<Project, Vec<Diagnostic>> {
    load_and_validate(&read_text(path)?)
}

/// Reads a file of at most [`MAX_INPUT_BYTES`] as UTF-8 text, with the errors
/// [`load_project`] describes for reading.
pub(crate) fn read_text(path: &Path) -> Result<String, Vec<Diagnostic>> {
    let bytes = read_at_most(path, MAX_INPUT_BYTES)
        .map_err(|err| vec![io_error(format!("cannot read {}: {err}", path.display()))])?;
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(vec![Diagnostic::new(
            ErrorCode::LimitInputSize,
            "",
            format!(
                "{} is larger than the limit of {MAX_INPUT_BYTES} bytes",
                path.display()
            ),
        )]);
    }
    String::from_utf8(bytes).map_err(|err| {
        vec![Diagnostic::new(
            ErrorCode::InvalidJson,
            "",
            format!("{} is not UTF-8 text: {err}", path.display()),
        )]
    })
}

/// The canonical `.eido` text of `project`, the one form
/// [`eidorythm_scene::to_canonical_string`] writes: loading it gives back an
/// equal project, and saving that reproduces the text byte for byte.
///
/// # Errors
///
/// Returns [`ErrorCode::NonFiniteNumber`] at the JSON Pointer of a number
/// that is NaN or infinite, which JSON cannot represent.
pub fn project_to_string(project: &Project) -> Result<String, Diagnostic> {
    to_canonical_string(project).map_err(save_error)
}

/// Checks `project` and writes its canonical text (see
/// [`project_to_string`]) to the file `path`.
///
/// The project is validated first, so a saved file always loads with
/// [`load_project`]. The text goes to a temporary file next to `path` that is
/// then renamed onto it, so a failure leaves `path` as it was and never
/// leaves a partial file behind.
///
/// # Errors
///
/// Returns every problem [`eidorythm_scene::validate`] finds, a
/// non-finite number as [`project_to_string`] does, and
/// [`ErrorCode::IoError`] when the file cannot be written. Nothing is
/// written in any of these cases.
pub fn save_project(path: &Path, project: &Project) -> Result<(), Vec<Diagnostic>> {
    let diagnostics = validate(project);
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    let text = project_to_string(project).map_err(|diagnostic| vec![diagnostic])?;
    write_replacing(path, text.as_bytes())
        .map_err(|err| vec![io_error(format!("cannot write {}: {err}", path.display()))])
}

/// The diagnostic for a project that cannot be written as text.
fn save_error(err: SaveError) -> Diagnostic {
    match err {
        SaveError::NonFiniteNumber { path } => Diagnostic::new(
            ErrorCode::NonFiniteNumber,
            path,
            "the number is NaN or infinite, which JSON cannot represent",
        ),
        SaveError::Serialize(message) => Diagnostic::new(ErrorCode::InvalidStructure, "", message),
    }
}

/// Reads up to `limit + 1` bytes, enough to tell whether the file is over
/// the limit without holding all of a huge file in memory.
fn read_at_most(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let cap = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    File::open(path)?.take(cap).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Evaluates a composition of a loaded project at an exact time.
///
/// `composition` defaults to the first composition of the project.
///
/// # Errors
///
/// Returns [`ErrorCode::UnknownComposition`] when the project has no
/// composition (or none with the given id), and otherwise the code of the
/// evaluation error, such as [`ErrorCode::TimeOutOfRange`] for a time outside
/// the composition. The diagnostic is located at the composition when it is
/// known, and names the node the error is about.
pub fn evaluate(
    project: &Project,
    composition: Option<&str>,
    time: Timestamp,
) -> Result<EvaluatedScene, Diagnostic> {
    let id = composition_id(project, composition)?;
    eidorythm_eval::evaluate(project, id, time)
        .map_err(|err| at_composition(project, id, err.code(), err.node_id(), err.to_string()))
}

/// The own value of one property of one node at an exact time, as
/// [`eidorythm_eval::sample_property`] samples it.
///
/// `composition` defaults to the first composition of the project.
///
/// The own value is the node's property sampled at its local time, after the
/// time offsets and repetition of the node and its ancestors and after
/// keyframe easing, and is never combined with any ancestor: a node's own
/// opacity is defined even under a fully transparent group. `instance_path`
/// holds the ids of the `composition` nodes the node is reached through,
/// outermost first, and is empty for a node of the composition itself. The
/// value is written in the JSON form
/// [`EditOperation::InsertKeyframe`](crate::EditOperation::InsertKeyframe)
/// takes, so it can be written back as a keyframe.
///
/// ```
/// use eidorythm_sdk::{
///     EditBatch, EditOperation, Easing, Project, PropertyName, Rational, Timestamp, apply_edits,
///     sample_property,
/// };
///
/// let mut project = Project::starter();
/// let time = Timestamp::new(Rational::new(1, 4)?);
/// let opacity = sample_property(&project, None, time, &[], "title", PropertyName::Opacity)?;
/// assert_eq!(serde_json::to_value(opacity)?, serde_json::json!(0.25));
/// let position =
///     sample_property(&project, None, time, &[], "title", PropertyName::TransformPosition)?;
/// assert_eq!(
///     serde_json::to_value(position)?,
///     serde_json::json!({"x": 160.0, "y": 460.0}),
/// );
/// let batch = EditBatch {
///     base_revision: Some(project.revision),
///     operations: vec![EditOperation::InsertKeyframe {
///         node_id: "title".to_owned(),
///         property: PropertyName::Opacity,
///         time,
///         value: serde_json::to_value(opacity)?,
///         easing: Easing::Linear,
///     }],
/// };
/// apply_edits(&mut project, &batch).map_err(|diagnostics| format!("{diagnostics:?}"))?;
/// assert_eq!(project.revision, 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// Returns a [`Diagnostic`] with the code of the sampling error, located at
/// the composition when it is known and naming the node it is about:
/// [`ErrorCode::UnknownComposition`] when the project has no composition (or
/// none with the given id), [`ErrorCode::TimeOutOfRange`] for a time outside
/// the composition, [`ErrorCode::UnknownNode`] when the instance path or the
/// node id is not reached, [`ErrorCode::UnknownProperty`] when the node has
/// no animatable value under `property`, and otherwise the code
/// [`evaluate`] would report.
pub fn sample_property(
    project: &Project,
    composition: Option<&str>,
    time: Timestamp,
    instance_path: &[String],
    node_id: &str,
    property: PropertyName,
) -> Result<SampledValue, Diagnostic> {
    let id = composition_id(project, composition)?;
    eidorythm_eval::sample_property(project, id, time, instance_path, node_id, property)
        .map_err(|err| at_composition(project, id, err.code(), err.node_id(), err.to_string()))
}

/// The id `composition` names, or the id of the first composition of the
/// project.
fn composition_id<'a>(
    project: &'a Project,
    composition: Option<&'a str>,
) -> Result<&'a str, Diagnostic> {
    match composition {
        Some(id) => Ok(id),
        None => project
            .compositions
            .first()
            .map(|first| first.id.as_str())
            .ok_or_else(no_composition),
    }
}

/// The diagnostic for an error about the composition `id`, located at it
/// when it is known and naming the node `node_id` the error is about.
fn at_composition(
    project: &Project,
    id: &str,
    code: ErrorCode,
    node_id: Option<&str>,
    message: String,
) -> Diagnostic {
    let mut diagnostic = Diagnostic::new(code, composition_path(project, id), message);
    diagnostic.node_id = node_id.map(str::to_owned);
    diagnostic
}

/// The composition `composition` names, or the first one of the project.
pub(crate) fn find_composition<'a>(
    project: &'a Project,
    composition: Option<&str>,
) -> Result<&'a Composition, Diagnostic> {
    match composition {
        Some(id) => project
            .compositions
            .iter()
            .find(|candidate| candidate.id == id)
            .ok_or_else(|| {
                Diagnostic::new(
                    ErrorCode::UnknownComposition,
                    "",
                    format!("the project has no composition {id:?}"),
                )
            }),
        None => project.compositions.first().ok_or_else(no_composition),
    }
}

/// The diagnostic for a project without any composition.
fn no_composition() -> Diagnostic {
    Diagnostic::new(
        ErrorCode::UnknownComposition,
        "",
        "the project has no composition to evaluate",
    )
}

/// The JSON Pointer of the composition `id`, or the document root when the
/// project has no such composition.
pub(crate) fn composition_path(project: &Project, id: &str) -> String {
    project
        .compositions
        .iter()
        .position(|composition| composition.id == id)
        .map_or_else(String::new, |index| format!("/compositions/{index}"))
}

/// A diagnostic about a file operation.
pub(crate) fn io_error(message: String) -> Diagnostic {
    Diagnostic::new(ErrorCode::IoError, "", message)
}
