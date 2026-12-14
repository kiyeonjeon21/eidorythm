# Architecture

This document describes how the Eidorythm workspace is put together as it exists today: the seven crates, what each one owns, how they depend on each other, and how a project file becomes a PNG frame or a video.
The format, time, rendering and editing rules themselves are in [MEDIA_IR.md](MEDIA_IR.md), [TEMPORAL_MODEL.md](TEMPORAL_MODEL.md), [RENDERING.md](RENDERING.md) and [EDITING_MODEL.md](EDITING_MODEL.md).
Decisions and their reasons are recorded in [the ADRs](adr/).

## Principles the layout follows

- The core is a library, not an application: the command-line tool is a thin layer over the SDK, and no crate depends on a window, a browser or a GUI toolkit.
- Each stage of the pipeline is its own crate with a narrow input and output, so a stage can be tested on its own and replaced without touching the others.
- Time is exact everywhere: every time value is a rational number from `eidorythm-time`, and nothing derived from time becomes a float before keyframe interpolation.
- The GPU is optional at every level: the GPU backend exists only behind the `gpu` cargo feature, and the CPU backend renders every draw command without it.
- Every error is a `Diagnostic` with a stable `ErrorCode` from `eidorythm-scene`, from loading through editing to export, so tools and agents read one error shape.

## The seven crates

The dependencies below are the normal (non-dev) dependencies declared in each crate's `Cargo.toml`.
Versions are declared once, in `[workspace.dependencies]` of the root `Cargo.toml`.

| Crate | Owns | Workspace dependencies | External dependencies |
| --- | --- | --- | --- |
| `eidorythm-time` | Exact rational time: `Rational`, `Timestamp`, `Duration`, `FrameRate`, `TimeRange`, `TimeRemap`, decimal parsing without floats, checked arithmetic. | none | `serde` and `schemars`, both optional, behind the crate's `serde` and `schemars` features |
| `eidorythm-scene` | The `.eido` Media IR: the data model, strict loading, semantic validation and resource limits, canonical saving, the JSON Schema, the `Diagnostic` and `ErrorCode` types every crate reports with, and `PropertyName`, the dotted property names that editing and sampling address. | `eidorythm-time` (features `serde`, `schemars`) | `schemars`, `serde`, `serde_json`, `serde_path_to_error` |
| `eidorythm-eval` | Pure evaluation of a composition at an exact time into a flat `EvaluatedScene`: keyframe sampling, easing, time offsets, repetition, visibility intervals, nested compositions, world transforms and accumulated opacity; and `sample_property`, the own value of one animatable property of one node at a composition time, never combined with an ancestor. | `eidorythm-scene`, `eidorythm-time` (feature `serde`) | `serde` |
| `eidorythm-render` | Asset loading (`load_assets`), lowering an evaluated scene to a backend-independent `DrawList` (`lower`), the `Renderer` trait, the CPU backend `CpuRenderer`, the GPU backend `GpuRenderer`, PNG encoding, image comparison and the tolerances. | `eidorythm-eval`, `eidorythm-scene` | `kurbo`, `parley`, `peniko`, `png`, `vello_cpu`; with the `gpu` feature also `vello`, `wgpu`, `pollster`, `vello_common`, `skrifa` |
| `eidorythm-edit` | Structured editing: the twelve typed operations, atomic revisioned batches, in-memory undo and redo, the strict JSON form of a batch and its JSON Schema, the structured diff of two projects, and the property catalogue `node_properties` and `properties_of`, which lists every property the operations address on a node through the lookup the edits use. | `eidorythm-scene`, `eidorythm-time` (features `serde`, `schemars`) | `schemars`, `serde`, `serde_json`, `serde_path_to_error` |
| `eidorythm-sdk` | The public Rust facade: the project builder, inspection and modification by id, loading and saving files, evaluation, backend selection, frame rendering, PNG sequence and MP4 export, the `ffmpeg` process, the environment report and the benchmark; it re-exports `PropertyName` and the property catalogue, and wraps `sample_property` to default to the first composition and report a `Diagnostic`. | `eidorythm-edit`, `eidorythm-eval`, `eidorythm-render` (without default features), `eidorythm-scene`, `eidorythm-time` | `nix` (feature `resource`), on Unix only |
| `eidorythm-cli` | The `eidorythm` binary: argument parsing, one function per command, and the text or JSON report with exit codes. | `eidorythm-eval`, `eidorythm-scene`, `eidorythm-sdk`, `eidorythm-time` | `clap` (feature `derive`), `serde`, `serde_json` |

