//! The SDK facade: loading, export planning, PNG sequence and MP4 export, and
//! FFmpeg discovery. Every render here runs on the CPU backend; no test opens
//! a GPU device.

use std::fs;
use std::io::Write as _;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use eidorythm_sdk::{
    Backend, BackendChoice, BackendKind, Diagnostic, Duration, Easing, ErrorCode, ExportOptions,
    ExportPlan, ExportRange, FORMAT_VERSION, FrameRate, MAX_FRAMES, NodeBuilder, NodeContent,
    NodeField, OutputFormat, PathCommand, Project, ProjectBuilder, PropertyEntry, PropertyKey,
    PropertyName, Rational, Timestamp, animate, evaluate, export_mp4, export_png_sequence,
    find_ffmpeg, find_ffmpeg_in, find_node, load_project, node_properties, plan_export,
    properties_of, render_frame, rgb, sample_property, vec2, write_png_file,
};

/// A fresh, empty scratch directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("eidorythm-sdk")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn flagship() -> Project {
    load_project(&repository().join("examples/flagship.eido")).unwrap()
}

/// A small project with an image asset: composition `main`, 160x96, 30 fps,
/// one second.
fn image_fixture() -> (Project, PathBuf) {
    let dir = repository().join("fixtures/golden");
    (load_project(&dir.join("image.eido")).unwrap(), dir)
}

fn plan(project: &Project, options: &ExportOptions, format: OutputFormat) -> ExportPlan {
    plan_export(project, options, format).unwrap()
}

fn plan_error(project: &Project, options: &ExportOptions, format: OutputFormat) -> Diagnostic {
    plan_export(project, options, format).unwrap_err()
}

fn range(range: ExportRange) -> ExportOptions {
    ExportOptions {
        range,
        ..ExportOptions::default()
    }
}

fn cpu(width: u32, height: u32) -> Backend {
    let backend = Backend::select(BackendChoice::Cpu, width, height).unwrap();
    assert_eq!(backend.info().kind, BackendKind::Cpu);
    backend
}

fn sorted_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn frame_names(frames: std::ops::Range<u64>) -> Vec<String> {
    frames.map(|i| format!("frame_{i:06}.png")).collect()
}

#[test]
fn load_reports_unreadable_files_and_evaluate_unknown_compositions() {
    let errors = load_project(Path::new("/nonexistent/eidorythm/project.eido")).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::IoError);

    let project = flagship();
    let scene = evaluate(&project, None, Timestamp::from_secs(1)).unwrap();
    assert_eq!(scene.composition, "flagship");
    let err = evaluate(&project, Some("nope"), Timestamp::ZERO).unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownComposition);
    let err = evaluate(&project, None, Timestamp::from_secs(10)).unwrap_err();
    assert_eq!(err.code, ErrorCode::TimeOutOfRange);
    assert_eq!(err.path, "/compositions/0");
}

#[test]
fn output_format_follows_the_extension() {
    assert_eq!(
        OutputFormat::from_path(Path::new("a.mp4")),
        OutputFormat::Mp4
    );
    assert_eq!(
        OutputFormat::from_path(Path::new("dir/A.Mp4")),
        OutputFormat::Mp4
    );
    assert_eq!(
        OutputFormat::from_path(Path::new("frames")),
        OutputFormat::PngSequence
    );
    assert_eq!(
        OutputFormat::from_path(Path::new("a.mov")),
        OutputFormat::PngSequence
    );
    assert_eq!(
        OutputFormat::from_path(Path::new("mp4")),
        OutputFormat::PngSequence
    );
    assert_eq!(OutputFormat::Mp4.as_str(), "mp4");
    assert_eq!(OutputFormat::PngSequence.as_str(), "png_sequence");
}

