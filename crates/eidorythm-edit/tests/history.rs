//! In-memory undo and redo restore exact projects.

mod common;

use common::{canonical, op, sample};
use eidorythm_edit::{EditBatch, EditHistory};
use eidorythm_scene::ErrorCode;
use serde_json::json;

fn rename(text: &str) -> EditBatch {
    EditBatch::new(vec![op(
        json!({"op": "update_text", "node_id": "card_title", "text": text}),
    )])
}

fn restructure() -> EditBatch {
    EditBatch::new(vec![
        op(json!({"op": "delete_node", "node_id": "badge"})),
        op(json!({"op": "move_node", "node_id": "card_logo", "parent": "main", "index": 0})),
        op(
            json!({"op": "insert_keyframe", "node_id": "card_title", "property": "opacity",
                  "time": "2", "value": 0.5, "easing": "linear"}),
        ),
    ])
}

#[test]
fn undo_and_redo_restore_exact_projects_across_batches() {
    let original = sample();
    let mut history = EditHistory::new(original.clone());

    let first = history.apply(&rename("First")).unwrap().clone();
    let second = history.apply(&restructure()).unwrap().clone();
    let third = history.apply(&rename("Third")).unwrap().clone();
    assert_eq!([first.revision, second.revision, third.revision], [1, 2, 3]);
    assert_eq!(history.undo_len(), 3);

    assert_eq!(history.undo().unwrap(), &second);
    assert_eq!(canonical(history.project()), canonical(&second));
    assert_eq!(history.undo().unwrap(), &first);
    assert_eq!(history.undo().unwrap(), &original);
    assert_eq!(canonical(history.project()), canonical(&original));
    assert_eq!(history.project().revision, 0);
    assert_eq!(history.redo_len(), 3);

    assert_eq!(history.redo().unwrap(), &first);
    assert_eq!(history.redo().unwrap(), &second);
    assert_eq!(canonical(history.project()), canonical(&second));
    assert_eq!(history.redo().unwrap(), &third);
    assert_eq!(canonical(history.project()), canonical(&third));
    assert_eq!(history.redo_len(), 0);
}

#[test]
fn a_new_edit_after_undo_clears_redo() {
    let original = sample();
    let mut history = EditHistory::new(original.clone());
    history.apply(&rename("First")).unwrap();
    let second = history.apply(&restructure()).unwrap().clone();
    history.undo().unwrap();
    assert_eq!(history.redo_len(), 1);

    let branched = history.apply(&rename("Branch")).unwrap().clone();
    assert_eq!(branched.revision, 2);
    assert_ne!(branched, second);
    assert_eq!(history.redo_len(), 0);
    let error = history.redo().unwrap_err();
    assert_eq!(error.code, ErrorCode::NothingToRedo);
    assert_eq!(history.project(), &branched);

    history.undo().unwrap();
    assert_eq!(history.undo().unwrap(), &original);
}

#[test]
fn undo_and_redo_on_empty_stacks_report_and_change_nothing() {
    let original = sample();
    let mut history = EditHistory::new(original.clone());
    let error = history.undo().unwrap_err();
    assert_eq!(error.code, ErrorCode::NothingToUndo);
    assert_eq!(error.path, "");
    let error = history.redo().unwrap_err();
    assert_eq!(error.code, ErrorCode::NothingToRedo);
    assert_eq!(history.project(), &original);

    history.apply(&rename("Once")).unwrap();
    history.undo().unwrap();
    assert_eq!(history.undo().unwrap_err().code, ErrorCode::NothingToUndo);
    assert_eq!(history.project(), &original);
}

#[test]
fn a_failed_apply_leaves_the_history_alone() {
    let mut history = EditHistory::new(sample());
    let first = history.apply(&rename("First")).unwrap().clone();
    history.undo().unwrap();
    let before = history.clone();

    let bad = EditBatch::new(vec![
        op(json!({"op": "update_text", "node_id": "card_title", "text": "ok"})),
        op(json!({"op": "delete_node", "node_id": "nobody"})),
    ]);
    let errors = history.apply(&bad).unwrap_err();
    assert_eq!(errors[0].path, "/operations/1");
    assert_eq!(history, before);
    assert_eq!(history.redo().unwrap(), &first);
    assert_eq!(history.into_project(), first);
}
