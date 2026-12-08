//! The commands: each loads what it needs and returns its [`Output`] or the
//! diagnostics explaining why it failed.

use std::ffi::OsString;
use std::fmt::Display;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use eidorythm_eval::{EvaluatedContent, EvaluatedNode, EvaluatedScene, EvaluatedStroke};
use eidorythm_render::{
    AssetError, BackendInfo, BackendKind, CpuRenderer, LowerError, MAX_DIMENSION, MAX_PIXELS,
    Renderer, encode_png, is_valid_size, load_assets, lower,
};
use eidorythm_scene::{
    Asset, AssetKind, Color, Composition, Diagnostic, ErrorCode, FontWeight, MAX_INPUT_BYTES, Node,
    NodeContent, Project, SaveError, Size, json_schema, load_and_validate, to_canonical_string,
};
use eidorythm_time::Timestamp;
use serde::Serialize;

use crate::report::Output;

/// The file name `init` writes.
pub const PROJECT_FILE: &str = "project.eido";

/// Reads, loads and validates a project file.
///
/// A file that cannot be read is an [`ErrorCode::IoError`] at the document
/// root, bytes that are not UTF-8 are [`ErrorCode::InvalidJson`], and a file
/// larger than [`MAX_INPUT_BYTES`] is [`ErrorCode::LimitInputSize`] without
/// being read to the end.
pub fn load(path: &Path) -> Result<Project, Vec<Diagnostic>> {
    let bytes = read_at_most(path, MAX_INPUT_BYTES).map_err(|err| {
        vec![Diagnostic::new(
            ErrorCode::IoError,
            "",
            format!("cannot read {}: {err}", path.display()),
        )]
    })?;
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(vec![Diagnostic::new(
            ErrorCode::LimitInputSize,
            "",
            format!(
                "{} is larger than the limit of {MAX_INPUT_BYTES} bytes",
                path.display()
            ),
        )]);
    }
    let text = String::from_utf8(bytes).map_err(|err| {
        vec![Diagnostic::new(
            ErrorCode::InvalidJson,
            "",
            format!("{} is not UTF-8 text: {err}", path.display()),
        )]
    })?;
    load_and_validate(&text)
}

/// Reads up to `limit + 1` bytes, enough to tell whether the file is over
/// the limit without holding all of a huge file in memory.
fn read_at_most(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let cap = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    File::open(path)?.take(cap).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The output of `init`.
#[derive(Debug, Serialize)]
pub struct Created {
    /// The path of the written project file.
    created: String,
}

impl Output for Created {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(out, "created {}", self.created)
    }
}

/// Writes the starter project in canonical form to `<dir>/project.eido`,
/// creating `dir` if needed. An existing file is left untouched and is an
/// error.
pub fn init(dir: &Path) -> Result<Created, Vec<Diagnostic>> {
    let text = to_canonical_string(&Project::starter()).map_err(|err| vec![save_error(err)])?;
    fs::create_dir_all(dir).map_err(|err| {
        vec![io_error(format!(
            "cannot create the directory {}: {err}",
            dir.display()
        ))]
    })?;
    let path = dir.join(PROJECT_FILE);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|err| {
            let message = if err.kind() == io::ErrorKind::AlreadyExists {
                format!(
                    "{} already exists; init never overwrites a file",
                    path.display()
                )
            } else {
                format!("cannot create {}: {err}", path.display())
            };
            vec![io_error(message)]
        })?;
    if let Err(err) = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        // The file is new and incomplete; removing it lets a retry succeed.
        let _ = fs::remove_file(&path);
        return Err(vec![io_error(format!(
            "cannot write {}: {err}",
            path.display()
        ))]);
    }
    Ok(Created {
        created: path.display().to_string(),
    })
}

/// A diagnostic about a file operation.
fn io_error(message: String) -> Diagnostic {
    Diagnostic::new(ErrorCode::IoError, "", message)
}

/// A diagnostic for a project that cannot be saved.
fn save_error(err: SaveError) -> Diagnostic {
    match err {
        SaveError::NonFiniteNumber { path } => Diagnostic::new(
            ErrorCode::NonFiniteNumber,
            path,
            "the number is NaN or infinite",
        ),
        SaveError::Serialize(message) => Diagnostic::new(ErrorCode::InvalidStructure, "", message),
    }
}

/// The output of a successful `validate`.
#[derive(Debug, Serialize)]
pub struct Validation {
    /// Always `true`; failures are reported as diagnostics instead.
    valid: bool,
    /// Always empty, so success and failure share one shape.
    errors: Vec<Diagnostic>,
    /// The checked file, for the text form.
    #[serde(skip)]
    file: String,
}

