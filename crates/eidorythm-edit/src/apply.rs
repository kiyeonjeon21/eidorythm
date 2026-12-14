//! Applying edit batches to projects.

use eidorythm_scene::{Diagnostic, ErrorCode, Node, NodeContent, Project, PropertyName, validate};

use crate::batch::EditBatch;
use crate::operation::EditOperation;
use crate::property::{slot, with_article};

/// Applies a batch to a project, returning the edited project.
///
/// The steps run in order and stop at the first that fails:
///
/// 1. if the batch has a `base_revision`, it must equal the project's
///    `revision` (`revision_conflict`, at `/base_revision`);
/// 2. the batch must have at least one operation (`invalid_edit`, at
///    `/operations`): an empty batch would change nothing but the revision;
/// 3. the project must pass [`eidorythm_scene::validate`]; its own
///    diagnostics are returned unchanged otherwise, with paths into the
///    project;
/// 4. the operations run in order on a copy of the project, so each sees the
///    effects of the ones before it, and after each one the copy must still
///    pass validation;
/// 5. the revision is raised by exactly one, whatever the number of
///    operations.
///
/// The batch is atomic: on any failure the input project is untouched and no
/// partial result is returned.
///
/// Every diagnostic about an operation has the path `/operations/<index>` of
/// that operation in the batch, the id of the node (or, for an asset edit,
/// the asset) it concerns in `node_id`, and a message naming the location in
/// the project. A validation rule an operation breaks keeps its own code,
/// such as `duplicate_id` or `value_out_of_range`, and the most precise
/// node id validation found.
///
/// # Errors
///
/// Returns the diagnostics of the first failing step. An operation that
/// cannot run reports one diagnostic; an operation that leaves the project
/// invalid reports every validation problem it caused. A project already at
/// revision [`u64::MAX`] cannot be edited (`value_out_of_range`, at
/// `/base_revision`).
pub fn apply_batch(project: &Project, batch: &EditBatch) -> Result<Project, Vec<Diagnostic>> {
    if let Some(base) = batch.base_revision
        && base != project.revision
    {
        return Err(vec![Diagnostic::new(
            ErrorCode::RevisionConflict,
            "/base_revision",
            format!(
                "the batch was written against revision {base}, but the project is at revision {}; nothing was applied",
                project.revision
            ),
        )]);
    }
    if batch.operations.is_empty() {
        return Err(vec![Diagnostic::new(
            ErrorCode::InvalidEdit,
            "/operations",
            "the batch has no operations",
        )]);
    }
    let Some(revision) = project.revision.checked_add(1) else {
        return Err(vec![Diagnostic::new(
            ErrorCode::ValueOutOfRange,
            "/base_revision",
            format!(
                "the project is at revision {}, which cannot be raised",
                project.revision
            ),
        )]);
    };
    let diagnostics = validate(project);
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    let mut edited = project.clone();
    for (index, operation) in batch.operations.iter().enumerate() {
        let path = format!("/operations/{index}");
        if let Err(failure) = apply_operation(&mut edited, operation) {
            return Err(vec![Diagnostic {
                code: failure.code,
                path,
                node_id: subject(operation).map(str::to_owned),
                message: failure.message,
            }]);
        }
        let diagnostics = validate(&edited);
        if !diagnostics.is_empty() {
            return Err(diagnostics
                .into_iter()
                .map(|diagnostic| Diagnostic {
                    code: diagnostic.code,
                    path: path.clone(),
                    node_id: diagnostic
                        .node_id
                        .or_else(|| subject(operation).map(str::to_owned)),
                    message: format!(
                        "{} would leave the project invalid at {}: {}",
                        operation.name(),
                        if diagnostic.path.is_empty() {
                            "(document)"
                        } else {
                            &diagnostic.path
                        },
                        diagnostic.message
                    ),
                })
                .collect());
        }
    }
    edited.revision = revision;
    Ok(edited)
}

