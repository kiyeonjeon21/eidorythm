//! Structured differences between two projects.

use std::collections::HashMap;

use eidorythm_scene::{Node, NodeContent, Project};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What a [`Change`] reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// A node, asset or composition exists only in the `after` project.
    Added,
    /// A node, asset or composition exists only in the `before` project.
    Removed,
    /// A node has another parent in `after` than in `before`.
    Moved,
    /// A node, asset or composition keeps its parent (or list) but its order
    /// relative to the matched items around it changed.
    Reordered,
    /// A value changed: the format `version`, the `revision`, one property of
    /// a node, or one field of an asset or a composition.
    Changed,
}

/// One difference between two projects, as reported by [`diff`].
///
/// Written as `{"kind", "path", "id", "before", "after"}`, in that order.
/// Values are written by the same serializers as the canonical `.eido`
/// writer, so numbers read back bit for bit; members inside an object value
/// are in `serde_json`'s sorted order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    /// What happened.
    pub kind: ChangeKind,
    /// The JSON Pointer of the changed value in the `after` project, or in
    /// the `before` project for a removal, for example
    /// `/compositions/0/nodes/2/opacity`.
    pub path: String,
    /// The id of the node, asset or composition the change concerns, or
    /// `None` (written `null`) for `/version` and `/revision`.
    pub id: Option<String>,
    /// The value in `before`: the old value for `changed`, the whole node,
    /// asset or composition for `removed`, `{"parent": id, "index": n}` for a
    /// node that is `moved` or `reordered`, `{"index": n}` for a `reordered`
    /// asset or composition, and `null` for `added`.
    pub before: Value,
    /// The value in `after`, in the same forms as `before`, and `null` for
    /// `removed`.
    pub after: Value,
}

/// The structured difference from `before` to `after`.
///
/// Items are matched by their stable id, never by position: assets among
/// assets, compositions among compositions, and nodes across the whole
/// project, so a node that moves to another group or composition is one
/// `moved` change rather than a removal and an addition.
///
/// - A difference in `version` or `revision` is one `changed` entry at
///   `/version` or `/revision` with no id.
/// - An item only in `after` is `added` with the whole item as `after`; an
///   item only in `before` is `removed` with the whole item as `before`. The
///   nodes inside an added or removed subtree (or composition) are part of
///   that value and not listed again, unless they are matched on the other
///   side, in which case they are `moved`.
/// - A node whose parent (composition or `group`) differs is `moved`. A node
///   with the same parent whose order relative to its matched siblings
///   changed is `reordered`; the reordered nodes are the fewest that explain
///   the new order, so moving one layer reports one node. Assets and
///   compositions are reordered in the same way within their lists.
/// - Each property that differs on a matched node is one `changed` entry, at
///   the granularity [`crate::EditOperation::SetName`],
///   [`crate::EditOperation::SetProperty`] and
///   [`crate::EditOperation::ModifyTimeRange`] address: `name`,
///   `transform.anchor`, `transform.position`, `transform.scale`,
///   `transform.rotation`, `opacity`, `clip`, `time_offset`, `repeat`,
///   `visibility` and the `content.*` members of the node's kind, such as
///   `content.text`. A `name` that one side does not have is `null` on that
///   side. A stroke present on both sides is compared as
///   `content.stroke.color` and `content.stroke.width`. A node whose kind
///   changed has one `changed` entry for its whole `content`.
/// - The `width`, `height`, `frame_rate` and `duration` of a composition
///   and the `kind` and `path` of an asset are compared the same way.
///
/// The order is deterministic: every change except removals in the document
/// order of `after` (a node's own entry before its properties, and both
/// before its children), then every removal in the document order of
/// `before`. Equal projects give an empty list.
///
/// Ids are unique in a valid project. If they are not, the first item with
/// an id in document order is the one matched, and later ones count as
/// added or removed.
pub fn diff(before: &Project, after: &Project) -> Vec<Change> {
    let differ = Differ {
        before: Side::new(before),
        after: Side::new(after),
    };
    let mut changes = Vec::new();
    differ.header(&mut changes);
    differ.assets(&mut changes);
    differ.compositions(&mut changes);
    differ.removed_assets(&mut changes);
    differ.removed_compositions(&mut changes);
    changes
}

