//! Measuring how long each phase of working with a project takes:
//! initialization, scene evaluation, CPU rendering, PNG and MP4 encoding,
//! and applying an edit then showing its result.
//!
//! [`run_benchmark`] runs one fixed workload, a project and an edit batch
//! given as text, and times every phase on its own with
//! [`std::time::Instant`]. Every render of the measured workload runs on the
//! CPU backend. A small GPU sample is measured only when
//! [`BenchmarkOptions::gpu`] asks for it; otherwise no GPU is ever opened.

use std::env;
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eidorythm_edit::{EditBatch, parse_batch};
use eidorythm_render::{Assets, BackendInfo, encode_png};
use eidorythm_scene::{Diagnostic, ErrorCode, Project, load_and_validate};
use eidorythm_time::{FrameRate, TimeError, Timestamp};

use crate::backend::{Backend, BackendChoice, GpuOpen, check_size, open_gpu, select_with};
use crate::export::{ExportOptions, ExportPlan, OutputFormat, check_format_size, plan_export};
use crate::ffmpeg::{Ffmpeg, encode_mp4, find_ffmpeg};
use crate::frame::{load_scene_assets, render_failed, render_scene};
use crate::patch::apply_edits;
use crate::project::{evaluate, io_error};

/// The number of sample frames [`BenchmarkOptions::default`] measures.
pub const DEFAULT_BENCHMARK_FRAMES: u32 = 60;

/// The largest number of sample frames a benchmark measures.
pub const MAX_BENCHMARK_FRAMES: u32 = 1000;

/// The number of edit samples [`BenchmarkOptions::default`] measures.
pub const DEFAULT_EDIT_SAMPLES: u32 = 20;

/// The largest number of edit samples a benchmark measures.
pub const MAX_EDIT_SAMPLES: u32 = 1000;

/// The number of frames the GPU sample renders. It is fixed and small: the
/// GPU sample shows that the GPU backend works and roughly how fast, and is
/// never a stress test.
pub const GPU_SAMPLE_FRAMES: u32 = 4;

/// The canvas size of the GPU sample when the benchmark has no explicit
/// size.
pub const GPU_SAMPLE_SIZE: (u32, u32) = (960, 540);

/// What [`run_benchmark`] measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BenchmarkOptions {
    /// The number of sample frames, spread evenly over the first composition
    /// of the project, from 1 to [`MAX_BENCHMARK_FRAMES`].
    pub frames: u32,
    /// The canvas size in pixels; defaults to the composition's. With
    /// [`BenchmarkOptions::gpu`] the GPU sample uses it too, and
    /// [`GPU_SAMPLE_SIZE`] without it.
    pub size: Option<(u32, u32)>,
    /// The number of times the edit batch is applied and its result
    /// rendered, from 1 to [`MAX_EDIT_SAMPLES`].
    pub edit_samples: u32,
    /// The composition time that is evaluated and rendered after each edit,
    /// a time where the edited node is visible.
    pub edit_time: Timestamp,
    /// Whether to also render the small GPU sample. Without it no GPU is
    /// opened.
    pub gpu: bool,
}

impl Default for BenchmarkOptions {
    /// [`DEFAULT_BENCHMARK_FRAMES`] frames at the composition's size,
    /// [`DEFAULT_EDIT_SAMPLES`] edits rendered at time 0, no GPU sample.
    fn default() -> Self {
        Self {
            frames: DEFAULT_BENCHMARK_FRAMES,
            size: None,
            edit_samples: DEFAULT_EDIT_SAMPLES,
            edit_time: Timestamp::ZERO,
            gpu: false,
        }
    }
}

/// Summary statistics of one measured phase, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timings {
    /// The number of measurements.
    pub samples: u32,
    /// The arithmetic mean.
    pub mean_ms: f64,
    /// The median: the middle measurement, or the mean of the two middle
    /// ones for an even count.
    pub median_ms: f64,
    /// The fastest measurement.
    pub min_ms: f64,
    /// The slowest measurement.
    pub max_ms: f64,
}

impl Timings {
    /// Summarizes measurements given in milliseconds; all zero for none.
    fn from_ms(samples: &[f64]) -> Self {
        let mut sorted = samples.to_vec();
        sorted.sort_by(f64::total_cmp);
        let count = u32::try_from(sorted.len()).unwrap_or(u32::MAX);
        let (Some(&min_ms), Some(&max_ms)) = (sorted.first(), sorted.last()) else {
            return Self {
                samples: 0,
                mean_ms: 0.0,
                median_ms: 0.0,
                min_ms: 0.0,
                max_ms: 0.0,
            };
        };
        let middle = sorted.len() / 2;
        let median_ms = if sorted.len().is_multiple_of(2) {
            f64::midpoint(sorted[middle - 1], sorted[middle])
        } else {
            sorted[middle]
        };
        Self {
            samples: count,
            mean_ms: to_nanosecond(sorted.iter().sum::<f64>() / f64::from(count)),
            median_ms: to_nanosecond(median_ms),
            min_ms,
            max_ms,
        }
    }