#[test]
fn plans_count_frames_exactly() {
    let project = flagship();
    let whole = plan(&project, &ExportOptions::default(), OutputFormat::Mp4);
    assert_eq!(whole.composition(), "flagship");
    assert_eq!((whole.width(), whole.height()), (1920, 1080));
    assert_eq!(whole.frame_rate(), FrameRate::FPS_30);
    assert_eq!((whole.first_frame(), whole.frame_count()), (0, 300));
    assert_eq!(whole.format(), OutputFormat::Mp4);

    let at = |frame_rate: FrameRate, range: ExportRange| {
        let options = ExportOptions {
            frame_rate: Some(frame_rate),
            range,
            ..ExportOptions::default()
        };
        let plan = plan(&project, &options, OutputFormat::PngSequence);
        (plan.first_frame(), plan.frame_count())
    };
    assert_eq!(at(FrameRate::FPS_60, ExportRange::Whole), (0, 600));
    // 10 s at 30000/1001 is 299.7 frames, so 300 start before the end.
    assert_eq!(at(FrameRate::NTSC_30, ExportRange::Whole), (0, 300));
    let half: Duration = "1/2".parse().unwrap();
    assert_eq!(at(FrameRate::FPS_30, ExportRange::Duration(half)), (0, 15));
    assert_eq!(at(FrameRate::FPS_60, ExportRange::Duration(half)), (0, 30));
    // 0.5 s at 30000/1001 is 14.985 frames.
    assert_eq!(at(FrameRate::NTSC_30, ExportRange::Duration(half)), (0, 15));
    let whole_duration = Duration::from_secs(10);
    assert_eq!(
        at(FrameRate::FPS_30, ExportRange::Duration(whole_duration)),
        (0, 300)
    );
    assert_eq!(
        at(
            FrameRate::FPS_30,
            ExportRange::Frames { start: 60, end: 84 }
        ),
        (60, 24)
    );
    assert_eq!(
        at(
            FrameRate::FPS_30,
            ExportRange::Frames {
                start: 299,
                end: 300
            }
        ),
        (299, 1)
    );
    assert_eq!(
        at(
            FrameRate::FPS_60,
            ExportRange::Frames {
                start: 590,
                end: 600
            }
        ),
        (590, 10)
    );

    let sized = ExportOptions {
        size: Some((480, 270)),
        composition: Some("flagship".to_owned()),
        ..ExportOptions::default()
    };
    let sized = plan(&project, &sized, OutputFormat::PngSequence);
    assert_eq!((sized.width(), sized.height()), (480, 270));
}

#[test]
fn plans_refuse_bad_exports() {
    let project = flagship();
    let code = |options: &ExportOptions, format| plan_error(&project, options, format).code;

    let unknown = ExportOptions {
        composition: Some("nope".to_owned()),
        ..ExportOptions::default()
    };
    assert_eq!(
        code(&unknown, OutputFormat::PngSequence),
        ErrorCode::UnknownComposition
    );

    for size in [(6144, 6144), (0, 10), (8193, 2)] {
        let options = ExportOptions {
            size: Some(size),
            ..ExportOptions::default()
        };
        assert_eq!(
            code(&options, OutputFormat::PngSequence),
            ErrorCode::LimitCanvasSize,
            "{size:?}"
        );
    }

    let odd = ExportOptions {
        size: Some((481, 271)),
        ..ExportOptions::default()
    };
    let err = plan_error(&project, &odd, OutputFormat::Mp4);
    assert_eq!(err.code, ErrorCode::ValueOutOfRange);
    assert!(err.message.contains("even"), "{}", err.message);
    assert_eq!(
        plan(&project, &odd, OutputFormat::PngSequence).frame_count(),
        300
    );
    let odd_height = ExportOptions {
        size: Some((480, 271)),
        ..ExportOptions::default()
    };
    assert_eq!(
        code(&odd_height, OutputFormat::Mp4),
        ErrorCode::ValueOutOfRange
    );

    for bad in [
        ExportRange::Frames {
            start: 290,
            end: 301,
        },
        ExportRange::Frames {
            start: 300,
            end: 301,
        },
        ExportRange::Frames { start: 5, end: 5 },
        ExportRange::Frames { start: 6, end: 5 },
        ExportRange::Duration(Duration::ZERO),
        ExportRange::Duration("-1".parse().unwrap()),
        ExportRange::Duration("10.001".parse().unwrap()),
    ] {
        assert_eq!(
            code(&range(bad), OutputFormat::PngSequence),
            ErrorCode::TimeOutOfRange,
            "{bad:?}"
        );
    }

    // 10 s at 100000 fps is a million frames.
    let too_many = ExportOptions {
        frame_rate: Some(FrameRate::new(100_000, 1).unwrap()),
        ..ExportOptions::default()
    };
    assert_eq!(
        code(&too_many, OutputFormat::PngSequence),
        ErrorCode::LimitFrameCount
    );
    let at_limit = ExportOptions {
        frame_rate: Some(FrameRate::new(100_000, 1).unwrap()),
        range: ExportRange::Frames {
            start: 0,
            end: MAX_FRAMES,
        },
        ..ExportOptions::default()
    };
    assert_eq!(
        plan(&project, &at_limit, OutputFormat::PngSequence).frame_count(),
        MAX_FRAMES
    );

    let overflow = ExportOptions {
        frame_rate: Some(FrameRate::new(i64::MAX, 1).unwrap()),
        ..ExportOptions::default()
    };
    assert_eq!(
        code(&overflow, OutputFormat::PngSequence),
        ErrorCode::TimeOverflow
    );
}

