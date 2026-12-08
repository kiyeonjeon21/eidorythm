//! The one place command results are written: JSON on stdout with `--json`,
//! text otherwise, and problems as lines on stderr.

use std::io::{self, BufWriter, Write};
use std::process::ExitCode;

use eidorythm_scene::Diagnostic;
use serde::Serialize;

/// What a successful command prints.
///
/// The JSON form is the `Serialize` implementation; field order is
/// declaration order, so output is deterministic.
pub trait Output: Serialize {
    /// Writes the human-readable form, used without `--json`.
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()>;
}

/// The JSON shape of a failure.
#[derive(Clone, Copy, Debug)]
pub enum FailureForm {
    /// `{"errors": [..]}`.
    Errors,
    /// `{"valid": false, "errors": [..]}`, matching the success form of
    /// `validate`.
    Validation,
}

/// A failure as a JSON document.
#[derive(Serialize)]
struct Failure<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    valid: Option<bool>,
    errors: &'a [Diagnostic],
}

/// Writes the result of a command and returns the exit code: 0 on success,
/// 1 on failure or when stdout cannot be written.
pub fn report<T: Output>(
    result: &Result<T, Vec<Diagnostic>>,
    json: bool,
    form: FailureForm,
) -> ExitCode {
    match result {
        Ok(output) if json => finish(write_stdout(|out| write_json(out, output)), true),
        Ok(output) => finish(write_stdout(|out| output.write_text(out)), true),
        Err(errors) if json => {
            let failure = Failure {
                valid: match form {
                    FailureForm::Errors => None,
                    FailureForm::Validation => Some(false),
                },
                errors,
            };
            finish(write_stdout(|out| write_json(out, &failure)), false)
        }
        Err(errors) => {
            let mut err = io::stderr().lock();
            for diagnostic in errors {
                // Nothing useful is left to do if stderr itself fails.
                let _ = writeln!(err, "{}", error_line(diagnostic));
            }
            ExitCode::FAILURE
        }
    }
}

/// Formats a diagnostic as `error[code] path (node "id"): message`.
///
/// The path is the JSON Pointer of the problem, or `(document)` for the whole
/// document; the node part is left out when the problem is not in a node.
pub fn error_line(diagnostic: &Diagnostic) -> String {
    let path = if diagnostic.path.is_empty() {
        "(document)"
    } else {
        &diagnostic.path
    };
    match &diagnostic.node_id {
        Some(node_id) => format!(
            "error[{}] {path} (node {node_id:?}): {}",
            diagnostic.code, diagnostic.message
        ),
        None => format!("error[{}] {path}: {}", diagnostic.code, diagnostic.message),
    }
}

/// Writes `value` as pretty-printed JSON followed by one newline.
fn write_json<T: Serialize + ?Sized>(out: &mut dyn Write, value: &T) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut *out, value)?;
    out.write_all(b"\n")
}

/// Runs `write` against a buffered, locked stdout and flushes it.
fn write_stdout(write: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    write(&mut out)?;
    out.flush()
}

/// Turns the outcome of writing to stdout into the exit code.
fn finish(written: io::Result<()>, succeeded: bool) -> ExitCode {
    let code = if succeeded {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    };
    match written {
        Ok(()) => code,
        // The reader has gone away, as in `eidorythm schema | head -n 1`;
        // there is nobody left to tell, and the command itself did its work.
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => code,
        Err(err) => {
            let _ = writeln!(io::stderr(), "error: cannot write to stdout: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use eidorythm_scene::ErrorCode;

    use super::*;

    #[test]
    fn error_line_with_and_without_node() {
        let mut diagnostic = Diagnostic::new(
            ErrorCode::DuplicateId,
            "/compositions/0/nodes/1",
            "the id is taken",
        );
        assert_eq!(
            error_line(&diagnostic),
            "error[duplicate_id] /compositions/0/nodes/1: the id is taken"
        );
        diagnostic.node_id = Some("title".to_owned());
        assert_eq!(
            error_line(&diagnostic),
            "error[duplicate_id] /compositions/0/nodes/1 (node \"title\"): the id is taken"
        );
        diagnostic.path = String::new();
        assert!(error_line(&diagnostic).starts_with("error[duplicate_id] (document) "));
    }
}
