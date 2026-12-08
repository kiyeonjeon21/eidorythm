//! `eidorythm`: creates, validates, describes, edits, compares and renders
//! `.eido` projects.
//!
//! The commands are `init`, `validate`, `inspect`, `tree`, `patch`, `diff`,
//! `frame`, `render`, `doctor` and `schema`.
//!
//! Every command that reads a project loads and validates it first, so a
//! command either succeeds on a valid project or reports why the project is
//! invalid. With `--json` a command prints exactly one JSON document on
//! stdout, success or failure; otherwise problems go to stderr as
//! `error[code] path (node "id"): message` lines.
//!
//! Exit codes: 0 on success, 1 for an invalid project, a file that cannot be
//! read or written, an edits file that is not an edit batch, an edit that
//! cannot apply or that was written against another project revision, a
//! project that cannot be evaluated at the requested time, an asset file
//! that is missing or does not decode, a frame size outside the renderer
//! limits, a frame range outside the composition, a scene that cannot be
//! rendered, a GPU backend that was asked for and is unavailable, or an MP4
//! output without FFmpeg or that FFmpeg fails to encode, 2 for bad
//! arguments. `diff` exits 0 whether or not the projects differ, and
//! `doctor` always exits 0.

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod commands;
mod report;

use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use eidorythm_sdk::{BackendChoice, ExportOptions, ExportRange};
use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};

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
    /// Applies a batch of structured edits to a project file in place.
    ///
    /// The edits file is one JSON edit batch, as `schema --edits` describes.
    /// The batch applies atomically: either every operation applies, the
    /// project `revision` goes up by one and the file is rewritten in
    /// canonical form, or nothing is written and the file stays byte for
    /// byte as it was.
    Patch {
        /// The `.eido` file to edit.
        project: PathBuf,
        /// The JSON file with the edit batch to apply.
        edits: PathBuf,
        /// Prints the file, the new revision and the changes as one JSON
        /// document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Lists the structured differences between two project files, with
    /// nodes, assets and compositions matched by id.
    ///
    /// Exits 0 whether or not the projects differ.
    Diff {
        /// The `.eido` file to compare from.
        before: PathBuf,
        /// The `.eido` file to compare to.
        after: PathBuf,
        /// Prints `{"changes": [..]}` on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Renders one moment of a composition to a PNG file.
    ///
    /// Renders at the composition's canvas size unless `--width` and
    /// `--height` are given, on the backend `--backend` selects, and reports
    /// the backend that rendered. The PNG is written only when rendering
    /// succeeds, so a failed command leaves no output file.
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
        /// The backend that renders: `gpu`, `cpu`, or `auto` for the GPU when
        /// one is usable and the CPU otherwise. An explicit `gpu` without a
        /// usable GPU is an error.
        #[arg(long, value_enum, default_value_t = BackendArg::Auto)]
        backend: BackendArg,
        /// Prints the written file, size, time and backend as one JSON
        /// document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Renders frames of a composition to an MP4 video or a PNG sequence.
    ///
    /// An output path ending in `.mp4` is an H.264 MP4 video, encoded by the
    /// `ffmpeg` program on PATH; any other path is a directory of
    /// `frame_NNNNNN.png` files, named by frame index, which needs no FFmpeg.
    /// Frame `k` shows the composition at exactly `k / fps` seconds. Every
    /// option is checked before anything is written.
    Render {
        /// The `.eido` file to render.
        file: PathBuf,
        /// The MP4 file or PNG directory to write. An existing MP4 file is
        /// replaced only once encoding succeeded.
        #[arg(long)]
        output: PathBuf,
        /// The id of the composition to render; defaults to the first one.
        #[arg(long)]
        composition: Option<String>,
        /// The width of every frame in pixels; the canvas is scaled to fit.
        /// Requires `--height`. MP4 output needs an even width.
        #[arg(long, requires = "height")]
        width: Option<u32>,
        /// The height of every frame in pixels; the canvas is scaled to fit.
        /// Requires `--width`. MP4 output needs an even height.
        #[arg(long, requires = "width")]
        height: Option<u32>,
        /// The output frame rate, written as an integer (`60`), a fraction
        /// (`30000/1001`) or a decimal; defaults to the composition's.
        #[arg(long, value_parser = parse_frame_rate)]
        fps: Option<FrameRate>,
        /// Renders the frames that start before this many seconds from the
        /// start of the composition, instead of all of it.
        #[arg(long)]
        duration: Option<Duration>,
        /// Renders the frames `START..END`, from START up to but not
        /// including END, counted at the output frame rate.
        #[arg(long, value_name = "START..END", value_parser = parse_frames, conflicts_with = "duration")]
        frames: Option<ExportRange>,
        /// The backend that renders: `gpu`, `cpu`, or `auto` for the GPU when
        /// one is usable and the CPU otherwise. An explicit `gpu` without a
        /// usable GPU is an error.
        #[arg(long, value_enum, default_value_t = BackendArg::Auto)]
        backend: BackendArg,
        /// Prints the output, format, size, frame rate, frame count and
        /// backend as one JSON document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Reports what this machine and build can render with: the GPU adapter,
    /// the selected and CPU backends, FFmpeg and the canvas limits.
    Doctor {
        /// Prints the report as one JSON document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Prints the JSON Schema of the `.eido` format.
    Schema {
        /// Prints the JSON Schema of an edits file for `patch` instead.
        #[arg(long)]
        edits: bool,
    },
}

/// The `--backend` values.
#[derive(Clone, Copy, Debug, ValueEnum)]
enum BackendArg {
    /// The GPU when one is usable, the CPU otherwise.
    Auto,
    /// The GPU, or an error.
    Gpu,
    /// The CPU.
    Cpu,
}

impl From<BackendArg> for BackendChoice {
    fn from(arg: BackendArg) -> Self {
        match arg {
            BackendArg::Auto => Self::Auto,
            BackendArg::Gpu => Self::Gpu,
            BackendArg::Cpu => Self::Cpu,
        }
    }
}

/// Parses `--fps`: a positive rational number of frames per second.
fn parse_frame_rate(value: &str) -> Result<FrameRate, String> {
    let rate: Rational = value.parse().map_err(|err| format!("{err}"))?;
    FrameRate::from_rational(rate).map_err(|err| format!("{err}"))
}

/// Parses `--frames START..END` into a frame range. An empty range parses;
/// the render reports it.
fn parse_frames(value: &str) -> Result<ExportRange, String> {
    let malformed = || format!("{value:?} is not a frame range START..END, such as 0..30");
    let (start, end) = value.split_once("..").ok_or_else(malformed)?;
    let index = |text: &str| {
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(malformed());
        }
        text.parse::<u64>().map_err(|_| malformed())
    };
    Ok(ExportRange::Frames {
        start: index(start)?,
        end: index(end)?,
    })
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
        Command::Patch {
            project,
            edits,
            json,
        } => report::report(
            &commands::patch(&project, &edits),
            json,
            FailureForm::Errors,
        ),
        Command::Diff {
            before,
            after,
            json,
        } => report::report(&commands::diff(&before, &after), json, FailureForm::Errors),
        Command::Frame {
            file,
            time,
            output,
            composition,
            width,
            height,
            backend,
            json,
        } => report::report(
            &commands::frame(
                &file,
                composition.as_deref(),
                time,
                width.zip(height),
                backend.into(),
                &output,
            ),
            json,
            FailureForm::Errors,
        ),
        Command::Render {
            file,
            output,
            composition,
            width,
            height,
            fps,
            duration,
            frames,
            backend,
            json,
        } => {
            let options = ExportOptions {
                composition,
                size: width.zip(height),
                frame_rate: fps,
                range: match (duration, frames) {
                    (Some(duration), _) => ExportRange::Duration(duration),
                    (None, Some(frames)) => frames,
                    (None, None) => ExportRange::Whole,
                },
            };
            // Progress is for a person watching a terminal: never in JSON
            // mode, and never into a pipe or file.
            let show_progress = !json && io::stderr().is_terminal();
            report::report(
                &commands::render(&file, &options, backend.into(), &output, show_progress),
                json,
                FailureForm::Errors,
            )
        }
        Command::Doctor { json } => report::report(
            &Ok::<_, Vec<_>>(commands::doctor()),
            json,
            FailureForm::Errors,
        ),
        // The schema is JSON already, so there is no separate `--json` form.
        Command::Schema { edits } => report::report(
            &Ok::<_, Vec<_>>(if edits {
                commands::edit_schema()
            } else {
                commands::schema()
            }),
            false,
            FailureForm::Errors,
        ),
    }
}
