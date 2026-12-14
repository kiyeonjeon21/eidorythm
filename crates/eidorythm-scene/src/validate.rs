//! Semantic validation of loaded projects.

use std::collections::BTreeMap;

use crate::error::{Diagnostic, ErrorCode};
use crate::limits::{
    MAX_CANVAS_DIMENSION, MAX_CANVAS_PIXELS, MAX_FRAMES, MAX_NAME_LENGTH, MAX_NESTING_DEPTH,
    MAX_NODES, MAX_TOTAL_NESTING_DEPTH,
};
use crate::model::{
    Animatable, AssetKind, Clip, Color, Composition, CompositionRef, Easing, FORMAT_VERSION,
    FontWeight, Node, NodeContent, PathCommand, Project, Size, Stroke, Transform, Vec2,
};

/// Checks the rules a well-formed project must also follow, returning every
/// problem found.
///
/// The rules:
///
/// - ids are non-empty; node ids are unique across the project, composition
///   ids among compositions and asset ids among assets;
/// - a node's optional name, when present, is non-empty, has no control
///   characters and is at most [`MAX_NAME_LENGTH`] characters long; names
///   need not be unique;
/// - `image` nodes name an existing image asset, `text` nodes a font asset or
///   `null`, and `composition` nodes an existing composition, without any
///   composition ending up inside itself;
/// - keyframe lists are non-empty and strictly increasing in time;
/// - a `text` node with a font asset keeps `font_weight` at `regular`, since
///   the font file decides its own weight;
/// - numbers are finite and in range: opacity and color channels from 0 to 1,
///   sizes, radii, stroke widths and font sizes not negative, cubic Bezier
///   `x1` and `x2` from 0 to 1, canvas sizes, durations, repeat periods and
///   repeat counts positive, visibility intervals non-empty;
/// - asset paths are relative, use `/`, stay inside the project directory and
///   name a file;
/// - the project stays within [`MAX_NODES`], [`MAX_NESTING_DEPTH`],
///   [`MAX_TOTAL_NESTING_DEPTH`], [`MAX_CANVAS_DIMENSION`],
///   [`MAX_CANVAS_PIXELS`] and [`MAX_FRAMES`].
///
/// Diagnostics come in document order, and a duplicate is reported at the
/// later occurrence. Problems with an id, the node count, the nesting depth,
/// the canvas area or the frame count are reported at the object they
/// concern (the asset, composition or node); every other problem at the
/// offending value.
/// Validation never stops at the first problem and never panics.
pub fn validate(project: &Project) -> Vec<Diagnostic> {
    let mut validator = Validator::new(project);
    validator.project(project);
    validator.diagnostics
}

/// The allowed values of a number.
#[derive(Clone, Copy)]
enum Range {
    /// Any finite number.
    Any,
    /// From 0 to 1, both included.
    Unit,
    /// Zero or more.
    NonNegative,
}

struct Validator<'a> {
    diagnostics: Vec<Diagnostic>,
    /// The id of the node being checked, if any.
    node_id: Option<String>,
    /// The first asset with each id, with its kind.
    assets: BTreeMap<&'a str, AssetKind>,
    /// The index of the first composition with each id.
    compositions: BTreeMap<&'a str, usize>,
    /// The `composition` nodes that close a cycle, keyed by the index of their
    /// composition and their position among that composition's `composition`
    /// nodes, with the cycle they close.
    cycles: BTreeMap<(usize, usize), String>,
    /// The deepest any node of each composition ends up, by composition
    /// index, counting through the compositions it places (see
    /// [`MAX_TOTAL_NESTING_DEPTH`]).
    total_depths: Vec<usize>,
    /// The path of the first node with each id.
    node_ids: BTreeMap<&'a str, String>,
    node_count: usize,
}

impl<'a> Validator<'a> {
    fn new(project: &'a Project) -> Self {
        let mut assets = BTreeMap::new();
        for asset in &project.assets {
            assets.entry(asset.id.as_str()).or_insert(asset.kind);
        }
        let mut compositions = BTreeMap::new();
        for (index, composition) in project.compositions.iter().enumerate() {
            compositions.entry(composition.id.as_str()).or_insert(index);
        }
        let (cycles, total_depths) = follow_references(project, &compositions);
        Self {
            diagnostics: Vec::new(),
            node_id: None,
            assets,
            compositions,
            cycles,
            total_depths,
            node_ids: BTreeMap::new(),
            node_count: 0,
        }
    }

