//! The structured diff: matching by id, every kind of change, ordering and
//! determinism.

mod common;

use common::{applied, color, flagship, node, node_mut, op, sample, size, text_mut};
use eidorythm_edit::{Change, ChangeKind, EditBatch, apply_batch, diff, parse_batch};
use eidorythm_scene::{
    Animatable, AssetKind, Ellipse, Node, NodeContent, Rect, Stroke, Vec2, load_and_validate,
};
use eidorythm_time::Duration;
use serde_json::{Value, json};

fn change(kind: ChangeKind, path: &str, id: Option<&str>, before: Value, after: Value) -> Change {
    Change {
        kind,
        path: path.to_owned(),
        id: id.map(str::to_owned),
        before,
        after,
    }
}

fn changed(path: &str, id: &str, before: Value, after: Value) -> Change {
    change(ChangeKind::Changed, path, Some(id), before, after)
}

fn revision(before: u64, after: u64) -> Change {
    change(
        ChangeKind::Changed,
        "/revision",
        None,
        json!(before),
        json!(after),
    )
}

fn value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap()
}

#[test]
fn identical_projects_have_no_changes() {
    assert_eq!(diff(&sample(), &sample()), Vec::new());
    let flagship = flagship();
    assert_eq!(diff(&flagship, &flagship.clone()), Vec::new());
}

#[test]
fn one_property_change_is_one_entry_with_the_whole_values() {
    let before = sample();
    let mut after = before.clone();
    node_mut(&mut after, "badge").transform.position = Animatable::Static(Vec2 { x: 5.0, y: 7.5 });
    assert_eq!(
        diff(&before, &after),
        vec![changed(
            "/compositions/0/nodes/2/transform/position",
            "badge",
            json!({"static": {"x": 0.0, "y": 0.0}}),
            json!({"static": {"x": 5.0, "y": 7.5}}),
        )]
    );
}

#[test]
fn several_properties_are_listed_one_by_one_in_document_order() {
    let before = sample();
    let mut after = before.clone();
    let title = node_mut(&mut after, "card_title");
    title.time_offset = Duration::from_secs(1);
    title.opacity = Animatable::Static(0.5);
    text_mut(&mut after, "card_title").text = "New".to_owned();
    let changes = diff(&before, &after);
    let paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/compositions/0/nodes/1/content/children/1/opacity",
            "/compositions/0/nodes/1/content/children/1/time_offset",
            "/compositions/0/nodes/1/content/children/1/content/text",
        ]
    );
    assert!(
        changes
            .iter()
            .all(|change| change.kind == ChangeKind::Changed
                && change.id.as_deref() == Some("card_title"))
    );
    assert_eq!(changes[1].before, json!("0"));
    assert_eq!(changes[1].after, json!("1"));
    assert_eq!(changes[2].before, json!("Card"));
    assert_eq!(changes[2].after, json!("New"));
}

#[test]
fn a_name_set_changed_or_cleared_is_one_entry_at_the_node_name() {
    let path = "/compositions/0/nodes/1/content/children/0/name";
    let unnamed = sample();
    let mut named = unnamed.clone();
    node_mut(&mut named, "card_box").name = Some("Card box".to_owned());
    let mut renamed = unnamed.clone();
    node_mut(&mut renamed, "card_box").name = Some("Bar 1 fill".to_owned());

    // Set: the unnamed side is `null`.
    assert_eq!(
        diff(&unnamed, &named),
        vec![changed(path, "card_box", Value::Null, json!("Card box"))]
    );
    // Change.
    assert_eq!(
        diff(&named, &renamed),
        vec![changed(
            path,
            "card_box",
            json!("Card box"),
            json!("Bar 1 fill")
        )]
    );
    // Clear.
    assert_eq!(
        diff(&renamed, &unnamed),
        vec![changed(path, "card_box", json!("Bar 1 fill"), Value::Null)]
    );
}