/// Where a node sits: the composition or `group` node holding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parent<'a> {
    Composition(&'a str),
    Node(&'a str),
}

impl<'a> Parent<'a> {
    const fn id(self) -> &'a str {
        match self {
            Self::Composition(id) | Self::Node(id) => id,
        }
    }
}

/// A node with its location.
struct Placed<'a> {
    node: &'a Node,
    path: String,
    parent: Parent<'a>,
    index: usize,
}

/// One of the two projects, indexed for matching.
struct Side<'a> {
    project: &'a Project,
    /// The whole project as JSON, which every reported value is taken from.
    json: Value,
    /// The first asset with each id, by index.
    assets: HashMap<&'a str, usize>,
    /// The first composition with each id, by index.
    compositions: HashMap<&'a str, usize>,
    /// The first node with each id, in document order.
    nodes: HashMap<&'a str, Placed<'a>>,
}

impl<'a> Side<'a> {
    fn new(project: &'a Project) -> Self {
        let mut nodes = HashMap::new();
        for (c, composition) in project.compositions.iter().enumerate() {
            index_nodes(
                &composition.nodes,
                Parent::Composition(&composition.id),
                &format!("/compositions/{c}/nodes"),
                &mut nodes,
            );
        }
        Self {
            project,
            // Serializing the data model to a `Value` cannot fail: it has no
            // maps with non-string keys, and the canonical writer serializes
            // the same types.
            json: serde_json::to_value(project).unwrap_or_default(),
            assets: first_indices(project.assets.iter().map(|asset| asset.id.as_str())),
            compositions: first_indices(
                project
                    .compositions
                    .iter()
                    .map(|composition| composition.id.as_str()),
            ),
            nodes,
        }
    }

    /// The value at a JSON Pointer, or `null` where there is none.
    fn value(&self, pointer: &str) -> Value {
        self.json.pointer(pointer).cloned().unwrap_or(Value::Null)
    }

    /// Whether the node at `path` is the one its id names on this side.
    fn is_first(&self, node: &Node, path: &str) -> bool {
        self.nodes
            .get(node.id.as_str())
            .is_some_and(|placed| placed.path == path)
    }
}

/// Records the first node with each id in `nodes` and their subtrees.
fn index_nodes<'a>(
    nodes: &'a [Node],
    parent: Parent<'a>,
    prefix: &str,
    index: &mut HashMap<&'a str, Placed<'a>>,
) {
    for (i, node) in nodes.iter().enumerate() {
        let path = format!("{prefix}/{i}");
        let children = format!("{path}/content/children");
        index.entry(node.id.as_str()).or_insert(Placed {
            node,
            path,
            parent,
            index: i,
        });
        if let NodeContent::Group(group) = &node.content {
            index_nodes(&group.children, Parent::Node(&node.id), &children, index);
        }
    }
}

/// The index of the first item with each id.
fn first_indices<'a>(ids: impl Iterator<Item = &'a str>) -> HashMap<&'a str, usize> {
    let mut indices = HashMap::new();
    for (i, id) in ids.enumerate() {
        indices.entry(id).or_insert(i);
    }
    indices
}

/// For each item of a list, the index of its match in the other list: the
/// item must be the first with its id in its own list, and the id must be
/// in the other list.
fn matches<'a>(
    ids: impl Iterator<Item = &'a str>,
    own: &HashMap<&str, usize>,
    other: &HashMap<&str, usize>,
) -> Vec<Option<usize>> {
    ids.enumerate()
        .map(|(i, id)| {
            if own.get(id) == Some(&i) {
                other.get(id).copied()
            } else {
                None
            }
        })
        .collect()
}

