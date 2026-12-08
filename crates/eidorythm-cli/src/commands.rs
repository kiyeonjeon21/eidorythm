//! The commands: each loads what it needs and returns its [`Output`] or the
//! diagnostics explaining why it failed.

use std::cell::Cell;
use std::fmt::Display;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use eidorythm_eval::{EvaluatedContent, EvaluatedNode, EvaluatedScene, EvaluatedStroke};
use eidorythm_scene::{
    Asset, AssetKind, Color, Composition, Diagnostic, ErrorCode, FontWeight, MAX_INPUT_BYTES, Node,
    NodeContent, Project, SaveError, Size, json_schema, to_canonical_string,
};
use eidorythm_sdk::{
    Backend, BackendChoice, BackendInfo, BackendKind, Change, ChangeKind, ExportOptions, GpuStatus,
    OutputFormat, apply_edits, describe_environment, edit_json_schema, export_mp4,
    export_png_sequence, ffmpeg_not_found, find_ffmpeg, parse_batch, plan_export, render_frame,
    save_project, write_png_file,
};
use eidorythm_time::Timestamp;
use serde::Serialize;

use crate::report::Output;

/// The file name `init` writes.
pub const PROJECT_FILE: &str = "project.eido";

/// Reads, loads and validates a project file with
/// [`eidorythm_sdk::load_project`].
pub fn load(path: &Path) -> Result<Project, Vec<Diagnostic>> {
    eidorythm_sdk::load_project(path)
}

/// The directory asset paths of the project `file` are resolved against.
fn base_dir(file: &Path) -> &Path {
    file.parent().unwrap_or_else(|| Path::new(""))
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
    /// The edit revision of the file.
    revision: u64,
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
        writeln!(out, "revision {}", self.revision)?;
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
        revision: project.revision,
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
    let scene = eidorythm_sdk::evaluate(&project, composition, time).map_err(|err| vec![err])?;
    Ok((project, scene))
}

/// The output of `patch`.
#[derive(Debug, Serialize)]
pub struct Patch {
    /// The patched project file, as given.
    file: String,
    /// The revision of the project after the edit.
    revision: u64,
    /// What changed, from the project before the edit to the one after, the
    /// revision entry included.
    changes: Vec<Change>,
}

impl Output for Patch {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(
            out,
            "patched {} to revision {}, {}",
            self.file,
            self.revision,
            count(self.changes.len(), "change"),
        )?;
        for change in &self.changes {
            writeln!(out, "  {}", change_line(change))?;
        }
        Ok(())
    }
}

/// Applies the edit batch in the file `edits` to the project file `project`
/// and writes the result back to `project`.
///
/// The project is loaded and validated, the edits file read (with the same
/// size limit as a project file) and parsed, and the batch applied
/// atomically. Only when all of that succeeded is the edited project written,
/// in canonical form, to a temporary file next to `project` that is then
/// renamed onto it. Any failure leaves the file byte for byte as it was.
pub fn patch(project: &Path, edits: &Path) -> Result<Patch, Vec<Diagnostic>> {
    let mut edited = load(project)?;
    let text = read_edits(edits)?;
    let batch = parse_batch(&text)?;
    let changes = apply_edits(&mut edited, &batch)?;
    save_project(project, &edited)?;
    Ok(Patch {
        file: project.display().to_string(),
        revision: edited.revision,
        changes,
    })
}

/// Reads an edits file as UTF-8 text.
///
/// A file that cannot be read is [`ErrorCode::IoError`], one larger than
/// [`MAX_INPUT_BYTES`] is [`ErrorCode::LimitInputSize`] without being read
/// to the end, and bytes that are not UTF-8 are [`ErrorCode::InvalidJson`].
fn read_edits(path: &Path) -> Result<String, Vec<Diagnostic>> {
    let cap = u64::try_from(MAX_INPUT_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(cap).read_to_end(&mut bytes))
        .map_err(|err| vec![io_error(format!("cannot read {}: {err}", path.display()))])?;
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
    String::from_utf8(bytes).map_err(|err| {
        vec![Diagnostic::new(
            ErrorCode::InvalidJson,
            "",
            format!("{} is not UTF-8 text: {err}", path.display()),
        )]
    })
}