    /// How many measurements of the mean length fit in one second:
    /// `1000 / mean_ms`, or 0 when the mean is 0.
    #[must_use]
    pub fn per_second(&self) -> f64 {
        if self.mean_ms > 0.0 {
            1000.0 / self.mean_ms
        } else {
            0.0
        }
    }
}

/// The initialization phase, measured once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Initialization {
    /// Parsing and validating the project text.
    pub load_validate_ms: f64,
    /// Creating the CPU backend.
    pub backend_ms: f64,
    /// Loading the image and font assets the composition uses.
    pub assets_ms: f64,
    /// The sum of the three parts.
    pub total_ms: f64,
}

/// MP4 encoding through FFmpeg, or why it was not measured.
#[derive(Clone, Debug, PartialEq)]
pub enum Mp4Measurement {
    /// The sample frames were rendered and piped to FFmpeg, which encoded
    /// them to H.264 in a temporary directory that was removed afterwards.
    Measured {
        /// The number of encoded frames, the sample frames.
        frames: u32,
        /// The whole pipeline: starting FFmpeg, evaluating, rendering and
        /// piping every frame, and waiting for FFmpeg to finish the file.
        total_ms: f64,
        /// The part of `total_ms` spent evaluating and rendering.
        render_ms: f64,
        /// `total_ms - render_ms`: converting and piping the frames and
        /// FFmpeg's encoding.
        encode_ms: f64,
    },
    /// MP4 encoding was not measured.
    Skipped {
        /// Why, such as no `ffmpeg` on `PATH` or an odd canvas size.
        reason: String,
    },
}

/// Applying the edit batch and showing its result, measured
/// [`BenchmarkOptions::edit_samples`] times on a fresh copy of the project.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditTimings {
    /// Each sample's total of the three parts below.
    pub total: Timings,
    /// The mean time of applying the batch with [`apply_edits`], which
    /// validates the edited project.
    pub apply_ms: f64,
    /// The mean time of evaluating the edited project at
    /// [`BenchmarkOptions::edit_time`].
    pub evaluate_ms: f64,
    /// The mean time of loading the edited scene's assets and rendering it on
    /// the CPU.
    pub render_ms: f64,
}

/// The GPU sample, or why there is none.
#[derive(Clone, Debug, PartialEq)]
pub enum GpuMeasurement {
    /// The benchmark did not ask for a GPU sample, so no GPU was opened.
    NotRequested,
    /// A GPU sample was asked for and the GPU backend could not be used:
    /// this build lacks the `gpu` feature or no GPU could be opened.
    Skipped {
        /// Why the GPU backend could not be used.
        reason: String,
    },
    /// [`GPU_SAMPLE_FRAMES`] frames were rendered on the GPU.
    Measured {
        /// The GPU backend that rendered.
        backend: BackendInfo,
        /// The width of every frame in pixels.
        width: u32,
        /// The height of every frame in pixels.
        height: u32,
        /// The time of rendering each frame (lowering and rendering, not
        /// evaluation).
        render: Timings,
    },
}

/// The results of [`run_benchmark`].
#[derive(Clone, Debug, PartialEq)]
pub struct BenchmarkReport {
    /// The id of the measured composition, the first one of the project.
    pub composition: String,
    /// The width of every CPU frame in pixels.
    pub width: u32,
    /// The height of every CPU frame in pixels.
    pub height: u32,
    /// The composition's frame rate, which places the sample frames.
    pub frame_rate: FrameRate,
    /// The number of sample frames.
    pub frames: u32,
    /// The number of edit samples.
    pub edit_samples: u32,
    /// The backend every CPU measurement ran on.
    pub backend: BackendInfo,
    /// Loading the project, creating the backend and loading assets.
    pub initialization: Initialization,
    /// From the start of initialization until the first sample frame was
    /// rendered in memory.
    pub time_to_first_frame_ms: f64,
    /// Evaluating the composition at each sample time.
    pub evaluation: Timings,
    /// Lowering and rendering each evaluated sample on the CPU, without
    /// evaluation or encoding.
    pub render: Timings,
    /// Encoding each rendered sample frame as a PNG in memory.
    pub png_encoding: Timings,
    /// Encoding the sample frames as an MP4 with FFmpeg.
    pub mp4: Mp4Measurement,
    /// Applying the edit batch, re-evaluating and re-rendering.
    pub incremental_edit: EditTimings,
    /// The peak resident set size of this process in bytes, read at the end
    /// of the benchmark; `None` where it cannot be read safely.
    pub peak_rss_bytes: Option<u64>,
    /// The GPU sample.
    pub gpu: GpuMeasurement,
}

