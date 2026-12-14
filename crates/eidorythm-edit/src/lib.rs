//! Structured editing of Eidorythm projects.
//!
//! Edits are data: an [`EditOperation`] is one typed change, such as
//! updating the text of a node, setting a property or inserting a keyframe,
//! that names nodes and assets by their stable id. Operations are grouped
//! into an [`EditBatch`], which is what gets applied, written to JSON and
//! read back.
//!
//! - [`apply_batch`] applies a batch atomically: every operation is checked
//!   against the project as left by the operations before it, the project is
//!   validated after each one, and either all of them apply and the project
//!   `revision` goes up by one, or nothing changes and every problem comes
//!   back as an [`eidorythm_scene::Diagnostic`] whose path is
//!   `/operations/<index>`. A batch with a `base_revision` applies only to
//!   that revision, and is rejected with `revision_conflict` otherwise.
//! - [`EditHistory`] keeps a project with in-memory undo and redo.
//! - [`parse_batch`] and [`batch_to_string`] read and write the JSON form,
//!   strictly: unknown operations and unknown members are rejected.
//! - [`edit_json_schema`] is the JSON Schema of the JSON form, generated from
//!   the types, for tools and agents that write edits.
//! - [`diff`] lists the structured differences between two projects, with
//!   nodes, assets and compositions matched by id.
//! - [`node_properties`] and [`properties_of`] list every property of a node
//!   that an edit operation addresses, with the operations that accept it
//!   and its current value. A listed [`PropertyName`] is exactly one that
//!   `set_property` accepts on that node.
//!
//! ```
//! use eidorythm_edit::{EditHistory, apply_batch, parse_batch};
//! use eidorythm_scene::{NodeContent, Project};
//!
//! let batch = parse_batch(
//!     r#"{
//!         "base_revision": 0,
//!         "operations": [
//!             {"op": "update_text", "node_id": "title", "text": "Edited"},
//!             {"op": "set_property", "node_id": "title", "property": "opacity",
//!              "value": {"static": 0.5}}
//!         ]
//!     }"#,
//! )
//! .map_err(|errors| errors[0].clone())?;
//!
//! let project = Project::starter();
//! let edited = apply_batch(&project, &batch).map_err(|errors| errors[0].clone())?;
//! assert_eq!(edited.revision, 1);
//! let NodeContent::Text(text) = &edited.compositions[0].nodes[1].content else {
//!     unreachable!("the starter title is a text node");
//! };
//! assert_eq!(text.text, "Edited");
//!
//! let mut history = EditHistory::new(project.clone());
//! history.apply(&batch).map_err(|errors| errors[0].clone())?;
//! assert_eq!(history.undo()?, &project);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod apply;
mod batch;
mod catalogue;
mod diff;
mod history;
mod operation;
mod property;
mod schema;

pub use apply::apply_batch;
pub use batch::{EditBatch, batch_to_string, parse_batch};
pub use catalogue::{
    NodeField, PropertyEntry, PropertyKey, ValueType, node_properties, properties_of,
};
pub use diff::{Change, ChangeKind, diff};
pub use eidorythm_scene::PropertyName;
pub use history::EditHistory;
pub use operation::EditOperation;
pub use schema::{edit_json_schema, edit_json_schema_string};