/// The output of `diff`.
#[derive(Debug, Serialize)]
pub struct Diff {
    /// Every difference, in the order [`eidorythm_sdk::diff`] gives; empty
    /// when the projects are equal.
    changes: Vec<Change>,
}

impl Output for Diff {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        if self.changes.is_empty() {
            return writeln!(out, "the projects are identical");
        }
        for change in &self.changes {
            writeln!(out, "{}", change_line(change))?;
        }
        Ok(())
    }
}

/// Lists the structured differences from the project file `before` to the
/// project file `after`, after loading and validating both.
pub fn diff(before: &Path, after: &Path) -> Result<Diff, Vec<Diagnostic>> {
    let before = load(before);
    let after = load(after);
    let (before, after) = match (before, after) {
        (Ok(before), Ok(after)) => (before, after),
        (before, after) => {
            let mut errors = before.err().unwrap_or_default();
            errors.extend(after.err().unwrap_or_default());
            return Err(errors);
        }
    };
    Ok(Diff {
        changes: eidorythm_sdk::diff(&before, &after),
    })
}

/// One change as a line: the kind, the path, the id when there is one, and
/// `before -> after` when both values are scalars, as in
/// `changed /revision: 0 -> 1`.
fn change_line(change: &Change) -> String {
    let kind = match change.kind {
        ChangeKind::Added => "added",
        ChangeKind::Removed => "removed",
        ChangeKind::Moved => "moved",
        ChangeKind::Reordered => "reordered",
        ChangeKind::Changed => "changed",
    };
    let mut line = format!("{kind} {}", change.path);
    if let Some(id) = &change.id {
        line.push_str(&format!(" (id {id:?})"));
    }
    let scalar = |value: &serde_json::Value| !value.is_object() && !value.is_array();
    if change.kind == ChangeKind::Changed && scalar(&change.before) && scalar(&change.after) {
        line.push_str(&format!(": {} -> {}", change.before, change.after));
    }
    line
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
    backend: BackendName,
}

/// A backend as `frame`, `render` and `doctor` report it.
#[derive(Debug, Serialize)]
struct BackendName {
    /// The stable name of the rasterizer, such as `vello_cpu`.
    name: &'static str,
    /// Where the rasterizer ran: `cpu` or `gpu`.
    kind: &'static str,
}

impl BackendName {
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

impl Display for BackendName {
    /// `vello_cpu on the CPU`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} on the {}", self.name, self.kind.to_uppercase())
    }
}

impl Output for Frame {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(
            out,
            "wrote {} ({}x{}, backend {})",
            self.output, self.width, self.height, self.backend,
        )
    }
}

/// Renders a composition of a project file at an exact time on the backend
/// `choice` selects and writes it to `output` as a PNG.
///
/// `composition` defaults to the first composition of the project and `size`
/// to its canvas size; a size outside the renderer limits is
/// [`ErrorCode::LimitCanvasSize`] before a backend is selected, so it never
/// reaches the GPU. Asset files are resolved against the directory of
/// `file`. The PNG is written to a temporary file next to `output` and
/// renamed onto it, so a failure leaves `output` as it was.
pub fn frame(
    file: &Path,
    composition: Option<&str>,
    time: Timestamp,
    size: Option<(u32, u32)>,
    choice: BackendChoice,
    output: &Path,
) -> Result<Frame, Vec<Diagnostic>> {
    let (project, scene) = load_and_evaluate(file, composition, time)?;
    let (width, height) = size.unwrap_or((scene.width, scene.height));
    let mut backend = Backend::select(choice, width, height).map_err(|err| vec![err])?;
    let image = render_frame(
        &project,
        base_dir(file),
        &scene,
        width,
        height,
        &mut backend,
    )
    .map_err(|err| vec![err])?;
    write_png_file(output, &image).map_err(|err| vec![err])?;
    Ok(Frame {
        output: output.display().to_string(),
        composition: scene.composition,
        time,
        width,
        height,
        backend: BackendName::new(backend.info()),
    })
}

