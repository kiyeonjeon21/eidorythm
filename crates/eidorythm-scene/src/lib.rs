//! The `.eido` Media IR of Eidorythm.
//!
//! A `.eido` file is a versioned JSON document describing a [`Project`]:
//! assets, compositions and trees of nodes with static or keyframed
//! properties. This crate holds the data model and its file format:
//!
//! - [`load_str`] reads a document strictly, rejecting unknown versions,
//!   unknown members, wrong shapes and oversized or overly deep input with
//!   structured [`Diagnostic`]s that carry a JSON Pointer.
//! - [`to_canonical_string`] writes the one canonical form of a project, so
//!   loading and saving a canonical document reproduces it byte for byte.
//! - [`json_schema`] is the JSON Schema of the format, generated from the
//!   data model.
//!
//! Time values are exact rationals from [`eidorythm_time`]. The model stores
//! keyframes, easing, repetition, offsets and visibility as data only; nothing
//! in this crate evaluates them.
//!
//! ```
//! use eidorythm_scene::{Project, load_str, to_canonical_string};
//!
//! let text = to_canonical_string(&Project::starter())?;
//! let project = load_str(&text).map_err(|errors| errors[0].clone())?;
//! assert_eq!(project, Project::starter());
//! assert_eq!(to_canonical_string(&project)?, text);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod error;
mod load;
mod model;
mod save;
mod schema;
mod starter;

pub use error::{Diagnostic, ErrorCode};
pub use load::{MAX_INPUT_BYTES, MAX_JSON_DEPTH, load_str};
pub use model::{
    Animatable, Asset, AssetKind, Clip, Color, Composition, CompositionRef, Easing, Ellipse,
    FORMAT_VERSION, Group, Image, Keyframe, Node, NodeContent, Path, PathCommand, Project, Rect,
    Repeat, RoundedRect, Size, Stroke, Text, TimeInterval, Transform, Vec2,
};
pub use save::{SaveError, to_canonical_string};
pub use schema::{json_schema, json_schema_string};