    fn report(&mut self, code: ErrorCode, path: impl Into<String>, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            code,
            path: path.into(),
            node_id: self.node_id.clone(),
            message: message.into(),
        });
    }

    fn project(&mut self, project: &'a Project) {
        if project.version != FORMAT_VERSION {
            self.report(
                ErrorCode::UnsupportedVersion,
                "/version",
                format!(
                    "format version {} is not supported; expected {FORMAT_VERSION}",
                    project.version
                ),
            );
        }

        let mut asset_ids: BTreeMap<&str, String> = BTreeMap::new();
        for (index, asset) in project.assets.iter().enumerate() {
            let path = format!("/assets/{index}");
            self.id(&path, &asset.id, "asset", &mut asset_ids);
            self.asset_path(&format!("{path}/path"), &asset.path);
        }

        let mut composition_ids: BTreeMap<&str, String> = BTreeMap::new();
        for (index, composition) in project.compositions.iter().enumerate() {
            self.composition(index, composition, &mut composition_ids);
        }
    }

    /// Reports an empty id, or an id already in `seen`, which it then records.
    fn id(&mut self, path: &str, id: &'a str, what: &str, seen: &mut BTreeMap<&'a str, String>) {
        if id.is_empty() {
            self.report(ErrorCode::EmptyId, path, format!("the {what} id is empty"));
        } else if let Some(first) = seen.get(id) {
            let message = format!("the {what} id {id:?} is already used at {first}");
            self.report(ErrorCode::DuplicateId, path, message);
        } else {
            seen.insert(id, path.to_owned());
        }
    }

    fn asset_path(&mut self, path: &str, value: &str) {
        let bytes = value.as_bytes();
        let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        if value.starts_with('/') || value.contains('\\') || drive {
            self.report(
                ErrorCode::AbsoluteAssetPath,
                path,
                format!(
                    "the asset path {value:?} must be relative to the project directory and use `/` as the separator"
                ),
            );
            return;
        }
        let mut depth = 0_usize;
        for segment in value.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    if depth == 0 {
                        self.report(
                            ErrorCode::AssetPathEscapesProject,
                            path,
                            format!("the asset path {value:?} leads outside the project directory"),
                        );
                        return;
                    }
                    depth -= 1;
                }
                _ => depth += 1,
            }
        }
        if depth == 0 {
            self.report(
                ErrorCode::ValueOutOfRange,
                path,
                format!("the asset path {value:?} names no file"),
            );
        }
    }

    fn composition(
        &mut self,
        index: usize,
        composition: &'a Composition,
        seen: &mut BTreeMap<&'a str, String>,
    ) {
        let path = format!("/compositions/{index}");
        self.node_id = None;

        let (width, height) = (composition.width, composition.height);
        let dimensions_fit = (1..=MAX_CANVAS_DIMENSION).contains(&width)
            && (1..=MAX_CANVAS_DIMENSION).contains(&height);
        let pixels = u64::from(width) * u64::from(height);
        if dimensions_fit && pixels > MAX_CANVAS_PIXELS {
            self.report(
                ErrorCode::LimitCanvasSize,
                &path,
                format!(
                    "the {width}x{height} canvas has {pixels} pixels; the limit is {MAX_CANVAS_PIXELS}"
                ),
            );
        }
        let duration = composition.duration.as_rational();
        if duration.is_positive() {
            let frames = duration
                .checked_mul(composition.frame_rate.as_rational())
                .ok()
                .and_then(|frames| {
                    let whole = frames.numer().div_euclid(frames.denom());
                    let partial = i64::from(frames.numer().rem_euclid(frames.denom()) != 0);
                    u64::try_from(whole.checked_add(partial)?).ok()
                });
            match frames {
                Some(frames) if frames <= MAX_FRAMES => {}
                Some(frames) => self.report(
                    ErrorCode::LimitFrameCount,
                    &path,
                    format!("the composition has {frames} frames; the limit is {MAX_FRAMES}"),
                ),
                None => self.report(
                    ErrorCode::LimitFrameCount,
                    &path,
                    format!(
                        "the composition has too many frames to count; the limit is {MAX_FRAMES}"
                    ),
                ),
            }
        }

        self.id(&path, &composition.id, "composition", seen);
        for (name, value) in [("width", width), ("height", height)] {
            if value == 0 {
                self.report(
                    ErrorCode::ValueOutOfRange,
                    format!("{path}/{name}"),
                    format!("the canvas {name} must be positive"),
                );
            } else if value > MAX_CANVAS_DIMENSION {
                self.report(
                    ErrorCode::LimitCanvasSize,
                    format!("{path}/{name}"),
                    format!(
                        "the canvas {name} is {value} pixels; the limit is {MAX_CANVAS_DIMENSION}"
                    ),
                );
            }
        }
        if !duration.is_positive() {
            self.report(
                ErrorCode::ValueOutOfRange,
                format!("{path}/duration"),
                format!("the duration must be positive, not {duration}"),
            );
        }

        let mut references = 0;
        let mut stack = top_level(&composition.nodes, &path);
        while let Some((node, node_path, depth)) = stack.pop() {
            self.node(index, &mut references, node, &node_path, depth);
            push_children(&mut stack, node, &node_path, depth);
        }
        self.node_id = None;
    }

    fn node(
        &mut self,
        composition: usize,
        references: &mut usize,
        node: &'a Node,
        path: &str,
        depth: usize,
    ) {
        self.node_id = (!node.id.is_empty()).then(|| node.id.clone());

        self.node_count += 1;
        if self.node_count == MAX_NODES + 1 {
            self.report(
                ErrorCode::LimitNodeCount,
                path,
                format!("the project has more than {MAX_NODES} nodes"),
            );
        }
        if depth == MAX_NESTING_DEPTH + 1 {
            self.report(
                ErrorCode::LimitNestingDepth,
                path,
                format!("nodes are nested more than {MAX_NESTING_DEPTH} levels deep"),
            );
        }
        if let NodeContent::Composition(reference) = &node.content {
            self.total_depth(composition, *references, reference, path, depth);
        }
        let mut node_ids = core::mem::take(&mut self.node_ids);
        self.id(path, &node.id, "node", &mut node_ids);
        self.node_ids = node_ids;
        if let Some(name) = &node.name {
            self.name(&format!("{path}/name"), name);
        }

        self.transform(&format!("{path}/transform"), &node.transform);
        self.animatable(&format!("{path}/opacity"), &node.opacity, |v, p, x| {
            v.number(p, *x, Range::Unit);
        });
        if let Some(clip) = &node.clip {
            self.clip(&format!("{path}/clip"), clip);
        }
        if let Some(repeat) = &node.repeat {
            if !repeat.period.as_rational().is_positive() {
                self.report(
                    ErrorCode::ValueOutOfRange,
                    format!("{path}/repeat/period"),
                    format!(
                        "the repeat period must be positive, not {}",
                        repeat.period.as_rational()
                    ),
                );
            }
            if repeat.count == 0 {
                self.report(
                    ErrorCode::ValueOutOfRange,
                    format!("{path}/repeat/count"),
                    "the repeat count must be at least 1",
                );
            }
        }
        for (index, interval) in node.visibility.iter().enumerate() {
            if interval.end <= interval.start {
                self.report(
                    ErrorCode::ValueOutOfRange,
                    format!("{path}/visibility/{index}"),
                    format!(
                        "the visibility interval from {} to {} is empty; `end` must be after `start`",
                        interval.start.as_rational(),
                        interval.end.as_rational()
                    ),
                );
            }
        }
        self.content(
            composition,
            references,
            &format!("{path}/content"),
            &node.content,
        );
    }

    /// Reports a node name that is empty, contains a control character or is
    /// longer than [`MAX_NAME_LENGTH`] characters, once even if several of
    /// these hold.
    fn name(&mut self, path: &str, name: &str) {
        let length = name.chars().count();
        let message = if name.is_empty() {
            "a node name must not be empty; leave the member out for no name".to_owned()
        } else if name.chars().any(char::is_control) {
            "a node name must not contain control characters".to_owned()
        } else if length > MAX_NAME_LENGTH {
            format!("a node name may be at most {MAX_NAME_LENGTH} characters long, not {length}")
        } else {
            return;
        };
        self.report(ErrorCode::InvalidName, path, message);
    }

    fn content(
        &mut self,
        composition: usize,
        references: &mut usize,
        path: &str,
        content: &NodeContent,
    ) {
        match content {
            NodeContent::Group(_) => {}
            NodeContent::Rect(rect) => {
                self.sizes(&format!("{path}/size"), &rect.size);
                self.fill(path, rect.fill.as_ref());
                self.stroke(path, rect.stroke.as_ref());
            }
            NodeContent::RoundedRect(rect) => {
                self.sizes(&format!("{path}/size"), &rect.size);
                self.animatable(
                    &format!("{path}/corner_radius"),
                    &rect.corner_radius,
                    |v, p, x| v.number(p, *x, Range::NonNegative),
                );
                self.fill(path, rect.fill.as_ref());
                self.stroke(path, rect.stroke.as_ref());
            }
            NodeContent::Ellipse(ellipse) => {
                self.sizes(&format!("{path}/size"), &ellipse.size);
                self.fill(path, ellipse.fill.as_ref());
                self.stroke(path, ellipse.stroke.as_ref());
            }
            NodeContent::Path(shape) => {
                for (index, command) in shape.commands.iter().enumerate() {
                    self.path_command(&format!("{path}/commands/{index}"), command);
                }
                self.fill(path, shape.fill.as_ref());
                self.stroke(path, shape.stroke.as_ref());
            }
            NodeContent::Text(text) => {
                if let Some(font) = &text.font {
                    self.asset_reference(&format!("{path}/font"), font, AssetKind::Font);
                    if text.font_weight != FontWeight::Regular {
                        self.report(
                            ErrorCode::ValueOutOfRange,
                            format!("{path}/font_weight"),
                            "a font asset decides its own weight, so font_weight must be \"regular\" when font names an asset",
                        );
                    }
                }
                self.animatable(&format!("{path}/font_size"), &text.font_size, |v, p, x| {
                    v.number(p, *x, Range::NonNegative);
                });
                self.animatable(
                    &format!("{path}/letter_spacing"),
                    &text.letter_spacing,
                    |v, p, x| v.number(p, *x, Range::Any),
                );
                self.colors(&format!("{path}/color"), &text.color);
            }
            NodeContent::Image(image) => {
                self.asset_reference(&format!("{path}/asset"), &image.asset, AssetKind::Image);
                self.sizes(&format!("{path}/size"), &image.size);
            }
            NodeContent::Composition(reference) => {
                let ordinal = *references;
                *references += 1;
                let path = format!("{path}/composition");
                let target = reference.composition.as_str();
                if !self.compositions.contains_key(target) {
                    self.report(
                        ErrorCode::DanglingCompositionReference,
                        path,
                        format!("no composition has the id {target:?}"),
                    );
                } else if let Some(cycle) = self.cycles.get(&(composition, ordinal)) {
                    let message = format!("this reference closes the composition cycle {cycle}");
                    self.report(ErrorCode::CompositionCycle, path, message);
                }
            }
        }
    }

    /// Reports the `composition` node at `depth` that is the `ordinal`-th of
    /// its composition if the composition it places stays within
    /// [`MAX_TOTAL_NESTING_DEPTH`] on its own but placing it here takes its
    /// nodes past the limit.
    ///
    /// A placed composition already past the limit has the problem reported
    /// inside it, and a reference that closes a cycle is reported as a cycle.
    fn total_depth(
        &mut self,
        composition: usize,
        ordinal: usize,
        reference: &CompositionRef,
        path: &str,
        depth: usize,
    ) {
        if self.cycles.contains_key(&(composition, ordinal)) {
            return;
        }
        let Some(&target) = self.compositions.get(reference.composition.as_str()) else {
            return;
        };
        let Some(&inner) = self.total_depths.get(target) else {
            return;
        };
        let total = depth.saturating_add(inner);
        if inner <= MAX_TOTAL_NESTING_DEPTH && total > MAX_TOTAL_NESTING_DEPTH {
            self.report(
                ErrorCode::LimitNestingDepth,
                path,
                format!(
                    "placing the composition {:?} here nests its nodes {total} levels deep, counting through placed compositions; the limit is {MAX_TOTAL_NESTING_DEPTH}",
                    reference.composition
                ),
            );
        }
    }

    fn asset_reference(&mut self, path: &str, id: &str, expected: AssetKind) {
        let expected_name = asset_kind_name(expected);
        match self.assets.get(id) {
            Some(kind) if *kind == expected => {}
            Some(kind) => {
                let message = format!(
                    "the asset {id:?} is a {} asset, not a {expected_name} asset",
                    asset_kind_name(*kind)
                );
                self.report(ErrorCode::DanglingAssetReference, path, message);
            }
            None => {
                let message = format!("no {expected_name} asset has the id {id:?}");
                self.report(ErrorCode::DanglingAssetReference, path, message);
            }
        }
    }

    fn transform(&mut self, path: &str, transform: &Transform) {
        for (name, value) in [
            ("anchor", &transform.anchor),
            ("position", &transform.position),
            ("scale", &transform.scale),
        ] {
            self.animatable(&format!("{path}/{name}"), value, Self::vec2);
        }
        self.animatable(
            &format!("{path}/rotation"),
            &transform.rotation,
            |v, p, x| {
                v.number(p, *x, Range::Any);
            },
        );
    }

    fn clip(&mut self, path: &str, clip: &Clip) {
        self.vec2(&format!("{path}/origin"), &clip.origin);
        self.size(&format!("{path}/size"), &clip.size);
        self.number(
            &format!("{path}/corner_radius"),
            clip.corner_radius,
            Range::NonNegative,
        );
    }

    fn fill(&mut self, path: &str, fill: Option<&Animatable<Color>>) {
        if let Some(fill) = fill {
            self.colors(&format!("{path}/fill"), fill);
        }
    }

    fn stroke(&mut self, path: &str, stroke: Option<&Stroke>) {
        if let Some(stroke) = stroke {
            self.colors(&format!("{path}/stroke/color"), &stroke.color);
            self.animatable(&format!("{path}/stroke/width"), &stroke.width, |v, p, x| {
                v.number(p, *x, Range::NonNegative);
            });
        }
    }

    fn path_command(&mut self, path: &str, command: &PathCommand) {
        match command {
            PathCommand::MoveTo(to) => self.vec2(&format!("{path}/move_to"), to),
            PathCommand::LineTo(to) => self.vec2(&format!("{path}/line_to"), to),
            PathCommand::QuadTo { control, to } => {
                self.vec2(&format!("{path}/quad_to/control"), control);
                self.vec2(&format!("{path}/quad_to/to"), to);
            }
            PathCommand::CubicTo {
                control1,
                control2,
                to,
            } => {
                self.vec2(&format!("{path}/cubic_to/control1"), control1);
                self.vec2(&format!("{path}/cubic_to/control2"), control2);
                self.vec2(&format!("{path}/cubic_to/to"), to);
            }
            PathCommand::Close => {}
        }
    }

    fn sizes(&mut self, path: &str, sizes: &Animatable<Size>) {
        self.animatable(path, sizes, Self::size);
    }

    fn colors(&mut self, path: &str, colors: &Animatable<Color>) {
        self.animatable(path, colors, Self::color);
    }

    /// Checks a static value or every keyframe of a keyframed one.
    fn animatable<T>(
        &mut self,
        path: &str,
        value: &Animatable<T>,
        mut check: impl FnMut(&mut Self, &str, &T),
    ) {
        match value {
            Animatable::Static(value) => check(self, &format!("{path}/static"), value),
            Animatable::Keyframes(keyframes) => {
                let path = format!("{path}/keyframes");
                if keyframes.is_empty() {
                    self.report(
                        ErrorCode::EmptyKeyframes,
                        &path,
                        "a keyframed property needs at least one keyframe",
                    );
                }
                let mut previous = None;
                for (index, keyframe) in keyframes.iter().enumerate() {
                    let path = format!("{path}/{index}");
                    if let Some(previous) = previous {
                        let time = keyframe.time;
                        if time < previous {
                            self.report(
                                ErrorCode::KeyframesUnsorted,
                                format!("{path}/time"),
                                format!(
                                    "the keyframe at {} comes after one at {}; keyframes must be in increasing time order",
                                    time.as_rational(),
                                    previous.as_rational()
                                ),
                            );
                        } else if time == previous {
                            self.report(
                                ErrorCode::KeyframesDuplicateTime,
                                format!("{path}/time"),
                                format!(
                                    "two keyframes in a row are at {}; keyframe times must differ",
                                    time.as_rational()
                                ),
                            );
                        }
                    }
                    previous = Some(keyframe.time);
                    check(self, &format!("{path}/value"), &keyframe.value);
                    self.easing(&format!("{path}/easing"), &keyframe.easing);
                }
            }
        }
    }

    fn easing(&mut self, path: &str, easing: &Easing) {
        if let Easing::CubicBezier { x1, y1, x2, y2 } = *easing {
            let path = format!("{path}/cubic_bezier");
            self.number(&format!("{path}/x1"), x1, Range::Unit);
            self.number(&format!("{path}/y1"), y1, Range::Any);
            self.number(&format!("{path}/x2"), x2, Range::Unit);
            self.number(&format!("{path}/y2"), y2, Range::Any);
        }
    }

    fn vec2(&mut self, path: &str, value: &Vec2) {
        self.number(&format!("{path}/x"), value.x, Range::Any);
        self.number(&format!("{path}/y"), value.y, Range::Any);
    }

    fn size(&mut self, path: &str, value: &Size) {
        self.number(&format!("{path}/width"), value.width, Range::NonNegative);
        self.number(&format!("{path}/height"), value.height, Range::NonNegative);
    }

    fn color(&mut self, path: &str, value: &Color) {
        for (name, channel) in [
            ("r", value.r),
            ("g", value.g),
            ("b", value.b),
            ("a", value.a),
        ] {
            self.number(&format!("{path}/{name}"), channel, Range::Unit);
        }
    }

    fn number(&mut self, path: &str, value: f64, range: Range) {
        if !value.is_finite() {
            self.report(
                ErrorCode::NonFiniteNumber,
                path,
                format!("{value} is not a finite number"),
            );
            return;
        }
        let message = match range {
            Range::Any => return,
            Range::Unit if (0.0..=1.0).contains(&value) => return,
            Range::Unit => format!("{value} is outside the range 0 to 1"),
            Range::NonNegative if value >= 0.0 => return,
            Range::NonNegative => format!("{value} is negative"),
        };
        self.report(ErrorCode::ValueOutOfRange, path, message);
    }
}

