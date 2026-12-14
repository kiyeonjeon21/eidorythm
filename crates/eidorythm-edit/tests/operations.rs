//! Each of the twelve operations: at least one test that applies it and
//! asserts the whole resulting project, and at least one that shows an
//! invalid use is rejected.

mod common;

use common::{
    applied, children, color, has_node, ids, next, node, node_mut, rejected, sample, size, text_mut,
};
use eidorythm_scene::{
    Animatable, AssetKind, Easing, ErrorCode, Keyframe, MAX_NAME_LENGTH, Node, NodeContent,
    Project, Rect, Repeat, TimeInterval,
};
use eidorythm_time::{Duration, Rational, Timestamp};
use serde_json::{Value, json};

fn half() -> Timestamp {
    Timestamp::new(Rational::new(1, 2).unwrap())
}

fn small_rect(id: &str) -> Node {
    Node::new(
        id,
        NodeContent::Rect(Rect {
            size: size(10.0, 10.0),
            fill: Some(Animatable::Static(color(1.0, 1.0, 0.0))),
            stroke: None,
        }),
    )
}

/// Asserts a rejection is the single diagnostic `code` about `node_id`.
fn assert_one(errors: &[eidorythm_scene::Diagnostic], code: ErrorCode, node_id: &str) {
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].code, code, "{}", errors[0]);
    assert_eq!(errors[0].node_id.as_deref(), Some(node_id), "{}", errors[0]);
}

// create_node

#[test]
fn create_node_inserts_into_a_composition_at_an_index() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "create_node", "parent": "main", "index": 1, "node": small_rect("added")}),
    );
    let mut expected = next(&project);
    expected.compositions[0]
        .nodes
        .insert(1, small_rect("added"));
    assert_eq!(edited, expected);
    assert_eq!(
        ids(&edited.compositions[0].nodes),
        ["background", "added", "card", "badge", "arrow", "instance"]
    );
}

#[test]
fn create_node_appends_to_a_group() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "create_node", "parent": "card_extras", "index": 1, "node": small_rect("added")}),
    );
    let mut expected = next(&project);
    let NodeContent::Group(group) = &mut node_mut(&mut expected, "card_extras").content else {
        unreachable!()
    };
    group.children.push(small_rect("added"));
    assert_eq!(edited, expected);
}

#[test]
fn create_node_rejects_a_duplicate_id() {
    let errors = rejected(
        &sample(),
        json!({"op": "create_node", "parent": "main", "index": 0, "node": small_rect("badge")}),
    );
    assert_one(&errors, ErrorCode::DuplicateId, "badge");
    assert!(
        errors[0].message.contains("/compositions/0/nodes/"),
        "{}",
        errors[0]
    );
}

#[test]
fn create_node_rejects_a_bad_parent_or_index() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "create_node", "parent": "main", "index": 6, "node": small_rect("added")}),
    );
    assert_one(&errors, ErrorCode::InvalidTarget, "added");
    let errors = rejected(
        &project,
        json!({"op": "create_node", "parent": "badge", "index": 0, "node": small_rect("added")}),
    );
    assert_one(&errors, ErrorCode::WrongNodeKind, "added");
    assert!(
        errors[0]
            .message
            .contains("an ellipse node, not a group node")
    );
    let errors = rejected(
        &project,
        json!({"op": "create_node", "parent": "nowhere", "index": 0, "node": small_rect("added")}),
    );
    assert_one(&errors, ErrorCode::UnknownNode, "added");
}

#[test]
fn create_node_rejects_an_ambiguous_parent() {
    let mut project = sample();
    project.compositions[1].id = "card".to_owned();
    if let NodeContent::Composition(reference) = &mut node_mut(&mut project, "instance").content {
        reference.composition = "card".to_owned();
    }
    let errors = rejected(
        &project,
        json!({"op": "create_node", "parent": "card", "index": 0, "node": small_rect("added")}),
    );
    assert_one(&errors, ErrorCode::InvalidTarget, "added");
    assert!(errors[0].message.contains("ambiguous"));
}