/// Measures `project_text` and the edit batch `edits_text` phase by phase.
///
/// The workload is the first composition of the project at
/// [`BenchmarkOptions::size`] (its canvas by default), with
/// [`BenchmarkOptions::frames`] frame indices spread evenly over the
/// composition at its frame rate. Every phase is timed on its own:
///
/// 1. Initialization: loading and validating the project text, creating the
///    CPU backend and loading the assets the composition uses.
/// 2. The time to the first frame: from the start of initialization until
///    the first sample frame is rendered in memory.
/// 3. For each sample frame: evaluation, then rendering on the CPU (lowering
///    and rasterizing), then PNG encoding in memory, each timed apart. One
///    frame is in memory at a time.
/// 4. MP4 encoding of the sample frames through the `ffmpeg` program
///    [`find_ffmpeg`] finds on `PATH`, into a temporary directory under
///    [`std::env::temp_dir`] that is removed afterwards, also on failure.
///    It is skipped, with the reason, without FFmpeg, for an odd canvas size
///    (H.264 in 4:2:0 needs even sides) or when FFmpeg fails.
/// 5. Incremental edits: on a fresh copy of the project (the copy is not
///    timed) the batch is applied with [`apply_edits`], the edited project
///    evaluated at [`BenchmarkOptions::edit_time`] and that frame rendered.
/// 6. The peak resident set size of the process, through the safe
///    `getrusage` wrapper of the `nix` crate on Unix; `None` elsewhere.
/// 7. Only with [`BenchmarkOptions::gpu`]: [`GPU_SAMPLE_FRAMES`] frames
///    rendered on the GPU at [`BenchmarkOptions::size`] or
///    [`GPU_SAMPLE_SIZE`]. Without a usable GPU the sample is
///    [`GpuMeasurement::Skipped`] and the CPU results stand.
///
/// Asset files are resolved against the current directory.
///
/// # Errors
///
/// - [`ErrorCode::ValueOutOfRange`] for a frame or edit sample count outside
///   its bounds.
/// - [`ErrorCode::LimitCanvasSize`] for a canvas size outside the renderer
///   limits, checked before anything is loaded or any GPU work starts.
/// - The diagnostics of loading the project or parsing the edit batch, and
///   of applying the batch.
/// - The errors of evaluating and rendering a frame, and
///   [`ErrorCode::IoError`] when the temporary directory for the MP4 cannot
///   be created.
pub fn run_benchmark(
    project_text: &str,
    edits_text: &str,
    options: &BenchmarkOptions,
) -> Result<BenchmarkReport, Vec<Diagnostic>> {
    run_benchmark_with(
        project_text,
        edits_text,
        options,
        find_ffmpeg().as_ref(),
        open_gpu,
    )
}