#[test]
fn cpu_selection_refuses_oversized_canvases() {
    let err = Backend::select(BackendChoice::Cpu, 6144, 6144).unwrap_err();
    assert_eq!(err.code, ErrorCode::LimitCanvasSize);
    assert_eq!(cpu(64, 48).info().name, "vello_cpu");
}

/// Without the `gpu` feature an explicit GPU request fails and `auto` renders
/// on the CPU; with it, this test would open a device, so it does not run.
#[cfg(not(feature = "gpu"))]
#[test]
fn without_the_feature_gpu_is_unavailable_and_auto_uses_the_cpu() {
    let err = Backend::select(BackendChoice::Gpu, 64, 48).unwrap_err();
    assert_eq!(err.code, ErrorCode::BackendUnavailable);
    assert!(err.message.contains("feature"), "{}", err.message);
    let auto = Backend::select(BackendChoice::Auto, 64, 48).unwrap();
    assert_eq!(auto.info().kind, BackendKind::Cpu);
}

#[test]
fn sequence_export_writes_the_planned_frames() {
    let (project, base_dir) = image_fixture();
    let dir = scratch("sequence").join("nested/frames");
    let options = range(ExportRange::Frames { start: 3, end: 7 });
    let plan = plan(&project, &options, OutputFormat::PngSequence);
    let mut backend = cpu(plan.width(), plan.height());
    let mut progress = Vec::new();
    export_png_sequence(
        &project,
        &base_dir,
        &plan,
        &mut backend,
        &dir,
        |done, total| {
            progress.push((done, total));
            ControlFlow::Continue(())
        },
    )
    .unwrap();
    assert_eq!(sorted_names(&dir), frame_names(3..7));
    assert_eq!(progress, [(1, 4), (2, 4), (3, 4), (4, 4)]);

    // Frame 5 is the scene at 5/30 s, exactly as a single-frame render.
    let scene = evaluate(&project, Some("main"), "5/30".parse().unwrap()).unwrap();
    let image = render_frame(&project, &base_dir, &scene, 160, 96, &mut backend).unwrap();
    let single = dir.parent().unwrap().join("single.png");
    write_png_file(&single, &image).unwrap();
    assert_eq!(
        fs::read(&single).unwrap(),
        fs::read(dir.join("frame_000005.png")).unwrap()
    );

    let small = ExportOptions {
        size: Some((80, 48)),
        range: ExportRange::Duration("1/2".parse().unwrap()),
        ..ExportOptions::default()
    };
    let small_plan = plan_export(&project, &small, OutputFormat::PngSequence).unwrap();
    let small_dir = scratch("sequence-small");
    export_png_sequence(
        &project,
        &base_dir,
        &small_plan,
        &mut cpu(80, 48),
        &small_dir,
        |_, _| ControlFlow::Continue(()),
    )
    .unwrap();
    assert_eq!(sorted_names(&small_dir), frame_names(0..15));
    let png = fs::read(small_dir.join("frame_000014.png")).unwrap();
    assert_eq!(&png[16..24], &[0, 0, 0, 80, 0, 0, 0, 48]);
}

#[test]
fn sequence_export_is_deterministic() {
    let project = flagship();
    let base_dir = repository().join("examples");
    let options = ExportOptions {
        size: Some((192, 108)),
        frame_rate: Some(FrameRate::FPS_24),
        range: ExportRange::Frames { start: 48, end: 54 },
        ..ExportOptions::default()
    };
    let plan = plan(&project, &options, OutputFormat::PngSequence);
    let dirs = [scratch("deterministic-a"), scratch("deterministic-b")];
    for dir in &dirs {
        let mut backend = cpu(plan.width(), plan.height());
        export_png_sequence(&project, &base_dir, &plan, &mut backend, dir, |_, _| {
            ControlFlow::Continue(())
        })
        .unwrap();
    }
    let names = sorted_names(&dirs[0]);
    assert_eq!(names, frame_names(48..54));
    assert_eq!(names, sorted_names(&dirs[1]));
    for name in &names {
        assert_eq!(
            fs::read(dirs[0].join(name)).unwrap(),
            fs::read(dirs[1].join(name)).unwrap(),
            "{name}"
        );
    }
    // The animation moves, so frames differ.
    assert_ne!(
        fs::read(dirs[0].join(&names[0])).unwrap(),
        fs::read(dirs[0].join(&names[5])).unwrap()
    );
}