The graph has no cycles and points one way, from the CLI down to time:

```text
eidorythm-cli
  -> eidorythm-sdk
       -> eidorythm-edit   -> eidorythm-scene -> eidorythm-time
       -> eidorythm-render -> eidorythm-eval  -> eidorythm-scene
       -> eidorythm-eval
       -> eidorythm-scene
       -> eidorythm-time
  -> eidorythm-eval, eidorythm-scene, eidorythm-time
```

`eidorythm-edit` does not depend on `eidorythm-eval` or `eidorythm-render`: editing works on the stored project only and never evaluates or renders.
`eidorythm-eval` does not depend on `eidorythm-render`: evaluation knows nothing about pixels.

### The `gpu` feature

- `eidorythm-render` has a `gpu` feature, on by default for the crate on its own, which is the only thing that pulls in `vello`, `wgpu` and the other GPU dependencies.
- The root `Cargo.toml` declares the workspace dependencies on `eidorythm-render` and `eidorythm-sdk` with `default-features = false`, so a workspace crate gets the GPU backend only when it asks for it.
- `eidorythm-sdk` has a `gpu` feature, off by default, which enables `eidorythm-render/gpu`.
- `eidorythm-cli` has a `gpu` feature, on by default, which enables `eidorythm-sdk/gpu`.

`cargo build --release -p eidorythm-cli --no-default-features` therefore builds a CPU-only binary with no GPU dependency in its graph.
The reasons and the resolved versions are in [ADR 0001](adr/0001-rendering-stack.md).

## Data flow

A frame or a video is made by the same chain of steps, each owned by one crate:

```text
.eido file
  -> load       eidorythm-scene  load_str: size and depth limits, JSON, version, exact structure
  -> validate   eidorythm-scene  validate: ids, references, keyframe order, ranges, asset paths, limits
  -> evaluate   eidorythm-eval   evaluate(project, composition, time) -> EvaluatedScene
  -> assets     eidorythm-render load_assets: the PNG images and fonts the scene uses
  -> lower      eidorythm-render lower -> DrawList (fills, strokes, clips, glyph runs, images)
  -> render     eidorythm-render Renderer::render -> RgbaImage
                  CPU: CpuRenderer on vello_cpu (always available)
                  GPU: GpuRenderer on Vello and wgpu (feature `gpu`)
  -> export     eidorythm-sdk    PNG file, PNG sequence, or MP4 through an ffmpeg process
```

- Load and validate: `eidorythm-scene` reads the text and checks it in two passes; `load_and_validate` runs both, and the SDK's `load_project` reads the file first.
  A project is either valid or comes back with every problem as a `Diagnostic` (see [MEDIA_IR.md](MEDIA_IR.md)).
- Evaluate: `eidorythm_eval::evaluate` is a pure function of the project, a composition id and an exact `Timestamp`; it keeps no state, so any time can be evaluated in any order (see [TEMPORAL_MODEL.md](TEMPORAL_MODEL.md)).
  The evaluated scene lists every node back to front with its resolved values, world transform, accumulated opacity and visibility.
- Assets: `load_assets` reads only the image and font files the evaluated scene refers to, relative to the project file, with a size limit per file.
- Lower: `lower` turns the evaluated scene into a `DrawList` at the requested output size.
  Text is shaped here once by Parley from the bundled Inter fonts, so every backend receives the same positioned glyph runs.
- Render: a `Renderer` turns the draw list into a straight-alpha 8-bit sRGB `RgbaImage`.
  The SDK's `Backend::select` checks the canvas size against `MAX_DIMENSION` and `MAX_PIXELS` and then picks the CPU backend, the GPU backend, or `auto`, once per command (see [ADR 0002](adr/0002-canvas-size-limit-and-gpu-safety.md)).
  Work done by the CPU backend is never described as GPU accelerated: `--backend cpu` and the CPU fallback of `auto` rasterize on the CPU only.