impl Output for Validation {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(out, "{}: valid", self.file)
    }
}

/// Checks a project file.
pub fn validate(file: &Path) -> Result<Validation, Vec<Diagnostic>> {
    load(file)?;
    Ok(Validation {
        valid: true,
        errors: Vec::new(),
        file: file.display().to_string(),
    })
}

/// The output of `inspect`.
#[derive(Debug, Serialize)]
pub struct Inspection {
    /// The format version of the file.
    version: u32,
    /// The assets, as stored.
    assets: Vec<Asset>,
    /// A summary of every composition, in document order.
    compositions: Vec<CompositionSummary>,
    /// The number of nodes in the whole project.
    node_count: usize,
}

/// One composition in [`Inspection`].
#[derive(Debug, Serialize)]
struct CompositionSummary {
    id: String,
    width: u32,
    height: u32,
    /// The exact frame rate, written like the file writes it.
    frame_rate: String,
    /// The exact duration in seconds, written like the file writes it.
    duration: String,
    /// The number of frames that start before the end of the duration.
    frame_count: Option<u64>,
    node_count: usize,
    /// Every node of the composition, depth first in document order.
    nodes: Vec<NodeSummary>,
}

/// One node in [`CompositionSummary`].
#[derive(Debug, Serialize)]
struct NodeSummary {
    id: String,
    kind: &'static str,
}

impl Output for Inspection {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(out, "version {}", self.version)?;
        writeln!(out, "assets {}", self.assets.len())?;
        for asset in &self.assets {
            let kind = match asset.kind {
                AssetKind::Image => "image",
                AssetKind::Font => "font",
            };
            writeln!(out, "  {kind} {} {}", asset.id, asset.path)?;
        }
        for composition in &self.compositions {
            let frames = composition.frame_count.map_or_else(
                || "too many frames".to_owned(),
                |frames| count(frames, "frame"),
            );
            writeln!(
                out,
                "composition {}: {}x{}, {} fps, {} s, {frames}, {}",
                composition.id,
                composition.width,
                composition.height,
                composition.frame_rate,
                composition.duration,
                count(composition.node_count, "node"),
            )?;
            for node in &composition.nodes {
                writeln!(out, "  {} {}", node.kind, node.id)?;
            }
        }
        writeln!(out, "nodes {}", self.node_count)
    }
}

