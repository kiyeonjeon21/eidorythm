//! In-memory undo and redo over applied batches.

use eidorythm_scene::{Diagnostic, ErrorCode, Project};

use crate::apply::apply_batch;
use crate::batch::EditBatch;

/// A project together with the undo and redo history of the batches applied
/// to it.
///
/// Each history entry is a whole copy of the project as it was, so undo and
/// redo restore exactly the earlier project, revision included, and never
/// have to invert an operation. The cost is memory: the history holds one
/// full project per applied batch that has not been dropped, so it grows by
/// the size of the project with every [`EditHistory::apply`] and is released
/// only when redo entries are cleared by a new edit or the history is
/// dropped. For the project sizes the format allows this is a deliberate
/// trade of memory for exactness and simplicity; a long-running editor on
/// large projects should drop the history from time to time with
/// [`EditHistory::into_project`].
///
/// Undo restores the earlier revision number too, so after an undo and a new
/// edit two different projects can have had the same revision. The history
/// lives in memory only; it is not saved with the project.
#[derive(Clone, Debug, PartialEq)]
pub struct EditHistory {
    current: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl EditHistory {
    /// A history whose current project is `project`, with nothing to undo
    /// or redo.
    pub fn new(project: Project) -> Self {
        Self {
            current: project,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// The current project.
    pub fn project(&self) -> &Project {
        &self.current
    }

    /// Ends the history and returns the current project.
    pub fn into_project(self) -> Project {
        self.current
    }

    /// Applies a batch to the current project with [`apply_batch`], making
    /// the result current, recording the previous project for undo and
    /// clearing everything that could be redone.
    ///
    /// # Errors
    ///
    /// Returns the diagnostics of [`apply_batch`]; the history is then
    /// unchanged.
    pub fn apply(&mut self, batch: &EditBatch) -> Result<&Project, Vec<Diagnostic>> {
        let edited = apply_batch(&self.current, batch)?;
        self.undo.push(std::mem::replace(&mut self.current, edited));
        self.redo.clear();
        Ok(&self.current)
    }

    /// Returns to the project as it was before the last applied (or redone)
    /// batch.
    ///
    /// # Errors
    ///
    /// Returns a `nothing_to_undo` diagnostic, leaving the history unchanged,
    /// if no batch is left to undo.
    pub fn undo(&mut self) -> Result<&Project, Diagnostic> {
        let previous = self.undo.pop().ok_or_else(|| {
            Diagnostic::new(
                ErrorCode::NothingToUndo,
                "",
                "there is no applied batch to undo",
            )
        })?;
        self.redo
            .push(std::mem::replace(&mut self.current, previous));
        Ok(&self.current)
    }

    /// Applies again the last undone batch, restoring exactly the project it
    /// produced.
    ///
    /// # Errors
    ///
    /// Returns a `nothing_to_redo` diagnostic, leaving the history unchanged,
    /// if no undone batch is left to redo.
    pub fn redo(&mut self) -> Result<&Project, Diagnostic> {
        let next = self.redo.pop().ok_or_else(|| {
            Diagnostic::new(
                ErrorCode::NothingToRedo,
                "",
                "there is no undone batch to redo",
            )
        })?;
        self.undo.push(std::mem::replace(&mut self.current, next));
        Ok(&self.current)
    }

    /// How many batches can be undone.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// How many batches can be redone.
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}