/// [`run_benchmark`] with the FFmpeg program and the GPU opener given.
/// `open_gpu` is called at most once, only for a GPU sample and only after
/// every size check passed.
fn run_benchmark_with(
    project_text: &str,
    edits_text: &str,
    options: &BenchmarkOptions,
    ffmpeg: Option<&Ffmpeg>,
    open_gpu: impl FnOnce() -> GpuOpen,
) -> Result<BenchmarkReport, Vec<Diagnostic>> {
    check_options(options).map_err(|err| vec![err])?;
    let batch = parse_batch(edits_text)?;
    let base_dir = Path::new("");

    let start = Instant::now();
    let project = load_and_validate(project_text)?;
    let load_validate = start.elapsed();
    let plan = plan_export(
        &project,
        &ExportOptions {
            size: options.size,
            ..ExportOptions::default()
        },
        OutputFormat::PngSequence,
    )
    .map_err(|err| vec![err])?;
    let (width, height) = (plan.width(), plan.height());
    let composition = plan.composition().to_owned();
    let times = sample_times(&plan, options.frames).map_err(|err| vec![err])?;
    let first_time = *times.first().ok_or_else(|| vec![no_frames()])?;

    let backend_start = Instant::now();
    let mut backend =
        Backend::select(BackendChoice::Cpu, width, height).map_err(|err| vec![err])?;
    let backend_time = backend_start.elapsed();
    // The scene at any time lists every node, shown or hidden, and so every
    // asset, as an export does.
    let first_scene =
        evaluate(&project, Some(&composition), first_time).map_err(|err| vec![err])?;
    let assets_start = Instant::now();
    let assets = load_scene_assets(&project, base_dir, &first_scene).map_err(|err| vec![err])?;
    let assets_time = assets_start.elapsed();
    let first_frame = render_scene(&project, &first_scene, &assets, width, height, &mut backend)
        .map_err(|err| vec![err])?;
    let time_to_first_frame = start.elapsed();
    drop(black_box(first_frame));

    let mut evaluations = Vec::with_capacity(times.len());
    let mut renders = Vec::with_capacity(times.len());
    let mut encodings = Vec::with_capacity(times.len());
    for &time in &times {
        let started = Instant::now();
        let scene = evaluate(&project, Some(&composition), time).map_err(|err| vec![err])?;
        evaluations.push(ms(started.elapsed()));

        let started = Instant::now();
        let image = render_scene(&project, &scene, &assets, width, height, &mut backend)
            .map_err(|err| vec![err])?;
        renders.push(ms(started.elapsed()));

        let started = Instant::now();
        let mut png = Vec::new();
        encode_png(&mut png, &image)
            .map_err(|err| vec![render_failed(format!("cannot encode the PNG: {err}"))])?;
        encodings.push(ms(started.elapsed()));
        drop(black_box(png));
    }

    let mp4 = match ffmpeg {
        None => Mp4Measurement::Skipped {
            reason: "no `ffmpeg` program was found on PATH".to_owned(),
        },
        Some(ffmpeg) => match check_format_size(OutputFormat::Mp4, width, height) {
            Err(err) => Mp4Measurement::Skipped {
                reason: err.message,
            },
            Ok(()) => measure_mp4(&project, &plan, &times, &assets, &mut backend, ffmpeg)
                .map_err(|err| vec![err])?,
        },
    };

    let incremental_edit = measure_edits(
        &project,
        &batch,
        &composition,
        options,
        (width, height),
        &mut backend,
    )?;

    let gpu = if options.gpu {
        measure_gpu(&project, &plan, &assets, options, open_gpu).map_err(|err| vec![err])?
    } else {
        GpuMeasurement::NotRequested
    };

    let initialization = Initialization {
        load_validate_ms: ms(load_validate),
        backend_ms: ms(backend_time),
        assets_ms: ms(assets_time),
        total_ms: ms(load_validate + backend_time + assets_time),
    };
    Ok(BenchmarkReport {
        composition,
        width,
        height,
        frame_rate: plan.frame_rate(),
        frames: options.frames,
        edit_samples: options.edit_samples,
        backend: backend.info(),
        initialization,
        time_to_first_frame_ms: ms(time_to_first_frame),
        evaluation: Timings::from_ms(&evaluations),
        render: Timings::from_ms(&renders),
        png_encoding: Timings::from_ms(&encodings),
        mp4,
        incremental_edit,
        peak_rss_bytes: peak_rss_bytes(),
        gpu,
    })
}

/// Checks the counts and the canvas sizes before anything else happens, so
/// an oversized canvas never reaches the GPU.
fn check_options(options: &BenchmarkOptions) -> Result<(), Diagnostic> {
    if !(1..=MAX_BENCHMARK_FRAMES).contains(&options.frames) {
        return Err(Diagnostic::new(
            ErrorCode::ValueOutOfRange,
            "",
            format!(
                "the benchmark measures from 1 to {MAX_BENCHMARK_FRAMES} frames, not {}",
                options.frames
            ),
        ));
    }
    if !(1..=MAX_EDIT_SAMPLES).contains(&options.edit_samples) {
        return Err(Diagnostic::new(
            ErrorCode::ValueOutOfRange,
            "",
            format!(
                "the benchmark measures from 1 to {MAX_EDIT_SAMPLES} edits, not {}",
                options.edit_samples
            ),
        ));
    }
    if let Some((width, height)) = options.size {
        check_size(width, height)?;
    }
    if options.gpu {
        let (width, height) = options.size.unwrap_or(GPU_SAMPLE_SIZE);
        check_size(width, height)?;
    }
    Ok(())
}

/// `count` times spread evenly over the frames of `plan`: the times of frames
/// `i * frames / count` for `i` in `0..count`.
fn sample_times(plan: &ExportPlan, count: u32) -> Result<Vec<Timestamp>, Diagnostic> {
    let total = plan.frame_count();
    (0..u64::from(count))
        .map(|i| {
            let index = plan.first_frame() + i.saturating_mul(total) / u64::from(count);
            i64::try_from(index)
                .map_err(|_| TimeError::Overflow)
                .and_then(|frame| plan.frame_rate().time_of_frame(frame))
                .map_err(|err| {
                    Diagnostic::new(
                        ErrorCode::TimeOverflow,
                        "",
                        format!("the time of frame {index} does not fit: {err}"),
                    )
                })
        })
        .collect()
}