/// Why one operation could not run.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) code: ErrorCode,
    pub(crate) message: String,
}

impl Failure {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The node or asset id an operation concerns, for `node_id`.
fn subject(operation: &EditOperation) -> Option<&str> {
    match operation {
        EditOperation::CreateNode { node, .. } => Some(&node.id),
        EditOperation::DeleteNode { node_id }
        | EditOperation::MoveNode { node_id, .. }
        | EditOperation::SetProperty { node_id, .. }
        | EditOperation::SetKeyframe { node_id, .. }
        | EditOperation::InsertKeyframe { node_id, .. }
        | EditOperation::RemoveKeyframe { node_id, .. }
        | EditOperation::ReorderLayer { node_id, .. }
        | EditOperation::UpdateText { node_id, .. }
        | EditOperation::ModifyTimeRange { node_id, .. }
        | EditOperation::SetName { node_id, .. } => Some(node_id),
        EditOperation::ReplaceAsset {
            asset_id, node_id, ..
        } => Some(node_id.as_deref().unwrap_or(asset_id)),
    }
}

fn apply_operation(project: &mut Project, operation: &EditOperation) -> Result<(), Failure> {
    match operation {
        EditOperation::CreateNode {
            parent,
            index,
            node,
        } => {
            let parent = resolve_parent(project, parent)?;
            insert(project, &parent, *index, Node::clone(node))
        }
        EditOperation::DeleteNode { node_id } => {
            let location = find(project, node_id)?;
            remove(project, &location)?;
            Ok(())
        }
        EditOperation::MoveNode {
            node_id,
            parent,
            index,
        } => {
            let location = find(project, node_id)?;
            let target = resolve_parent(project, parent)?;
            if let Parent::Group(group) = &target
                && group.composition == location.composition
                && group.indices.starts_with(&location.indices)
            {
                return Err(Failure::new(
                    ErrorCode::InvalidTarget,
                    format!(
                        "the node {node_id:?} at {} cannot move into itself or its own subtree (the group {parent:?} at {})",
                        location.pointer(),
                        group.pointer()
                    ),
                ));
            }
            let node = remove(project, &location)?;
            // Taking the node out can shift the indices of the new parent,
            // so it is found again by id.
            let target = resolve_parent(project, parent)?;
            insert(project, &target, *index, node)
        }
        EditOperation::SetProperty {
            node_id,
            property,
            value,
        } => {
            let location = find(project, node_id)?;
            let node = node_mut(project, &location)?;
            let target = property_slot(node, *property, &location)?;
            target.set(value).map_err(|message| {
                Failure::new(
                    ErrorCode::InvalidValue,
                    format!(
                        "the value for {} of the node {node_id:?} at {} is invalid: {message}",
                        property.as_str(),
                        location.pointer()
                    ),
                )
            })
        }
        EditOperation::SetKeyframe {
            node_id,
            property,
            time,
            value,
            easing,
        } => {
            if value.is_none() && easing.is_none() {
                return Err(Failure::new(
                    ErrorCode::InvalidEdit,
                    "set_keyframe needs a value, an easing or both",
                ));
            }
            let location = find(project, node_id)?;
            let node = node_mut(project, &location)?;
            animated(node, *property, &location)?
                .set_keyframe(*time, value.as_ref(), *easing)
                .map_err(|failure| at_property(failure, node_id, *property, &location))
        }
        EditOperation::InsertKeyframe {
            node_id,
            property,
            time,
            value,
            easing,
        } => {
            let location = find(project, node_id)?;
            let node = node_mut(project, &location)?;
            animated(node, *property, &location)?
                .insert_keyframe(*time, value, *easing)
                .map_err(|failure| at_property(failure, node_id, *property, &location))
        }
        EditOperation::RemoveKeyframe {
            node_id,
            property,
            time,
        } => {
            let location = find(project, node_id)?;
            let node = node_mut(project, &location)?;
            animated(node, *property, &location)?
                .remove_keyframe(*time)
                .map_err(|failure| at_property(failure, node_id, *property, &location))
        }
        EditOperation::ReorderLayer { node_id, index } => {
            let location = find(project, node_id)?;
            let (position, parents) = location.split()?;
            let siblings = siblings_mut(project, location.composition, parents)?;
            if *index >= siblings.len() {
                return Err(Failure::new(
                    ErrorCode::InvalidTarget,
                    format!(
                        "the node {node_id:?} at {} has {} siblings including itself, so index {index} is out of range",
                        location.pointer(),
                        siblings.len()
                    ),
                ));
            }
            let node = siblings.remove(position);
            siblings.insert(*index, node);
            Ok(())
        }
        EditOperation::ReplaceAsset {
            asset_id,
            path,
            kind,
            node_id,
        } => replace_asset(
            project,
            asset_id,
            path.as_deref(),
            *kind,
            node_id.as_deref(),
        ),
        EditOperation::UpdateText { node_id, text } => {
            let location = find(project, node_id)?;
            let node = node_mut(project, &location)?;
            match &mut node.content {
                NodeContent::Text(content) => {
                    content.text.clone_from(text);
                    Ok(())
                }
                other => Err(wrong_kind(node_id, &location, other, "a text")),
            }
        }
        EditOperation::ModifyTimeRange {
            node_id,
            time_offset,
            visibility,
            repeat,
        } => {
            if time_offset.is_none() && visibility.is_none() && repeat.is_none() {
                return Err(Failure::new(
                    ErrorCode::InvalidEdit,
                    "modify_time_range needs at least one of time_offset, visibility and repeat",
                ));
            }
            let location = find(project, node_id)?;
            let node = node_mut(project, &location)?;
            if let Some(time_offset) = time_offset {
                node.time_offset = *time_offset;
            }
            if let Some(visibility) = visibility {
                node.visibility.clone_from(visibility);
            }
            if let Some(repeat) = repeat {
                node.repeat = *repeat;
            }
            Ok(())
        }
        EditOperation::SetName { node_id, name } => {
            let location = find(project, node_id)?;
            let node = node_mut(project, &location)?;
            node.name.clone_from(name);
            Ok(())
        }
    }
}

fn replace_asset(
    project: &mut Project,
    asset_id: &str,
    path: Option<&str>,
    kind: Option<eidorythm_scene::AssetKind>,
    node_id: Option<&str>,
) -> Result<(), Failure> {
    let asset = project
        .assets
        .iter()
        .position(|asset| asset.id == asset_id)
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::UnknownAsset,
                format!("no asset has the id {asset_id:?}"),
            )
        })?;
    match (path, node_id) {
        (Some(path), None) => {
            let Some(asset) = project.assets.get_mut(asset) else {
                return Err(lost("an asset"));
            };
            path.clone_into(&mut asset.path);
            if let Some(kind) = kind {
                asset.kind = kind;
            }
            Ok(())
        }
        (None, Some(node_id)) if kind.is_none() => {
            let location = find(project, node_id)?;
            let node = node_mut(project, &location)?;
            match &mut node.content {
                NodeContent::Image(image) => {
                    asset_id.clone_into(&mut image.asset);
                    Ok(())
                }
                NodeContent::Text(text) => {
                    text.font = Some(asset_id.to_owned());
                    Ok(())
                }
                other => Err(wrong_kind(node_id, &location, other, "an image or text")),
            }
        }
        _ => Err(Failure::new(
            ErrorCode::InvalidEdit,
            "replace_asset needs either path (optionally with kind) to re-point the asset, or node_id to point a node at it",
        )),
    }
}