/// The output of `render`.
#[derive(Debug, Serialize)]
pub struct Render {
    /// The written MP4 file or PNG directory, as given.
    output: String,
    /// What was written: `mp4` or `png_sequence`.
    format: &'static str,
    /// The id of the rendered composition.
    composition: String,
    /// The width of every frame in pixels.
    width: u32,
    /// The height of every frame in pixels.
    height: u32,
    /// The exact output frame rate, such as `30` or `30000/1001`.
    frame_rate: String,
    /// The number of rendered frames.
    frame_count: u64,
    /// The backend that rendered the frames.
    backend: BackendName,
}

impl Output for Render {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(
            out,
            "wrote {} ({}, {}x{}, {} fps, backend {})",
            self.output,
            count(self.frame_count, "frame"),
            self.width,
            self.height,
            self.frame_rate,
            self.backend,
        )
    }
}

/// Renders frames of a composition of a project file to `output`: an MP4
/// video when the path ends in `.mp4`, a directory of PNG files otherwise.
///
/// Everything that can be checked up front is checked before anything is
/// written or any GPU work starts: the project, the size, frame rate and
/// range in `options`, an even size and FFmpeg on `PATH` for MP4 output, and
/// only then the backend `choice` selects. With `show_progress` a progress
/// line on stderr is updated after every frame.
pub fn render(
    file: &Path,
    options: &ExportOptions,
    choice: BackendChoice,
    output: &Path,
    show_progress: bool,
) -> Result<Render, Vec<Diagnostic>> {
    let project = load(file)?;
    let format = OutputFormat::from_path(output);
    let plan = plan_export(&project, options, format).map_err(|err| vec![err])?;
    let ffmpeg = match format {
        OutputFormat::Mp4 => Some(find_ffmpeg().ok_or_else(|| vec![ffmpeg_not_found()])?),
        OutputFormat::PngSequence => None,
    };
    let mut backend =
        Backend::select(choice, plan.width(), plan.height()).map_err(|err| vec![err])?;
    let base_dir = base_dir(file);
    let line_open = Cell::new(false);
    let progress = |done: u64, total: u64| {
        if show_progress {
            let mut err = io::stderr().lock();
            // Progress is a courtesy; a broken stderr does not stop a render.
            let _ = write!(err, "\rrendered frame {done} of {total}");
            let _ = err.flush();
            line_open.set(true);
        }
    };
    let exported = match &ffmpeg {
        Some(ffmpeg) => export_mp4(
            &project,
            base_dir,
            &plan,
            &mut backend,
            ffmpeg,
            output,
            progress,
        ),
        None => export_png_sequence(&project, base_dir, &plan, &mut backend, output, progress),
    };
    if line_open.get() {
        let _ = writeln!(io::stderr());
    }
    exported.map_err(|err| vec![err])?;
    Ok(Render {
        output: output.display().to_string(),
        format: format.as_str(),
        composition: plan.composition().to_owned(),
        width: plan.width(),
        height: plan.height(),
        frame_rate: plan.frame_rate().to_string(),
        frame_count: plan.frame_count(),
        backend: BackendName::new(backend.info()),
    })
}

/// The output of `doctor`.
#[derive(Debug, Serialize)]
pub struct Doctor {
    /// Whether the GPU backend can run, and on which adapter.
    gpu: DoctorGpu,
    /// The backend `--backend auto` selects, and the CPU backend.
    backends: DoctorBackends,
    /// The FFmpeg program MP4 output uses.
    ffmpeg: DoctorFfmpeg,
    /// The canvas size limits of every backend.
    limits: DoctorLimits,
}

