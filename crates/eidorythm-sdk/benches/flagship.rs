//! Criterion benchmarks of the flagship project on the CPU backend.
//!
//! `cargo bench -p eidorythm-sdk --bench flagship` runs the group `flagship`
//! with these benchmarks:
//!
//! - `load_validate`: parse and validate the flagship text.
//! - `evaluate`: evaluate the flagship at 5 s.
//! - `render_frame_cpu`: lower and render the scene evaluated at 5 s as one
//!   1920x1080 frame on the CPU backend.
//! - `edit_reevaluate`: apply `examples/flagship-edit.json` to a fresh copy
//!   of the project, then evaluate the frame the edit shows in.
//!
//! The project and the edit batch are compiled in, so the benchmarks read no
//! file. Every render selects [`BackendChoice::Cpu`]; nothing here opens a
//! GPU device. The flagship declares no asset files, so rendering it through
//! [`render_frame`] loads none. Criterion writes its reports under
//! `target/criterion`.

use std::hint::black_box;
use std::path::Path;
use std::time::Duration as StdDuration;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use eidorythm_sdk::{
    Backend, BackendChoice, Timestamp, apply_edits, evaluate, parse_batch, render_frame,
    scene::load_and_validate,
};

/// The flagship project, `examples/flagship.eido`.
const FLAGSHIP: &str = include_str!("../../../examples/flagship.eido");

/// The flagship edit batch, `examples/flagship-edit.json`. It changes the
/// text of `intro_title_1`.
const FLAGSHIP_EDIT: &str = include_str!("../../../examples/flagship-edit.json");

/// The canvas size of the rendered frame, the flagship's own.
const SIZE: (u32, u32) = (1920, 1080);

/// The time `evaluate` and `render_frame_cpu` use, inside the chart scene.
const FRAME_TIME: Timestamp = Timestamp::from_secs(5);

/// The time `edit_reevaluate` evaluates, inside the intro scene, where the
/// edited title is shown.
const EDIT_TIME: Timestamp = Timestamp::from_secs(2);

fn flagship(c: &mut Criterion) {
    let project = load_and_validate(FLAGSHIP).expect("the flagship loads and validates");
    let batch = parse_batch(FLAGSHIP_EDIT).expect("the flagship edit batch parses");
    let scene = evaluate(&project, None, FRAME_TIME).expect("the flagship evaluates at 5 s");
    let mut backend =
        Backend::select(BackendChoice::Cpu, SIZE.0, SIZE.1).expect("the CPU backend opens");
    assert_eq!(backend.info().name, "vello_cpu");
    let base_dir = Path::new("");

    let mut group = c.benchmark_group("flagship");
    // A 1080p CPU frame renders in about a millisecond on the machine of the
    // recorded run (docs/benchmarks), so a few seconds of measurement per
    // benchmark is plenty and keeps the whole `cargo bench` short.
    group
        .sample_size(30)
        .warm_up_time(StdDuration::from_secs(1))
        .measurement_time(StdDuration::from_secs(4));

    group.bench_function("load_validate", |b| {
        b.iter(|| load_and_validate(black_box(FLAGSHIP)));
    });

    group.bench_function("evaluate", |b| {
        b.iter(|| evaluate(black_box(&project), None, black_box(FRAME_TIME)));
    });

    group.bench_function("render_frame_cpu", |b| {
        b.iter(|| {
            render_frame(
                &project,
                base_dir,
                black_box(&scene),
                SIZE.0,
                SIZE.1,
                &mut backend,
            )
            .expect("the flagship frame renders")
        });
    });

    group.bench_function("edit_reevaluate", |b| {
        b.iter_batched(
            || project.clone(),
            |mut edited| {
                apply_edits(&mut edited, black_box(&batch)).expect("the edit applies");
                evaluate(&edited, None, EDIT_TIME).expect("the edited flagship evaluates")
            },
            BatchSize::SmallInput,
        );
    });

    group.finish();
}

criterion_group!(benches, flagship);
criterion_main!(benches);
