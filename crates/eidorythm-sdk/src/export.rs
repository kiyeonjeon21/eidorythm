//! Exporting a range of frames as a PNG sequence or an MP4 video.

use std::fs;
use std::ops::ControlFlow;
use std::path::Path;

use eidorythm_render::RgbaImage;
use eidorythm_scene::{Diagnostic, ErrorCode, MAX_FRAMES, Project};
use eidorythm_time::{Duration, FrameRate, TimeError};

use crate::backend::{Backend, check_size};
use crate::ffmpeg::{Ffmpeg, encode_mp4, ffmpeg_not_found, find_ffmpeg};
use crate::frame::{load_scene_assets, render_scene, write_png_file};
use crate::project::{evaluate, find_composition, io_error};

/// The kind of file an export writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutputFormat {
    /// One H.264 MP4 video, encoded by FFmpeg.
    Mp4,
    /// A directory of PNG files, one per frame.
    PngSequence,
}

impl OutputFormat {
    /// The format an output path asks for: [`OutputFormat::Mp4`] for a path
    /// ending in `.mp4` (in any ASCII case), a [`OutputFormat::PngSequence`]
    /// directory otherwise.
    #[must_use]
    pub fn from_path(path: &Path) -> Self {
        match path.extension() {
            Some(extension) if extension.eq_ignore_ascii_case("mp4") => Self::Mp4,
            _ => Self::PngSequence,
        }
    }

    /// The name of the format: `mp4` or `png_sequence`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::PngSequence => "png_sequence",
        }
    }
}

/// Which frames of a composition an export renders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportRange {
    /// Every frame that starts before the composition ends.
    #[default]
    Whole,
    /// Every frame that starts before this time from the start of the
    /// composition.
    Duration(Duration),
    /// The frames `start..end`: from `start` up to but not including `end`.
    Frames {
        /// The first frame rendered.
        start: u64,
        /// The frame after the last one rendered.
        end: u64,
    },
}

/// What an export renders; every field left unset follows the composition.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportOptions {
    /// The id of the composition; defaults to the first one of the project.
    pub composition: Option<String>,
    /// The output size in pixels; defaults to the composition's canvas.
    pub size: Option<(u32, u32)>,
    /// The output frame rate; defaults to the composition's.
    pub frame_rate: Option<FrameRate>,
    /// The frames to render.
    pub range: ExportRange,
}

/// A checked export: the frames to render and how, made by [`plan_export`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportPlan {
    composition: String,
    width: u32,
    height: u32,
    frame_rate: FrameRate,
    first_frame: u64,
    frame_count: u64,
    format: OutputFormat,
}

impl ExportPlan {
    /// The id of the rendered composition.
    #[must_use]
    pub fn composition(&self) -> &str {
        &self.composition
    }

    /// The width of every frame in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// The height of every frame in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// The output frame rate: frame `k` shows the composition at
    /// `k / frame_rate` seconds.
    #[must_use]
    pub const fn frame_rate(&self) -> FrameRate {
        self.frame_rate
    }

    /// The index of the first rendered frame.
    #[must_use]
    pub const fn first_frame(&self) -> u64 {
        self.first_frame
    }

    /// The number of rendered frames, at least 1.
    #[must_use]
    pub const fn frame_count(&self) -> u64 {
        self.frame_count
    }

    /// The format the plan was checked for.
    #[must_use]
    pub const fn format(&self) -> OutputFormat {
        self.format
    }
}

