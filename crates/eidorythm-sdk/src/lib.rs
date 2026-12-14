//! The Eidorythm SDK: build, inspect, edit, save, load and render projects
//! on the CPU or the GPU, and export PNG sequences and MP4 video.
//!
//! - [`ProjectBuilder`] and [`NodeBuilder`] create a project in code: assets,
//!   compositions and nodes of every kind with caller-chosen ids, with static
//!   values or keyframes at exact times ([`animate`]).
//!   [`ProjectBuilder::build`] validates the result.
//! - [`find_node`], [`list_nodes`] and [`composition_ids`] inspect a project,
//!   and [`modify_node`] changes one node by its id, keeping the change only
//!   if the project stays valid.
//! - [`apply_edits`] and [`apply_patch_str`] apply an [`EditBatch`] of typed
//!   [`EditOperation`]s atomically, raising the project `revision` by one,
//!   and return the [`Change`]s; [`load_edits`] reads a batch from a JSON
//!   file. The edit types come from `eidorythm-edit`.
//! - [`node_properties`] and [`properties_of`] list every property of a node
//!   that an edit operation addresses, as [`PropertyEntry`]s with the
//!   operations that accept it, whether it can be keyframed, its
//!   [`ValueType`] and its current value. A listed [`PropertyName`] is
//!   exactly one that `set_property` accepts on that node.
//! - [`load_project`] reads and validates a `.eido` file,
//!   [`project_to_string`] writes the canonical text and [`save_project`]
//!   writes it to a file.
//! - [`evaluate`] evaluates a composition at an exact time, and
//!   [`sample_property`] reads the own value of one animatable property of
//!   one node at an exact time: the property sampled at the node's local
//!   time, never combined with any ancestor, as a [`SampledValue`] that
//!   `insert_keyframe` takes back.
//! - [`Backend::select`] checks the canvas size and then picks the backend
//!   once, from a [`BackendChoice`]: the GPU, the CPU, or `auto` (the GPU when
//!   one is usable, the CPU otherwise). The GPU backend needs the `gpu` cargo
//!   feature.
//! - [`render_frame_at`] evaluates and renders one frame, and
//!   [`render_frame`] renders an evaluated scene; [`write_png_file`] writes
//!   the image.
//! - [`render_composition`] renders a whole composition (or part of it) to
//!   a PNG sequence or an MP4. Underneath, [`plan_export`] checks an export
//!   and works out its frames with exact rational arithmetic;
//!   [`export_png_sequence`] and [`export_mp4`] render them one at a time,
//!   keeping one frame in memory, and call a progress callback after each
//!   frame whose [`ControlFlow::Break`](std::ops::ControlFlow::Break) result
//!   cancels the export ([`ErrorCode::Cancelled`]) and removes what it wrote.
//!   MP4 encoding runs the `ffmpeg` program [`find_ffmpeg`] finds on `PATH`.
//! - [`run_benchmark`] measures a project and an edit batch phase by phase:
//!   initialization, evaluation, CPU rendering, PNG and MP4 encoding and
//!   incremental edits, and a small GPU sample only when asked.
//! - [`describe_environment`] reports the GPU adapter, the backends, FFmpeg
//!   and the canvas limits.
//!
//! Every error is a [`Diagnostic`] with a stable [`ErrorCode`], the same shape
//! project validation uses.
//!
//! ```
//! use eidorythm_sdk::{
//!     Backend, BackendChoice, Duration, Easing, FrameRate, NodeBuilder, ProjectBuilder,
//!     Timestamp, animate, render_frame_at, rgb, vec2,
//! };
//!
//! let project = ProjectBuilder::new()
//!     .composition("main", 160, 90, FrameRate::FPS_30, Duration::from_secs(2))
//!     .node("main", NodeBuilder::rect("background", (160.0, 90.0)).fill(rgb(0.07, 0.08, 0.1)))
//!     .node(
//!         "main",
//!         NodeBuilder::ellipse("ball", (30.0, 30.0))
//!             .fill(rgb(0.95, 0.45, 0.2))
//!             .position(animate([
//!                 (Timestamp::ZERO, vec2(10.0, 30.0), Easing::Linear),
//!                 (Timestamp::from_secs(2), vec2(120.0, 30.0), Easing::Linear),
//!             ])),
//!     )
//!     .build()
//!     .map_err(|errors| errors[0].clone())?;
//!
//! let mut backend = Backend::select(BackendChoice::Cpu, 160, 90)?;
//! let time = Timestamp::from_secs(1);
//! let image = render_frame_at(&project, ".".as_ref(), None, time, None, &mut backend)?;
//! assert_eq!((image.width, image.height), (160, 90));
//! assert_eq!(backend.info().name, "vello_cpu");
//! # Ok::<(), eidorythm_sdk::Diagnostic>(())
//! ```
//!
//! The property catalogue lists what can be edited on a node, under the
//! names the edit operations accept:
//!
//! ```
//! use eidorythm_sdk::{NodeField, Project, PropertyKey, PropertyName, properties_of};
//!
//! let project = Project::starter();
//! let entries = properties_of(&project, "title")?;
//! for entry in &entries {
//!     println!("{} {:?} {}", entry.key.as_str(), entry.value_type, entry.value);
//! }
//! let opacity = entries
//!     .iter()
//!     .find(|entry| entry.key == PropertyKey::Property(PropertyName::Opacity))
//!     .ok_or("no opacity")?;
//! assert!(opacity.animatable);
//! assert!(opacity.operations.contains(&"insert_keyframe"));
//! let text = entries
//!     .iter()
//!     .find(|entry| entry.key == PropertyKey::Field(NodeField::ContentText))
//!     .ok_or("no text")?;
//! assert_eq!(text.operations, ["update_text"]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod backend;
mod benchmark;
mod builder;
mod doctor;
mod export;
mod ffmpeg;
mod frame;
mod inspect;
mod patch;
mod project;