// delete_node

#[test]
fn delete_node_removes_the_subtree() {
    let project = sample();
    let edited = applied(&project, json!({"op": "delete_node", "node_id": "card"}));
    let mut expected = next(&project);
    expected.compositions[0].nodes.remove(1);
    assert_eq!(edited, expected);
    for id in ["card", "card_box", "card_title", "card_extras", "card_dot"] {
        assert!(!has_node(&edited, id), "{id}");
    }
}

#[test]
fn delete_node_rejects_an_unknown_id() {
    let errors = rejected(&sample(), json!({"op": "delete_node", "node_id": "ghost"}));
    assert_one(&errors, ErrorCode::UnknownNode, "ghost");
}

// move_node

#[test]
fn move_node_reparents_within_and_across_compositions() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "move_node", "node_id": "card_title", "parent": "main", "index": 0}),
    );
    let mut expected = next(&project);
    let NodeContent::Group(card) = &mut expected.compositions[0].nodes[1].content else {
        unreachable!()
    };
    let title = card.children.remove(1);
    expected.compositions[0].nodes.insert(0, title);
    assert_eq!(edited, expected);

    let edited = applied(
        &project,
        json!({"op": "move_node", "node_id": "badge", "parent": "inner", "index": 1}),
    );
    let mut expected = next(&project);
    let badge = expected.compositions[0].nodes.remove(2);
    expected.compositions[1].nodes.push(badge);
    assert_eq!(edited, expected);
}

#[test]
fn move_node_index_counts_after_the_node_left() {
    let project = sample();
    // `card_box` leaves `card`, which then has three children; index 3
    // appends after `card_extras`.
    let edited = applied(
        &project,
        json!({"op": "move_node", "node_id": "card_box", "parent": "card", "index": 3}),
    );
    assert_eq!(
        ids(children(&edited, "card")),
        ["card_title", "card_logo", "card_extras", "card_box"]
    );
    let errors = rejected(
        &project,
        json!({"op": "move_node", "node_id": "card_box", "parent": "card", "index": 4}),
    );
    assert_one(&errors, ErrorCode::InvalidTarget, "card_box");
}

#[test]
fn move_node_rejects_moving_into_its_own_subtree() {
    let project = sample();
    for parent in ["card", "card_extras"] {
        let errors = rejected(
            &project,
            json!({"op": "move_node", "node_id": "card", "parent": parent, "index": 0}),
        );
        assert_one(&errors, ErrorCode::InvalidTarget, "card");
        assert!(errors[0].message.contains("own subtree"), "{}", errors[0]);
    }
}

// set_property

#[test]
fn set_property_replaces_a_value() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "set_property", "node_id": "badge", "property": "opacity", "value": {"static": 0.25}}),
    );
    let mut expected = next(&project);
    node_mut(&mut expected, "badge").opacity = Animatable::Static(0.25);
    assert_eq!(edited, expected);
}

#[test]
fn set_property_rejects_a_wrong_type_and_an_out_of_range_value() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "set_property", "node_id": "badge", "property": "opacity", "value": 0.25}),
    );
    assert_one(&errors, ErrorCode::InvalidValue, "badge");
    assert!(
        errors[0].message.contains("/compositions/0/nodes/2"),
        "{}",
        errors[0]
    );
    let errors = rejected(
        &project,
        json!({"op": "set_property", "node_id": "badge", "property": "opacity", "value": {"static": 2.0}}),
    );
    assert_one(&errors, ErrorCode::ValueOutOfRange, "badge");
    assert!(
        errors[0]
            .message
            .contains("/compositions/0/nodes/2/opacity/static"),
        "{}",
        errors[0]
    );
}

// set_keyframe

