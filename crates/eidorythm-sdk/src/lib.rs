//! The Eidorythm SDK: load a project, evaluate it, render frames on the CPU
//! or the GPU, and export PNG sequences and MP4 video.
//!
//! - [`load_project`] reads and validates a `.eido` file, and [`evaluate`]
//!   evaluates one of its compositions at an exact time.
//! - [`Backend::select`] checks the canvas size and then picks the backend
//!   once, from a [`BackendChoice`]: the GPU, the CPU, or `auto` (the GPU when
//!   one is usable, the CPU otherwise). The GPU backend needs the `gpu` cargo
//!   feature.
//! - [`render_frame`] renders an evaluated scene, and [`write_png_file`]
//!   writes the image.
//! - [`plan_export`] checks an export and works out its frames with exact
//!   rational arithmetic; [`export_png_sequence`] and [`export_mp4`] render
//!   them one at a time, keeping one frame in memory. MP4 encoding runs the
//!   `ffmpeg` program [`find_ffmpeg`] finds on `PATH`.
//! - [`describe_environment`] reports the GPU adapter, the backends, FFmpeg
//!   and the canvas limits.
//!
//! Every error is a [`Diagnostic`] with a stable [`ErrorCode`], the same shape
//! project validation uses.
//!
//! ```
//! use eidorythm_sdk::{Backend, BackendChoice, Project, Timestamp, evaluate, render_frame};
//!
//! let project = Project::starter();
//! let scene = evaluate(&project, None, Timestamp::from_secs(1))?;
//! let mut backend = Backend::select(BackendChoice::Cpu, 160, 90)?;
//! let image = render_frame(&project, ".".as_ref(), &scene, 160, 90, &mut backend)?;
//! assert_eq!((image.width, image.height), (160, 90));
//! assert_eq!(backend.info().name, "vello_cpu");
//! # Ok::<(), eidorythm_sdk::Diagnostic>(())
//! ```

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod backend;
mod doctor;
mod export;
mod ffmpeg;
mod frame;
mod project;

pub use backend::{Backend, BackendChoice, ParseBackendChoiceError, check_size};
pub use doctor::{Environment, FfmpegInfo, GpuAdapter, GpuStatus, describe_environment};
pub use eidorythm_eval::EvaluatedScene;
pub use eidorythm_render::{BackendInfo, BackendKind, MAX_DIMENSION, MAX_PIXELS, RgbaImage};
pub use eidorythm_scene::{Diagnostic, ErrorCode, MAX_FRAMES, Project};
pub use eidorythm_time::{Duration, FrameRate, Timestamp};
pub use export::{
    ExportOptions, ExportPlan, ExportRange, OutputFormat, export_mp4, export_png_sequence,
    plan_export,
};
pub use ffmpeg::{Ffmpeg, ffmpeg_not_found, find_ffmpeg, find_ffmpeg_in};
pub use frame::{render_frame, write_png_file};
pub use project::{evaluate, load_project};