/// The diagnostic for a benchmark without any sample frame, which the checks
/// rule out.
fn no_frames() -> Diagnostic {
    Diagnostic::new(
        ErrorCode::ValueOutOfRange,
        "",
        "the benchmark has no frame to measure",
    )
}

/// Renders the frames at `times` and encodes them as an MP4 with `ffmpeg`
/// in a temporary directory, timing the whole pipeline and the evaluation
/// and rendering inside it.
fn measure_mp4(
    project: &Project,
    plan: &ExportPlan,
    times: &[Timestamp],
    assets: &Assets,
    backend: &mut Backend,
    ffmpeg: &Ffmpeg,
) -> Result<Mp4Measurement, Diagnostic> {
    let directory = TemporaryDirectory::create()?;
    let output = directory.path().join("benchmark.mp4");
    let mut render_time = Duration::ZERO;
    let started = Instant::now();
    let encoded = encode_mp4(ffmpeg, plan, &output, |sink| {
        for &time in times {
            let rendering = Instant::now();
            let scene = evaluate(project, Some(plan.composition()), time)?;
            let image = render_scene(
                project,
                &scene,
                assets,
                plan.width(),
                plan.height(),
                backend,
            )?;
            render_time += rendering.elapsed();
            sink(&image)?;
        }
        Ok(())
    });
    let total = started.elapsed();
    drop(directory);
    match encoded {
        Ok(()) => Ok(Mp4Measurement::Measured {
            frames: u32::try_from(times.len()).unwrap_or(u32::MAX),
            total_ms: ms(total),
            render_ms: ms(render_time),
            encode_ms: ms(total.saturating_sub(render_time)),
        }),
        Err(err) if err.code == ErrorCode::FfmpegFailed => Ok(Mp4Measurement::Skipped {
            reason: err.message,
        }),
        Err(err) => Err(err),
    }
}

/// Applies `batch` to fresh copies of `project` and evaluates and renders
/// the result at [`BenchmarkOptions::edit_time`], timing each part.
fn measure_edits(
    project: &Project,
    batch: &EditBatch,
    composition: &str,
    options: &BenchmarkOptions,
    (width, height): (u32, u32),
    backend: &mut Backend,
) -> Result<EditTimings, Vec<Diagnostic>> {
    let samples = usize::try_from(options.edit_samples).unwrap_or(usize::MAX);
    let mut applies = Vec::with_capacity(samples);
    let mut evaluations = Vec::with_capacity(samples);
    let mut renders = Vec::with_capacity(samples);
    let mut totals = Vec::with_capacity(samples);
    for _ in 0..options.edit_samples {
        let mut edited = project.clone();

        let started = Instant::now();
        apply_edits(&mut edited, batch)?;
        let apply = started.elapsed();

        let started = Instant::now();
        let scene =
            evaluate(&edited, Some(composition), options.edit_time).map_err(|err| vec![err])?;
        let evaluation = started.elapsed();

        let started = Instant::now();
        let assets = load_scene_assets(&edited, Path::new(""), &scene).map_err(|err| vec![err])?;
        let image = render_scene(&edited, &scene, &assets, width, height, backend)
            .map_err(|err| vec![err])?;
        let render = started.elapsed();
        drop(black_box(image));

        applies.push(ms(apply));
        evaluations.push(ms(evaluation));
        renders.push(ms(render));
        totals.push(ms(apply + evaluation + render));
    }
    Ok(EditTimings {
        total: Timings::from_ms(&totals),
        apply_ms: Timings::from_ms(&applies).mean_ms,
        evaluate_ms: Timings::from_ms(&evaluations).mean_ms,
        render_ms: Timings::from_ms(&renders).mean_ms,
    })
}

