//! In-memory undo and redo restore exact projects.

mod common;

use common::{canonical, node, op, sample};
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

#[test]
fn undo_and_redo_restore_names_set_and_cleared_by_set_name() {
    let set_name = |name: Option<&str>| {
        EditBatch::new(vec![op(
            json!({"op": "set_name", "node_id": "card_box", "name": name}),
        )])
    };
    let original = sample();
    let mut history = EditHistory::new(original.clone());

    let named = history.apply(&set_name(Some("Card box"))).unwrap().clone();
    assert_eq!(node(&named, "card_box").name.as_deref(), Some("Card box"));
    let renamed = history
        .apply(&set_name(Some("Bar 1 fill")))
        .unwrap()
        .clone();
    let cleared = history.apply(&set_name(None)).unwrap().clone();
    assert_eq!(node(&cleared, "card_box").name, None);

    // Undo restores each previous name.
    assert_eq!(history.undo().unwrap(), &renamed);
    assert_eq!(
        node(history.project(), "card_box").name.as_deref(),
        Some("Bar 1 fill")
    );
    assert_eq!(history.undo().unwrap(), &named);
    assert_eq!(
        node(history.project(), "card_box").name.as_deref(),
        Some("Card box")
    );
    assert_eq!(history.undo().unwrap(), &original);
    assert_eq!(node(history.project(), "card_box").name, None);
    assert_eq!(canonical(history.project()), canonical(&original));

    // Redo reapplies them.
    assert_eq!(history.redo().unwrap(), &named);
    assert_eq!(history.redo().unwrap(), &renamed);
    assert_eq!(
        node(history.project(), "card_box").name.as_deref(),
        Some("Bar 1 fill")
    );
    assert_eq!(history.redo().unwrap(), &cleared);
    assert_eq!(node(history.project(), "card_box").name, None);
    assert_eq!(history.project().revision, 3);
}