#[test]
fn a_name_change_comes_before_the_other_properties_of_its_node() {
    let before = sample();
    let mut after = before.clone();
    let title = node_mut(&mut after, "card_title");
    title.name = Some("Title".to_owned());
    title.transform.anchor = Animatable::Static(Vec2 { x: 1.0, y: 1.0 });
    title.opacity = Animatable::Static(0.5);
    text_mut(&mut after, "card_title").text = "New".to_owned();
    let changes = diff(&before, &after);
    let paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/compositions/0/nodes/1/content/children/1/name",
            "/compositions/0/nodes/1/content/children/1/transform/anchor",
            "/compositions/0/nodes/1/content/children/1/opacity",
            "/compositions/0/nodes/1/content/children/1/content/text",
        ]
    );
    assert_eq!(
        changes[0],
        changed(
            "/compositions/0/nodes/1/content/children/1/name",
            "card_title",
            Value::Null,
            json!("Title"),
        )
    );
}

#[test]
fn a_set_name_edit_diffs_as_the_revision_and_the_name() {
    let before = sample();
    let after = applied(
        &before,
        json!({"op": "set_name", "node_id": "inner_box", "name": "Inner box"}),
    );
    assert_eq!(
        diff(&before, &after),
        vec![
            revision(0, 1),
            changed(
                "/compositions/1/nodes/0/name",
                "inner_box",
                Value::Null,
                json!("Inner box"),
            ),
        ]
    );
}

#[test]
fn an_added_node_is_one_entry_with_the_whole_node() {
    let before = sample();
    let mut after = before.clone();
    let dot = Node::new(
        "new_dot",
        NodeContent::Ellipse(Ellipse {
            size: size(8.0, 8.0),
            fill: Some(Animatable::Static(color(0.0, 0.0, 1.0))),
            stroke: None,
        }),
    );
    after.compositions[0].nodes.insert(1, dot.clone());
    // Nothing else is reported: the siblings keep their relative order.
    assert_eq!(
        diff(&before, &after),
        vec![change(
            ChangeKind::Added,
            "/compositions/0/nodes/1",
            Some("new_dot"),
            Value::Null,
            value(&dot),
        )]
    );
}

#[test]
fn an_added_subtree_is_listed_only_at_its_root() {
    let before = sample();
    let edited = applied(
        &before,
        json!({"op": "create_node", "parent": "main", "index": 5, "node": {
            "id": "panel",
            "transform": {
                "anchor": {"static": {"x": 0.0, "y": 0.0}},
                "position": {"static": {"x": 0.0, "y": 0.0}},
                "scale": {"static": {"x": 1.0, "y": 1.0}},
                "rotation": {"static": 0.0}
            },
            "opacity": {"static": 1.0},
            "clip": null,
            "time_offset": "0",
            "repeat": null,
            "visibility": [],
            "content": {"kind": "group", "children": [{
                "id": "panel_box",
                "transform": {
                    "anchor": {"static": {"x": 0.0, "y": 0.0}},
                    "position": {"static": {"x": 0.0, "y": 0.0}},
                    "scale": {"static": {"x": 1.0, "y": 1.0}},
                    "rotation": {"static": 0.0}
                },
                "opacity": {"static": 1.0},
                "clip": null,
                "time_offset": "0",
                "repeat": null,
                "visibility": [],
                "content": {"kind": "rect", "size": {"static": {"width": 4.0, "height": 4.0}},
                            "fill": null, "stroke": null}
            }]}
        }}),
    );
    let changes = diff(&before, &edited);
    assert_eq!(changes.len(), 2, "{changes:#?}");
    assert_eq!(changes[0], revision(0, 1));
    assert_eq!(changes[1].kind, ChangeKind::Added);
    assert_eq!(changes[1].path, "/compositions/0/nodes/5");
    assert_eq!(changes[1].id.as_deref(), Some("panel"));
    assert_eq!(changes[1].after, value(node(&edited, "panel")));
}

#[test]
fn a_removed_node_is_one_entry_with_the_whole_node_at_its_old_path() {
    let before = sample();
    let after = applied(&before, json!({"op": "delete_node", "node_id": "card"}));
    // The removed group's children are part of its value, not listed again.
    assert_eq!(
        diff(&before, &after),
        vec![
            revision(0, 1),
            change(
                ChangeKind::Removed,
                "/compositions/0/nodes/1",
                Some("card"),
                value(node(&before, "card")),
                Value::Null,
            ),
        ]
    );
}