/// For a list of distinct numbers, whether each one belongs to a longest
/// strictly increasing subsequence (always the same one for the same input).
///
/// Given the old positions of items in their new order, the items outside
/// that subsequence are the fewest that must have moved.
fn in_order(positions: &[usize]) -> Vec<bool> {
    // `tails[k]` is the index of the smallest last element of an increasing
    // subsequence of length k + 1; `previous` links each element to the one
    // before it in the subsequence it extends.
    let mut tails: Vec<usize> = Vec::new();
    let mut previous: Vec<Option<usize>> = vec![None; positions.len()];
    for (i, &position) in positions.iter().enumerate() {
        let length = tails.partition_point(|&tail| positions.get(tail) < Some(&position));
        if let Some(slot) = previous.get_mut(i) {
            *slot = length.checked_sub(1).and_then(|k| tails.get(k).copied());
        }
        if let Some(tail) = tails.get_mut(length) {
            *tail = i;
        } else {
            tails.push(i);
        }
    }
    let mut kept = vec![false; positions.len()];
    let mut current = tails.last().copied();
    while let Some(i) = current {
        if let Some(flag) = kept.get_mut(i) {
            *flag = true;
        }
        current = previous.get(i).copied().flatten();
    }
    kept
}

/// Whether each item of a list is reordered, given each item's match in the
/// other list (if any) and whether that match is a candidate (same parent).
fn reordered(candidates: &[Option<usize>]) -> Vec<bool> {
    let positions: Vec<usize> = candidates.iter().flatten().copied().collect();
    let mut kept = in_order(&positions).into_iter();
    candidates
        .iter()
        .map(|candidate| candidate.is_some() && !kept.next().unwrap_or(true))
        .collect()
}

/// The JSON Pointer suffixes of the properties every node has (or, for the
/// optional `name`, may have), in document order.
const NODE_PROPERTIES: &[&str] = &[
    "/name",
    "/transform/anchor",
    "/transform/position",
    "/transform/scale",
    "/transform/rotation",
    "/opacity",
    "/clip",
    "/time_offset",
    "/repeat",
    "/visibility",
];

/// The JSON Pointer suffixes of the content properties of a node kind, in
/// document order.
const fn content_properties(content: &NodeContent) -> &'static [&'static str] {
    match content {
        NodeContent::Group(_) => &[],
        NodeContent::Rect(_) | NodeContent::Ellipse(_) => {
            &["/content/size", "/content/fill", "/content/stroke"]
        }
        NodeContent::RoundedRect(_) => &[
            "/content/size",
            "/content/corner_radius",
            "/content/fill",
            "/content/stroke",
        ],
        NodeContent::Path(_) => &["/content/commands", "/content/fill", "/content/stroke"],
        NodeContent::Text(_) => &[
            "/content/text",
            "/content/font",
            "/content/font_weight",
            "/content/font_size",
            "/content/letter_spacing",
            "/content/color",
        ],
        NodeContent::Image(_) => &["/content/asset", "/content/size"],
        NodeContent::Composition(_) => &["/content/composition"],
    }
}

/// The JSON Pointer suffixes of the compared fields of a composition.
const COMPOSITION_FIELDS: &[&str] = &["/width", "/height", "/frame_rate", "/duration"];

/// The JSON Pointer suffixes of the compared fields of an asset.
const ASSET_FIELDS: &[&str] = &["/kind", "/path"];

struct Differ<'a> {
    before: Side<'a>,
    after: Side<'a>,
}

impl<'a> Differ<'a> {
    /// The `version` and `revision` entries.
    fn header(&self, out: &mut Vec<Change>) {
        for pointer in ["/version", "/revision"] {
            self.compare(pointer, pointer, None, out);
        }
    }

    /// Records a `changed` entry if the values at `before_path` in `before`
    /// and `after_path` in `after` differ.
    fn compare(
        &self,
        before_path: &str,
        after_path: &str,
        id: Option<&str>,
        out: &mut Vec<Change>,
    ) {
        let old = self.before.value(before_path);
        let new = self.after.value(after_path);
        if old != new {
            out.push(Change {
                kind: ChangeKind::Changed,
                path: after_path.to_owned(),
                id: id.map(str::to_owned),
                before: old,
                after: new,
            });
        }
    }