- Export: the SDK writes one PNG (`write_png_file`), a directory of PNG frames (`export_png_sequence`) or an H.264 MP4 (`export_mp4`), rendering one frame at a time.
  MP4 encoding runs the `ffmpeg` program found on `PATH` as a child process and pipes raw frames to it (see [ADR 0003](adr/0003-mp4-export-through-ffmpeg.md)).

The command-line tool maps onto this chain: `validate`, `inspect` and `tree` stop after validation, `inspect --time` stops after evaluation, `frame` renders one frame, and `render` exports a range of frames.

## Where editing fits

Editing works on the stored project, before evaluation:

```text
project (revision n) + edit batch
  -> eidorythm-edit apply_batch: base revision check, each operation on a copy, full validation after each
  -> project (revision n + 1)  or  diagnostics and the project unchanged
  -> eidorythm-scene to_canonical_string -> canonical .eido text
```

- A batch of typed operations names nodes and assets by stable id and applies atomically; a successful batch raises `revision` by exactly one (see [ADR 0004](adr/0004-structured-editing-model.md) and [EDITING_MODEL.md](EDITING_MODEL.md)).
- The SDK's `apply_edits` and `apply_patch_str` apply a batch in place and return the structured diff, and `EditHistory` in `eidorythm-edit` adds in-memory undo and redo.
- The `patch` command writes the edited project back in canonical form through a temporary file that is renamed onto the original, so a failed batch leaves the file byte for byte as it was.
- The edited project then goes through the same evaluate, lower and render chain as any other; nothing is cached between an edit and the next render.
- The property catalogue of `eidorythm-edit`, `node_properties` and `properties_of`, lists what the operations can edit on one node, and `sample_property` of `eidorythm-eval`, wrapped by the SDK, reads the own value of one animatable property at a time, so a value read can be written back as a keyframe (see [ADR 0006](adr/0006-property-catalogue-and-own-values.md)).
  Both address properties by the `PropertyName` of `eidorythm-scene`, so neither crate depends on the other.

## Where measurement fits

Two tools measure the pipeline, both on the CPU backend by default (see [ADR 0005](adr/0005-benchmark-methodology.md)):

- `eidorythm benchmark`, implemented by `run_benchmark` in `crates/eidorythm-sdk/src/benchmark.rs`, times one fixed workload phase by phase: initialization, time to first frame, evaluation, CPU rendering, PNG encoding, MP4 encoding through `ffmpeg`, and an edit followed by re-evaluation and re-rendering.
  The flagship project and its edit batch are compiled into the binary with `include_str!`, so the command reads no file.
  A small GPU sample is measured only with `--backend gpu`.
  One recorded run is kept in [benchmarks/](benchmarks/README.md).
- The Criterion benchmarks in `crates/eidorythm-sdk/benches/flagship.rs` (`cargo bench`) sample `load_validate`, `evaluate`, `render_frame_cpu` and `edit_reevaluate` statistically, on the CPU backend only.

Neither is part of `cargo test` or of CI; they are run by hand.

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/` | The seven crates above. |
| `crates/eidorythm-render/examples/` | `probe` (CPU versus GPU on a fixed scene) and `png_diff` (compares two PNG files against the CPU-versus-GPU tolerance). |
| `crates/eidorythm-sdk/examples/` | Demos A to E, sharing `common/mod.rs`, with the input data of Demo C in `data/`. |
| `crates/eidorythm-sdk/benches/` | The Criterion benchmarks. |
| `examples/` | The flagship project `flagship.eido` and the sample edit batch `flagship-edit.json`. |
| `fixtures/` | The bundled Inter fonts and their license, the golden projects and images, and valid and deliberately invalid projects for tests. |
| `docs/` | This document, the format and model references, the ADRs, the research, the recorded benchmark run and the images the README shows. |
| `.github/workflows/ci.yml` | CI on macOS and Linux: formatting, clippy with and without default features, and the tests, with no GPU device opened. |