#[test]
fn reordering_one_layer_reports_only_that_layer() {
    let before = sample();
    let after = applied(
        &before,
        json!({"op": "reorder_layer", "node_id": "instance", "index": 0}),
    );
    assert_eq!(
        diff(&before, &after),
        vec![
            revision(0, 1),
            change(
                ChangeKind::Reordered,
                "/compositions/0/nodes/0",
                Some("instance"),
                json!({"parent": "main", "index": 4}),
                json!({"parent": "main", "index": 0}),
            ),
        ]
    );
}

#[test]
fn a_swap_reports_one_of_the_two_nodes() {
    let before = sample();
    let mut after = before.clone();
    after.compositions[0].nodes.swap(2, 3);
    let changes = diff(&before, &after);
    assert_eq!(changes.len(), 1, "{changes:#?}");
    assert_eq!(changes[0].kind, ChangeKind::Reordered);
}

#[test]
fn a_node_moved_between_parents_is_matched_by_id() {
    let before = sample();
    let after = applied(
        &before,
        json!({"op": "move_node", "node_id": "card_dot", "parent": "inner", "index": 0}),
    );
    assert_eq!(
        diff(&before, &after),
        vec![
            revision(0, 1),
            change(
                ChangeKind::Moved,
                "/compositions/1/nodes/0",
                Some("card_dot"),
                json!({"parent": "card_extras", "index": 0}),
                json!({"parent": "inner", "index": 0}),
            ),
        ]
    );
}

#[test]
fn a_moved_node_also_lists_its_property_changes() {
    let before = sample();
    let mut after = applied(
        &before,
        json!({"op": "move_node", "node_id": "badge", "parent": "card", "index": 4}),
    );
    node_mut(&mut after, "badge").opacity = Animatable::Static(0.25);
    let changes = diff(&before, &after);
    assert_eq!(changes.len(), 3, "{changes:#?}");
    assert_eq!(changes[1].kind, ChangeKind::Moved);
    assert_eq!(
        changes[1].path,
        "/compositions/0/nodes/1/content/children/4"
    );
    assert_eq!(
        changes[2],
        changed(
            "/compositions/0/nodes/1/content/children/4/opacity",
            "badge",
            json!({"static": 1.0}),
            json!({"static": 0.25}),
        )
    );
}

#[test]
fn asset_changes_are_matched_by_id() {
    let before = sample();
    let mut after = before.clone();
    after.assets[1].path = "assets/other.png".to_owned();
    after.assets.remove(2);
    after.assets.push(eidorythm_scene::Asset {
        id: "photo".to_owned(),
        kind: AssetKind::Image,
        path: "assets/photo.png".to_owned(),
    });
    assert_eq!(
        diff(&before, &after),
        vec![
            changed(
                "/assets/1/path",
                "logo_alt",
                json!("assets/logo_alt.png"),
                json!("assets/other.png"),
            ),
            change(
                ChangeKind::Added,
                "/assets/2",
                Some("photo"),
                Value::Null,
                json!({"id": "photo", "kind": "image", "path": "assets/photo.png"}),
            ),
            change(
                ChangeKind::Removed,
                "/assets/2",
                Some("brand"),
                json!({"id": "brand", "kind": "font", "path": "fonts/brand.ttf"}),
                Value::Null,
            ),
        ]
    );
}

#[test]
fn replace_asset_through_an_edit_is_one_asset_field() {
    let before = sample();
    let after = applied(
        &before,
        json!({"op": "replace_asset", "asset_id": "logo", "path": "assets/new_logo.png"}),
    );
    assert_eq!(
        diff(&before, &after),
        vec![
            revision(0, 1),
            changed(
                "/assets/0/path",
                "logo",
                json!("assets/logo.png"),
                json!("assets/new_logo.png"),
            ),
        ]
    );
}

#[test]
fn a_revision_only_change_is_one_entry_without_an_id() {
    let before = sample();
    let mut after = before.clone();
    after.revision = 7;
    let changes = diff(&before, &after);
    assert_eq!(changes, vec![revision(0, 7)]);
    assert_eq!(changes[0].id, None);
}