/// Opens the GPU backend with `open_gpu` and renders [`GPU_SAMPLE_FRAMES`]
/// frames spread over the composition, timing the rendering of each.
///
/// The size was checked by [`check_options`], and [`select_with`] checks it
/// again before calling `open_gpu`.
fn measure_gpu(
    project: &Project,
    plan: &ExportPlan,
    assets: &Assets,
    options: &BenchmarkOptions,
    open_gpu: impl FnOnce() -> GpuOpen,
) -> Result<GpuMeasurement, Diagnostic> {
    let (width, height) = options.size.unwrap_or(GPU_SAMPLE_SIZE);
    let mut backend = match select_with(BackendChoice::Gpu, width, height, open_gpu) {
        Ok(backend) => backend,
        Err(err) if err.code == ErrorCode::BackendUnavailable => {
            return Ok(GpuMeasurement::Skipped {
                reason: err.message,
            });
        }
        Err(err) => return Err(err),
    };
    let mut renders = Vec::new();
    for time in sample_times(plan, GPU_SAMPLE_FRAMES)? {
        let scene = evaluate(project, Some(plan.composition()), time)?;
        let started = Instant::now();
        let image = render_scene(project, &scene, assets, width, height, &mut backend)?;
        renders.push(ms(started.elapsed()));
        drop(black_box(image));
    }
    Ok(GpuMeasurement::Measured {
        backend: backend.info(),
        width,
        height,
        render: Timings::from_ms(&renders),
    })
}