/// Where a node is: its composition and the index path from the
/// composition's top-level nodes through group children.
#[derive(Clone, Debug)]
pub(crate) struct Location {
    composition: usize,
    /// Never empty: the last index is the node's position among its
    /// siblings, the ones before it lead through its ancestor groups.
    indices: Vec<usize>,
}

impl Location {
    /// The JSON Pointer of the node in the project.
    fn pointer(&self) -> String {
        let mut out = format!("/compositions/{}", self.composition);
        for (depth, index) in self.indices.iter().enumerate() {
            if depth == 0 {
                out.push_str(&format!("/nodes/{index}"));
            } else {
                out.push_str(&format!("/content/children/{index}"));
            }
        }
        out
    }

    /// The node's position among its siblings and the path to its parent.
    fn split(&self) -> Result<(usize, &[usize]), Failure> {
        self.indices
            .split_last()
            .map(|(last, parents)| (*last, parents))
            .ok_or_else(|| Failure::new(ErrorCode::InvalidTarget, "a node location is empty"))
    }
}

/// A place that holds nodes.
enum Parent {
    /// The top-level nodes of the composition at this index.
    Composition(usize),
    /// The children of the group node at this location.
    Group(Location),
}

impl Parent {
    fn composition(&self) -> usize {
        match self {
            Self::Composition(index) => *index,
            Self::Group(location) => location.composition,
        }
    }