#[test]
fn a_version_change_comes_first() {
    let before = sample();
    let mut after = before.clone();
    after.version = 2;
    after.revision = 1;
    assert_eq!(
        diff(&before, &after),
        vec![
            change(ChangeKind::Changed, "/version", None, json!(1), json!(2)),
            revision(0, 1),
        ]
    );
}

#[test]
fn composition_fields_and_compositions_are_matched_by_id() {
    let before = sample();
    let mut after = before.clone();
    after.compositions[1].width = 300;
    after.compositions.swap(0, 1);
    let changes = diff(&before, &after);
    assert_eq!(
        changes,
        vec![
            change(
                ChangeKind::Reordered,
                "/compositions/0",
                Some("inner"),
                json!({"index": 1}),
                json!({"index": 0}),
            ),
            changed("/compositions/0/width", "inner", json!(200), json!(300)),
        ]
    );
}

#[test]
fn an_added_and_a_removed_composition_carry_their_nodes() {
    let before = sample();
    let mut after = before.clone();
    let mut extra = after.compositions[1].clone();
    extra.id = "extra".to_owned();
    extra.nodes[0].id = "extra_box".to_owned();
    after.compositions.push(extra);
    after.compositions.remove(1);
    // `instance` pointed at `inner`, so point it at the new composition.
    match &mut node_mut(&mut after, "instance").content {
        NodeContent::Composition(reference) => reference.composition = "extra".to_owned(),
        _ => unreachable!(),
    }
    let changes = diff(&before, &after);
    let summary: Vec<(ChangeKind, &str, Option<&str>)> = changes
        .iter()
        .map(|change| (change.kind, change.path.as_str(), change.id.as_deref()))
        .collect();
    assert_eq!(
        summary,
        [
            (
                ChangeKind::Changed,
                "/compositions/0/nodes/4/content/composition",
                Some("instance")
            ),
            (ChangeKind::Added, "/compositions/1", Some("extra")),
            (ChangeKind::Removed, "/compositions/1", Some("inner")),
        ]
    );
}

#[test]
fn a_stroke_on_both_sides_is_compared_by_member() {
    let before = sample();
    let mut after = before.clone();
    match &mut node_mut(&mut after, "card_box").content {
        NodeContent::RoundedRect(rect) => {
            rect.stroke.as_mut().unwrap().width = Animatable::Static(4.0);
        }
        _ => unreachable!(),
    }
    match &mut node_mut(&mut after, "badge").content {
        NodeContent::Ellipse(ellipse) => {
            ellipse.stroke = Some(Stroke {
                color: Animatable::Static(color(0.0, 0.0, 0.0)),
                width: Animatable::Static(1.0),
            });
        }
        _ => unreachable!(),
    }
    let paths: Vec<String> = diff(&before, &after)
        .into_iter()
        .map(|change| change.path)
        .collect();
    assert_eq!(
        paths,
        [
            "/compositions/0/nodes/1/content/children/0/content/stroke/width",
            "/compositions/0/nodes/2/content/stroke",
        ]
    );
}

#[test]
fn a_changed_node_kind_is_one_content_entry() {
    let before = sample();
    let mut after = before.clone();
    node_mut(&mut after, "badge").content = NodeContent::Rect(Rect {
        size: size(40.0, 40.0),
        fill: None,
        stroke: None,
    });
    let changes = diff(&before, &after);
    assert_eq!(changes.len(), 1, "{changes:#?}");
    assert_eq!(changes[0].path, "/compositions/0/nodes/2/content");
    assert_eq!(changes[0].before["kind"], json!("ellipse"));
    assert_eq!(changes[0].after["kind"], json!("rect"));
}

#[test]
fn a_diff_of_an_applied_batch_lists_exactly_the_edited_property_and_the_revision() {
    let before = sample();
    let batch = EditBatch::new(vec![op(json!({
        "op": "set_property",
        "node_id": "card_title",
        "property": "opacity",
        "value": {"static": 0.5}
    }))]);
    let after = apply_batch(&before, &batch).unwrap();
    assert_eq!(
        diff(&before, &after),
        vec![
            revision(0, 1),
            changed(
                "/compositions/0/nodes/1/content/children/1/opacity",
                "card_title",
                value(&node(&before, "card_title").opacity),
                json!({"static": 0.5}),
            ),
        ]
    );
}