/// A new directory under [`std::env::temp_dir`], removed with everything in
/// it when dropped.
struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    /// Creates `eidorythm-benchmark-<pid>-<nanos>-<n>`; it must not exist
    /// yet, so nothing that was there before is ever removed.
    fn create() -> Result<Self, Diagnostic> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos());
        let path = env::temp_dir().join(format!(
            "eidorythm-benchmark-{}-{nanos}-{}",
            process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).map_err(|err| {
            io_error(format!(
                "cannot create the temporary directory {}: {err}",
                path.display()
            ))
        })?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        // Best effort: a directory left in the temporary area is harmless.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A duration in milliseconds, to the nanosecond.
fn ms(duration: Duration) -> f64 {
    duration.as_nanos() as f64 / 1_000_000.0
}

/// A number of milliseconds rounded to the nanosecond, the resolution of the
/// clock; the digits past it are noise of the arithmetic.
fn to_nanosecond(ms: f64) -> f64 {
    (ms * 1_000_000.0).round() / 1_000_000.0
}

/// The peak resident set size of this process in bytes, from `getrusage`.
/// `ru_maxrss` is in bytes on Apple platforms and in kilobytes elsewhere.
#[cfg(unix)]
fn peak_rss_bytes() -> Option<u64> {
    use nix::sys::resource::{UsageWho, getrusage};

    let max_rss = u64::try_from(getrusage(UsageWho::RUSAGE_SELF).ok()?.max_rss()).ok()?;
    if cfg!(target_vendor = "apple") {
        Some(max_rss)
    } else {
        max_rss.checked_mul(1024)
    }
}

/// The peak resident set size, which this platform does not report safely.
#[cfg(not(unix))]
fn peak_rss_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use eidorythm_render::{
        BackendKind, CpuRenderer, DrawList, MAX_DIMENSION, RenderError, Renderer, RgbaImage,
    };
    use eidorythm_time::Rational;

    use super::*;

    const FLAGSHIP: &str = include_str!("../../../examples/flagship.eido");
    const FLAGSHIP_EDIT: &str = include_str!("../../../examples/flagship-edit.json");

    /// A stand-in GPU renderer: the CPU renderer reporting the GPU backend.
    struct FakeGpu(CpuRenderer);

    impl Renderer for FakeGpu {
        fn backend(&self) -> BackendInfo {
            BackendInfo {
                name: "vello",
                kind: BackendKind::Gpu,
            }
        }

        fn render(
            &mut self,
            list: &DrawList,
            width: u32,
            height: u32,
        ) -> Result<RgbaImage, RenderError> {
            self.0.render(list, width, height)
        }
    }

    fn small(gpu: bool) -> BenchmarkOptions {
        BenchmarkOptions {
            frames: 2,
            size: Some((320, 180)),
            edit_samples: 2,
            edit_time: Timestamp::new(Rational::new(3, 2).unwrap()),
            gpu,
        }
    }

    /// Runs the benchmark without FFmpeg and with an opener that records
    /// whether it was called.
    fn run(
        options: &BenchmarkOptions,
        open: fn() -> GpuOpen,
    ) -> (Result<BenchmarkReport, Vec<Diagnostic>>, bool) {
        let called = Cell::new(false);
        let result = run_benchmark_with(FLAGSHIP, FLAGSHIP_EDIT, options, None, || {
            called.set(true);
            open()
        });
        (result, called.get())
    }

    fn unavailable() -> GpuOpen {
        GpuOpen::Unavailable("no adapter found".to_owned())
    }

    fn ready() -> GpuOpen {
        GpuOpen::Ready(Box::new(FakeGpu(CpuRenderer::new())))
    }

    #[test]
    fn measures_every_cpu_phase_without_opening_the_gpu() {
        let (report, called) = run(&small(false), ready);
        let report = report.unwrap();
        assert!(!called, "the default benchmark opened the GPU");
        assert_eq!(report.gpu, GpuMeasurement::NotRequested);
        assert_eq!(report.composition, "flagship");
        assert_eq!((report.width, report.height), (320, 180));
        assert_eq!(report.frame_rate.to_string(), "30");
        assert_eq!((report.frames, report.edit_samples), (2, 2));
        assert_eq!(report.backend, CpuRenderer::BACKEND);
        let init = report.initialization;
        assert!(init.load_validate_ms > 0.0 && init.backend_ms >= 0.0);
        assert!(
            (init.total_ms - (init.load_validate_ms + init.backend_ms + init.assets_ms)).abs()
                < 1e-6
        );
        assert!(report.time_to_first_frame_ms >= init.total_ms);
        for timings in [report.evaluation, report.render, report.png_encoding] {
            assert_eq!(timings.samples, 2);
            assert!(timings.min_ms > 0.0, "{timings:?}");
            assert!(timings.min_ms <= timings.median_ms && timings.median_ms <= timings.max_ms);
            assert!(timings.min_ms <= timings.mean_ms && timings.mean_ms <= timings.max_ms);
        }
        assert!(report.render.per_second() > 0.0);
        let edit = report.incremental_edit;
        assert_eq!(edit.total.samples, 2);
        assert!(edit.apply_ms > 0.0 && edit.evaluate_ms > 0.0 && edit.render_ms > 0.0);
        assert!(
            (edit.total.mean_ms - (edit.apply_ms + edit.evaluate_ms + edit.render_ms)).abs() < 1e-5
        );
        match report.mp4 {
            Mp4Measurement::Skipped { reason } => assert!(reason.contains("ffmpeg"), "{reason}"),
            Mp4Measurement::Measured { .. } => panic!("measured MP4 without FFmpeg"),
        }
        if cfg!(unix) {
            assert!(report.peak_rss_bytes.unwrap() > 1024 * 1024);
        }
    }

    #[test]
    fn an_unavailable_gpu_is_skipped_and_the_cpu_results_stand() {
        let (report, called) = run(&small(true), unavailable);
        let report = report.unwrap();
        assert!(called);
        match &report.gpu {
            GpuMeasurement::Skipped { reason } => {
                assert!(reason.contains("no adapter found"), "{reason}");
            }
            other => panic!("expected a skipped GPU sample, got {other:?}"),
        }
        assert_eq!(report.backend, CpuRenderer::BACKEND);
        assert!(report.render.mean_ms > 0.0);
    }

    #[test]
    fn a_build_without_the_gpu_feature_skips_the_gpu_sample() {
        let (report, _) = run(&small(true), || GpuOpen::FeatureDisabled);
        match report.unwrap().gpu {
            GpuMeasurement::Skipped { reason } => assert!(reason.contains("feature"), "{reason}"),
            other => panic!("expected a skipped GPU sample, got {other:?}"),
        }
    }

    #[test]
    fn a_ready_gpu_renders_the_small_fixed_sample() {
        let options = BenchmarkOptions {
            size: None,
            ..small(true)
        };
        let (report, called) = run(&options, ready);
        let report = report.unwrap();
        assert!(called);
        assert_eq!((report.width, report.height), (1920, 1080));
        match report.gpu {
            GpuMeasurement::Measured {
                backend,
                width,
                height,
                render,
            } => {
                assert_eq!(backend.kind, BackendKind::Gpu);
                assert_eq!((width, height), GPU_SAMPLE_SIZE);
                assert_eq!(render.samples, GPU_SAMPLE_FRAMES);
                assert!(render.mean_ms > 0.0);
            }
            other => panic!("expected a measured GPU sample, got {other:?}"),
        }
    }

    #[test]
    fn an_oversized_canvas_is_refused_before_anything_runs() {
        for gpu in [false, true] {
            for size in [(8192, 8192), (0, 10), (MAX_DIMENSION + 1, 1)] {
                let options = BenchmarkOptions {
                    size: Some(size),
                    ..small(gpu)
                };
                let (report, called) = run(&options, ready);
                let errors = report.unwrap_err();
                assert_eq!(errors.len(), 1);
                assert_eq!(errors[0].code, ErrorCode::LimitCanvasSize, "{size:?}");
                assert!(!called, "{size:?}");
            }
        }
    }

    #[test]
    fn counts_out_of_bounds_are_refused() {
        for (frames, edit_samples) in [
            (0, 2),
            (MAX_BENCHMARK_FRAMES + 1, 2),
            (2, 0),
            (2, MAX_EDIT_SAMPLES + 1),
        ] {
            let options = BenchmarkOptions {
                frames,
                edit_samples,
                ..small(false)
            };
            let errors = run(&options, ready).0.unwrap_err();
            assert_eq!(errors[0].code, ErrorCode::ValueOutOfRange);
        }
    }

    #[test]
    fn invalid_inputs_are_diagnostics() {
        let errors =
            run_benchmark_with("{", FLAGSHIP_EDIT, &small(false), None, ready).unwrap_err();
        assert_eq!(errors[0].code, ErrorCode::InvalidJson);
        let errors = run_benchmark_with(FLAGSHIP, "[]", &small(false), None, ready).unwrap_err();
        assert!(!errors.is_empty());
    }

    #[test]
    fn sample_times_spread_over_the_composition() {
        let project = load_and_validate(FLAGSHIP).unwrap();
        let plan = plan_export(
            &project,
            &ExportOptions::default(),
            OutputFormat::PngSequence,
        )
        .unwrap();
        let times = sample_times(&plan, 4).unwrap();
        let expected: Vec<Timestamp> = [0, 75, 150, 225]
            .into_iter()
            .map(|frame| plan.frame_rate().time_of_frame(frame).unwrap())
            .collect();
        assert_eq!(times, expected);
        assert_eq!(sample_times(&plan, 1).unwrap(), [Timestamp::ZERO]);
    }

    #[test]
    fn timings_summarize_samples() {
        let timings = Timings::from_ms(&[4.0, 1.0, 3.0, 2.0]);
        assert_eq!(timings.samples, 4);
        assert!((timings.mean_ms - 2.5).abs() < 1e-12);
        assert!((timings.median_ms - 2.5).abs() < 1e-12);
        assert!((timings.min_ms - 1.0).abs() < 1e-12);
        assert!((timings.max_ms - 4.0).abs() < 1e-12);
        assert!((timings.per_second() - 400.0).abs() < 1e-9);
        let odd = Timings::from_ms(&[5.0, 1.0, 3.0]);
        assert!((odd.median_ms - 3.0).abs() < 1e-12);
        assert_eq!(Timings::from_ms(&[]).samples, 0);
        assert!(Timings::from_ms(&[]).per_second().abs() < f64::EPSILON);
    }

    /// A stand-in `ffmpeg` that runs the shell `script`, in its own
    /// temporary directory, which is returned too so it lives as long.
    #[cfg(unix)]
    fn stand_in_ffmpeg(script: &str) -> (TemporaryDirectory, Ffmpeg) {
        use std::os::unix::fs::PermissionsExt as _;

        let bin = TemporaryDirectory::create().unwrap();
        let program = bin.path().join("ffmpeg");
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let ffmpeg = crate::find_ffmpeg_in([bin.path()]).unwrap();
        (bin, ffmpeg)
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_ffmpeg_skips_the_mp4_measurement() {
        let (_bin, ffmpeg) =
            stand_in_ffmpeg("#!/bin/sh\necho 'stand-in encoder failure' >&2\nexit 1\n");
        let report =
            run_benchmark_with(FLAGSHIP, FLAGSHIP_EDIT, &small(false), Some(&ffmpeg), ready)
                .unwrap();
        match report.mp4 {
            Mp4Measurement::Skipped { reason } => assert!(reason.contains("FFmpeg"), "{reason}"),
            Mp4Measurement::Measured { .. } => panic!("a failing FFmpeg was measured"),
        }
        assert!(report.render.mean_ms > 0.0);
    }

    #[cfg(unix)]
    #[test]
    fn an_odd_size_skips_the_mp4_measurement() {
        // It would fail if it ran; the size check keeps it from starting.
        let (_bin, ffmpeg) = stand_in_ffmpeg("#!/bin/sh\nexit 1\n");
        let options = BenchmarkOptions {
            size: Some((321, 180)),
            ..small(false)
        };
        let report =
            run_benchmark_with(FLAGSHIP, FLAGSHIP_EDIT, &options, Some(&ffmpeg), ready).unwrap();
        match report.mp4 {
            Mp4Measurement::Skipped { reason } => assert!(reason.contains("even"), "{reason}"),
            Mp4Measurement::Measured { .. } => panic!("an odd size was measured"),
        }
    }

    #[test]
    fn the_temporary_directory_is_removed_when_dropped() {
        let directory = TemporaryDirectory::create().unwrap();
        let path = directory.path().to_owned();
        fs::write(path.join("file"), b"x").unwrap();
        assert!(path.starts_with(env::temp_dir()));
        drop(directory);
        assert!(!path.exists());
    }
}