/// `n` followed by `noun`, with an `s` unless `n` is 1.
fn count(n: impl Display, noun: &str) -> String {
    let n = n.to_string();
    if n == "1" {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// Summarizes a project file.
pub fn inspect(file: &Path) -> Result<Inspection, Vec<Diagnostic>> {
    let project = load(file)?;
    let compositions: Vec<CompositionSummary> = project
        .compositions
        .iter()
        .map(|composition| {
            let mut nodes = Vec::new();
            collect_nodes(&composition.nodes, &mut nodes);
            CompositionSummary {
                id: composition.id.clone(),
                width: composition.width,
                height: composition.height,
                frame_rate: composition.frame_rate.to_string(),
                duration: composition.duration.to_string(),
                frame_count: frame_count(composition),
                node_count: nodes.len(),
                nodes,
            }
        })
        .collect();
    Ok(Inspection {
        version: project.version,
        node_count: compositions.iter().map(|c| c.node_count).sum(),
        assets: project.assets,
        compositions,
    })
}

/// Appends `nodes` and their descendants, depth first.
fn collect_nodes(nodes: &[Node], out: &mut Vec<NodeSummary>) {
    for node in nodes {
        out.push(NodeSummary {
            id: node.id.clone(),
            kind: kind_name(&node.content),
        });
        if let NodeContent::Group(group) = &node.content {
            collect_nodes(&group.children, out);
        }
    }
}

/// The number of frames starting before the composition ends: the duration
/// times the frame rate, rounded up. `None` if it does not fit in a `u64`.
fn frame_count(composition: &Composition) -> Option<u64> {
    let frames = composition
        .duration
        .as_rational()
        .checked_mul(composition.frame_rate.as_rational())
        .ok()?;
    let whole = frames.numer().div_euclid(frames.denom());
    let partial = i64::from(frames.numer().rem_euclid(frames.denom()) != 0);
    u64::try_from(whole.checked_add(partial)?).ok()
}

/// The `kind` string of a node, as written in the file.
fn kind_name(content: &NodeContent) -> &'static str {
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

/// The output of `inspect --time`: a composition evaluated at one time.
///
/// The JSON form is the evaluated scene itself.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Evaluation(EvaluatedScene);

impl Output for Evaluation {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        let scene = &self.0;
        writeln!(
            out,
            "composition {} at {} s, {}x{}, {}",
            scene.composition,
            scene.time,
            scene.width,
            scene.height,
            count(scene.nodes.len(), "node"),
        )?;
        for node in &scene.nodes {
            write_evaluated_node(out, node)?;
        }
        Ok(())
    }
}

/// Writes one evaluated node as one line, indented by its depth: kind, id,
/// visibility, opacity, world transform and the kind-specific values.
fn write_evaluated_node(out: &mut dyn Write, node: &EvaluatedNode) -> io::Result<()> {
    let kind = match &node.content {
        EvaluatedContent::Group => "group",
        EvaluatedContent::Rect(_) => "rect",
        EvaluatedContent::RoundedRect(_) => "rounded_rect",
        EvaluatedContent::Ellipse(_) => "ellipse",
        EvaluatedContent::Path(_) => "path",
        EvaluatedContent::Text(_) => "text",
        EvaluatedContent::Image(_) => "image",
        EvaluatedContent::Composition(_) => "composition",
    };
    write!(out, "{}{kind} {}", "  ".repeat(node.depth), node.id)?;
    if !node.instance_path.is_empty() {
        write!(out, " (in {})", node.instance_path.join("/"))?;
    }
    let [a, b, c, d, e, f] = node.transform;
    write!(
        out,
        ": {}, opacity {}, transform [{a} {b} {c} {d} {e} {f}]",
        if node.visible { "visible" } else { "hidden" },
        node.opacity,
    )?;
    match &node.content {
        EvaluatedContent::Group => {}
        EvaluatedContent::Rect(shape) | EvaluatedContent::Ellipse(shape) => {
            write!(out, ", size {}", size_text(shape.size))?;
            write_paint(out, shape.fill, shape.stroke)?;
        }
        EvaluatedContent::RoundedRect(shape) => {
            write!(
                out,
                ", size {}, corner radius {}",
                size_text(shape.size),
                shape.corner_radius
            )?;
            write_paint(out, shape.fill, shape.stroke)?;
        }
        EvaluatedContent::Path(path) => {
            write!(out, ", {}", count(path.commands.len(), "command"))?;
            write_paint(out, path.fill, path.stroke)?;
        }
        EvaluatedContent::Text(text) => write!(
            out,
            ", text {:?}, font {}, weight {}, size {}, letter spacing {}, color {}",
            text.text,
            text.font.as_deref().unwrap_or("(built-in)"),
            weight_name(text.font_weight),
            text.font_size,
            text.letter_spacing,
            color_text(text.color),
        )?,
        EvaluatedContent::Image(image) => write!(
            out,
            ", asset {}, size {}",
            image.asset,
            size_text(image.size)
        )?,
        EvaluatedContent::Composition(instance) => {
            write!(out, ", composition {}", instance.composition)?;
        }
    }
    writeln!(out)
}

/// Writes the fill and stroke of a shape.
fn write_paint(
    out: &mut dyn Write,
    fill: Option<Color>,
    stroke: Option<EvaluatedStroke>,
) -> io::Result<()> {
    match fill {
        Some(color) => write!(out, ", fill {}", color_text(color))?,
        None => write!(out, ", no fill")?,
    }
    match stroke {
        Some(stroke) => write!(
            out,
            ", stroke {} width {}",
            color_text(stroke.color),
            stroke.width
        ),
        None => write!(out, ", no stroke"),
    }
}

/// A size as `WxH`.
fn size_text(size: Size) -> String {
    format!("{}x{}", size.width, size.height)
}

/// A font weight as its name in the file format.
fn weight_name(weight: FontWeight) -> &'static str {
    match weight {
        FontWeight::Regular => "regular",
        FontWeight::Semibold => "semibold",
    }
}

/// A color as `rgba(r g b a)` with channels from 0 to 1.
fn color_text(color: Color) -> String {
    format!("rgba({} {} {} {})", color.r, color.g, color.b, color.a)
}

/// Evaluates a composition of a project file at an exact time.
///
/// `composition` defaults to the first composition of the project. An
/// evaluation failure is one diagnostic located at the composition when it
/// is known.
pub fn evaluate(
    file: &Path,
    composition: Option<&str>,
    time: Timestamp,
) -> Result<Evaluation, Vec<Diagnostic>> {
    load_and_evaluate(file, composition, time).map(|(_, scene)| Evaluation(scene))
}