#[test]
fn the_sample_edit_on_the_flagship_is_one_text_change_and_the_revision() {
    let text = std::fs::read_to_string(common::example_path("flagship-edit.json")).unwrap();
    let batch = parse_batch(&text).unwrap();
    let before = flagship();
    let after = apply_batch(&before, &batch).unwrap();
    let changes = diff(&before, &after);
    assert_eq!(changes.len(), 2, "{changes:#?}");
    assert_eq!(changes[0], revision(before.revision, before.revision + 1));
    assert_eq!(changes[1].kind, ChangeKind::Changed);
    assert_eq!(changes[1].id.as_deref(), Some("intro_title_1"));
    assert!(changes[1].path.ends_with("/content/text"), "{changes:#?}");
    assert_eq!(changes[1].after, json!("Every edit,"));
}

#[test]
fn the_json_form_is_ordered_and_identical_on_repeat() {
    let before = flagship();
    let mut after = before.clone();
    after.revision += 1;
    after.compositions[0].nodes.reverse();
    after.assets.reverse();
    let first = serde_json::to_string_pretty(&diff(&before, &after)).unwrap();
    for _ in 0..3 {
        assert_eq!(
            serde_json::to_string_pretty(&diff(&before, &after)).unwrap(),
            first
        );
    }
    let change = serde_json::to_string(&diff(&sample(), &{
        let mut after = sample();
        after.revision = 1;
        after
    }))
    .unwrap();
    assert_eq!(
        change,
        r#"[{"kind":"changed","path":"/revision","id":null,"before":0,"after":1}]"#
    );
    let read: Vec<Change> = serde_json::from_str(&first).unwrap();
    assert_eq!(read, diff(&before, &after));
}

#[test]
fn numbers_keep_their_exact_value() {
    let before = sample();
    let mut after = before.clone();
    let precise = 0.1 + 0.2;
    node_mut(&mut after, "badge").opacity = Animatable::Static(precise);
    let text = serde_json::to_string(&diff(&before, &after)).unwrap();
    let read: Vec<Change> = serde_json::from_str(&text).unwrap();
    assert_eq!(read[0].after["static"].as_f64(), Some(precise));
}

#[test]
fn diffing_a_loaded_copy_is_empty() {
    let project = flagship();
    let text = eidorythm_scene::to_canonical_string(&project).unwrap();
    let copy = load_and_validate(&text).unwrap();
    assert!(diff(&project, &copy).is_empty());
}

#[test]
fn a_node_wrapped_in_a_new_group_is_moved_and_the_group_added() {
    let before = sample();
    let mut after = before.clone();
    let badge = after.compositions[0].nodes.remove(2);
    let wrapper = Node::new(
        "wrapper",
        NodeContent::Group(eidorythm_scene::Group {
            children: vec![badge],
        }),
    );
    after.compositions[0].nodes.insert(2, wrapper);
    let removed_group = {
        let mut after = after.clone();
        after.compositions[0].nodes.remove(2);
        after
    };
    let summary = |changes: Vec<Change>| -> Vec<(ChangeKind, String, Option<String>)> {
        changes
            .into_iter()
            .map(|change| (change.kind, change.path, change.id))
            .collect()
    };
    assert_eq!(
        summary(diff(&before, &after)),
        [
            (
                ChangeKind::Added,
                "/compositions/0/nodes/2".to_owned(),
                Some("wrapper".to_owned())
            ),
            (
                ChangeKind::Moved,
                "/compositions/0/nodes/2/content/children/0".to_owned(),
                Some("badge".to_owned())
            ),
        ]
    );
    // Deleting the wrapper with the badge inside lists only the wrapper: the
    // badge is part of its removed value.
    assert_eq!(
        summary(diff(&after, &removed_group)),
        [(
            ChangeKind::Removed,
            "/compositions/0/nodes/2".to_owned(),
            Some("wrapper".to_owned())
        )]
    );
}
