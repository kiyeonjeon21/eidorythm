//! Evaluation of `.eido` projects at an exact point in time.
//!
//! [`evaluate`] takes a [`Project`](eidorythm_scene::Project), the id of one
//! of its compositions and a [`Timestamp`](eidorythm_time::Timestamp), and
//! returns an [`EvaluatedScene`]: every node of the composition, including
//! the content of nested compositions, flattened into one back-to-front list
//! with its resolved property values, world transform, accumulated opacity
//! and visibility at that time.
//!
//! Evaluation is a pure function of its inputs.
//! It keeps no state, cache, clock or random source, so the same project,
//! composition and time always give the same scene, in any order and on any
//! thread.
//!
//! Time stays exact: local times, offsets, repetition, visibility and the
//! composition range are computed with checked rational arithmetic, and the
//! only floating point value derived from time is the interpolation parameter
//! between two keyframes.
//! The rules are described in `docs/TEMPORAL_MODEL.md`.
//!
//! Evaluation never panics: a missing composition, a time outside the
//! composition, an exact time that overflows and a non-finite result are
//! [`EvalError`]s.
//!
//! ```
//! use eidorythm_eval::evaluate;
//! use eidorythm_scene::Project;
//! use eidorythm_time::{Rational, Timestamp};
//!
//! // The starter title fades in from opacity 0 at 0 s to 1 at 1 s.
//! let project = Project::starter();
//! let scene = evaluate(&project, "main", Timestamp::new(Rational::new(1, 4)?))?;
//! let title = scene.nodes.iter().find(|node| node.id == "title").ok_or("no title")?;
//! assert_eq!(title.opacity, 0.25);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod easing;
mod error;
mod evaluate;
mod interpolate;
mod scene;
mod timing;

pub use error::EvalError;
pub use evaluate::evaluate;
pub use scene::{
    EvaluatedContent, EvaluatedImage, EvaluatedInstance, EvaluatedNode, EvaluatedPath,
    EvaluatedRoundedRect, EvaluatedScene, EvaluatedShape, EvaluatedStroke, EvaluatedText,
};