/// Loads and validates a project file and evaluates one of its compositions
/// at `time`, returning the project with the evaluated scene.
///
/// `composition` defaults to the first composition of the project. An
/// evaluation failure is one diagnostic located at the composition when it
/// is known.
fn load_and_evaluate(
    file: &Path,
    composition: Option<&str>,
    time: Timestamp,
) -> Result<(Project, EvaluatedScene), Vec<Diagnostic>> {
    let project = load(file)?;
    let id = match composition {
        Some(id) => id,
        None => match project.compositions.first() {
            Some(first) => first.id.as_str(),
            None => {
                return Err(vec![Diagnostic::new(
                    ErrorCode::UnknownComposition,
                    "",
                    "the project has no composition to evaluate",
                )]);
            }
        },
    };
    let scene = eidorythm_eval::evaluate(&project, id, time).map_err(|err| {
        let mut diagnostic =
            Diagnostic::new(err.code(), composition_path(&project, id), err.to_string());
        diagnostic.node_id = err.node_id().map(str::to_owned);
        vec![diagnostic]
    })?;
    Ok((project, scene))
}

/// The JSON Pointer of the composition `id`, or the document root when the
/// project has no such composition.
fn composition_path(project: &Project, id: &str) -> String {
    project
        .compositions
        .iter()
        .position(|composition| composition.id == id)
        .map_or_else(String::new, |index| format!("/compositions/{index}"))
}

/// The output of `frame`.
#[derive(Debug, Serialize)]
pub struct Frame {
    /// The path of the written PNG file, as given.
    output: String,
    /// The id of the rendered composition.
    composition: String,
    /// The exact rendered time in seconds.
    time: Timestamp,
    /// The width of the image in pixels.
    width: u32,
    /// The height of the image in pixels.
    height: u32,
    /// The backend that rendered the image.
    backend: Backend,
}

/// The backend in [`Frame`].
#[derive(Debug, Serialize)]
struct Backend {
    /// The stable name of the rasterizer, such as `vello_cpu`.
    name: &'static str,
    /// Where the rasterizer ran: `cpu` or `gpu`.
    kind: &'static str,
}

impl Backend {
    fn new(info: BackendInfo) -> Self {
        Self {
            name: info.name,
            kind: match info.kind {
                BackendKind::Cpu => "cpu",
                BackendKind::Gpu => "gpu",
            },
        }
    }
}

impl Output for Frame {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(
            out,
            "wrote {} ({}x{}, backend {} on the {})",
            self.output,
            self.width,
            self.height,
            self.backend.name,
            self.backend.kind.to_uppercase(),
        )
    }
}

/// Renders a composition of a project file at an exact time on the CPU
/// backend and writes it to `output` as a PNG.
///
/// `composition` defaults to the first composition of the project and `size`
/// to its canvas size; a size outside the renderer limits is
/// [`ErrorCode::LimitCanvasSize`] before any asset is read. Asset files are
/// resolved against the directory of `file`. The PNG is written to a
/// temporary file next to `output` and renamed onto it, so a failure leaves
/// `output` as it was.
pub fn frame(
    file: &Path,
    composition: Option<&str>,
    time: Timestamp,
    size: Option<(u32, u32)>,
    output: &Path,
) -> Result<Frame, Vec<Diagnostic>> {
    let (project, scene) = load_and_evaluate(file, composition, time)?;
    let (width, height) = size.unwrap_or((scene.width, scene.height));
    if !is_valid_size(width, height) {
        return Err(vec![Diagnostic::new(
            ErrorCode::LimitCanvasSize,
            "",
            format!(
                "cannot render a {width}x{height} frame: each side must be between 1 and {MAX_DIMENSION} pixels, with at most {MAX_PIXELS} pixels in total"
            ),
        )]);
    }
    let base_dir = file.parent().unwrap_or_else(|| Path::new(""));
    let assets = load_assets(&project, &scene, base_dir).map_err(|err| {
        let code = match err {
            AssetError::Decode { .. } => ErrorCode::AssetDecodeFailed,
            _ => ErrorCode::AssetUnreadable,
        };
        let path = project
            .assets
            .iter()
            .position(|asset| asset.id == err.id())
            .map_or_else(String::new, |index| format!("/assets/{index}"));
        vec![Diagnostic::new(code, path, err.to_string())]
    })?;
    let list = lower(&scene, &assets, width, height).map_err(|err| {
        let mut diagnostic = Diagnostic::new(
            ErrorCode::RenderFailed,
            composition_path(&project, &scene.composition),
            err.to_string(),
        );
        diagnostic.node_id = match &err {
            LowerError::MissingImage { node_id, .. }
            | LowerError::MissingFont { node_id, .. }
            | LowerError::Text { node_id, .. } => Some(node_id.clone()),
            _ => None,
        };
        vec![diagnostic]
    })?;
    let mut renderer = CpuRenderer::new();
    let image = renderer
        .render(&list, width, height)
        .map_err(|err| vec![render_failed(err.to_string())])?;
    let mut png = Vec::new();
    encode_png(&mut png, &image)
        .map_err(|err| vec![render_failed(format!("cannot encode the PNG: {err}"))])?;
    write_replacing(output, &png).map_err(|err| {
        vec![io_error(format!(
            "cannot write {}: {err}",
            output.display()
        ))]
    })?;
    Ok(Frame {
        output: output.display().to_string(),
        composition: scene.composition,
        time,
        width,
        height,
        backend: Backend::new(renderer.backend()),
    })
}