#[test]
fn set_keyframe_changes_value_and_easing() {
    let project = sample();
    let ease = Easing::CubicBezier {
        x1: 0.4,
        y1: 0.0,
        x2: 0.2,
        y2: 1.0,
    };
    let edited = applied(
        &project,
        json!({"op": "set_keyframe", "node_id": "card_title", "property": "opacity", "time": "1",
               "value": 0.75, "easing": ease}),
    );
    let mut expected = next(&project);
    let Animatable::Keyframes(keyframes) = &mut node_mut(&mut expected, "card_title").opacity
    else {
        unreachable!()
    };
    keyframes[1].value = 0.75;
    keyframes[1].easing = ease;
    assert_eq!(edited, expected);

    // Only the easing.
    let edited = applied(
        &project,
        json!({"op": "set_keyframe", "node_id": "card_title", "property": "opacity", "time": "0",
               "easing": "step"}),
    );
    let mut expected = next(&project);
    let Animatable::Keyframes(keyframes) = &mut node_mut(&mut expected, "card_title").opacity
    else {
        unreachable!()
    };
    keyframes[0].easing = Easing::Step;
    assert_eq!(edited, expected);
}

#[test]
fn set_keyframe_rejects_missing_keyframes_and_bad_values() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "set_keyframe", "node_id": "card_title", "property": "opacity", "time": "1/2", "value": 0.5}),
    );
    assert_one(&errors, ErrorCode::UnknownKeyframe, "card_title");
    let errors = rejected(
        &project,
        json!({"op": "set_keyframe", "node_id": "badge", "property": "opacity", "time": "0", "value": 0.5}),
    );
    assert_one(&errors, ErrorCode::UnknownKeyframe, "badge");
    assert!(errors[0].message.contains("static"));
    let errors = rejected(
        &project,
        json!({"op": "set_keyframe", "node_id": "card_title", "property": "opacity", "time": "0"}),
    );
    assert_one(&errors, ErrorCode::InvalidEdit, "card_title");
    let errors = rejected(
        &project,
        json!({"op": "set_keyframe", "node_id": "card_title", "property": "opacity", "time": "0", "value": "half"}),
    );
    assert_one(&errors, ErrorCode::InvalidValue, "card_title");
}

// insert_keyframe

#[test]
fn insert_keyframe_keeps_time_order() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "insert_keyframe", "node_id": "card_title", "property": "opacity", "time": "1/2",
               "value": 0.9, "easing": "step"}),
    );
    let mut expected = next(&project);
    let Animatable::Keyframes(keyframes) = &mut node_mut(&mut expected, "card_title").opacity
    else {
        unreachable!()
    };
    keyframes.insert(
        1,
        Keyframe {
            time: half(),
            value: 0.9,
            easing: Easing::Step,
        },
    );
    assert_eq!(edited, expected);
}

#[test]
fn insert_keyframe_converts_a_static_property() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "insert_keyframe", "node_id": "card_box", "property": "content.size", "time": "2",
               "value": {"width": 100.0, "height": 50.0}, "easing": "linear"}),
    );
    let mut expected = next(&project);
    let NodeContent::RoundedRect(rect) = &mut node_mut(&mut expected, "card_box").content else {
        unreachable!()
    };
    rect.size = Animatable::Keyframes(vec![Keyframe {
        time: Timestamp::from_secs(2),
        value: eidorythm_scene::Size {
            width: 100.0,
            height: 50.0,
        },
        easing: Easing::Linear,
    }]);
    assert_eq!(edited, expected);
}

#[test]
fn insert_keyframe_rejects_a_taken_time_and_a_non_animatable_property() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "insert_keyframe", "node_id": "card_title", "property": "opacity", "time": "1",
               "value": 0.5, "easing": "linear"}),
    );
    assert_one(&errors, ErrorCode::KeyframesDuplicateTime, "card_title");
    let errors = rejected(
        &project,
        json!({"op": "insert_keyframe", "node_id": "card_title", "property": "content.font_weight", "time": "1",
               "value": "regular", "easing": "linear"}),
    );
    assert_one(&errors, ErrorCode::UnknownProperty, "card_title");
    let errors = rejected(
        &project,
        json!({"op": "insert_keyframe", "node_id": "badge", "property": "content.fill", "time": "1",
               "value": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "easing": "linear"}),
    );
    assert_one(&errors, ErrorCode::UnknownProperty, "badge");
    assert!(errors[0].message.contains("fill is null"));
}

