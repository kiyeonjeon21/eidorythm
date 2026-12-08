//! Applying structured edits to a project in place.

use eidorythm_edit::{Change, EditBatch, apply_batch, diff, parse_batch};
use eidorythm_scene::{Diagnostic, Project};

/// Applies `batch` to `project` atomically and returns what changed.
///
/// This is [`eidorythm_edit::apply_batch`]: every operation is checked and
/// the project validated after each one, and the `revision` goes up by one.
/// On success `project` is replaced by the edited project and the changes
/// are [`eidorythm_edit::diff`] from the old project to the new one, the
/// revision entry included.
///
/// # Errors
///
/// Returns the diagnostics of [`eidorythm_edit::apply_batch`], with paths
/// `/operations/<index>` for an operation that cannot apply and code
/// `revision_conflict` for a batch written against another revision. The
/// project is then left unchanged.
pub fn apply_edits(
    project: &mut Project,
    batch: &EditBatch,
) -> Result<Vec<Change>, Vec<Diagnostic>> {
    let edited = apply_batch(project, batch)?;
    let changes = diff(project, &edited);
    *project = edited;
    Ok(changes)
}

/// Reads an edit batch from its JSON text and applies it with
/// [`apply_edits`].
///
/// # Errors
///
/// Returns the diagnostic of [`eidorythm_edit::parse_batch`] for text that
/// is not an edit batch (`invalid_json`, `invalid_edit` or
/// `limit_input_size`), and otherwise the errors of [`apply_edits`]. The
/// project is left unchanged in every case.
pub fn apply_patch_str(project: &mut Project, patch: &str) -> Result<Vec<Change>, Vec<Diagnostic>> {
    let batch = parse_batch(patch)?;
    apply_edits(project, &batch)
}