fn asset_kind_name(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Image => "image",
        AssetKind::Font => "font",
    }
}

/// A node waiting to be visited, with its JSON Pointer and nesting depth.
type Pending<'a> = (&'a Node, String, usize);

/// The stack that visits a composition's nodes in document order, without
/// recursion.
fn top_level<'a>(nodes: &'a [Node], composition_path: &str) -> Vec<Pending<'a>> {
    nodes
        .iter()
        .enumerate()
        .rev()
        .map(|(index, node)| (node, format!("{composition_path}/nodes/{index}"), 1))
        .collect()
}

/// Pushes a group's children so that the first child is visited next.
fn push_children<'a>(stack: &mut Vec<Pending<'a>>, node: &'a Node, path: &str, depth: usize) {
    if let NodeContent::Group(group) = &node.content {
        for (index, child) in group.children.iter().enumerate().rev() {
            stack.push((child, format!("{path}/content/children/{index}"), depth + 1));
        }
    }
}

/// A composition's `composition` nodes and how deep its nodes nest.
struct References {
    /// The resolved target and the depth of each `composition` node, in
    /// document order.
    targets: Vec<(Option<usize>, usize)>,
    /// The depth of the composition's deepest node, 0 if it has none.
    depth: usize,
}

/// Finds the `composition` nodes that close a cycle of compositions, and how
/// deep the nodes of each composition end up through the compositions it
/// places.
///
/// An iterative depth-first search over the compositions, in document order,
/// follows each composition's references in document order. A reference to a
/// composition still on the search path closes a cycle; that reference is
/// reported, so every cycle yields at least one diagnostic and a simple cycle
/// exactly one. Returns the cycles keyed like [`Validator::cycles`] and the
/// total depths like [`Validator::total_depths`], where a reference that
/// closes a cycle adds nothing to the depth.
fn follow_references(
    project: &Project,
    compositions: &BTreeMap<&str, usize>,
) -> (BTreeMap<(usize, usize), String>, Vec<usize>) {
    let references: Vec<References> = project
        .compositions
        .iter()
        .map(|composition| {
            let mut references = References {
                targets: Vec::new(),
                depth: 0,
            };
            let mut stack = top_level(&composition.nodes, "");
            while let Some((node, path, depth)) = stack.pop() {
                references.depth = references.depth.max(depth);
                if let NodeContent::Composition(reference) = &node.content {
                    let target = compositions.get(reference.composition.as_str()).copied();
                    references.targets.push((target, depth));
                }
                push_children(&mut stack, node, &path, depth);
            }
            references
        })
        .collect();

    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Unvisited,
        OnPath,
        Done,
    }
    let mut state = vec![State::Unvisited; references.len()];
    let mut cycles = BTreeMap::new();
    let mut total_depths = vec![0; references.len()];
    for root in 0..references.len() {
        if state[root] != State::Unvisited {
            continue;
        }
        state[root] = State::OnPath;
        // Each entry is a composition on the search path and the index of its
        // next reference to follow.
        let mut path: Vec<(usize, usize)> = vec![(root, 0)];
        while let Some(&(current, ordinal)) = path.last() {
            let Some(&(target, _)) = references[current].targets.get(ordinal) else {
                // Every composition this one places is done, except those
                // still on the path, whose references close a cycle.
                let own = &references[current];
                total_depths[current] = own
                    .targets
                    .iter()
                    .filter_map(|&(target, depth)| {
                        let target = target?;
                        (state[target] == State::Done)
                            .then(|| depth.saturating_add(total_depths[target]))
                    })
                    .fold(own.depth, usize::max);
                state[current] = State::Done;
                path.pop();
                continue;
            };
            if let Some(top) = path.last_mut() {
                top.1 += 1;
            }
            let Some(target) = target else { continue };
            match state[target] {
                State::Unvisited => {
                    state[target] = State::OnPath;
                    path.push((target, 0));
                }
                State::OnPath => {
                    let start = path
                        .iter()
                        .position(|&(composition, _)| composition == target)
                        .unwrap_or(0);
                    let names: Vec<String> = path[start..]
                        .iter()
                        .map(|&(composition, _)| &project.compositions[composition].id)
                        .chain([&project.compositions[target].id])
                        .map(|id| format!("{id:?}"))
                        .collect();
                    cycles.insert((current, ordinal), names.join(" -> "));
                }
                State::Done => {}
            }
        }
    }
    (cycles, total_depths)
}