// remove_keyframe

#[test]
fn remove_keyframe_removes_one_keyframe() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "remove_keyframe", "node_id": "card_title", "property": "opacity", "time": "0"}),
    );
    let mut expected = next(&project);
    let Animatable::Keyframes(keyframes) = &mut node_mut(&mut expected, "card_title").opacity
    else {
        unreachable!()
    };
    keyframes.remove(0);
    assert_eq!(edited, expected);
}

#[test]
fn remove_keyframe_rejects_an_unknown_time_and_the_last_keyframe() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "remove_keyframe", "node_id": "card_title", "property": "opacity", "time": "3"}),
    );
    assert_one(&errors, ErrorCode::UnknownKeyframe, "card_title");

    let once = applied(
        &project,
        json!({"op": "remove_keyframe", "node_id": "card_title", "property": "opacity", "time": "0"}),
    );
    let errors = rejected(
        &once,
        json!({"op": "remove_keyframe", "node_id": "card_title", "property": "opacity", "time": "1"}),
    );
    assert_one(&errors, ErrorCode::EmptyKeyframes, "card_title");
}

// reorder_layer

#[test]
fn reorder_layer_moves_a_node_among_its_siblings() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "reorder_layer", "node_id": "background", "index": 4}),
    );
    let mut expected = next(&project);
    let background = expected.compositions[0].nodes.remove(0);
    expected.compositions[0].nodes.push(background);
    assert_eq!(edited, expected);
    assert_eq!(
        ids(&edited.compositions[0].nodes),
        ["card", "badge", "arrow", "instance", "background"]
    );
}

#[test]
fn reorder_layer_rejects_an_index_past_the_siblings() {
    let errors = rejected(
        &sample(),
        json!({"op": "reorder_layer", "node_id": "card_dot", "index": 1}),
    );
    assert_one(&errors, ErrorCode::InvalidTarget, "card_dot");
}

// replace_asset

#[test]
fn replace_asset_repoints_an_asset() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "replace_asset", "asset_id": "logo", "path": "assets/new_logo.png"}),
    );
    let mut expected = next(&project);
    expected.assets[0].path = "assets/new_logo.png".to_owned();
    assert_eq!(edited, expected);
}

#[test]
fn replace_asset_points_a_node_at_another_asset() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "replace_asset", "asset_id": "logo_alt", "node_id": "card_logo"}),
    );
    let mut expected = next(&project);
    let NodeContent::Image(image) = &mut node_mut(&mut expected, "card_logo").content else {
        unreachable!()
    };
    image.asset = "logo_alt".to_owned();
    assert_eq!(edited, expected);

    // A text node takes a font asset, which needs the regular weight.
    let regular = applied(
        &project,
        json!({"op": "set_property", "node_id": "card_title", "property": "content.font_weight", "value": "regular"}),
    );
    let edited = applied(
        &regular,
        json!({"op": "replace_asset", "asset_id": "brand", "node_id": "card_title"}),
    );
    let mut expected = next(&regular);
    text_mut(&mut expected, "card_title").font = Some("brand".to_owned());
    assert_eq!(edited, expected);
}