/// Checks an export of `project` to `format` and works out its frames.
///
/// The frame rate defaults to the composition's, and frame `k` shows the
/// composition at exactly `k / frame_rate` seconds. A composition has the
/// frames whose time is before its duration, `ceil(duration * frame_rate)`
/// of them; [`ExportRange::Duration`] of `d` renders frames
/// `0..ceil(d * frame_rate)`. All of it is exact rational arithmetic.
///
/// Planning only reads `project`: it selects no backend, starts no FFmpeg and
/// writes nothing.
///
/// # Errors
///
/// - [`ErrorCode::UnknownComposition`] for a composition the project lacks.
/// - [`ErrorCode::LimitCanvasSize`] for a size outside the renderer limits.
/// - [`ErrorCode::ValueOutOfRange`] for an MP4 with an odd width or height,
///   which H.264 in 4:2:0 cannot encode.
/// - [`ErrorCode::TimeOutOfRange`] for an empty range (a duration of zero or
///   less, or `start >= end`) or one that ends after the composition does.
/// - [`ErrorCode::LimitFrameCount`] for more than [`MAX_FRAMES`] frames.
/// - [`ErrorCode::TimeOverflow`] when a frame count does not fit in 64 bits.
pub fn plan_export(
    project: &Project,
    options: &ExportOptions,
    format: OutputFormat,
) -> Result<ExportPlan, Diagnostic> {
    let composition = find_composition(project, options.composition.as_deref())?;
    let (width, height) = options
        .size
        .unwrap_or((composition.width, composition.height));
    check_size(width, height)?;
    check_format_size(format, width, height)?;
    let frame_rate = options.frame_rate.unwrap_or(composition.frame_rate);
    let total = frames_before(composition.duration, frame_rate)?;
    let (first_frame, end) = match options.range {
        ExportRange::Whole => (0, total),
        ExportRange::Duration(duration) => {
            if !duration.as_rational().is_positive() {
                return Err(out_of_range(format!(
                    "the duration {duration} s is not positive, so there is nothing to render"
                )));
            }
            if duration > composition.duration {
                return Err(out_of_range(format!(
                    "the duration {duration} s is longer than composition {:?}, which lasts {} s",
                    composition.id, composition.duration
                )));
            }
            (0, frames_before(duration, frame_rate)?)
        }
        ExportRange::Frames { start, end } => {
            if start >= end {
                return Err(out_of_range(format!(
                    "the frame range {start}..{end} is empty"
                )));
            }
            if end > total {
                return Err(out_of_range(format!(
                    "the frame range {start}..{end} ends after composition {:?}, which has frames 0..{total} at {frame_rate} fps",
                    composition.id
                )));
            }
            (start, end)
        }
    };
    let frame_count = end - first_frame;
    if frame_count == 0 {
        return Err(out_of_range(format!(
            "composition {:?} has no frame to render at {frame_rate} fps",
            composition.id
        )));
    }
    if frame_count > MAX_FRAMES {
        return Err(Diagnostic::new(
            ErrorCode::LimitFrameCount,
            "",
            format!("the export has {frame_count} frames, more than the limit of {MAX_FRAMES}"),
        ));
    }
    Ok(ExportPlan {
        composition: composition.id.clone(),
        width,
        height,
        frame_rate,
        first_frame,
        frame_count,
        format,
    })
}

/// Checks that `format` can store `width` x `height` frames: MP4 output is
/// H.264 in 4:2:0 and needs even sides.
pub(crate) fn check_format_size(
    format: OutputFormat,
    width: u32,
    height: u32,
) -> Result<(), Diagnostic> {
    if format == OutputFormat::Mp4 && (!width.is_multiple_of(2) || !height.is_multiple_of(2)) {
        return Err(Diagnostic::new(
            ErrorCode::ValueOutOfRange,
            "",
            format!(
                "MP4 output needs an even width and height, and {width}x{height} is not; choose an even size or write a PNG sequence to a directory"
            ),
        ));
    }
    Ok(())
}