#[cfg(test)]
mod tests {
    use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};

    use super::*;
    use crate::model::{
        Asset, Ellipse, Group, Image, Keyframe, Path, Rect, Repeat, RoundedRect, Text, TimeInterval,
    };
    use crate::{MAX_JSON_DEPTH, load_str, to_canonical_string};

    fn rect(id: &str) -> Node {
        Node::new(
            id,
            NodeContent::Rect(Rect {
                size: Animatable::Static(Size {
                    width: 10.0,
                    height: 10.0,
                }),
                fill: None,
                stroke: None,
            }),
        )
    }

    fn group(id: &str, children: Vec<Node>) -> Node {
        Node::new(id, NodeContent::Group(Group { children }))
    }

    fn instance(id: &str, composition: &str) -> Node {
        Node::new(
            id,
            NodeContent::Composition(CompositionRef {
                composition: composition.to_owned(),
            }),
        )
    }

    fn composition(id: &str, nodes: Vec<Node>) -> Composition {
        Composition {
            id: id.to_owned(),
            width: 64,
            height: 32,
            frame_rate: FrameRate::FPS_30,
            duration: Duration::from_secs(2),
            nodes,
        }
    }

    fn project(nodes: Vec<Node>) -> Project {
        Project {
            version: FORMAT_VERSION,
            revision: 0,
            assets: Vec::new(),
            compositions: vec![composition("main", nodes)],
        }
    }

    fn time(text: &str) -> Timestamp {
        Timestamp::new(text.parse::<Rational>().unwrap())
    }

    fn keyframes(times: &[&str]) -> Animatable<f64> {
        Animatable::Keyframes(
            times
                .iter()
                .map(|t| Keyframe {
                    time: time(t),
                    value: 0.5,
                    easing: Easing::Linear,
                })
                .collect(),
        )
    }

    /// The code, path and node id of each diagnostic.
    fn found(project: &Project) -> Vec<(ErrorCode, String, Option<String>)> {
        validate(project)
            .into_iter()
            .map(|d| (d.code, d.path, d.node_id))
            .collect()
    }

    fn one(
        code: ErrorCode,
        path: &str,
        node_id: Option<&str>,
    ) -> Vec<(ErrorCode, String, Option<String>)> {
        vec![(code, path.to_owned(), node_id.map(str::to_owned))]
    }

    #[test]
    fn starter_is_valid() {
        assert_eq!(validate(&Project::starter()), []);
    }

    #[test]
    fn version_must_match() {
        let mut p = project(vec![]);
        p.version = 7;
        assert_eq!(
            found(&p),
            one(ErrorCode::UnsupportedVersion, "/version", None)
        );
    }

    #[test]
    fn empty_ids() {
        let mut p = project(vec![rect("")]);
        p.compositions[0].id = String::new();
        p.assets.push(Asset {
            id: String::new(),
            kind: AssetKind::Image,
            path: "a.png".to_owned(),
        });
        assert_eq!(
            found(&p),
            [
                (ErrorCode::EmptyId, "/assets/0".to_owned(), None),
                (ErrorCode::EmptyId, "/compositions/0".to_owned(), None),
                (
                    ErrorCode::EmptyId,
                    "/compositions/0/nodes/0".to_owned(),
                    None
                ),
            ]
        );
    }

    #[test]
    fn node_ids_are_unique_across_the_project() {
        let mut p = project(vec![rect("a"), group("g", vec![rect("b"), rect("a")])]);
        p.compositions.push(composition("other", vec![rect("b")]));
        assert_eq!(
            found(&p),
            [
                (
                    ErrorCode::DuplicateId,
                    "/compositions/0/nodes/1/content/children/1".to_owned(),
                    Some("a".to_owned())
                ),
                (
                    ErrorCode::DuplicateId,
                    "/compositions/1/nodes/0".to_owned(),
                    Some("b".to_owned())
                ),
            ]
        );
    }

    fn named(id: &str, name: &str) -> Node {
        Node {
            name: Some(name.to_owned()),
            ..rect(id)
        }
    }

    #[test]
    fn invalid_names_are_reported_once_at_the_name() {
        let too_long = "n".repeat(MAX_NAME_LENGTH + 1);
        for name in ["", "Bar\n1", "tab\there", "\u{7f}", too_long.as_str()] {
            assert_eq!(
                found(&project(vec![named("a", name)])),
                one(
                    ErrorCode::InvalidName,
                    "/compositions/0/nodes/0/name",
                    Some("a")
                ),
                "name {name:?}"
            );
        }
        // An empty name that also has no id still gets exactly one
        // `invalid_name`, without a node id.
        let both = found(&project(vec![named("", "")]));
        assert_eq!(
            both,
            [
                (
                    ErrorCode::EmptyId,
                    "/compositions/0/nodes/0".to_owned(),
                    None
                ),
                (
                    ErrorCode::InvalidName,
                    "/compositions/0/nodes/0/name".to_owned(),
                    None
                ),
            ]
        );
    }

    #[test]
    fn invalid_names_of_nested_nodes_point_at_the_nested_name() {
        let p = project(vec![group("g", vec![rect("a"), named("b", "")])]);
        assert_eq!(
            found(&p),
            one(
                ErrorCode::InvalidName,
                "/compositions/0/nodes/0/content/children/1/name",
                Some("b")
            )
        );
    }

    #[test]
    fn valid_names_need_not_be_unique_and_may_equal_an_id() {
        let at_limit = "n".repeat(MAX_NAME_LENGTH);
        let wide_at_limit = "\u{d55c}".repeat(MAX_NAME_LENGTH);
        let p = project(vec![
            rect("unnamed"),
            named("a", &at_limit),
            named("b", &wide_at_limit),
            named("c", "Bar 1 fill"),
            named("d", "Bar 1 fill"),
            named("e", "Titel \u{fc}ber alles \u{d55c}\u{ae00}"),
            named("f", "a"),
            named("g", "g"),
        ]);
        assert_eq!(found(&p), []);
    }

    #[test]
    fn composition_and_asset_ids_are_unique_within_their_kind() {
        let mut p = project(vec![rect("main")]);
        p.compositions.push(composition("main", vec![]));
        let asset = |id: &str| Asset {
            id: id.to_owned(),
            kind: AssetKind::Image,
            path: "a.png".to_owned(),
        };
        p.assets = vec![asset("main"), asset("x"), asset("main")];
        assert_eq!(
            found(&p),
            [
                (ErrorCode::DuplicateId, "/assets/2".to_owned(), None),
                (ErrorCode::DuplicateId, "/compositions/1".to_owned(), None),
            ]
        );
    }

    #[test]
    fn asset_references_must_resolve_to_the_right_kind() {
        let image = |asset: &str| {
            Node::new(
                "image",
                NodeContent::Image(Image {
                    asset: asset.to_owned(),
                    size: Animatable::Static(Size {
                        width: 1.0,
                        height: 1.0,
                    }),
                }),
            )
        };
        let text = |font: Option<&str>| {
            Node::new(
                "text",
                NodeContent::Text(Text {
                    text: "hi".to_owned(),
                    font: font.map(str::to_owned),
                    font_weight: FontWeight::Regular,
                    font_size: Animatable::Static(12.0),
                    letter_spacing: Animatable::Static(0.0),
                    color: Animatable::Static(Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                }),
            )
        };
        let mut p = project(vec![image("logo")]);
        p.assets.push(Asset {
            id: "logo".to_owned(),
            kind: AssetKind::Image,
            path: "logo.png".to_owned(),
        });
        p.assets.push(Asset {
            id: "inter".to_owned(),
            kind: AssetKind::Font,
            path: "inter.ttf".to_owned(),
        });
        assert_eq!(validate(&p), []);

        for (node, path) in [
            (image("missing"), "/content/asset"),
            (image("inter"), "/content/asset"),
            (text(Some("logo")), "/content/font"),
            (text(Some("missing")), "/content/font"),
        ] {
            let id = node.id.clone();
            p.compositions[0].nodes = vec![node];
            assert_eq!(
                found(&p),
                one(
                    ErrorCode::DanglingAssetReference,
                    &format!("/compositions/0/nodes/0{path}"),
                    Some(&id)
                )
            );
        }
        p.compositions[0].nodes = vec![text(None), text(Some("inter"))];
        p.compositions[0].nodes[1].id = "text2".to_owned();
        assert_eq!(validate(&p), []);
    }

    fn styled_text(font: Option<&str>, weight: FontWeight, spacing: Animatable<f64>) -> Node {
        Node::new(
            "title",
            NodeContent::Text(Text {
                text: "Eidorythm".to_owned(),
                font: font.map(str::to_owned),
                font_weight: weight,
                font_size: Animatable::Static(48.0),
                letter_spacing: spacing,
                color: Animatable::Static(Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                }),
            }),
        )
    }

    fn with_font_asset(nodes: Vec<Node>) -> Project {
        let mut p = project(nodes);
        p.assets.push(Asset {
            id: "inter".to_owned(),
            kind: AssetKind::Font,
            path: "inter.ttf".to_owned(),
        });
        p
    }

    #[test]
    fn semibold_built_in_font_is_valid() {
        let node = styled_text(None, FontWeight::Semibold, Animatable::Static(-2.5));
        assert_eq!(validate(&project(vec![node])), []);
    }

    #[test]
    fn font_weight_must_be_regular_with_a_font_asset() {
        let regular = styled_text(Some("inter"), FontWeight::Regular, Animatable::Static(0.0));
        assert_eq!(validate(&with_font_asset(vec![regular])), []);

        let semibold = styled_text(Some("inter"), FontWeight::Semibold, Animatable::Static(0.0));
        let diagnostics = validate(&with_font_asset(vec![semibold]));
        assert_eq!(
            diagnostics
                .iter()
                .map(|d| (d.code, d.path.clone(), d.node_id.clone()))
                .collect::<Vec<_>>(),
            one(
                ErrorCode::ValueOutOfRange,
                "/compositions/0/nodes/0/content/font_weight",
                Some("title")
            )
        );
        assert!(
            diagnostics[0]
                .message
                .contains("font asset decides its own weight")
        );
    }

    #[test]
    fn letter_spacing_must_be_finite() {
        let node = styled_text(None, FontWeight::Regular, Animatable::Static(f64::NAN));
        assert_eq!(
            found(&project(vec![node])),
            one(
                ErrorCode::NonFiniteNumber,
                "/compositions/0/nodes/0/content/letter_spacing/static",
                Some("title")
            )
        );

        let keyframed = Animatable::Keyframes(vec![
            Keyframe {
                time: time("0"),
                value: 0.0,
                easing: Easing::Linear,
            },
            Keyframe {
                time: time("1"),
                value: f64::INFINITY,
                easing: Easing::Linear,
            },
        ]);
        let node = styled_text(None, FontWeight::Semibold, keyframed);
        assert_eq!(
            found(&project(vec![node])),
            one(
                ErrorCode::NonFiniteNumber,
                "/compositions/0/nodes/0/content/letter_spacing/keyframes/1/value",
                Some("title")
            )
        );
    }

    #[test]
    fn negative_letter_spacing_is_valid() {
        let node = styled_text(None, FontWeight::Regular, Animatable::Static(-12.0));
        assert_eq!(validate(&project(vec![node])), []);
    }

    #[test]
    fn composition_references_must_resolve() {
        let p = project(vec![instance("i", "nowhere")]);
        assert_eq!(
            found(&p),
            one(
                ErrorCode::DanglingCompositionReference,
                "/compositions/0/nodes/0/content/composition",
                Some("i")
            )
        );
    }

    #[test]
    fn self_reference_is_a_cycle() {
        let p = project(vec![group("g", vec![instance("me", "main")])]);
        assert_eq!(
            found(&p),
            one(
                ErrorCode::CompositionCycle,
                "/compositions/0/nodes/0/content/children/0/content/composition",
                Some("me")
            )
        );
    }

    #[test]
    fn longer_cycle_is_reported_once_at_the_closing_reference() {
        let p = Project {
            version: FORMAT_VERSION,
            revision: 0,
            assets: Vec::new(),
            compositions: vec![
                composition("a", vec![instance("a_to_b", "b"), instance("a_to_d", "d")]),
                composition("b", vec![instance("b_to_c", "c")]),
                composition("c", vec![instance("c_to_a", "a"), instance("c_to_d", "d")]),
                composition("d", vec![]),
            ],
        };
        let errors = validate(&p);
        assert_eq!(errors.len(), 1, "{errors:#?}");
        assert_eq!(errors[0].code, ErrorCode::CompositionCycle);
        assert_eq!(
            errors[0].path,
            "/compositions/2/nodes/0/content/composition"
        );
        assert_eq!(errors[0].node_id.as_deref(), Some("c_to_a"));
        assert!(
            errors[0].message.contains(r#""a" -> "b" -> "c" -> "a""#),
            "{}",
            errors[0].message
        );
    }

    #[test]
    fn shared_compositions_without_a_cycle_are_valid() {
        // A diamond: a uses b and c, both use d.
        let p = Project {
            version: FORMAT_VERSION,
            revision: 0,
            assets: Vec::new(),
            compositions: vec![
                composition("a", vec![instance("ab", "b"), instance("ac", "c")]),
                composition("b", vec![instance("bd", "d")]),
                composition("c", vec![instance("cd", "d")]),
                composition("d", vec![rect("leaf")]),
            ],
        };
        assert_eq!(validate(&p), []);
    }

    #[test]
    fn keyframe_order() {
        let mut node = rect("r");
        node.opacity = keyframes(&["0", "1", "1", "1/2", "2"]);
        let p = project(vec![node]);
        assert_eq!(
            found(&p),
            [
                (
                    ErrorCode::KeyframesDuplicateTime,
                    "/compositions/0/nodes/0/opacity/keyframes/2/time".to_owned(),
                    Some("r".to_owned())
                ),
                (
                    ErrorCode::KeyframesUnsorted,
                    "/compositions/0/nodes/0/opacity/keyframes/3/time".to_owned(),
                    Some("r".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn empty_keyframes() {
        let mut node = rect("r");
        node.transform.rotation = Animatable::Keyframes(Vec::new());
        assert_eq!(
            found(&project(vec![node])),
            one(
                ErrorCode::EmptyKeyframes,
                "/compositions/0/nodes/0/transform/rotation/keyframes",
                Some("r")
            )
        );
    }

    #[test]
    fn number_ranges() {
        let stroke = Some(Stroke {
            color: Animatable::Static(Color {
                r: 0.0,
                g: 1.5,
                b: 0.0,
                a: 1.0,
            }),
            width: Animatable::Static(-1.0),
        });
        let mut shape = Node::new(
            "shape",
            NodeContent::RoundedRect(RoundedRect {
                size: Animatable::Static(Size {
                    width: -2.0,
                    height: 1.0,
                }),
                corner_radius: Animatable::Static(-3.0),
                fill: Some(Animatable::Keyframes(vec![Keyframe {
                    time: Timestamp::ZERO,
                    value: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: -0.1,
                    },
                    easing: Easing::CubicBezier {
                        x1: 1.1,
                        y1: -5.0,
                        x2: -0.1,
                        y2: 5.0,
                    },
                }])),
                stroke,
            }),
        );
        shape.opacity = Animatable::Static(1.01);
        shape.clip = Some(Clip {
            origin: Vec2 { x: -9.0, y: -9.0 },
            size: Size {
                width: 1.0,
                height: -1.0,
            },
            corner_radius: -0.5,
        });
        shape.repeat = Some(Repeat {
            period: Duration::ZERO,
            count: 0,
        });
        shape.visibility = vec![
            TimeInterval {
                start: time("1"),
                end: time("2"),
            },
            TimeInterval {
                start: time("2"),
                end: time("2"),
            },
            TimeInterval {
                start: time("3"),
                end: time("1"),
            },
        ];
        let paths: Vec<String> = validate(&project(vec![shape]))
            .into_iter()
            .map(|d| {
                assert_eq!(d.code, ErrorCode::ValueOutOfRange, "{d}");
                assert_eq!(d.node_id.as_deref(), Some("shape"));
                d.path.replace("/compositions/0/nodes/0", "")
            })
            .collect();
        assert_eq!(
            paths,
            [
                "/opacity/static",
                "/clip/size/height",
                "/clip/corner_radius",
                "/repeat/period",
                "/repeat/count",
                "/visibility/1",
                "/visibility/2",
                "/content/size/static/width",
                "/content/corner_radius/static",
                "/content/fill/keyframes/0/value/a",
                "/content/fill/keyframes/0/easing/cubic_bezier/x1",
                "/content/fill/keyframes/0/easing/cubic_bezier/x2",
                "/content/stroke/color/static/g",
                "/content/stroke/width/static",
            ]
        );
    }

    #[test]
    fn boundary_values_are_in_range() {
        let mut node = Node::new(
            "e",
            NodeContent::Ellipse(Ellipse {
                size: Animatable::Static(Size {
                    width: 0.0,
                    height: -0.0,
                }),
                fill: Some(Animatable::Static(Color {
                    r: 0.0,
                    g: 1.0,
                    b: 0.0,
                    a: 1.0,
                })),
                stroke: None,
            }),
        );
        node.opacity = Animatable::Static(0.0);
        node.repeat = Some(Repeat {
            period: Duration::new(Rational::new(1, 1000).unwrap()),
            count: 1,
        });
        assert_eq!(validate(&project(vec![node])), []);
    }

    #[test]
    fn non_finite_numbers() {
        let mut node = Node::new(
            "p",
            NodeContent::Path(Path {
                commands: vec![
                    PathCommand::MoveTo(Vec2 { x: 0.0, y: 0.0 }),
                    PathCommand::CubicTo {
                        control1: Vec2 { x: 1.0, y: 1.0 },
                        control2: Vec2 {
                            x: f64::NAN,
                            y: 1.0,
                        },
                        to: Vec2 { x: 2.0, y: 2.0 },
                    },
                    PathCommand::Close,
                ],
                fill: None,
                stroke: None,
            }),
        );
        node.opacity = Animatable::Static(f64::NAN);
        node.transform.rotation = Animatable::Static(f64::NEG_INFINITY);
        assert_eq!(
            found(&project(vec![node])),
            [
                (
                    ErrorCode::NonFiniteNumber,
                    "/compositions/0/nodes/0/transform/rotation/static".to_owned(),
                    Some("p".to_owned())
                ),
                (
                    ErrorCode::NonFiniteNumber,
                    "/compositions/0/nodes/0/opacity/static".to_owned(),
                    Some("p".to_owned())
                ),
                (
                    ErrorCode::NonFiniteNumber,
                    "/compositions/0/nodes/0/content/commands/1/cubic_to/control2/x".to_owned(),
                    Some("p".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn asset_paths() {
        let cases = [
            ("logo.png", None),
            ("./assets/./logo.png", None),
            ("assets/../logo.png", None),
            ("a/b/../../c/logo.png", None),
            ("..file.png", None),
            ("/etc/passwd", Some(ErrorCode::AbsoluteAssetPath)),
            ("assets\\logo.png", Some(ErrorCode::AbsoluteAssetPath)),
            ("C:/logo.png", Some(ErrorCode::AbsoluteAssetPath)),
            ("c:logo.png", Some(ErrorCode::AbsoluteAssetPath)),
            ("../logo.png", Some(ErrorCode::AssetPathEscapesProject)),
            (
                "assets/../../logo.png",
                Some(ErrorCode::AssetPathEscapesProject),
            ),
            ("a/./../b/../..", Some(ErrorCode::AssetPathEscapesProject)),
            ("", Some(ErrorCode::ValueOutOfRange)),
            (".", Some(ErrorCode::ValueOutOfRange)),
            ("assets/..", Some(ErrorCode::ValueOutOfRange)),
        ];
        for (path, code) in cases {
            let mut p = project(vec![]);
            p.assets.push(Asset {
                id: "a".to_owned(),
                kind: AssetKind::Image,
                path: path.to_owned(),
            });
            let codes: Vec<(ErrorCode, String)> =
                validate(&p).into_iter().map(|d| (d.code, d.path)).collect();
            let expected: Vec<(ErrorCode, String)> = code
                .map(|c| (c, "/assets/0/path".to_owned()))
                .into_iter()
                .collect();
            assert_eq!(codes, expected, "{path:?}");
        }
    }

    #[test]
    fn canvas_size_limits() {
        let mut p = project(vec![]);
        let canvas = |p: &mut Project, width: u32, height: u32| {
            p.compositions[0].width = width;
            p.compositions[0].height = height;
            validate(p)
                .into_iter()
                .map(|d| (d.code, d.path))
                .collect::<Vec<_>>()
        };
        assert_eq!(canvas(&mut p, 4096, 4096), []);
        assert_eq!(canvas(&mut p, MAX_CANVAS_DIMENSION, 2048), []);
        assert_eq!(
            canvas(&mut p, 4097, 4096),
            [(ErrorCode::LimitCanvasSize, "/compositions/0".to_owned())]
        );
        assert_eq!(
            canvas(&mut p, MAX_CANVAS_DIMENSION + 1, 1),
            [(
                ErrorCode::LimitCanvasSize,
                "/compositions/0/width".to_owned()
            )]
        );
        assert_eq!(
            canvas(&mut p, 0, u32::MAX),
            [
                (
                    ErrorCode::ValueOutOfRange,
                    "/compositions/0/width".to_owned()
                ),
                (
                    ErrorCode::LimitCanvasSize,
                    "/compositions/0/height".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn frame_count_limits() {
        let mut p = project(vec![]);
        let frames = |p: &mut Project, duration: &str, fps: FrameRate| {
            p.compositions[0].duration = Duration::new(duration.parse().unwrap());
            p.compositions[0].frame_rate = fps;
            validate(p)
                .into_iter()
                .map(|d| (d.code, d.path))
                .collect::<Vec<_>>()
        };
        let over = [(ErrorCode::LimitFrameCount, "/compositions/0".to_owned())];
        assert_eq!(frames(&mut p, "7200", FrameRate::FPS_30), []);
        assert_eq!(frames(&mut p, "7200.01", FrameRate::FPS_30), over);
        // 3600 s at 60 fps is exactly the limit.
        assert_eq!(frames(&mut p, "3600", FrameRate::FPS_60), []);
        // 7207.2 s at 30000/1001 fps is exactly 216_000 frames; a little more
        // rounds up to one frame over.
        assert_eq!(frames(&mut p, "7207.2", FrameRate::NTSC_30), []);
        assert_eq!(frames(&mut p, "7207.21", FrameRate::NTSC_30), over);
        // The product overflows i64 and counts as over the limit.
        let huge = FrameRate::new(i64::MAX, 1).unwrap();
        assert_eq!(frames(&mut p, "4", huge), over);
        assert_eq!(
            frames(&mut p, "0", FrameRate::FPS_30),
            [(
                ErrorCode::ValueOutOfRange,
                "/compositions/0/duration".to_owned()
            )]
        );
        assert_eq!(
            frames(&mut p, "-1/2", FrameRate::FPS_30),
            [(
                ErrorCode::ValueOutOfRange,
                "/compositions/0/duration".to_owned()
            )]
        );
    }

    #[test]
    fn node_count_limit_is_reported_once_at_the_first_node_over() {
        let nodes: Vec<Node> = (0..MAX_NODES).map(|i| rect(&format!("n{i}"))).collect();
        let mut p = project(nodes);
        assert_eq!(validate(&p), []);
        p.compositions.push(composition(
            "second",
            vec![group("over", vec![rect("over2")])],
        ));
        assert_eq!(
            found(&p),
            one(
                ErrorCode::LimitNodeCount,
                "/compositions/1/nodes/0",
                Some("over")
            )
        );
    }

    /// A chain of `levels` nested groups whose innermost node holds the most
    /// deeply nested JSON a node can contain.
    fn nested(levels: usize) -> Node {
        let mut node = Node::new(
            format!("n{levels}"),
            NodeContent::Rect(Rect {
                size: Animatable::Static(Size {
                    width: 1.0,
                    height: 1.0,
                }),
                fill: None,
                stroke: Some(Stroke {
                    color: Animatable::Keyframes(vec![Keyframe {
                        time: Timestamp::ZERO,
                        value: Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 1.0,
                        },
                        easing: Easing::CubicBezier {
                            x1: 0.5,
                            y1: 0.0,
                            x2: 0.5,
                            y2: 1.0,
                        },
                    }]),
                    width: Animatable::Static(1.0),
                }),
            }),
        );
        for level in (1..levels).rev() {
            node = group(&format!("n{level}"), vec![node]);
        }
        node
    }

    fn json_depth(value: &serde_json::Value) -> usize {
        match value {
            serde_json::Value::Array(items) => 1 + items.iter().map(json_depth).max().unwrap_or(0),
            serde_json::Value::Object(map) => 1 + map.values().map(json_depth).max().unwrap_or(0),
            _ => 0,
        }
    }

    #[test]
    fn nesting_at_the_limit_loads_and_validates() {
        let p = project(vec![nested(MAX_NESTING_DEPTH)]);
        let text = to_canonical_string(&p).unwrap();
        let depth = json_depth(&serde_json::from_str(&text).unwrap());
        assert_eq!(depth, 3 * MAX_NESTING_DEPTH + 2 + 7);
        assert!(depth <= MAX_JSON_DEPTH);
        assert_eq!(load_str(&text).unwrap(), p);
        assert_eq!(validate(&p), []);
    }

    #[test]
    fn nesting_over_the_limit_is_reported_at_the_first_node_too_deep() {
        let mut p = project(vec![nested(MAX_NESTING_DEPTH + 2)]);
        let deepest = format!(
            "/compositions/0/nodes/0{}",
            "/content/children/0".repeat(MAX_NESTING_DEPTH)
        );
        assert_eq!(
            found(&p),
            one(ErrorCode::LimitNestingDepth, &deepest, Some("n33"))
        );
        assert!(load_str(&to_canonical_string(&p).unwrap()).is_ok());

        // A sibling branch at the same depth is reported too.
        p.compositions[0].nodes.push(nested(MAX_NESTING_DEPTH + 1));
        p.compositions[0].nodes[1] = rename(p.compositions[0].nodes[1].clone(), "m");
        assert_eq!(validate(&p).len(), 2);
    }

    /// `levels` compositions `c0`, `c1`, ..., each placing the next with one
    /// `composition` node `p<i>`; the last holds one rect `leaf`. The leaf
    /// ends up at depth `levels` when `c0` is evaluated.
    fn chain(levels: usize) -> Project {
        let compositions = (0..levels)
            .map(|level| {
                let node = if level + 1 < levels {
                    instance(&format!("p{level}"), &format!("c{}", level + 1))
                } else {
                    rect("leaf")
                };
                composition(&format!("c{level}"), vec![node])
            })
            .collect();
        Project {
            version: FORMAT_VERSION,
            revision: 0,
            assets: Vec::new(),
            compositions,
        }
    }

    #[test]
    fn nested_compositions_at_the_total_limit_are_valid() {
        assert_eq!(validate(&chain(MAX_TOTAL_NESTING_DEPTH)), []);
    }

    #[test]
    fn nested_compositions_over_the_total_limit_are_reported_once() {
        assert_eq!(
            found(&chain(MAX_TOTAL_NESTING_DEPTH + 1)),
            one(
                ErrorCode::LimitNestingDepth,
                "/compositions/0/nodes/0",
                Some("p0")
            )
        );

        // Only the first composition node that goes past the limit is
        // reported, however long the chain; `c<i>` reaches depth
        // `levels - i`.
        let levels = 5000;
        let first = levels - MAX_TOTAL_NESTING_DEPTH - 1;
        let errors = validate(&chain(levels));
        assert_eq!(errors.len(), 1, "{errors:#?}");
        assert_eq!(errors[0].code, ErrorCode::LimitNestingDepth);
        assert_eq!(errors[0].path, format!("/compositions/{first}/nodes/0"));
        assert_eq!(errors[0].node_id, Some(format!("p{first}")));
        assert!(
            errors[0]
                .message
                .contains(&format!("{} levels deep", MAX_TOTAL_NESTING_DEPTH + 1)),
            "{}",
            errors[0].message
        );
    }

    #[test]
    fn total_depth_adds_the_depth_of_each_composition_node() {
        // Compositions s0, s1, ... each place the next from depth
        // MAX_NESTING_DEPTH, and the last nests MAX_NESTING_DEPTH deep, so
        // the deepest node of s0 is exactly at the total limit.
        assert_eq!(MAX_TOTAL_NESTING_DEPTH % MAX_NESTING_DEPTH, 0);
        let placing = MAX_TOTAL_NESTING_DEPTH / MAX_NESTING_DEPTH - 1;
        let mut compositions: Vec<Composition> = (0..placing)
            .map(|index| {
                let mut node = instance(&format!("s{index}"), &format!("s{}", index + 1));
                for level in (1..MAX_NESTING_DEPTH).rev() {
                    node = group(&format!("s{index}_g{level}"), vec![node]);
                }
                composition(&format!("s{index}"), vec![node])
            })
            .collect();
        compositions.push(composition(
            &format!("s{placing}"),
            vec![nested(MAX_NESTING_DEPTH)],
        ));
        let mut p = Project {
            version: FORMAT_VERSION,
            revision: 0,
            assets: Vec::new(),
            compositions,
        };
        assert_eq!(validate(&p), []);

        // Placing s0 even from a top-level node goes one level past it.
        p.compositions
            .push(composition("top", vec![instance("place_s0", "s0")]));
        assert_eq!(
            found(&p),
            one(
                ErrorCode::LimitNestingDepth,
                &format!("/compositions/{}/nodes/0", placing + 1),
                Some("place_s0")
            )
        );
    }

    fn rename(mut node: Node, prefix: &str) -> Node {
        let mut stack = vec![&mut node];
        while let Some(node) = stack.pop() {
            node.id = format!("{prefix}{}", node.id);
            if let NodeContent::Group(group) = &mut node.content {
                stack.extend(group.children.iter_mut());
            }
        }
        node
    }

    #[test]
    fn many_problems_are_reported_together_in_document_order() {
        let mut first = rect("dup");
        first.opacity = Animatable::Static(2.0);
        let mut second = rect("dup");
        second.opacity = keyframes(&["1", "0"]);
        let mut p = project(vec![first, group("g", vec![second, instance("i", "gone")])]);
        p.assets.push(Asset {
            id: "a".to_owned(),
            kind: AssetKind::Font,
            path: "../font.ttf".to_owned(),
        });
        p.compositions[0].width = 0;
        p.compositions
            .push(composition("loop", vec![instance("self", "loop")]));
        assert_eq!(
            found(&p),
            [
                (
                    ErrorCode::AssetPathEscapesProject,
                    "/assets/0/path".to_owned(),
                    None
                ),
                (
                    ErrorCode::ValueOutOfRange,
                    "/compositions/0/width".to_owned(),
                    None
                ),
                (
                    ErrorCode::ValueOutOfRange,
                    "/compositions/0/nodes/0/opacity/static".to_owned(),
                    Some("dup".to_owned())
                ),
                (
                    ErrorCode::DuplicateId,
                    "/compositions/0/nodes/1/content/children/0".to_owned(),
                    Some("dup".to_owned())
                ),
                (
                    ErrorCode::KeyframesUnsorted,
                    "/compositions/0/nodes/1/content/children/0/opacity/keyframes/1/time"
                        .to_owned(),
                    Some("dup".to_owned())
                ),
                (
                    ErrorCode::DanglingCompositionReference,
                    "/compositions/0/nodes/1/content/children/1/content/composition".to_owned(),
                    Some("i".to_owned())
                ),
                (
                    ErrorCode::CompositionCycle,
                    "/compositions/1/nodes/0/content/composition".to_owned(),
                    Some("self".to_owned())
                ),
            ]
        );
    }
}