#[test]
fn replace_asset_rejects_bad_uses() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "replace_asset", "asset_id": "missing", "path": "assets/x.png"}),
    );
    assert_one(&errors, ErrorCode::UnknownAsset, "missing");
    // `card_logo` uses `logo` as an image, so it cannot become a font.
    let errors = rejected(
        &project,
        json!({"op": "replace_asset", "asset_id": "logo", "path": "fonts/logo.ttf", "kind": "font"}),
    );
    assert_one(&errors, ErrorCode::DanglingAssetReference, "card_logo");
    let errors = rejected(
        &project,
        json!({"op": "replace_asset", "asset_id": "logo", "path": "../logo.png"}),
    );
    assert_one(&errors, ErrorCode::AssetPathEscapesProject, "logo");
    let errors = rejected(
        &project,
        json!({"op": "replace_asset", "asset_id": "logo_alt", "node_id": "badge"}),
    );
    assert_one(&errors, ErrorCode::WrongNodeKind, "badge");
    let errors = rejected(
        &project,
        json!({"op": "replace_asset", "asset_id": "brand", "node_id": "card_logo"}),
    );
    assert_one(&errors, ErrorCode::DanglingAssetReference, "card_logo");
    let errors = rejected(
        &project,
        json!({"op": "replace_asset", "asset_id": "logo", "path": "a.png", "node_id": "card_logo"}),
    );
    assert_one(&errors, ErrorCode::InvalidEdit, "card_logo");
    let errors = rejected(&project, json!({"op": "replace_asset", "asset_id": "logo"}));
    assert_one(&errors, ErrorCode::InvalidEdit, "logo");
}

#[test]
fn replace_asset_can_change_the_kind_of_an_unused_asset() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "replace_asset", "asset_id": "logo_alt", "path": "fonts/alt.ttf", "kind": "font"}),
    );
    let mut expected = next(&project);
    expected.assets[1].path = "fonts/alt.ttf".to_owned();
    expected.assets[1].kind = AssetKind::Font;
    assert_eq!(edited, expected);
}

// update_text

#[test]
fn update_text_sets_the_string() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "update_text", "node_id": "card_title", "text": "Hello"}),
    );
    let mut expected = next(&project);
    text_mut(&mut expected, "card_title").text = "Hello".to_owned();
    assert_eq!(edited, expected);
}

#[test]
fn update_text_rejects_other_kinds_and_unknown_ids() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "update_text", "node_id": "card_box", "text": "Hello"}),
    );
    assert_one(&errors, ErrorCode::WrongNodeKind, "card_box");
    assert!(
        errors[0]
            .message
            .contains("/compositions/0/nodes/1/content/children/0"),
        "{}",
        errors[0]
    );
    let errors = rejected(
        &project,
        json!({"op": "update_text", "node_id": "nobody", "text": "Hello"}),
    );
    assert_one(&errors, ErrorCode::UnknownNode, "nobody");
}

// modify_time_range

#[test]
fn modify_time_range_sets_the_given_members() {
    let project = sample();
    let edited = applied(
        &project,
        json!({"op": "modify_time_range", "node_id": "badge", "time_offset": "1/2",
               "visibility": [{"start": "1", "end": "3"}], "repeat": {"period": "1", "count": 2}}),
    );
    let mut expected = next(&project);
    let badge = node_mut(&mut expected, "badge");
    badge.time_offset = Duration::new(Rational::new(1, 2).unwrap());
    badge.visibility = vec![TimeInterval {
        start: Timestamp::from_secs(1),
        end: Timestamp::from_secs(3),
    }];
    badge.repeat = Some(Repeat {
        period: Duration::from_secs(1),
        count: 2,
    });
    assert_eq!(edited, expected);

    // Only `repeat`, removed with `null`; the rest is kept.
    let cleared = applied(
        &edited,
        json!({"op": "modify_time_range", "node_id": "badge", "repeat": null}),
    );
    let mut expected = next(&edited);
    node_mut(&mut expected, "badge").repeat = None;
    assert_eq!(cleared, expected);
}

#[test]
fn modify_time_range_rejects_nothing_to_change_and_empty_intervals() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "modify_time_range", "node_id": "badge"}),
    );
    assert_one(&errors, ErrorCode::InvalidEdit, "badge");
    let errors = rejected(
        &project,
        json!({"op": "modify_time_range", "node_id": "badge", "visibility": [{"start": "2", "end": "2"}]}),
    );
    assert_one(&errors, ErrorCode::ValueOutOfRange, "badge");
}

// set_name