/// The GPU in [`Doctor`]: the adapter when one is usable, the reason
/// otherwise.
#[derive(Debug, Serialize)]
#[serde(untagged)]
enum DoctorGpu {
    Available {
        /// Always `true`.
        available: bool,
        adapter: DoctorAdapter,
    },
    Unavailable {
        /// Always `false`.
        available: bool,
        reason: String,
    },
}

/// The GPU adapter in [`DoctorGpu`].
#[derive(Debug, Serialize)]
struct DoctorAdapter {
    name: String,
    /// The graphics API, such as `Metal`.
    backend: String,
    device_type: String,
}

/// The backends in [`Doctor`].
#[derive(Debug, Serialize)]
struct DoctorBackends {
    selected: BackendName,
    cpu: BackendName,
}

/// FFmpeg in [`Doctor`]: its path and version when it is on `PATH`.
#[derive(Debug, Serialize)]
#[serde(untagged)]
enum DoctorFfmpeg {
    Found {
        /// Always `true`.
        available: bool,
        path: String,
        /// The version it reports, or `null` when it could not be read.
        version: Option<String>,
    },
    Missing {
        /// Always `false`.
        available: bool,
    },
}

/// The limits in [`Doctor`].
#[derive(Debug, Serialize)]
struct DoctorLimits {
    max_dimension: u32,
    max_pixels: u64,
}

impl Output for Doctor {
    fn write_text(&self, out: &mut dyn Write) -> io::Result<()> {
        match &self.gpu {
            DoctorGpu::Available { adapter, .. } => writeln!(
                out,
                "GPU: {} ({}, {})",
                adapter.name, adapter.backend, adapter.device_type
            )?,
            DoctorGpu::Unavailable { reason, .. } => writeln!(out, "GPU: unavailable: {reason}")?,
        }
        writeln!(out, "selected backend: {}", self.backends.selected)?;
        writeln!(out, "CPU backend: {}", self.backends.cpu)?;
        match &self.ffmpeg {
            DoctorFfmpeg::Found { path, version, .. } => writeln!(
                out,
                "FFmpeg: {path}, version {}",
                version.as_deref().unwrap_or("unknown")
            )?,
            DoctorFfmpeg::Missing { .. } => writeln!(
                out,
                "FFmpeg: not found on PATH; MP4 output needs it, PNG sequences do not"
            )?,
        }
        writeln!(
            out,
            "max dimension: {} pixels per side",
            self.limits.max_dimension
        )?;
        writeln!(out, "max pixels: {} per frame", self.limits.max_pixels)
    }
}

/// Reports the rendering environment: the GPU adapter, the backends, FFmpeg
/// and the canvas limits. It renders nothing and never fails.
pub fn doctor() -> Doctor {
    let environment = describe_environment();
    Doctor {
        gpu: match environment.gpu {
            GpuStatus::Available(adapter) => DoctorGpu::Available {
                available: true,
                adapter: DoctorAdapter {
                    name: adapter.name,
                    backend: adapter.backend,
                    device_type: adapter.device_type,
                },
            },
            GpuStatus::Unavailable { reason } => DoctorGpu::Unavailable {
                available: false,
                reason,
            },
        },
        backends: DoctorBackends {
            selected: BackendName::new(environment.selected),
            cpu: BackendName::new(environment.cpu),
        },
        ffmpeg: match environment.ffmpeg {
            Some(ffmpeg) => DoctorFfmpeg::Found {
                available: true,
                path: ffmpeg.path.display().to_string(),
                version: ffmpeg.version,
            },
            None => DoctorFfmpeg::Missing { available: false },
        },
        limits: DoctorLimits {
            max_dimension: environment.max_dimension,
            max_pixels: environment.max_pixels,
        },
    }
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

/// The JSON Schema of an edits file for `patch`: one edit batch.
///
/// Printed in the same form as [`eidorythm_sdk::edit_json_schema_string`].
pub fn edit_schema() -> Schema {
    Schema(edit_json_schema())
}
