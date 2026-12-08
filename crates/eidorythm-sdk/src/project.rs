//! Loading a project file and evaluating its compositions.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use eidorythm_eval::EvaluatedScene;
use eidorythm_scene::{
    Composition, Diagnostic, ErrorCode, MAX_INPUT_BYTES, Project, load_and_validate,
};
use eidorythm_time::Timestamp;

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
    let text = String::from_utf8(bytes).map_err(|err| {
        vec![Diagnostic::new(
            ErrorCode::InvalidJson,
            "",
            format!("{} is not UTF-8 text: {err}", path.display()),
        )]
    })?;
    load_and_validate(&text)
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
    let id = match composition {
        Some(id) => id,
        None => match project.compositions.first() {
            Some(first) => first.id.as_str(),
            None => return Err(no_composition()),
        },
    };
    eidorythm_eval::evaluate(project, id, time).map_err(|err| {
        let mut diagnostic =
            Diagnostic::new(err.code(), composition_path(project, id), err.to_string());
        diagnostic.node_id = err.node_id().map(str::to_owned);
        diagnostic
    })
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