/// The Media IR crate, for the node content types and the format functions
/// the SDK does not re-export by name.
pub use eidorythm_scene as scene;

pub use backend::{Backend, BackendChoice, ParseBackendChoiceError, check_size};
pub use benchmark::{
    BenchmarkOptions, BenchmarkReport, DEFAULT_BENCHMARK_FRAMES, DEFAULT_EDIT_SAMPLES, EditTimings,
    GPU_SAMPLE_FRAMES, GPU_SAMPLE_SIZE, GpuMeasurement, Initialization, MAX_BENCHMARK_FRAMES,
    MAX_EDIT_SAMPLES, Mp4Measurement, Timings, run_benchmark,
};
pub use builder::{IntoAnimatable, NodeBuilder, ProjectBuilder, animate, rgb, rgba, size, vec2};
pub use doctor::{Environment, FfmpegInfo, GpuAdapter, GpuStatus, describe_environment};
pub use eidorythm_edit::{
    Change, ChangeKind, EditBatch, EditHistory, EditOperation, NodeField, PropertyEntry,
    PropertyKey, PropertyName, ValueType, apply_batch, batch_to_string, diff, edit_json_schema,
    edit_json_schema_string, node_properties, parse_batch, properties_of,
};
pub use eidorythm_eval::{EvaluatedScene, SampledValue};
pub use eidorythm_render::{BackendInfo, BackendKind, MAX_DIMENSION, MAX_PIXELS, RgbaImage};
pub use eidorythm_scene::{
    Animatable, Asset, AssetKind, Clip, Color, Composition, Diagnostic, Easing, ErrorCode,
    FORMAT_VERSION, FontWeight, Keyframe, MAX_FRAMES, Node, NodeContent, PathCommand, Project,
    Repeat, Size, Stroke, TimeInterval, Transform, Vec2,
};
pub use eidorythm_time::{Duration, FrameRate, Rational, TimeError, Timestamp};
pub use export::{
    ExportOptions, ExportPlan, ExportRange, OutputFormat, export_mp4, export_png_sequence,
    plan_export, render_composition,
};
pub use ffmpeg::{Ffmpeg, ffmpeg_not_found, find_ffmpeg, find_ffmpeg_in};
pub use frame::{render_frame, render_frame_at, write_png_file};
pub use inspect::{NodeInfo, composition_ids, find_node, list_nodes, modify_node};
pub use patch::{apply_edits, apply_patch_str, load_edits};
pub use project::{evaluate, load_project, project_to_string, sample_property, save_project};