/// The number of frames whose time `k / frame_rate` is before `duration`:
/// `duration * frame_rate` rounded up, or 0 for a duration of zero or less.
fn frames_before(duration: Duration, frame_rate: FrameRate) -> Result<u64, Diagnostic> {
    let overflow = || {
        Diagnostic::new(
            ErrorCode::TimeOverflow,
            "",
            format!("the frame count of {duration} s at {frame_rate} fps does not fit in 64 bits"),
        )
    };
    let frames = duration
        .as_rational()
        .checked_mul(frame_rate.as_rational())
        .map_err(|_| overflow())?;
    // The denominator is positive, so the Euclidean division is a floor.
    let whole = frames.numer().div_euclid(frames.denom());
    let partial = i64::from(frames.numer().rem_euclid(frames.denom()) != 0);
    let count = whole.checked_add(partial).ok_or_else(overflow)?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// A diagnostic about a time range that cannot be rendered.
fn out_of_range(message: String) -> Diagnostic {
    Diagnostic::new(ErrorCode::TimeOutOfRange, "", message)
}

/// Renders the frames of `plan` into the directory `dir` as
/// `frame_{index:06}.png`, where the index is the output frame index, so
/// frames `60..84` give `frame_000060.png` to `frame_000083.png`.
///
/// `dir` and its parents are created if needed; existing files with the same
/// names are replaced, each through a temporary file. Asset files are
/// resolved against `base_dir`. FFmpeg is never needed.
///
/// `progress` is called after each frame, the last one included, with the
/// number of frames written and the total. Returning
/// [`ControlFlow::Break`] cancels the export: no further frame is rendered,
/// `progress` is not called again, and every frame file this call wrote is
/// removed, including those that replaced an existing file, whose earlier
/// content cannot be restored. The directory and every other file in it are
/// left as they are. Return [`ControlFlow::Continue`] to go on.
///
/// # Errors
///
/// - [`ErrorCode::Cancelled`] when `progress` returned
///   [`ControlFlow::Break`].
/// - [`ErrorCode::IoError`] when the directory or a file cannot be written.
/// - The errors of [`evaluate`](crate::evaluate) and
///   [`render_frame`](crate::render_frame) for a frame that cannot be
///   rendered.
///
/// On a failure other than a cancellation, the frames written before the
/// failure stay.
pub fn export_png_sequence(
    project: &Project,
    base_dir: &Path,
    plan: &ExportPlan,
    backend: &mut Backend,
    dir: &Path,
    progress: impl FnMut(u64, u64) -> ControlFlow<()>,
) -> Result<(), Diagnostic> {
    fs::create_dir_all(dir).map_err(|err| {
        io_error(format!(
            "cannot create the directory {}: {err}",
            dir.display()
        ))
    })?;
    let frame_path = |index: u64| dir.join(format!("frame_{index:06}.png"));
    let mut written = 0;
    let result = render_frames(
        project,
        base_dir,
        plan,
        backend,
        |index, image| {
            write_png_file(&frame_path(index), image)?;
            written += 1;
            Ok(())
        },
        progress,
    );
    if let Err(diagnostic) = &result
        && diagnostic.code == ErrorCode::Cancelled
    {
        // Frames are written in order from the first, so this call wrote
        // exactly these files; nothing else in `dir` is touched.
        for index in plan.first_frame..plan.first_frame + written {
            let _ = fs::remove_file(frame_path(index));
        }
    }
    result
}

/// Renders the frames of `plan` and encodes them with `ffmpeg` as an H.264
/// MP4 video (yuv420p) at `output`.
///
/// Every frame is composited over black, since the video has no alpha, and
/// piped to FFmpeg as raw video, one frame at a time. FFmpeg writes to a
/// hidden temporary file next to `output` that is renamed onto `output` only
/// after FFmpeg exits successfully; on any failure the temporary file is
/// removed and an existing `output` is left as it was. Asset files are
/// resolved against `base_dir`.
///
/// `progress` is called after each frame, the last one included, with the
/// number of frames encoded and the total. Returning [`ControlFlow::Break`]
/// cancels the export: no further frame is rendered, `progress` is not called
/// again, FFmpeg is killed and waited for, the temporary file is removed and
/// an existing `output` is left as it was. Return [`ControlFlow::Continue`] to
/// go on.
///
/// # Errors
///
/// - [`ErrorCode::Cancelled`] when `progress` returned
///   [`ControlFlow::Break`].
/// - [`ErrorCode::ValueOutOfRange`] for an odd width or height.
/// - [`ErrorCode::FfmpegFailed`] when FFmpeg cannot be started, stops
///   accepting frames or exits unsuccessfully; the message ends with the last
///   lines FFmpeg wrote to stderr.
/// - [`ErrorCode::IoError`] when the finished video cannot be moved onto
///   `output`.
/// - The errors of [`evaluate`](crate::evaluate) and
///   [`render_frame`](crate::render_frame) for a frame that cannot be
///   rendered.
pub fn export_mp4(
    project: &Project,
    base_dir: &Path,
    plan: &ExportPlan,
    backend: &mut Backend,
    ffmpeg: &Ffmpeg,
    output: &Path,
    progress: impl FnMut(u64, u64) -> ControlFlow<()>,
) -> Result<(), Diagnostic> {
    check_format_size(OutputFormat::Mp4, plan.width, plan.height)?;
    encode_mp4(ffmpeg, plan, output, |sink| {
        render_frames(
            project,
            base_dir,
            plan,
            backend,
            |_, image| sink(image),
            progress,
        )
    })
}

/// Renders a composition of `project`, whole or in part as `options` say, to
/// `output`: an MP4 video when the path ends in `.mp4`, a directory of PNG
/// frames otherwise (see [`OutputFormat::from_path`]).
///
/// This is [`plan_export`] followed by [`export_png_sequence`] or, with the
/// `ffmpeg` program [`find_ffmpeg`] finds on `PATH`, [`export_mp4`]. The
/// files are named and written as those functions describe. Asset files are
/// resolved against `base_dir`, the directory of the project file. Returns
/// the plan that was rendered, which tells the size, frame rate and frame
/// count.
///
/// # Errors
///
/// Returns the errors of [`plan_export`], then
/// [`ErrorCode::FfmpegNotFound`] for an MP4 without FFmpeg on `PATH` (before
/// anything is rendered), and the errors of the export function.
pub fn render_composition(
    project: &Project,
    base_dir: &Path,
    options: &ExportOptions,
    backend: &mut Backend,
    output: &Path,
) -> Result<ExportPlan, Diagnostic> {
    let format = OutputFormat::from_path(output);
    let plan = plan_export(project, options, format)?;
    match format {
        OutputFormat::Mp4 => {
            let ffmpeg = find_ffmpeg().ok_or_else(ffmpeg_not_found)?;
            export_mp4(
                project,
                base_dir,
                &plan,
                backend,
                &ffmpeg,
                output,
                |_, _| ControlFlow::Continue(()),
            )?;
        }
        OutputFormat::PngSequence => {
            export_png_sequence(project, base_dir, &plan, backend, output, |_, _| {
                ControlFlow::Continue(())
            })?;
        }
    }
    Ok(plan)
}

/// Renders the frames of `plan` in order and hands each image to `sink`
/// with its output frame index.
///
/// Memory stays bounded: one frame is in memory at a time, because each image
/// is dropped once `sink` returns, before the next frame is evaluated. The
/// backend (one device and renderer for a GPU) and the assets are set up once
/// and reused for every frame; the assets come from the first frame's scene,
/// which lists every node, shown or hidden, at any time.
///
/// `progress` is called after each frame, the last one included; when it
/// returns [`ControlFlow::Break`] the loop stops at once with an
/// [`ErrorCode::Cancelled`] diagnostic and `progress` is not called again.
fn render_frames(
    project: &Project,
    base_dir: &Path,
    plan: &ExportPlan,
    backend: &mut Backend,
    mut sink: impl FnMut(u64, &RgbaImage) -> Result<(), Diagnostic>,
    mut progress: impl FnMut(u64, u64) -> ControlFlow<()>,
) -> Result<(), Diagnostic> {
    let end = plan.first_frame + plan.frame_count;
    let mut assets = None;
    for (done, index) in (plan.first_frame..end).enumerate() {
        let time = i64::try_from(index)
            .map_err(|_| TimeError::Overflow)
            .and_then(|frame| plan.frame_rate.time_of_frame(frame))
            .map_err(|err| {
                Diagnostic::new(
                    ErrorCode::TimeOverflow,
                    "",
                    format!("the time of frame {index} does not fit: {err}"),
                )
            })?;
        let scene = evaluate(project, Some(&plan.composition), time)?;
        let assets = match &mut assets {
            Some(assets) => assets,
            None => assets.insert(load_scene_assets(project, base_dir, &scene)?),
        };
        let image = render_scene(project, &scene, assets, plan.width, plan.height, backend)?;
        sink(index, &image)?;
        drop(image);
        let done = u64::try_from(done).unwrap_or(u64::MAX) + 1;
        if progress(done, plan.frame_count).is_break() {
            return Err(Diagnostic::new(
                ErrorCode::Cancelled,
                "",
                format!(
                    "the export was cancelled after {done} of {} frames",
                    plan.frame_count
                ),
            ));
        }
    }
    Ok(())
}