    fn indices(&self) -> &[usize] {
        match self {
            Self::Composition(_) => &[],
            Self::Group(location) => &location.indices,
        }
    }

    fn pointer(&self) -> String {
        match self {
            Self::Composition(index) => format!("/compositions/{index}/nodes"),
            Self::Group(location) => format!("{}/content/children", location.pointer()),
        }
    }
}

/// The location of the node with the id `id`, if there is one.
pub(crate) fn locate(project: &Project, id: &str) -> Option<Location> {
    fn search(nodes: &[Node], id: &str, indices: &mut Vec<usize>) -> bool {
        for (index, node) in nodes.iter().enumerate() {
            indices.push(index);
            if node.id == id {
                return true;
            }
            if let NodeContent::Group(group) = &node.content
                && search(&group.children, id, indices)
            {
                return true;
            }
            indices.pop();
        }
        false
    }

    project
        .compositions
        .iter()
        .enumerate()
        .find_map(|(composition, contents)| {
            let mut indices = Vec::new();
            search(&contents.nodes, id, &mut indices).then_some(Location {
                composition,
                indices,
            })
        })
}

fn find(project: &Project, id: &str) -> Result<Location, Failure> {
    locate(project, id)
        .ok_or_else(|| Failure::new(ErrorCode::UnknownNode, format!("no node has the id {id:?}")))
}

/// Resolves the id of a composition or group node that should receive a
/// node.
fn resolve_parent(project: &Project, id: &str) -> Result<Parent, Failure> {
    let composition = project
        .compositions
        .iter()
        .position(|composition| composition.id == id);
    match (composition, locate(project, id)) {
        (Some(composition), Some(location)) => Err(Failure::new(
            ErrorCode::InvalidTarget,
            format!(
                "the parent id {id:?} is ambiguous: it names both the composition at /compositions/{composition} and the node at {}",
                location.pointer()
            ),
        )),
        (Some(composition), None) => Ok(Parent::Composition(composition)),
        (None, Some(location)) => {
            let node = node_ref(project, &location)?;
            match &node.content {
                NodeContent::Group(_) => Ok(Parent::Group(location)),
                other => Err(wrong_kind(id, &location, other, "a group")),
            }
        }
        (None, None) => Err(Failure::new(
            ErrorCode::UnknownNode,
            format!("no composition or node has the id {id:?}"),
        )),
    }
}

/// The list of nodes reached from a composition's top-level nodes through
/// the group children at `parents`.
fn siblings_mut<'a>(
    project: &'a mut Project,
    composition: usize,
    parents: &[usize],
) -> Result<&'a mut Vec<Node>, Failure> {
    let mut nodes = &mut project
        .compositions
        .get_mut(composition)
        .ok_or_else(|| lost("a composition"))?
        .nodes;
    for &index in parents {
        nodes = match nodes.get_mut(index).map(|node| &mut node.content) {
            Some(NodeContent::Group(group)) => &mut group.children,
            _ => return Err(lost("a group")),
        };
    }
    Ok(nodes)
}

