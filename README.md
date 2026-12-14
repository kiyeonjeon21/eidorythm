# Eidorythm

Form. Time. Computation.

Eidorythm is a programmable media runtime written in Rust: a native foundation for creating, editing and rendering motion graphics from code, from the command line or from a coding agent.
A project is a versioned JSON document, a frame is a pure function of that document and an exact time, and frames are rendered natively on the CPU or the GPU.

## What Eidorythm is and is not

Eidorythm is:

- A project format, `.eido`, with strict loading, semantic validation, structured errors, a canonical form that round-trips byte for byte and a generated JSON Schema.
- An evaluator that computes any moment of a composition directly from exact rational time, in any order, with no state carried between frames.
- A renderer that turns an evaluated moment into pixels on the CPU (`vello_cpu`) or, optionally, the GPU (Vello on wgpu), with no window.
- An editing model of typed, atomic, revisioned operations addressed by stable ids, with undo, redo and a structured diff.
- A Rust SDK and the `eidorythm` command-line tool on top of these, every command with a JSON output for tools and agents.

Eidorythm is not:

- A video editor or a design tool: there is no visual editor, timeline UI or playground.
- A browser-based framework: no HTML, CSS, JavaScript or browser engine is involved anywhere.
- A finished product: it is an early-stage runtime, built and tested mainly on macOS, with the gaps listed under [Limitations](#limitations).

The long-term direction is in [docs/VISION.md](docs/VISION.md), and what exists and what comes next in [docs/ROADMAP.md](docs/ROADMAP.md).

## How it differs from browser-based frameworks

Several programmable video frameworks describe a video as a web page or a component tree, lay it out and paint it in a headless browser, capture the page frame by frame and encode the captures.
Eidorythm is built differently, as a matter of architecture:

- Evaluation is native: the Rust crate `eidorythm-eval` computes positions, opacities, colors and text of every node at an exact time from the project document; nothing is laid out by a browser.
- Rendering is native: the scene becomes a backend-independent draw list, rasterized by Vello on the CPU or the GPU, in the same process.
- There is no browser, no WebView, no Node.js and no headless Chromium in the pipeline, and nothing is captured from a screen or a page.
  Demo D renders frames with an empty environment, without a window, a browser or FFmpeg (see [docs/REFERENCE.md](docs/REFERENCE.md#demos)).
- The only external program is `ffmpeg`, used for MP4 export alone; PNG frames and sequences need nothing outside the binary.

This section describes how the pipeline is built, not how it compares in speed or output quality: no other system has been measured against Eidorythm.
A survey of the neighboring systems, with each claim labeled as verified, hypothesis or untested, is in [docs/research/competitive-landscape.md](docs/research/competitive-landscape.md).

## Quick start

You need the Rust toolchain (see [Installation](#installation)).
From the root of a clone of this repository:

```sh
cargo run --release -p eidorythm-cli -- validate examples/flagship.eido
mkdir -p out
cargo run --release -p eidorythm-cli -- frame examples/flagship.eido --time 6 --backend cpu --output out/flagship.png
cargo run --release -p eidorythm-cli -- render examples/flagship.eido --frames 0..30 --backend cpu --output out/frames
```

- The first command builds the tool on first use and prints `examples/flagship.eido: valid`.
- The second creates `out/`, because `frame` writes only into an existing directory.
- The third writes the flagship at 6 seconds as a 1920 by 1080 PNG to `out/flagship.png` and prints `wrote out/flagship.png (1920x1080, backend vello_cpu on the CPU)`.
- The fourth writes the first 30 frames, the first second, as `out/frames/frame_000000.png` to `out/frames/frame_000029.png`.

With FFmpeg installed and on `PATH`, the whole 10 second piece renders to an H.264 MP4 of 300 frames:

```sh
cargo run --release -p eidorythm-cli -- render examples/flagship.eido --backend cpu --output out/flagship.mp4
```

Without FFmpeg this command fails with `ffmpeg_not_found` before rendering anything, while PNG output keeps working.

`--backend cpu` renders on the CPU, which works on every machine.
Leave it out and `frame` and `render` use the GPU when one is usable, and the CPU otherwise; the output line always names the backend that rendered.
`cargo run --release -p eidorythm-cli -- doctor` reports the GPU adapter, the backends, FFmpeg and the canvas limits of this machine.

## Rendered demonstration

This is a frame of the flagship project, [`examples/flagship.eido`](examples/flagship.eido), at 6 seconds, rendered on the CPU backend at 960 by 540:

![The flagship's bar chart at 6 seconds](docs/images/flagship-chart.png)

It is the committed file [`docs/images/flagship-chart.png`](docs/images/flagship-chart.png), produced by exactly this command:

```sh
cargo run --release -p eidorythm-cli -- frame examples/flagship.eido --time 6 --width 960 --height 540 --backend cpu --output out/flagship-chart.png
```

With `--backend cpu` the same project, time and size give byte-identical PNGs on the same machine, so the output can be compared with the committed image:

```sh
cargo run --release -p eidorythm-render --example png_diff -- docs/images/flagship-chart.png out/flagship-chart.png
```

The flagship is a 10 second, 1920 by 1080, 30 fps piece made of original vector shapes and text in the bundled Inter fonts: an intro with a title and an orbiting mark, this bar chart, whose bars rise one after another, and an end card.
The intro and the end card at 1.5 and 9 seconds, rendered the same way with `--time 1.5` and `--time 9`, are [`docs/images/flagship-intro.png`](docs/images/flagship-intro.png) and [`docs/images/flagship-end.png`](docs/images/flagship-end.png).
Its timeline, segment by segment, is in [docs/REFERENCE.md](docs/REFERENCE.md#flagship).

## Installation

- The Rust 1.94 toolchain, for example through [rustup](https://rustup.rs) with `rustup toolchain install 1.94.1`; the workspace declares `rust-version = "1.94"`, and CI pins 1.94.1.
- Optional: FFmpeg with `libx264`, found on `PATH`, for MP4 export.
  It is never downloaded or searched for elsewhere; PNG output needs no FFmpeg.

Build the `eidorythm` binary with GPU support, which is on by default:

```sh
cargo build --release -p eidorythm-cli
target/release/eidorythm --help
```

Or build a CPU-only binary, with no GPU dependency in its graph, in a separate target directory:

```sh
cargo build --release -p eidorythm-cli --no-default-features --target-dir target/cpu-only
target/cpu-only/release/eidorythm doctor
```

In the CPU-only binary every render is on the CPU, `--backend gpu` fails with `backend_unavailable`, and `doctor` says the `gpu` feature is missing.
To use the SDK from Rust, depend on the `eidorythm-sdk` crate by path; its `gpu` feature, off by default, enables the GPU backend.

## Capabilities

What is built today; each item is described in the linked document.

- The `.eido` Media IR: assets, compositions and eight node kinds (group, rectangle, rounded rectangle, ellipse, path, single-line text, PNG image and placed composition), optional human-readable node names separate from the stable ids, clipping, strict loading, validation with structured errors and resource limits, canonical saving and a JSON Schema ([docs/MEDIA_IR.md](docs/MEDIA_IR.md)).
- Exact rational time: frame rates such as 30 and 30000/1001, keyframes with linear, step and cubic Bezier easing, time offsets, repetition, half-open visibility intervals and nested compositions ([docs/TEMPORAL_MODEL.md](docs/TEMPORAL_MODEL.md)).
- Rendering to PNG on the CPU backend, always available, or on the GPU backend behind the `gpu` cargo feature, with automatic or explicit backend selection ([docs/RENDERING.md](docs/RENDERING.md)).
- Export of single frames, PNG sequences and H.264 MP4 video, one frame in memory at a time; from the SDK, an export whose progress callback returns `ControlFlow::Break` stops, removes what it wrote and fails with `cancelled` ([docs/RENDERING.md](docs/RENDERING.md#png-sequences)).
- Structured editing: twelve typed operations, including `set_name` to set or remove a node's name, atomic batches, revisions with conflict detection, in-memory undo and redo, a structured diff, and a per-node property catalogue, `node_properties` and `properties_of`, that lists every property the operations address on a node with its current value, exactly under the names the operations accept ([docs/EDITING_MODEL.md](docs/EDITING_MODEL.md)).
- The `eidorythm` command-line tool: `init`, `validate`, `inspect`, `tree`, `patch`, `diff`, `frame`, `render`, `benchmark`, `doctor` and `schema`, each with `--json` and stable error codes; `tree` and `inspect` show each node's name, if it has one, next to its id ([docs/REFERENCE.md](docs/REFERENCE.md#cli)).
- The Rust SDK, `eidorythm-sdk`: a project builder, inspection and modification by id, edits, the property catalogue (`node_properties`, `properties_of`), the own value of one animatable property of a node at an exact time, never combined with its ancestors (`sample_property`), saving, rendering and export, with five runnable demos (A to E) ([docs/REFERENCE.md](docs/REFERENCE.md#editing-and-the-sdk)).
- Phase-by-phase measurement with `eidorythm benchmark` and Criterion benchmarks with `cargo bench`, both on the CPU by default ([Performance](#performance)).
- Golden-image tests for every rendering primitive and CPU-versus-GPU comparison tests within a documented tolerance ([docs/REFERENCE.md](docs/REFERENCE.md#golden-tests)).

## Architecture

The workspace has seven crates, each one stage of the pipeline:

```text
eidorythm-cli     the eidorythm binary: arguments, one function per command, text or JSON reports
eidorythm-sdk     the public facade: builder, editing helpers, backend selection, export, benchmark
eidorythm-edit    typed edit operations, atomic revisioned batches, undo and redo, diff, property catalogue
eidorythm-render  asset loading, lowering to a draw list, the CPU and GPU renderers
eidorythm-eval    pure evaluation of a composition at an exact time, own property values
eidorythm-scene   the .eido data model, property names, loading, validation, canonical saving, diagnostics
eidorythm-time    exact rational time, frame rates and ranges
```

A frame is made by one chain: load and validate the project, evaluate it at a time, load the assets the scene uses, lower the scene to a draw list, and render the list to an RGBA image; export then writes PNG files or pipes frames to `ffmpeg`.
Editing works on the stored project before evaluation, so an edited project goes through the same chain.
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) describes each crate, the dependencies between them and the `gpu` feature, and the decisions behind them are recorded in the ADRs:

- [ADR 0001](docs/adr/0001-rendering-stack.md): the rendering stack and the CPU-versus-GPU tolerance.
- [ADR 0002](docs/adr/0002-canvas-size-limit-and-gpu-safety.md): the canvas size limit and the GPU safety rule.
- [ADR 0003](docs/adr/0003-mp4-export-through-ffmpeg.md): MP4 export through an `ffmpeg` process.
- [ADR 0004](docs/adr/0004-structured-editing-model.md): the structured editing model.
- [ADR 0005](docs/adr/0005-benchmark-methodology.md): the benchmark methodology.
- [ADR 0006](docs/adr/0006-property-catalogue-and-own-values.md): the per-node property catalogue and own property values at a time.

## Performance

### Methodology

`eidorythm benchmark` measures one fixed workload built into the binary, the flagship project and the edit batch [`examples/flagship-edit.json`](examples/flagship-edit.json), and times each phase on its own with a wall-clock timer around exactly that phase.
Initialization (load and validate, backend, assets) is measured once; evaluation, CPU rendering and PNG encoding in memory are measured for each of 60 sample frames spread evenly over the whole composition; the MP4 pipeline encodes those 60 frames through `ffmpeg`; and the incremental edit applies the edit batch to a fresh copy, then evaluates and renders the edited frame, 20 times.
Rendering excludes evaluation and encoding, and its frames-per-second figure is the reciprocal of the mean rendering time alone, not the rate of a full export.
Everything runs on the CPU backend; no GPU is opened.
The reasons and every JSON key are in [ADR 0005](docs/adr/0005-benchmark-methodology.md) and [docs/REFERENCE.md](docs/REFERENCE.md#benchmark).

### Recorded run

These figures are from the one recorded run, [docs/benchmarks/flagship-cpu.json](docs/benchmarks/flagship-cpu.json), the byte-for-byte output of `eidorythm benchmark --json` in a release build.
It was built from commit `8ed5fe6` (8ed5fe6d799737790a1b828e60a039c67e114fb4), which contains the M8 fixes, with a clean working tree, and run on a MacBook Air (Mac17,4) with an Apple M5 under macOS 26.7.1, with rustc 1.94.1 and FFmpeg 8.1 from Homebrew.
[docs/benchmarks/README.md](docs/benchmarks/README.md) records the machine, the toolchain, the date and the exact commands.
The figures are rounded to three significant digits; the JSON has the full values.

The workload is 1920 by 1080 at 30 fps, with 60 sample frames and 20 edit samples.

| Phase | JSON key | Recorded value |
| --- | --- | --- |
| Initialization: load, validate, backend and assets | `initialization.total_ms` | 1.30 ms |
| Of which loading and validating the project | `initialization.load_validate_ms` | 1.29 ms |
| Time to the first rendered frame | `time_to_first_frame_ms` | 2.59 ms |
| Evaluation of one frame, mean | `evaluation.mean_ms` | 0.00576 ms |
| CPU rendering of one frame, mean | `render.mean_ms` | 1.06 ms |
| CPU rendering of one frame, median | `render.median_ms` | 1.11 ms |
| CPU rendering rate, rendering alone | `render.frames_per_second` | 946 frames per second |
| PNG encoding of one frame in memory, mean | `encoding.png.mean_ms` | 9.67 ms |
| MP4 pipeline for 60 frames, total | `encoding.mp4.total_ms` | 397 ms |
| Of which evaluating and rendering | `encoding.mp4.render_ms` | 78.9 ms |
| Of which converting, piping and FFmpeg encoding | `encoding.mp4.encode_ms` | 318 ms |
| Incremental edit: apply, evaluate and render, mean | `incremental_edit.mean_ms` | 2.93 ms |
| Of which applying the edit batch, mean | `incremental_edit.apply_ms` | 1.73 ms |
| Of which re-evaluating, mean | `incremental_edit.evaluate_ms` | 0.00555 ms |
| Of which re-rendering, mean | `incremental_edit.render_ms` | 1.20 ms |
| Peak resident memory of the process | `peak_rss_bytes` | 37732352 bytes |

These are one run on one machine: they show where time goes, not what another machine will measure.
No other system was measured, and nothing here is a comparison with one.

### Reproducing

```sh
cargo build --release -p eidorythm-cli
target/release/eidorythm benchmark --json
target/release/eidorythm benchmark
cargo bench -p eidorythm-sdk --bench flagship
```

The first `benchmark` prints the JSON document, the second the same figures as text; run them on an otherwise idle machine, and check out the recorded commit to measure exactly the recorded workload.
`--frames`, `--width` and `--height` change the workload, and `--backend gpu` adds a small, bounded GPU sample that is reported as skipped where no GPU is usable.
`cargo bench` samples `load_validate`, `evaluate`, `render_frame_cpu` and `edit_reevaluate` statistically with Criterion, on the CPU backend only, and writes its reports under `target/criterion`; its estimates are not recorded in the repository.

## Roadmap

M1 to M8 are delivered: time, the format and the tool, evaluation, rendering, the flagship, export and the SDK, structured editing, and the release work of M8 (the fixes, the benchmarks, CI and these documents).
The next steps, in priority order, are running CI on hosted runners, measuring the GPU backend on more machines, incremental evaluation and rendering, parallel export, richer media, audio and video assets, and embedding interfaces; each is planned and none is built.
The full list, with the status of every capability, is in [docs/ROADMAP.md](docs/ROADMAP.md).

## Limitations

What Eidorythm does not do today:

- Canvas size is limited to 8192 pixels per side and 16777216 pixels in total (4096 by 4096), on both backends.
  Vello 0.12.1 hangs on larger GPU canvases and a hung GPU submission cannot be cancelled, so a larger size is refused with `limit_canvas_size` before any GPU work starts ([ADR 0002](docs/adr/0002-canvas-size-limit-and-gpu-safety.md)).
- Demo F, the same project running on desktop, mobile, browser and server, is not built.
- Only macOS is exercised locally, on Apple Silicon.
  Linux is covered by the CI workflow, with GPU rendering on Linux untested, and Windows, iOS and WebAssembly targets are not built or tested.
- There is no audio, and a project cannot contain video assets.
- Text is single-line, in the bundled Inter Regular and Inter SemiBold or in a font file the project declares; there is no wrapping and no system font discovery.
- Compositing is source-over only: no other blend modes, masks, gradients, shadows, blur or shader effects.
- MP4 export runs an external `ffmpeg` process found on `PATH`, with fixed H.264 settings and no alpha; there is no built-in encoder ([ADR 0003](docs/adr/0003-mp4-export-through-ffmpeg.md)).
- Undo and redo live in memory only; the history is not saved with the project.
- There is no visual editor, studio or playground; projects are edited through code, JSON edit batches and the CLI.
- Pixels are not guaranteed to be bitwise identical across platforms or backends.
  The CPU backend is byte-identical on the same machine, golden images match within a documented tolerance, and GPU output matches the CPU within the CPU-versus-GPU tolerance of [ADR 0001](docs/adr/0001-rendering-stack.md).

## Documentation

- [docs/REFERENCE.md](docs/REFERENCE.md): every command and option, the flagship timeline, editing and the SDK, the demos, the benchmarks and the test tools.
- [docs/VISION.md](docs/VISION.md): the long-term direction, with every future item marked planned or unsupported.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): the crates, their dependencies and the data flow.
- [docs/ROADMAP.md](docs/ROADMAP.md): delivered milestones, current capabilities and next steps.
- [docs/MEDIA_IR.md](docs/MEDIA_IR.md): the `.eido` format, its error codes and limits.
- [docs/TEMPORAL_MODEL.md](docs/TEMPORAL_MODEL.md): exact time and evaluation.
- [docs/RENDERING.md](docs/RENDERING.md): how frames are rendered and exported, and the conventions every backend follows.
- [docs/EDITING_MODEL.md](docs/EDITING_MODEL.md): the edit operations, revisions, undo, redo and diff.
- [docs/adr/](docs/adr/): the architecture decision records, 0001 to 0006.
- [docs/research/competitive-landscape.md](docs/research/competitive-landscape.md): the survey of neighboring systems.
- [docs/benchmarks/README.md](docs/benchmarks/README.md): the recorded benchmark run.

## Contributing

Before sending a change, run the checks CI runs:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --no-default-features -- -D warnings
cargo test --workspace -- --skip cpu_gpu_within_tolerance
cargo test -p eidorythm-render --no-default-features
```

The CI workflow, [`.github/workflows/ci.yml`](.github/workflows/ci.yml), runs these on macOS and Ubuntu for every push and pull request, with Rust 1.94.1.
It skips `cpu_gpu_within_tolerance`, the one default test that opens a GPU device; a plain `cargo test --workspace` runs it too, at 800 by 600 and 320 by 240.
New tests render on the CPU backend, and GPU work stays within the canvas limits and the safety rule of [ADR 0002](docs/adr/0002-canvas-size-limit-and-gpu-safety.md).

Conventions:

- The workspace forbids `unsafe` code and warns on missing documentation and a set of pedantic clippy lints, and the checks treat every warning as an error.
- New dependencies are declared once in `[workspace.dependencies]` of the root `Cargo.toml`, with a comment saying why.
- Commit messages follow Conventional Commits.
- In Markdown, each full sentence goes on its own line, and a plain dash is used instead of an em dash.
- Golden images change only through `EIDORYTHM_UPDATE_GOLDENS=1` after an intended rendering change (see [docs/REFERENCE.md](docs/REFERENCE.md#golden-tests)).

## License

MIT, see [LICENSE](LICENSE).
The bundled Inter fonts are under the SIL Open Font License 1.1, see [fixtures/fonts/Inter-LICENSE.txt](fixtures/fonts/Inter-LICENSE.txt).
