//! What the demos share: where they write, the CPU backend, rendering and
//! saving with a `wrote <path>` line per file, and the error `main` returns.

// Every demo compiles this module on its own and uses a different part of it.
#![allow(dead_code, reason = "each demo uses a different subset of the helpers")]

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use eidorythm_sdk::{
    Backend, BackendChoice, Diagnostic, Project, TimeError, Timestamp, render_frame_at,
    save_project, write_png_file,
};

/// Why a demo failed: one line per problem, printed by `main` on stderr
/// (as `Error: ` and the lines) before the demo exits with status 1.
pub struct Failure(Vec<String>);

impl fmt::Debug for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join("\n"))
    }
}

impl From<Diagnostic> for Failure {
    fn from(diagnostic: Diagnostic) -> Self {
        Self(vec![diagnostic.to_string()])
    }
}

impl From<Vec<Diagnostic>> for Failure {
    fn from(diagnostics: Vec<Diagnostic>) -> Self {
        Self(diagnostics.iter().map(ToString::to_string).collect())
    }
}

impl From<TimeError> for Failure {
    fn from(err: TimeError) -> Self {
        Self(vec![format!("time error: {err}")])
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self(vec![message])
    }
}

/// The directory the demo writes to, created if needed: the first
/// command-line argument, or `target/demos/<example name>/` in the
/// workspace, whatever the working directory is.
pub fn output_dir() -> Result<PathBuf, Failure> {
    let dir = match std::env::args_os().nth(1) {
        Some(dir) => PathBuf::from(dir),
        None => workspace_root()
            .join("target")
            .join("demos")
            .join(env!("CARGO_CRATE_NAME")),
    };
    fs::create_dir_all(&dir)
        .map_err(|err| format!("cannot create the directory {}: {err}", dir.display()))?;
    Ok(dir)
}

/// The workspace root: two levels above this crate's directory.
pub fn workspace_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .ancestors()
        .nth(2)
        .unwrap_or(manifest_dir)
        .to_path_buf()
}

/// The CPU backend for a `width` x `height` canvas, announced with a
/// `backend: <name>` line.
pub fn cpu_backend(width: u32, height: u32) -> Result<Backend, Failure> {
    let backend = Backend::select(BackendChoice::Cpu, width, height)?;
    say(&format!("backend: {}", backend.info().name));
    Ok(backend)
}

/// Prints the `wrote <path>` line for a file the demo has written.
pub fn wrote(path: &Path) {
    say(&format!("wrote {}", path.display()));
}

/// Prints `line` on stdout.
///
/// A stdout that has been closed, such as a pipe into `grep -q` or `head`
/// that has already exited, does not stop the demo: its output is the files,
/// and it goes on writing them.
pub fn say(line: &str) {
    let _ = writeln!(io::stdout().lock(), "{line}");
}

/// Renders the first composition of `project` at `time`, at its canvas
/// size, and writes it as the PNG file `dir/name`.
pub fn render_png(
    project: &Project,
    time: Timestamp,
    backend: &mut Backend,
    dir: &Path,
    name: &str,
) -> Result<PathBuf, Failure> {
    // The demos use no asset files, so the base directory is never read.
    let image = render_frame_at(project, dir, None, time, None, backend)?;
    let path = dir.join(name);
    write_png_file(&path, &image)?;
    wrote(&path);
    Ok(path)
}

/// Saves `project` as the canonical `.eido` file `dir/name`.
pub fn save(project: &Project, dir: &Path, name: &str) -> Result<PathBuf, Failure> {
    let path = dir.join(name);
    save_project(&path, project)?;
    wrote(&path);
    Ok(path)
}

/// The time `text`, written as seconds (`"2.5"`) or a ratio (`"5/2"`).
pub fn at(text: &str) -> Result<Timestamp, Failure> {
    text.parse::<Timestamp>()
        .map_err(|err| Failure::from(format!("cannot read the time {text:?}: {err}")))
}