    /// Added, reordered and changed assets, in `after` order.
    fn assets(&self, out: &mut Vec<Change>) {
        let assets = &self.after.project.assets;
        let matched = matches(
            assets.iter().map(|asset| asset.id.as_str()),
            &self.after.assets,
            &self.before.assets,
        );
        let reordered = reordered(&matched);
        for (i, (asset, old)) in assets.iter().zip(&matched).enumerate() {
            let path = format!("/assets/{i}");
            match old {
                None => out.push(added(&path, &asset.id, self.after.value(&path))),
                Some(old) => {
                    if reordered.get(i).copied().unwrap_or(false) {
                        out.push(list_reordered(&path, &asset.id, *old, i));
                    }
                    let old_path = format!("/assets/{old}");
                    for field in ASSET_FIELDS {
                        self.compare(
                            &format!("{old_path}{field}"),
                            &format!("{path}{field}"),
                            Some(&asset.id),
                            out,
                        );
                    }
                }
            }
        }
    }

    /// Removed assets, in `before` order.
    fn removed_assets(&self, out: &mut Vec<Change>) {
        let assets = &self.before.project.assets;
        let matched = matches(
            assets.iter().map(|asset| asset.id.as_str()),
            &self.before.assets,
            &self.after.assets,
        );
        for (i, (asset, new)) in assets.iter().zip(matched).enumerate() {
            if new.is_none() {
                let path = format!("/assets/{i}");
                out.push(removed(&path, &asset.id, self.before.value(&path)));
            }
        }
    }

    /// Every change to compositions and nodes except removals, in `after`
    /// document order.
    fn compositions(&self, out: &mut Vec<Change>) {
        let compositions = &self.after.project.compositions;
        let matched = matches(
            compositions
                .iter()
                .map(|composition| composition.id.as_str()),
            &self.after.compositions,
            &self.before.compositions,
        );
        let reordered = reordered(&matched);
        for (i, (composition, old)) in compositions.iter().zip(&matched).enumerate() {
            let path = format!("/compositions/{i}");
            let parent = Parent::Composition(&composition.id);
            let nodes = format!("{path}/nodes");
            match old {
                None => {
                    out.push(added(&path, &composition.id, self.after.value(&path)));
                    self.nodes(&composition.nodes, parent, &nodes, true, out);
                }
                Some(old) => {
                    if reordered.get(i).copied().unwrap_or(false) {
                        out.push(list_reordered(&path, &composition.id, *old, i));
                    }
                    let old_path = format!("/compositions/{old}");
                    for field in COMPOSITION_FIELDS {
                        self.compare(
                            &format!("{old_path}{field}"),
                            &format!("{path}{field}"),
                            Some(&composition.id),
                            out,
                        );
                    }
                    self.nodes(&composition.nodes, parent, &nodes, false, out);
                }
            }
        }
    }