#[test]
fn set_name_sets_and_clears_the_name() {
    let project = sample();
    let named = applied(
        &project,
        json!({"op": "set_name", "node_id": "card_title", "name": "Card title"}),
    );
    // Only the name changes: the id and every other field are kept.
    let mut expected = next(&project);
    node_mut(&mut expected, "card_title").name = Some("Card title".to_owned());
    assert_eq!(named, expected);
    assert_eq!(named.revision, project.revision + 1);
    let node_after = node(&named, "card_title");
    assert_eq!(node_after.id, "card_title");
    assert_eq!(
        Node {
            name: None,
            ..node_after.clone()
        },
        *node(&project, "card_title")
    );

    // Another name replaces it.
    let renamed = applied(
        &named,
        json!({"op": "set_name", "node_id": "card_title", "name": "Bar 1 fill"}),
    );
    let mut expected = next(&named);
    node_mut(&mut expected, "card_title").name = Some("Bar 1 fill".to_owned());
    assert_eq!(renamed, expected);

    // `null` clears it, giving back the original node.
    let cleared = applied(
        &renamed,
        json!({"op": "set_name", "node_id": "card_title", "name": null}),
    );
    let mut expected = next(&renamed);
    node_mut(&mut expected, "card_title").name = None;
    assert_eq!(cleared, expected);
    assert_eq!(node(&cleared, "card_title"), node(&project, "card_title"));
    assert_eq!(cleared.revision, project.revision + 3);
}

#[test]
fn set_name_to_the_current_name_still_applies() {
    let project = sample();
    let named = applied(
        &project,
        json!({"op": "set_name", "node_id": "badge", "name": "Badge"}),
    );
    let again = applied(
        &named,
        json!({"op": "set_name", "node_id": "badge", "name": "Badge"}),
    );
    assert_eq!(again, next(&named));
    // Clearing a node that has no name also applies.
    let cleared = applied(
        &project,
        json!({"op": "set_name", "node_id": "background", "name": null}),
    );
    assert_eq!(cleared, next(&project));
}

#[test]
fn set_name_accepts_names_any_node_may_have() {
    let project = sample();
    let longest = "n".repeat(MAX_NAME_LENGTH);
    for name in [
        "Bar 1 fill",
        "Titel \u{e4}\u{f6}\u{fc} \u{c81c}\u{baa9}",
        "card_box",
        longest.as_str(),
    ] {
        let edited = applied(
            &project,
            json!({"op": "set_name", "node_id": "inner_box", "name": name}),
        );
        assert_eq!(node(&edited, "inner_box").name.as_deref(), Some(name));
    }
    // Two nodes may share a name.
    let first = applied(
        &project,
        json!({"op": "set_name", "node_id": "badge", "name": "Shared"}),
    );
    let both = applied(
        &first,
        json!({"op": "set_name", "node_id": "arrow", "name": "Shared"}),
    );
    assert_eq!(node(&both, "arrow").name, node(&both, "badge").name);
}

#[test]
fn set_name_rejects_an_unknown_node() {
    let project = sample();
    let errors = rejected(
        &project,
        json!({"op": "set_name", "node_id": "nobody", "name": "Nobody"}),
    );
    assert_one(&errors, ErrorCode::UnknownNode, "nobody");
    assert_eq!(project, sample());
}

#[test]
fn set_name_rejects_an_invalid_name() {
    let project = sample();
    let too_long = "n".repeat(MAX_NAME_LENGTH + 1);
    for name in ["", "Line\nbreak", "tab\there", too_long.as_str()] {
        let errors = rejected(
            &project,
            json!({"op": "set_name", "node_id": "card_title", "name": name}),
        );
        assert_one(&errors, ErrorCode::InvalidName, "card_title");
        assert!(
            errors[0].message.contains(
                "set_name would leave the project invalid at /compositions/0/nodes/1/content/children/1/name"
            ),
            "{}",
            errors[0]
        );
    }
    assert_eq!(project, sample());
}

// set_property across every property family

