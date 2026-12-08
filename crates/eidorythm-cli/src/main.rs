//! `eidorythm`: creates, validates, describes and renders `.eido` projects.
//!
//! Every command that reads a project loads and validates it first, so a
//! command either succeeds on a valid project or reports why the project is
//! invalid. With `--json` a command prints exactly one JSON document on
//! stdout, success or failure; otherwise problems go to stderr as
//! `error[code] path (node "id"): message` lines.
//!
//! Exit codes: 0 on success, 1 for an invalid project, a file that cannot be
//! read or written, a project that cannot be evaluated at the requested time,
//! an asset file that is missing or does not decode, a frame size outside the
//! renderer limits, or a scene that cannot be rendered, 2 for bad arguments.

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod commands;
mod report;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use eidorythm_time::Timestamp;

use crate::report::FailureForm;

/// Creates, validates, describes and renders Eidorythm `.eido` projects.
#[derive(Debug, Parser)]
#[command(name = "eidorythm", version)]
struct Cli {
    /// The command to run.
    #[command(subcommand)]
    command: Command,
}

/// The `eidorythm` commands.
#[derive(Debug, Subcommand)]
enum Command {
    /// Creates `<DIR>/project.eido` with a small starter project.
    ///
    /// The directory is created if it is missing. An existing project file is
    /// never overwritten.
    Init {
        /// The directory to create the project in.
        dir: PathBuf,
        /// Prints the result as one JSON document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Checks a project file and reports every problem found.
    Validate {
        /// The `.eido` file to check.
        file: PathBuf,
        /// Prints `{"valid": .., "errors": [..]}` on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Summarizes a project: assets, compositions and every node.
    ///
    /// With `--time`, evaluates one composition at that time instead and
    /// prints every node with its resolved values, world transform, opacity
    /// and visibility.
    Inspect {
        /// The `.eido` file to describe.
        file: PathBuf,
        /// Evaluates a composition at this exact time in seconds, written as
        /// an integer (`2`), a fraction (`1001/500`) or a decimal (`2.002`);
        /// a negative time is written `--time=-1`.
        #[arg(long)]
        time: Option<Timestamp>,
        /// The id of the composition to evaluate; defaults to the first one.
        #[arg(long, requires = "time")]
        composition: Option<String>,
        /// Prints the summary or the evaluated scene as one JSON document on
        /// stdout.
        #[arg(long)]
        json: bool,
    },
    /// Prints the compositions of a project and their node hierarchy.
    Tree {
        /// The `.eido` file to describe.
        file: PathBuf,
        /// Prints the hierarchy as one nested JSON document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Renders one moment of a composition to a PNG file.
    ///
    /// Renders on the CPU backend at the composition's canvas size unless
    /// `--width` and `--height` are given. The PNG is written only when
    /// rendering succeeds, so a failed command leaves no output file.
    Frame {
        /// The `.eido` file to render.
        file: PathBuf,
        /// The exact time in seconds to render, written as an integer (`2`),
        /// a fraction (`5/2`) or a decimal (`2.5`).
        #[arg(long)]
        time: Timestamp,
        /// The PNG file to write; an existing file is replaced.
        #[arg(long)]
        output: PathBuf,
        /// The id of the composition to render; defaults to the first one.
        #[arg(long)]
        composition: Option<String>,
        /// The width of the image in pixels; the canvas is scaled to fit.
        /// Requires `--height`.
        #[arg(long, requires = "height")]
        width: Option<u32>,
        /// The height of the image in pixels; the canvas is scaled to fit.
        /// Requires `--width`.
        #[arg(long, requires = "width")]
        height: Option<u32>,
        /// Prints the written file, size, time and backend as one JSON
        /// document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Prints the JSON Schema of the `.eido` format.
    Schema,
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Init { dir, json } => {
            report::report(&commands::init(&dir), json, FailureForm::Errors)
        }
        Command::Validate { file, json } => {
            report::report(&commands::validate(&file), json, FailureForm::Validation)
        }
        Command::Inspect {
            file,
            time: None,
            json,
            ..
        } => report::report(&commands::inspect(&file), json, FailureForm::Errors),
        Command::Inspect {
            file,
            time: Some(time),
            composition,
            json,
        } => report::report(
            &commands::evaluate(&file, composition.as_deref(), time),
            json,
            FailureForm::Errors,
        ),
        Command::Tree { file, json } => {
            report::report(&commands::tree(&file), json, FailureForm::Errors)
        }
        Command::Frame {
            file,
            time,
            output,
            composition,
            width,
            height,
            json,
        } => report::report(
            &commands::frame(
                &file,
                composition.as_deref(),
                time,
                width.zip(height),
                &output,
            ),
            json,
            FailureForm::Errors,
        ),
        // The schema is JSON already, so there is no separate `--json` form.
        Command::Schema => report::report(
            &Ok::<_, Vec<_>>(commands::schema()),
            false,
            FailureForm::Errors,
        ),
    }
}