    /// Every change to `nodes` (the children of `parent` in `after`, at
    /// `prefix`) and their subtrees except removals. `parent_is_new` says
    /// the parent itself is not in `before`, so its new children are part
    /// of its own `added` entry.
    fn nodes(
        &self,
        nodes: &'a [Node],
        parent: Parent<'a>,
        prefix: &str,
        parent_is_new: bool,
        out: &mut Vec<Change>,
    ) {
        let matched: Vec<Option<&Placed<'a>>> = nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                if self.after.is_first(node, &format!("{prefix}/{i}")) {
                    self.before.nodes.get(node.id.as_str())
                } else {
                    None
                }
            })
            .collect();
        let siblings: Vec<Option<usize>> = matched
            .iter()
            .map(|old| old.filter(|old| old.parent == parent).map(|old| old.index))
            .collect();
        let reordered = reordered(&siblings);

        for (i, (node, old)) in nodes.iter().zip(matched).enumerate() {
            let path = format!("{prefix}/{i}");
            match old {
                None => {
                    if !parent_is_new {
                        out.push(added(&path, &node.id, self.after.value(&path)));
                    }
                }
                Some(old) => {
                    let old_place = json!({"parent": old.parent.id(), "index": old.index});
                    let kind = if old.parent != parent {
                        Some(ChangeKind::Moved)
                    } else if reordered.get(i).copied().unwrap_or(false) {
                        Some(ChangeKind::Reordered)
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        out.push(Change {
                            kind,
                            path: path.clone(),
                            id: Some(node.id.clone()),
                            before: old_place,
                            after: json!({"parent": parent.id(), "index": i}),
                        });
                    }
                    self.properties(old, node, &path, out);
                }
            }
            if let NodeContent::Group(group) = &node.content {
                self.nodes(
                    &group.children,
                    Parent::Node(&node.id),
                    &format!("{path}/content/children"),
                    old.is_none(),
                    out,
                );
            }
        }
    }

    /// The `changed` entries of a matched node's own properties.
    fn properties(&self, old: &Placed<'a>, node: &Node, path: &str, out: &mut Vec<Change>) {
        let id = Some(node.id.as_str());
        for property in NODE_PROPERTIES {
            self.compare(
                &format!("{}{property}", old.path),
                &format!("{path}{property}"),
                id,
                out,
            );
        }
        if core::mem::discriminant(&old.node.content) != core::mem::discriminant(&node.content) {
            self.compare(
                &format!("{}/content", old.path),
                &format!("{path}/content"),
                id,
                out,
            );
            return;
        }
        for property in content_properties(&node.content) {
            let old_path = format!("{}{property}", old.path);
            let new_path = format!("{path}{property}");
            let both_strokes = *property == "/content/stroke"
                && self.before.value(&old_path).is_object()
                && self.after.value(&new_path).is_object();
            if both_strokes {
                for member in ["/color", "/width"] {
                    self.compare(
                        &format!("{old_path}{member}"),
                        &format!("{new_path}{member}"),
                        id,
                        out,
                    );
                }
            } else {
                self.compare(&old_path, &new_path, id, out);
            }
        }
    }

    /// Removed compositions and nodes, in `before` document order.
    fn removed_compositions(&self, out: &mut Vec<Change>) {
        let compositions = &self.before.project.compositions;
        let matched = matches(
            compositions
                .iter()
                .map(|composition| composition.id.as_str()),
            &self.before.compositions,
            &self.after.compositions,
        );
        for (i, (composition, new)) in compositions.iter().zip(matched).enumerate() {
            let path = format!("/compositions/{i}");
            if new.is_none() {
                out.push(removed(&path, &composition.id, self.before.value(&path)));
            }
            self.removed_nodes(
                &composition.nodes,
                &format!("{path}/nodes"),
                new.is_none(),
                out,
            );
        }
    }

    /// Removed nodes among `nodes` (children in `before`, at `prefix`) and
    /// their subtrees. `parent_is_gone` says the parent itself is not in
    /// `after`, so its removed children are part of its own `removed` entry.
    fn removed_nodes(
        &self,
        nodes: &[Node],
        prefix: &str,
        parent_is_gone: bool,
        out: &mut Vec<Change>,
    ) {
        for (i, node) in nodes.iter().enumerate() {
            let path = format!("{prefix}/{i}");
            let gone = !(self.before.is_first(node, &path)
                && self.after.nodes.contains_key(node.id.as_str()));
            if gone && !parent_is_gone {
                out.push(removed(&path, &node.id, self.before.value(&path)));
            }
            if let NodeContent::Group(group) = &node.content {
                self.removed_nodes(
                    &group.children,
                    &format!("{path}/content/children"),
                    gone,
                    out,
                );
            }
        }
    }
}

fn added(path: &str, id: &str, value: Value) -> Change {
    Change {
        kind: ChangeKind::Added,
        path: path.to_owned(),
        id: Some(id.to_owned()),
        before: Value::Null,
        after: value,
    }
}

fn removed(path: &str, id: &str, value: Value) -> Change {
    Change {
        kind: ChangeKind::Removed,
        path: path.to_owned(),
        id: Some(id.to_owned()),
        before: value,
        after: Value::Null,
    }
}

/// A `reordered` entry for an asset or a composition.
fn list_reordered(path: &str, id: &str, old: usize, new: usize) -> Change {
    Change {
        kind: ChangeKind::Reordered,
        path: path.to_owned(),
        id: Some(id.to_owned()),
        before: json!({"index": old}),
        after: json!({"index": new}),
    }
}