/// A diagnostic about a scene that could not be rendered.
fn render_failed(message: String) -> Diagnostic {
    Diagnostic::new(ErrorCode::RenderFailed, "", message)
}

/// Writes `bytes` to `path` through a new temporary file in the same
/// directory that is then renamed onto `path`.
///
/// On failure the temporary file is removed and `path` is left as it was;
/// nothing that existed before is ever deleted.
fn write_replacing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the path does not name a file")
    })?;
    let mut temporary_name = OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(temporary_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let synced = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let written = synced.and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        // The temporary file is ours and incomplete or unplaceable.
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// The output of `tree`.
#[derive(Debug, Serialize)]
pub struct Tree {
    /// Every composition, in document order.
    compositions: Vec<TreeComposition>,
}

/// One composition in [`Tree`].
#[derive(Debug, Serialize)]
struct TreeComposition {
    id: String,
    /// The top-level nodes.
    nodes: Vec<TreeNode>,
}

/// One node in [`Tree`].
#[derive(Debug, Serialize)]
struct TreeNode {
    id: String,
    kind: &'static str,
    /// For a `composition` node, the id of the composition it shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    composition: Option<String>,
    /// The children of a `group`; empty for every other kind.
    children: Vec<TreeNode>,
}

impl Output for Tree {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        for composition in &self.compositions {
            writeln!(out, "composition {}", composition.id)?;
            write_tree_nodes(out, &composition.nodes, 1)?;
        }
        Ok(())
    }
}

/// Writes nodes and their children, two spaces of indentation per level.
fn write_tree_nodes(out: &mut dyn Write, nodes: &[TreeNode], depth: usize) -> io::Result<()> {
    let indent = "  ".repeat(depth);
    for node in nodes {
        write!(out, "{indent}{} {}", node.kind, node.id)?;
        if let Some(target) = &node.composition {
            write!(out, " -> {target}")?;
        }
        writeln!(out)?;
        write_tree_nodes(out, &node.children, depth + 1)?;
    }
    Ok(())
}

/// Builds the composition and node hierarchy of a project file.
pub fn tree(file: &Path) -> Result<Tree, Vec<Diagnostic>> {
    let project = load(file)?;
    Ok(Tree {
        compositions: project
            .compositions
            .iter()
            .map(|composition| TreeComposition {
                id: composition.id.clone(),
                nodes: tree_nodes(&composition.nodes),
            })
            .collect(),
    })
}

/// Converts nodes and their descendants to [`TreeNode`]s.
fn tree_nodes(nodes: &[Node]) -> Vec<TreeNode> {
    nodes
        .iter()
        .map(|node| TreeNode {
            id: node.id.clone(),
            kind: kind_name(&node.content),
            composition: match &node.content {
                NodeContent::Composition(reference) => Some(reference.composition.clone()),
                _ => None,
            },
            children: match &node.content {
                NodeContent::Group(group) => tree_nodes(&group.children),
                _ => Vec::new(),
            },
        })
        .collect()
}

/// The output of `schema`: the JSON Schema of the format.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Schema(serde_json::Value);

impl Output for Schema {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        // The same text as `eidorythm_scene::json_schema_string`.
        writeln!(out, "{:#}", self.0)
    }
}

/// The JSON Schema of the `.eido` format.
pub fn schema() -> Schema {
    Schema(json_schema())
}