/// The JSON Pointer of the node `id` in the project's JSON form.
fn node_pointer(project: &Project, id: &str) -> String {
    fn search(nodes: &[Node], id: &str, prefix: &str) -> Option<String> {
        nodes.iter().enumerate().find_map(|(index, node)| {
            let path = format!("{prefix}/{index}");
            if node.id == id {
                return Some(path);
            }
            match &node.content {
                NodeContent::Group(group) => {
                    search(&group.children, id, &format!("{path}/content/children"))
                }
                _ => None,
            }
        })
    }
    project
        .compositions
        .iter()
        .enumerate()
        .find_map(|(index, composition)| {
            search(
                &composition.nodes,
                id,
                &format!("/compositions/{index}/nodes"),
            )
        })
        .unwrap()
}

/// Sets `property` of `node_id` to `value` and checks the result is the
/// input with exactly that member of the node's JSON form replaced.
fn assert_sets(project: &Project, node_id: &str, property: &str, value: &Value) {
    let edited = applied(
        project,
        json!({"op": "set_property", "node_id": node_id, "property": property, "value": value}),
    );
    let mut json = serde_json::to_value(project).unwrap();
    let pointer = format!(
        "{}/{}",
        node_pointer(project, node_id),
        property.replace('.', "/")
    );
    *json.pointer_mut(&pointer).unwrap() = value.clone();
    json["revision"] = json!(project.revision + 1);
    let expected: Project = serde_json::from_value(json).unwrap();
    assert_eq!(edited, expected, "{node_id} {property}");
    assert_eq!(
        serde_json::to_value(&edited)
            .unwrap()
            .pointer(&pointer)
            .unwrap(),
        value,
        "{node_id} {property}"
    );
}

