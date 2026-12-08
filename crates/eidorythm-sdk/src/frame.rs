//! Rendering one evaluated scene to an image, and writing images as PNG
//! files.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use eidorythm_eval::EvaluatedScene;
use eidorythm_render::{AssetError, Assets, LowerError, RgbaImage, encode_png, load_assets, lower};
use eidorythm_scene::{Diagnostic, ErrorCode, Project};
use eidorythm_time::Timestamp;

use crate::backend::{Backend, check_size};
use crate::project::{composition_path, evaluate, find_composition, io_error};

/// Renders an evaluated scene of `project` as a `width` x `height` image on
/// `backend`.
///
/// The scene is scaled from its canvas to the requested size. Asset files are
/// resolved against `base_dir`, the directory of the project file.
///
/// # Errors
///
/// - [`ErrorCode::LimitCanvasSize`] for a size outside the renderer limits,
///   before any asset is read.
/// - [`ErrorCode::AssetUnreadable`] or [`ErrorCode::AssetDecodeFailed`] at
///   `/assets/N` for an asset file that is missing or does not decode.
/// - [`ErrorCode::RenderFailed`] when the scene cannot be lowered (naming
///   the node) or the backend fails.
pub fn render_frame(
    project: &Project,
    base_dir: &Path,
    scene: &EvaluatedScene,
    width: u32,
    height: u32,
    backend: &mut Backend,
) -> Result<RgbaImage, Diagnostic> {
    check_size(width, height)?;
    let assets = load_scene_assets(project, base_dir, scene)?;
    render_scene(project, scene, &assets, width, height, backend)
}

/// Evaluates a composition of `project` at an exact time and renders it on
/// `backend`: [`evaluate`] followed by [`render_frame`].
///
/// `composition` defaults to the first composition of the project and
/// `size` to the composition's canvas. Asset files are resolved against
/// `base_dir`, the directory of the project file.
///
/// # Errors
///
/// Returns the errors of [`evaluate`], such as
/// [`ErrorCode::UnknownComposition`] or [`ErrorCode::TimeOutOfRange`], and
/// those of [`render_frame`].
pub fn render_frame_at(
    project: &Project,
    base_dir: &Path,
    composition: Option<&str>,
    time: Timestamp,
    size: Option<(u32, u32)>,
    backend: &mut Backend,
) -> Result<RgbaImage, Diagnostic> {
    let target = find_composition(project, composition)?;
    let (width, height) = size.unwrap_or((target.width, target.height));
    let scene = evaluate(project, Some(&target.id), time)?;
    render_frame(project, base_dir, &scene, width, height, backend)
}

/// Loads every image and font the nodes of `scene` use, shown or hidden.
pub(crate) fn load_scene_assets(
    project: &Project,
    base_dir: &Path,
    scene: &EvaluatedScene,
) -> Result<Assets, Diagnostic> {
    load_assets(project, scene, base_dir).map_err(|err| {
        let code = match err {
            AssetError::Decode { .. } => ErrorCode::AssetDecodeFailed,
            _ => ErrorCode::AssetUnreadable,
        };
        let path = project
            .assets
            .iter()
            .position(|asset| asset.id == err.id())
            .map_or_else(String::new, |index| format!("/assets/{index}"));
        Diagnostic::new(code, path, err.to_string())
    })
}

/// Lowers `scene` with `assets` and renders it on `backend`.
pub(crate) fn render_scene(
    project: &Project,
    scene: &EvaluatedScene,
    assets: &Assets,
    width: u32,
    height: u32,
    backend: &mut Backend,
) -> Result<RgbaImage, Diagnostic> {
    let list = lower(scene, assets, width, height).map_err(|err| {
        let mut diagnostic = Diagnostic::new(
            ErrorCode::RenderFailed,
            composition_path(project, &scene.composition),
            err.to_string(),
        );
        diagnostic.node_id = match &err {
            LowerError::MissingImage { node_id, .. }
            | LowerError::MissingFont { node_id, .. }
            | LowerError::Text { node_id, .. } => Some(node_id.clone()),
            _ => None,
        };
        diagnostic
    })?;
    backend
        .render(&list, width, height)
        .map_err(|err| render_failed(err.to_string()))
}

/// Writes `image` as an 8-bit sRGB RGBA PNG file at `path`.
///
/// The PNG goes to a temporary file next to `path` that is then renamed onto
/// it, so a failure leaves `path` as it was and never leaves a partial file
/// behind.
///
/// # Errors
///
/// Returns [`ErrorCode::RenderFailed`] when the image cannot be encoded and
/// [`ErrorCode::IoError`] when the file cannot be written.
pub fn write_png_file(path: &Path, image: &RgbaImage) -> Result<(), Diagnostic> {
    let mut png = Vec::new();
    encode_png(&mut png, image)
        .map_err(|err| render_failed(format!("cannot encode the PNG: {err}")))?;
    write_replacing(path, &png)
        .map_err(|err| io_error(format!("cannot write {}: {err}", path.display())))
}

/// A diagnostic about a scene that could not be rendered.
pub(crate) fn render_failed(message: String) -> Diagnostic {
    Diagnostic::new(ErrorCode::RenderFailed, "", message)
}

/// The hidden temporary file next to `path` that is renamed onto it:
/// `.{name}.{pid}.tmp` in the same directory.
pub(crate) fn temporary_path(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the path does not name a file")
    })?;
    let mut temporary_name = OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(format!(".{}.tmp", std::process::id()));
    Ok(path.with_file_name(temporary_name))
}

/// Writes `bytes`, of any file type, to `path` through a new temporary file
/// in the same directory that is then renamed onto `path`.
///
/// On failure the temporary file is removed and `path` is left as it was;
/// nothing that existed before is ever deleted.
pub(crate) fn write_replacing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = temporary_path(path)?;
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
