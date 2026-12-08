//! Looking nodes up by id, listing a project's contents and changing one
//! node in place.

use eidorythm_scene::{Diagnostic, ErrorCode, Node, NodeContent, Project, validate};

/// A node of a project, as listed by [`list_nodes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeInfo<'a> {
    /// The id of the node.
    pub id: &'a str,
    /// The kind of the node as written in the `kind` member, such as `rect`
    /// or `group`.
    pub kind: &'static str,
    /// The id of the composition the node is in.
    pub composition: &'a str,
    /// The id of the node's parent: the `group` node it is a child of, or
    /// the composition for a top-level node.
    pub parent: &'a str,
    /// How deep the node is: 0 for a top-level node, 1 for a child of a
    /// top-level group, and so on.
    pub depth: usize,
}

/// The kind of a node as written in the `kind` member of its content, such
/// as `rounded_rect`.
#[must_use]
pub const fn node_kind(content: &NodeContent) -> &'static str {
    match content {
        NodeContent::Group(_) => "group",
        NodeContent::Rect(_) => "rect",
        NodeContent::RoundedRect(_) => "rounded_rect",
        NodeContent::Ellipse(_) => "ellipse",
        NodeContent::Path(_) => "path",
        NodeContent::Text(_) => "text",
        NodeContent::Image(_) => "image",
        NodeContent::Composition(_) => "composition",
    }
}

/// The node with id `id`, in any composition at any depth.
///
/// Ids are unique in a valid project; otherwise the first node with the id
/// in document order is returned.
#[must_use]
pub fn find_node<'a>(project: &'a Project, id: &str) -> Option<&'a Node> {
    project
        .compositions
        .iter()
        .find_map(|composition| find_in(&composition.nodes, id))
}

fn find_in<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
    nodes.iter().find_map(|node| {
        if node.id == id {
            Some(node)
        } else if let NodeContent::Group(group) = &node.content {
            find_in(&group.children, id)
        } else {
            None
        }
    })
}

/// The node with id `id`, found as by [`find_node`], to change in place.
pub(crate) fn find_node_mut<'a>(project: &'a mut Project, id: &str) -> Option<&'a mut Node> {
    project
        .compositions
        .iter_mut()
        .find_map(|composition| find_in_mut(&mut composition.nodes, id))
}

fn find_in_mut<'a>(nodes: &'a mut [Node], id: &str) -> Option<&'a mut Node> {
    nodes.iter_mut().find_map(|node| {
        if node.id == id {
            Some(node)
        } else if let NodeContent::Group(group) = &mut node.content {
            find_in_mut(&mut group.children, id)
        } else {
            None
        }
    })
}

/// Changes the node with id `id` with `modify`, keeping the change only if
/// the project is still valid.
///
/// `modify` runs on a copy of the project, which is then checked with
/// [`eidorythm_scene::validate`]; the project is replaced by the copy only
/// when no problem is found. The `revision` is left as it is: it counts
/// applied edit batches (see [`crate::apply_edits`]), and this is a direct
/// change.
///
/// # Errors
///
/// Returns [`ErrorCode::UnknownNode`] when no node has the id, and otherwise
/// every validation problem of the changed project. In both cases the
/// project is left unchanged.
pub fn modify_node(
    project: &mut Project,
    id: &str,
    modify: impl FnOnce(&mut Node),
) -> Result<(), Vec<Diagnostic>> {
    let mut changed = project.clone();
    let Some(node) = find_node_mut(&mut changed, id) else {
        let mut diagnostic = Diagnostic::new(
            ErrorCode::UnknownNode,
            "",
            format!("the project has no node with the id {id:?}"),
        );
        diagnostic.node_id = Some(id.to_owned());
        return Err(vec![diagnostic]);
    };
    modify(node);
    let diagnostics = validate(&changed);
    if diagnostics.is_empty() {
        *project = changed;
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// The ids of the compositions of `project`, in order.
#[must_use]
pub fn composition_ids(project: &Project) -> Vec<&str> {
    project
        .compositions
        .iter()
        .map(|composition| composition.id.as_str())
        .collect()
}

/// Every node of `project` in document order: composition by composition,
/// each node before its children.
#[must_use]
pub fn list_nodes(project: &Project) -> Vec<NodeInfo<'_>> {
    let mut list = Vec::new();
    for composition in &project.compositions {
        collect(
            &composition.nodes,
            &composition.id,
            &composition.id,
            0,
            &mut list,
        );
    }
    list
}

fn collect<'a>(
    nodes: &'a [Node],
    composition: &'a str,
    parent: &'a str,
    depth: usize,
    list: &mut Vec<NodeInfo<'a>>,
) {
    for node in nodes {
        list.push(NodeInfo {
            id: &node.id,
            kind: node_kind(&node.content),
            composition,
            parent,
            depth,
        });
        if let NodeContent::Group(group) = &node.content {
            collect(&group.children, composition, &node.id, depth + 1, list);
        }
    }
}