#[test]
fn set_property_covers_every_property_family() {
    let project = sample();
    let point = json!({"static": {"x": 3.0, "y": 4.0}});
    let red = json!({"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0});
    let keyed_size = json!({"keyframes": [
        {"time": "0", "value": {"width": 1.0, "height": 2.0}, "easing": "linear"},
        {"time": "1", "value": {"width": 3.0, "height": 4.0}, "easing": "step"}
    ]});
    let cases: Vec<(&str, &str, Value)> = vec![
        // Transform and node-level properties, on several kinds.
        ("card", "transform.anchor", point.clone()),
        ("badge", "transform.position", point.clone()),
        ("arrow", "transform.scale", point),
        ("instance", "transform.rotation", json!({"static": 45.0})),
        ("card_title", "opacity", json!({"static": 0.5})),
        (
            "card",
            "clip",
            json!({"origin": {"x": 0.0, "y": 0.0}, "size": {"width": 10.0, "height": 20.0}, "corner_radius": 4.0}),
        ),
        // rect
        ("background", "content.size", keyed_size.clone()),
        ("background", "content.fill", json!({"static": red})),
        ("background", "content.fill", Value::Null),
        // rounded_rect
        ("card_box", "content.size", keyed_size.clone()),
        ("card_box", "content.corner_radius", json!({"static": 8.0})),
        ("card_box", "content.stroke", Value::Null),
        ("card_box", "content.stroke.color", json!({"static": red})),
        ("card_box", "content.stroke.width", json!({"static": 6.0})),
        // ellipse
        ("badge", "content.size", keyed_size.clone()),
        (
            "badge",
            "content.stroke",
            json!({"color": {"static": red}, "width": {"static": 1.5}}),
        ),
        // path
        (
            "arrow",
            "content.commands",
            json!([{"move_to": {"x": 1.0, "y": 1.0}}, {"quad_to": {"control": {"x": 2.0, "y": 0.0}, "to": {"x": 3.0, "y": 1.0}}}, "close"]),
        ),
        ("arrow", "content.fill", json!({"static": red})),
        // text
        ("card_title", "content.font_weight", json!("regular")),
        ("card_title", "content.font_size", json!({"static": 72.0})),
        (
            "card_title",
            "content.letter_spacing",
            json!({"static": -1.5}),
        ),
        ("card_title", "content.color", json!({"static": red})),
        // image
        ("card_logo", "content.size", keyed_size),
        ("card_logo", "content.asset", json!("logo_alt")),
        // A node of the second composition.
        (
            "inner_box",
            "content.size",
            json!({"static": {"width": 5.0, "height": 5.0}}),
        ),
    ];
    for (node_id, property, value) in &cases {
        assert_sets(&project, node_id, property, value);
    }

    // Removing a clip the node has.
    let clipped = applied(
        &project,
        json!({"op": "set_property", "node_id": "card", "property": "clip", "value": cases[5].2}),
    );
    assert_sets(&clipped, "card", "clip", &Value::Null);
    assert!(node(&clipped, "card").clip.is_some());

    // `content.font` needs the regular weight, and `content.composition` a
    // composition that does not contain the node.
    let regular = applied(
        &project,
        json!({"op": "set_property", "node_id": "card_title", "property": "content.font_weight", "value": "regular"}),
    );
    assert_sets(&regular, "card_title", "content.font", &json!("brand"));
    let mut two_inner = project.clone();
    let mut other = two_inner.compositions[1].clone();
    other.id = "other".to_owned();
    other.nodes[0].id = "other_box".to_owned();
    two_inner.compositions.push(other);
    assert_sets(
        &two_inner,
        "instance",
        "content.composition",
        &json!("other"),
    );
}

#[test]
fn set_property_rejects_wrong_types_and_wrong_kinds() {
    let project = sample();
    let wrong_type: Vec<(&str, &str, Value)> = vec![
        ("badge", "transform.position", json!({"static": [1.0, 2.0]})),
        ("badge", "transform.rotation", json!({"static": "45"})),
        ("card", "clip", json!(5)),
        ("card_box", "content.stroke.width", json!({"dynamic": 1.0})),
        ("card_title", "content.font_weight", json!("bold")),
        (
            "arrow",
            "content.commands",
            json!([{"arc_to": {"x": 1.0, "y": 1.0}}]),
        ),
        (
            "background",
            "content.size",
            json!({"static": {"width": 1.0}}),
        ),
        (
            "background",
            "content.fill",
            json!({"static": {"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0, "hue": 0.0}}),
        ),
    ];
    for (node_id, property, value) in wrong_type {
        let errors = rejected(
            &project,
            json!({"op": "set_property", "node_id": node_id, "property": property, "value": value}),
        );
        assert_one(&errors, ErrorCode::InvalidValue, node_id);
        assert!(errors[0].message.contains(property), "{}", errors[0]);
    }

    let wrong_kind = [
        ("background", "content.corner_radius"),
        ("background", "content.font"),
        ("card", "content.size"),
        ("card", "content.fill"),
        ("card_title", "content.size"),
        ("card_title", "content.asset"),
        ("card_logo", "content.color"),
        ("arrow", "content.size"),
        ("instance", "content.commands"),
        ("badge", "content.composition"),
        ("badge", "content.stroke.color"),
        ("background", "content.stroke.width"),
    ];
    for (node_id, property) in wrong_kind {
        let errors = rejected(
            &project,
            json!({"op": "set_property", "node_id": node_id, "property": property, "value": {"static": 1.0}}),
        );
        assert_one(&errors, ErrorCode::UnknownProperty, node_id);
        assert!(errors[0].message.contains(property), "{}", errors[0]);
    }

    let errors = rejected(
        &project,
        json!({"op": "set_property", "node_id": "card_logo", "property": "content.asset", "value": "brand"}),
    );
    assert_one(&errors, ErrorCode::DanglingAssetReference, "card_logo");
}

#[test]
fn rejected_edits_leave_the_project_alone() {
    let project = sample();
    let before = common::canonical(&project);
    rejected(
        &project,
        json!({"op": "update_text", "node_id": "card_box", "text": "Hello"}),
    );
    assert_eq!(project, sample());
    assert_eq!(common::canonical(&project), before);
    assert_eq!(node(&project, "card_title").id, "card_title");
}