#[test]
fn sequence_export_reports_missing_assets() {
    let (project, _) = image_fixture();
    let dir = scratch("missing-asset");
    let plan = plan(
        &project,
        &range(ExportRange::Frames { start: 0, end: 2 }),
        OutputFormat::PngSequence,
    );
    let err = export_png_sequence(
        &project,
        &dir,
        &plan,
        &mut cpu(160, 96),
        &dir.join("frames"),
        |_, _| ControlFlow::Continue(()),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::AssetUnreadable);
    assert_eq!(err.path, "/assets/0");
    assert_eq!(sorted_names(&dir.join("frames")), Vec::<String>::new());
}

#[test]
fn ffmpeg_is_not_found_in_an_empty_search_path() {
    assert_eq!(find_ffmpeg_in(Vec::<PathBuf>::new()), None);
    assert_eq!(find_ffmpeg_in([""]), None);
    let dir = scratch("no-ffmpeg");
    // A directory named ffmpeg is not the program.
    fs::create_dir(dir.join("ffmpeg")).unwrap();
    assert_eq!(find_ffmpeg_in([&dir]), None);
}

/// Writes an executable shell script named `ffmpeg` into `dir`.
#[cfg(unix)]
fn stand_in_ffmpeg(dir: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt as _;

    fs::create_dir_all(dir).unwrap();
    let path = dir.join("ffmpeg");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn ffmpeg_is_the_first_executable_on_the_search_path() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = scratch("find-ffmpeg");
    let not_executable = root.join("a");
    fs::create_dir_all(&not_executable).unwrap();
    fs::write(not_executable.join("ffmpeg"), "").unwrap();
    fs::set_permissions(
        not_executable.join("ffmpeg"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let first = root.join("b");
    let second = root.join("c");
    stand_in_ffmpeg(
        &first,
        "#!/bin/sh\necho 'ffmpeg version 8.1 Copyright (c) the FFmpeg developers'\n",
    );
    stand_in_ffmpeg(&second, "#!/bin/sh\n");
    let found = find_ffmpeg_in([&root.join("missing"), &not_executable, &first, &second]).unwrap();
    assert_eq!(found.path(), first.join("ffmpeg"));
    assert_eq!(found.version().as_deref(), Some("8.1"));
    let silent = find_ffmpeg_in([&second]).unwrap();
    assert_eq!(silent.version(), None);
}

#[cfg(unix)]
#[test]
fn a_failing_encoder_leaves_no_output() {
    let (project, base_dir) = image_fixture();
    let dir = scratch("failing-ffmpeg");
    // Writes to its output path, as a real encoder would, then fails.
    stand_in_ffmpeg(
        &dir.join("bin"),
        "#!/bin/sh\nfor last; do :; done\necho partial > \"$last\"\necho 'stand-in encoder: unsupported input' >&2\nexit 3\n",
    );
    let ffmpeg = find_ffmpeg_in([dir.join("bin")]).unwrap();
    let plan = plan(
        &project,
        &range(ExportRange::Frames { start: 0, end: 4 }),
        OutputFormat::Mp4,
    );

    let output = dir.join("out.mp4");
    let err = export_mp4(
        &project,
        &base_dir,
        &plan,
        &mut cpu(160, 96),
        &ffmpeg,
        &output,
        |_, _| ControlFlow::Continue(()),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::FfmpegFailed);
    assert!(
        err.message.contains("stand-in encoder: unsupported input"),
        "{}",
        err.message
    );
    assert_eq!(sorted_names(&dir), ["bin"]);

    // An existing output stays as it was.
    let existing = dir.join("existing.mp4");
    fs::write(&existing, "keep").unwrap();
    let err = export_mp4(
        &project,
        &base_dir,
        &plan,
        &mut cpu(160, 96),
        &ffmpeg,
        &existing,
        |_, _| ControlFlow::Continue(()),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::FfmpegFailed);
    assert_eq!(fs::read_to_string(&existing).unwrap(), "keep");
    assert_eq!(sorted_names(&dir), ["bin", "existing.mp4"]);
}

#[cfg(unix)]
#[test]
fn a_render_error_stops_the_encoder_and_leaves_no_output() {
    let (project, _) = image_fixture();
    let dir = scratch("render-error-ffmpeg");
    // Reads all input and would succeed.
    stand_in_ffmpeg(
        &dir.join("bin"),
        "#!/bin/sh\nfor last; do :; done\ncat > \"$last\"\n",
    );
    let ffmpeg = find_ffmpeg_in([dir.join("bin")]).unwrap();
    let plan = plan(
        &project,
        &range(ExportRange::Frames { start: 0, end: 2 }),
        OutputFormat::Mp4,
    );
    let output = dir.join("out.mp4");
    // The assets are looked for in the wrong directory.
    let err = export_mp4(
        &project,
        &dir,
        &plan,
        &mut cpu(160, 96),
        &ffmpeg,
        &output,
        |_, _| ControlFlow::Continue(()),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::AssetUnreadable);
    assert_eq!(sorted_names(&dir), ["bin"]);
}

#[test]
fn mp4_export_encodes_with_the_real_ffmpeg() {
    let Some(ffmpeg) = find_ffmpeg() else {
        // Written to the real stderr, not the captured test output, so the
        // skip is visible in a normal `cargo test` run.
        let _ = writeln!(
            std::io::stderr(),
            "SKIPPED mp4_export_encodes_with_the_real_ffmpeg: no ffmpeg on PATH"
        );
        return;
    };
    let (project, base_dir) = image_fixture();
    let dir = scratch("real-ffmpeg");
    let plan = plan(
        &project,
        &range(ExportRange::Frames { start: 0, end: 6 }),
        OutputFormat::Mp4,
    );
    let output = dir.join("tiny.mp4");
    let mut progress = 0;
    export_mp4(
        &project,
        &base_dir,
        &plan,
        &mut cpu(160, 96),
        &ffmpeg,
        &output,
        |done, total| {
            assert_eq!(total, 6);
            progress = done;
            ControlFlow::Continue(())
        },
    )
    .unwrap();
    assert_eq!(progress, 6);
    let bytes = fs::read(&output).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp", "not an MP4");
    assert_eq!(sorted_names(&dir), ["tiny.mp4"]);
}

/// A progress callback that records every call and cancels the export once
/// `stop_at` frames are done.
fn cancel_at(
    stop_at: u64,
    calls: &mut Vec<(u64, u64)>,
) -> impl FnMut(u64, u64) -> ControlFlow<()> + '_ {
    move |done, total| {
        calls.push((done, total));
        if done == stop_at {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

#[test]
fn cancelling_a_sequence_export_removes_its_frames() {
    let (project, base_dir) = image_fixture();
    let root = scratch("cancel-sequence");
    let plan = plan(
        &project,
        &range(ExportRange::Frames { start: 3, end: 7 }),
        OutputFormat::PngSequence,
    );
    let mut backend = cpu(plan.width(), plan.height());

    let dir = root.join("frames");
    let mut calls = Vec::new();
    let err = export_png_sequence(
        &project,
        &base_dir,
        &plan,
        &mut backend,
        &dir,
        cancel_at(2, &mut calls),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(err.code.as_str(), "cancelled");
    assert_eq!(err.path, "");
    assert!(err.message.contains("2 of 4"), "{}", err.message);
    assert_eq!(calls, [(1, 4), (2, 4)]);
    assert_eq!(sorted_names(&dir), Vec::<String>::new());

    // Only the frames this export wrote are removed.
    let shared = root.join("shared");
    fs::create_dir_all(&shared).unwrap();
    fs::write(shared.join("notes.txt"), "keep").unwrap();
    let mut calls = Vec::new();
    let err = export_png_sequence(
        &project,
        &base_dir,
        &plan,
        &mut backend,
        &shared,
        cancel_at(2, &mut calls),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(calls, [(1, 4), (2, 4)]);
    assert_eq!(sorted_names(&shared), ["notes.txt"]);
    assert_eq!(
        fs::read_to_string(shared.join("notes.txt")).unwrap(),
        "keep"
    );
}

#[test]
fn cancelling_an_mp4_export_leaves_no_output() {
    let Some(ffmpeg) = find_ffmpeg() else {
        // Written to the real stderr, not the captured test output, so the
        // skip is visible in a normal `cargo test` run.
        let _ = writeln!(
            std::io::stderr(),
            "SKIPPED cancelling_an_mp4_export_leaves_no_output: no ffmpeg on PATH"
        );
        return;
    };
    let (project, base_dir) = image_fixture();
    let dir = scratch("cancel-real-ffmpeg");
    let plan = plan(
        &project,
        &range(ExportRange::Frames { start: 0, end: 6 }),
        OutputFormat::Mp4,
    );

    let output = dir.join("tiny.mp4");
    let mut calls = Vec::new();
    let err = export_mp4(
        &project,
        &base_dir,
        &plan,
        &mut cpu(160, 96),
        &ffmpeg,
        &output,
        cancel_at(2, &mut calls),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(calls, [(1, 6), (2, 6)]);
    assert!(!output.exists());
    assert_eq!(sorted_names(&dir), Vec::<String>::new());

    // An existing output stays as it was.
    let existing = dir.join("existing.mp4");
    fs::write(&existing, "keep").unwrap();
    let mut calls = Vec::new();
    let err = export_mp4(
        &project,
        &base_dir,
        &plan,
        &mut cpu(160, 96),
        &ffmpeg,
        &existing,
        cancel_at(2, &mut calls),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(calls, [(1, 6), (2, 6)]);
    assert_eq!(fs::read_to_string(&existing).unwrap(), "keep");
    assert_eq!(sorted_names(&dir), ["existing.mp4"]);
}

#[cfg(unix)]
#[test]
fn cancelling_an_mp4_export_stops_the_encoder() {
    let (project, base_dir) = image_fixture();
    let dir = scratch("cancel-stand-in-ffmpeg");
    // Records its process id, then becomes a `cat` that reads every frame.
    stand_in_ffmpeg(
        &dir.join("bin"),
        "#!/bin/sh\nfor last; do :; done\necho $$ > \"$(dirname \"$0\")/pid\"\nexec cat > \"$last\"\n",
    );
    let ffmpeg = find_ffmpeg_in([dir.join("bin")]).unwrap();
    let plan = plan(
        &project,
        &range(ExportRange::Frames { start: 0, end: 5 }),
        OutputFormat::Mp4,
    );

    let mut calls = Vec::new();
    let err = export_mp4(
        &project,
        &base_dir,
        &plan,
        &mut cpu(160, 96),
        &ffmpeg,
        &dir.join("out.mp4"),
        cancel_at(3, &mut calls),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(calls, [(1, 5), (2, 5), (3, 5)]);
    assert_eq!(sorted_names(&dir), ["bin"]);

    // Three frames do not fit in a pipe buffer, so the encoder had read some
    // of them and recorded its id; once the export returns, it is gone.
    let pid = fs::read_to_string(dir.join("bin/pid")).unwrap();
    let alive = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success(), "the encoder {} still runs", pid.trim());
}

/// The key of a catalogue entry as written in JSON.
fn key_name(entry: &PropertyEntry) -> &'static str {
    entry.key.as_str()
}

#[test]
fn the_catalogue_lists_the_starter_title_in_order() {
    let project = Project::starter();
    let entries = properties_of(&project, "title").unwrap();

    let keys: Vec<&str> = entries.iter().map(key_name).collect();
    assert_eq!(
        keys,
        [
            "transform.anchor",
            "transform.position",
            "transform.scale",
            "transform.rotation",
            "opacity",
            "clip",
            "content.font",
            "content.font_weight",
            "content.font_size",
            "content.letter_spacing",
            "content.color",
            "name",
            "content.text",
            "time_offset",
            "visibility",
            "repeat",
        ]
    );
    // `PropertyName` entries in `PropertyName::ALL` order, then `NodeField`
    // entries in `NodeField::ALL` order.
    let order: Vec<PropertyKey> = PropertyName::ALL
        .iter()
        .map(|&property| PropertyKey::Property(property))
        .chain(
            NodeField::ALL
                .iter()
                .map(|&field| PropertyKey::Field(field)),
        )
        .collect();
    let positions: Vec<usize> = entries
        .iter()
        .map(|entry| order.iter().position(|key| *key == entry.key).unwrap())
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));

    let entry = |key: PropertyKey| entries.iter().find(|entry| entry.key == key).unwrap();
    let opacity = entry(PropertyKey::Property(PropertyName::Opacity));
    assert_eq!(
        serde_json::to_value(opacity).unwrap(),
        serde_json::json!({
            "key": "opacity",
            "operations": ["set_property", "set_keyframe", "insert_keyframe", "remove_keyframe"],
            "animatable": true,
            "nullable": false,
            "value_type": "number",
            "value": {
                "keyframes": [
                    { "time": "0", "value": 0.0, "easing": "linear" },
                    { "time": "1", "value": 1.0, "easing": "linear" }
                ]
            }
        })
    );
    let text = entry(PropertyKey::Field(NodeField::ContentText));
    assert_eq!(
        serde_json::to_value(text).unwrap(),
        serde_json::json!({
            "key": "content.text",
            "operations": ["update_text"],
            "animatable": false,
            "nullable": false,
            "value_type": "string",
            "value": "Hello, Eidorythm"
        })
    );
    // The members are written in declaration order.
    for entry in [opacity, text] {
        let written = serde_json::to_string(entry).unwrap();
        let members: Vec<usize> = [
            "\"key\":",
            "\"operations\":",
            "\"animatable\":",
            "\"nullable\":",
            "\"value_type\":",
            "\"value\":",
        ]
        .iter()
        .map(|member| written.find(member).unwrap())
        .collect();
        assert!(
            members.windows(2).all(|pair| pair[0] < pair[1]),
            "{written}"
        );
    }

    let err = properties_of(&project, "nope").unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownNode);
    assert_eq!(err.node_id.as_deref(), Some("nope"));
}

/// A project with one node of every kind, a shape without a fill and shapes
/// without a stroke, built with the SDK.
///
/// `main` (2 s) holds `card` (group of `card_box` rounded rect with a stroke
/// and `label` text), `panel` (rect without a stroke), `badge` (ellipse
/// without a fill or a stroke), `arrow` (path with a keyframed stroke),
/// `logo` (image) and `instance` (composition node showing `inner`), and
/// `inner` (1 s) holds `inner_box` (rect, offset by 1/4 s).
fn every_kind() -> Project {
    ProjectBuilder::new()
        .image_asset("logo_image", "assets/logo.png")
        .font_asset("brand", "fonts/brand.ttf")
        .composition("main", 320, 180, FrameRate::FPS_30, Duration::from_secs(2))
        .composition("inner", 100, 100, FrameRate::FPS_30, Duration::from_secs(1))
        .node("main", NodeBuilder::group("card").position((10.0, 20.0)))
        .node(
            "card",
            NodeBuilder::rounded_rect("card_box", (200.0, 100.0), 12.0)
                .fill(rgb(0.2, 0.3, 0.4))
                .stroke(rgb(1.0, 1.0, 1.0), 2.0),
        )
        .node(
            "card",
            NodeBuilder::text("label", "Label", 24.0)
                .font("brand")
                .opacity(animate([
                    (Timestamp::ZERO, 0.0, Easing::Linear),
                    (Timestamp::from_secs(1), 1.0, Easing::Linear),
                ])),
        )
        .node("main", NodeBuilder::rect("panel", (320.0, 180.0)))
        .node(
            "main",
            NodeBuilder::ellipse("badge", (20.0, 20.0)).no_fill(),
        )
        .node(
            "main",
            NodeBuilder::path(
                "arrow",
                [
                    PathCommand::MoveTo(vec2(0.0, 0.0)),
                    PathCommand::LineTo(vec2(10.0, 5.0)),
                    PathCommand::Close,
                ],
            )
            .stroke(
                rgb(0.0, 1.0, 0.0),
                animate([
                    (Timestamp::ZERO, 1.0, Easing::Linear),
                    (Timestamp::from_secs(2), 3.0, Easing::Linear),
                ]),
            ),
        )
        .node(
            "main",
            NodeBuilder::image("logo", "logo_image", (32.0, 32.0)),
        )
        .node(
            "main",
            NodeBuilder::composition("instance", "inner").position((50.0, 50.0)),
        )
        .node(
            "inner",
            NodeBuilder::rect("inner_box", (100.0, 100.0)).scale(animate([
                (Timestamp::ZERO, vec2(1.0, 1.0), Easing::Linear),
                (Timestamp::from_secs(1), vec2(2.0, 2.0), Easing::Linear),
            ])),
        )
        .build()
        .unwrap()
}

#[test]
fn sample_property_accepts_exactly_the_animatable_entries() {
    let project = every_kind();
    let time = Timestamp::new(Rational::new(1, 2).unwrap());
    // Every node of `main`, nested ones included, with its instance path.
    let scene = evaluate(&project, None, time).unwrap();
    assert_eq!(scene.nodes.len(), 9);

    let mut kinds = Vec::new();
    let mut null_fill = false;
    let mut null_stroke = false;
    let (mut sampled_count, mut refused_count) = (0, 0);
    for evaluated in &scene.nodes {
        let node = find_node(&project, &evaluated.id).unwrap();
        kinds.push(match node.content {
            NodeContent::Group(_) => "group",
            NodeContent::Rect(_) => "rect",
            NodeContent::Ellipse(_) => "ellipse",
            NodeContent::RoundedRect(_) => "rounded_rect",
            NodeContent::Path(_) => "path",
            NodeContent::Text(_) => "text",
            NodeContent::Image(_) => "image",
            NodeContent::Composition(_) => "composition",
        });
        let entries = node_properties(node);
        for entry in &entries {
            match (entry.key.as_str(), &entry.value) {
                ("content.fill", serde_json::Value::Null) => null_fill = true,
                ("content.stroke", serde_json::Value::Null) => null_stroke = true,
                _ => {}
            }
        }

        for &property in PropertyName::ALL {
            let animatable = entries
                .iter()
                .any(|entry| entry.key == PropertyKey::Property(property) && entry.animatable);
            let sampled = sample_property(
                &project,
                None,
                time,
                &evaluated.instance_path,
                &evaluated.id,
                property,
            );
            match sampled {
                Ok(value) => {
                    assert!(
                        animatable,
                        "{} {} sampled {value:?} but is not listed as animatable",
                        evaluated.id,
                        property.as_str()
                    );
                    sampled_count += 1;
                }
                Err(err) => {
                    refused_count += 1;
                    assert!(
                        !animatable,
                        "{} {} is listed as animatable but sampling failed: {err:?}",
                        evaluated.id,
                        property.as_str()
                    );
                    assert_eq!(err.code, ErrorCode::UnknownProperty, "{err:?}");
                    assert_eq!(err.node_id.as_deref(), Some(evaluated.id.as_str()));
                }
            }
        }
    }
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(
        kinds,
        [
            "composition",
            "ellipse",
            "group",
            "image",
            "path",
            "rect",
            "rounded_rect",
            "text"
        ]
    );
    assert!(null_fill && null_stroke);
    assert!(sampled_count > 0 && refused_count > 0);
    // The nested node is reached through its instance path.
    assert!(
        scene
            .nodes
            .iter()
            .any(|node| node.id == "inner_box" && node.instance_path == ["instance"])
    );
}

#[test]
fn sample_property_reports_diagnostics_and_defaults_to_the_first_composition() {
    let project = every_kind();
    let time = Timestamp::new(Rational::new(1, 2).unwrap());
    let instance = ["instance".to_owned()];

    // The default composition is the first one, `main`.
    let default =
        sample_property(&project, None, time, &[], "label", PropertyName::Opacity).unwrap();
    let main = sample_property(
        &project,
        Some("main"),
        time,
        &[],
        "label",
        PropertyName::Opacity,
    );
    assert_eq!(default, main.unwrap());
    assert_eq!(
        serde_json::to_value(default).unwrap(),
        serde_json::json!(0.5)
    );
    let nested = sample_property(
        &project,
        None,
        time,
        &instance,
        "inner_box",
        PropertyName::TransformScale,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(nested).unwrap(),
        serde_json::json!({"x": 1.5, "y": 1.5})
    );
    let err = sample_property(
        &project,
        None,
        time,
        &[],
        "inner_box",
        PropertyName::TransformScale,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownNode);
    assert_eq!(err.path, "/compositions/0");
    assert_eq!(err.node_id.as_deref(), Some("inner_box"));
    let direct = sample_property(
        &project,
        Some("inner"),
        time,
        &[],
        "inner_box",
        PropertyName::TransformScale,
    )
    .unwrap();
    assert_eq!(direct, nested);

    // An unknown node, and a path element that is no composition node.
    let err =
        sample_property(&project, None, time, &[], "nope", PropertyName::Opacity).unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownNode);
    assert_eq!(err.path, "/compositions/0");
    assert_eq!(err.node_id.as_deref(), Some("nope"));
    let err = sample_property(
        &project,
        None,
        time,
        &["panel".to_owned()],
        "inner_box",
        PropertyName::Opacity,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownNode);
    assert_eq!(err.node_id.as_deref(), Some("panel"));

    // A property the node does not have, or cannot be keyframed.
    let err = sample_property(
        &project,
        None,
        time,
        &[],
        "label",
        PropertyName::ContentSize,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownProperty);
    assert_eq!(err.path, "/compositions/0");
    assert_eq!(err.node_id.as_deref(), Some("label"));
    let err = sample_property(
        &project,
        None,
        time,
        &[],
        "badge",
        PropertyName::ContentFill,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownProperty);
    assert_eq!(err.node_id.as_deref(), Some("badge"));

    // An unknown composition, and a project without any.
    let err = sample_property(
        &project,
        Some("nope"),
        time,
        &[],
        "label",
        PropertyName::Opacity,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownComposition);
    assert_eq!(err.path, "");
    assert_eq!(err.node_id, None);
    let empty = Project {
        version: FORMAT_VERSION,
        revision: 0,
        assets: Vec::new(),
        compositions: Vec::new(),
    };
    let err = sample_property(&empty, None, time, &[], "label", PropertyName::Opacity).unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownComposition);
    assert_eq!(err.node_id, None);

    // A time outside the composition sampled, by default the first one.
    let err = sample_property(
        &project,
        None,
        Timestamp::from_secs(2),
        &[],
        "label",
        PropertyName::Opacity,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::TimeOutOfRange);
    assert_eq!(err.path, "/compositions/0");
    assert_eq!(err.node_id, None);
    let err = sample_property(
        &project,
        Some("inner"),
        Timestamp::from_secs(1),
        &[],
        "inner_box",
        PropertyName::Opacity,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::TimeOutOfRange);
    assert_eq!(err.path, "/compositions/1");
}
