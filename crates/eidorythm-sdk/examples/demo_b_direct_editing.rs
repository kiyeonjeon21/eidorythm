//! Demo B: direct editing with structured operations.
//!
//! Builds a project, renders it, then changes it with one atomic
//! [`EditBatch`] of typed `eidorythm-edit` operations (no rebuilding): it
//! moves and resizes a shape and recolors it, rewrites a headline and makes a
//! badge appear earlier. It renders the same time again and prints the
//! structured diff between the two versions, nodes matched by id.
//!
//! ```sh
//! cargo run -p eidorythm-sdk --example demo_b_direct_editing [output-dir]
//! ```
//!
//! Writes `before.png` and `after.png` (both at 1.5 s), `before.eido` and
//! `after.eido` to `target/demos/demo_b_direct_editing/`, or to the
//! directory given as the first argument.

mod common;

use eidorythm_sdk::{
    ChangeKind, Duration, EditBatch, EditOperation, FontWeight, FrameRate, NodeBuilder, Project,
    ProjectBuilder, PropertyName, TimeInterval, Timestamp, apply_edits, diff, rgb, rgba,
};
use serde_json::json;

use common::{Failure, at, cpu_backend, output_dir, render_png, save};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

fn main() -> Result<(), Failure> {
    let dir = output_dir()?;
    let mut backend = cpu_backend(WIDTH, HEIGHT)?;
    let time = at("1.5")?;

    let before = build()?;
    render_png(&before, time, &mut backend, &dir, "before.png")?;
    save(&before, &dir, "before.eido")?;

    // The edit: typed operations addressing nodes by their stable ids,
    // written against the project's current revision.
    let batch = EditBatch::with_base_revision(
        before.revision,
        vec![
            EditOperation::SetProperty {
                node_id: "shape".to_owned(),
                property: PropertyName::TransformPosition,
                value: json!({"static": {"x": 560.0, "y": 300.0}}),
            },
            EditOperation::SetProperty {
                node_id: "shape".to_owned(),
                property: PropertyName::ContentSize,
                value: json!({"static": {"width": 320.0, "height": 150.0}}),
            },
            EditOperation::SetProperty {
                node_id: "shape".to_owned(),
                property: PropertyName::ContentFill,
                value: json!({"static": {"r": 0.32, "g": 0.86, "b": 0.72, "a": 1.0}}),
            },
            EditOperation::UpdateText {
                node_id: "headline".to_owned(),
                text: "Edited, not rebuilt".to_owned(),
            },
            EditOperation::ModifyTimeRange {
                node_id: "badge".to_owned(),
                time_offset: None,
                visibility: Some(vec![TimeInterval {
                    start: at("0.5")?,
                    end: Timestamp::from_secs(3),
                }]),
                repeat: None,
            },
        ],
    );

    // Applied atomically: every operation is checked, the result is
    // validated, and the revision goes up by one, or nothing changes.
    let mut after = before.clone();
    apply_edits(&mut after, &batch)?;
    render_png(&after, time, &mut backend, &dir, "after.png")?;
    save(&after, &dir, "after.eido")?;

    println!(
        "revision {} -> {}, changes:",
        before.revision, after.revision
    );
    for change in diff(&before, &after) {
        let kind = match change.kind {
            ChangeKind::Added => "added",
            ChangeKind::Removed => "removed",
            ChangeKind::Moved => "moved",
            ChangeKind::Reordered => "reordered",
            ChangeKind::Changed => "changed",
        };
        let id = change.id.as_deref().unwrap_or("-");
        println!(
            "  {kind} {} [{id}]: {} -> {}",
            change.path, change.before, change.after
        );
    }
    Ok(())
}

/// A title card with a shape, a headline and a badge that shows from 2 s.
fn build() -> Result<Project, Failure> {
    let project = ProjectBuilder::new()
        .composition(
            "card",
            WIDTH,
            HEIGHT,
            FrameRate::FPS_30,
            Duration::from_secs(3),
        )
        .node(
            "card",
            NodeBuilder::rect("background", (f64::from(WIDTH), f64::from(HEIGHT)))
                .fill(rgb(0.95, 0.94, 0.91)),
        )
        .node(
            "card",
            NodeBuilder::rounded_rect("shape", (220.0, 220.0), 28.0)
                .position((640.0, 120.0))
                .fill(rgb(1.0, 0.45, 0.42)),
        )
        .node(
            "card",
            NodeBuilder::text("kicker", "STRUCTURED EDITING", 18.0)
                .position((80.0, 150.0))
                .font_weight(FontWeight::Semibold)
                .letter_spacing(2.0)
                .color(rgba(0.1, 0.11, 0.16, 0.55)),
        )
        .node(
            "card",
            NodeBuilder::text("headline", "Original draft", 60.0)
                .position((76.0, 186.0))
                .font_weight(FontWeight::Semibold)
                .color(rgb(0.1, 0.11, 0.16)),
        )
        .node(
            "card",
            NodeBuilder::group("badge")
                .position((80.0, 300.0))
                .visible(Timestamp::from_secs(2), Timestamp::from_secs(3))
                .child(
                    NodeBuilder::rounded_rect("badge_plate", (132.0, 40.0), 20.0)
                        .fill(rgb(0.49, 0.42, 1.0)),
                )
                .child(
                    NodeBuilder::text("badge_text", "Updated", 20.0)
                        .position((28.0, 8.0))
                        .font_weight(FontWeight::Semibold)
                        .color(rgb(1.0, 1.0, 1.0)),
                ),
        )
        .build()?;
    Ok(project)
}