fn node_mut<'a>(project: &'a mut Project, location: &Location) -> Result<&'a mut Node, Failure> {
    let (position, parents) = location.split()?;
    siblings_mut(project, location.composition, parents)?
        .get_mut(position)
        .ok_or_else(|| lost("a node"))
}

pub(crate) fn node_ref<'a>(project: &'a Project, location: &Location) -> Result<&'a Node, Failure> {
    let (position, parents) = location.split()?;
    let mut nodes = &project
        .compositions
        .get(location.composition)
        .ok_or_else(|| lost("a composition"))?
        .nodes;
    for &index in parents {
        nodes = match nodes.get(index).map(|node| &node.content) {
            Some(NodeContent::Group(group)) => &group.children,
            _ => return Err(lost("a group")),
        };
    }
    nodes.get(position).ok_or_else(|| lost("a node"))
}

/// Inserts `node` at `index` among the nodes of `parent`.
fn insert(project: &mut Project, parent: &Parent, index: usize, node: Node) -> Result<(), Failure> {
    let pointer = parent.pointer();
    let nodes = siblings_mut(project, parent.composition(), parent.indices())?;
    if index > nodes.len() {
        return Err(Failure::new(
            ErrorCode::InvalidTarget,
            format!(
                "index {index} is out of range for the {} nodes at {pointer}; the largest is {}",
                nodes.len(),
                nodes.len()
            ),
        ));
    }
    nodes.insert(index, node);
    Ok(())
}

/// Takes the node at `location` out of the project.
fn remove(project: &mut Project, location: &Location) -> Result<Node, Failure> {
    let (position, parents) = location.split()?;
    let nodes = siblings_mut(project, location.composition, parents)?;
    if position >= nodes.len() {
        return Err(lost("a node"));
    }
    Ok(nodes.remove(position))
}

/// The property of the node at `location`, or the `unknown_property`
/// failure.
fn property_slot<'a>(
    node: &'a mut Node,
    property: PropertyName,
    location: &Location,
) -> Result<crate::property::Slot<'a>, Failure> {
    let id = node.id.clone();
    slot(node, property).map_err(|reason| {
        Failure::new(
            ErrorCode::UnknownProperty,
            format!("the node {id:?} at {}: {reason}", location.pointer()),
        )
    })
}

/// The animatable property of the node at `location`, or the
/// `unknown_property` failure.
fn animated<'a>(
    node: &'a mut Node,
    property: PropertyName,
    location: &Location,
) -> Result<crate::property::Animated<'a>, Failure> {
    let id = node.id.clone();
    property_slot(node, property, location)?
        .animated()
        .map_err(|reason| {
            Failure::new(
                ErrorCode::UnknownProperty,
                format!(
                    "{} of the node {id:?} at {} has no keyframes: {reason}",
                    property.as_str(),
                    location.pointer()
                ),
            )
        })
}

/// Adds the node and property to a keyframe failure's message.
fn at_property(
    mut failure: Failure,
    node_id: &str,
    property: PropertyName,
    location: &Location,
) -> Failure {
    failure.message = format!(
        "{} of the node {node_id:?} at {}: {}",
        property.as_str(),
        location.pointer(),
        failure.message
    );
    failure
}

fn wrong_kind(id: &str, location: &Location, content: &NodeContent, expected: &str) -> Failure {
    Failure::new(
        ErrorCode::WrongNodeKind,
        format!(
            "the node {id:?} at {} is {} node, not {expected} node",
            location.pointer(),
            with_article(content)
        ),
    )
}

/// A location found a moment ago no longer resolves. Unreachable for
/// locations from [`locate`], but reported instead of panicking.
fn lost(what: &str) -> Failure {
    Failure::new(
        ErrorCode::InvalidTarget,
        format!("{what} the edit located could not be reached again"),
    )
}
