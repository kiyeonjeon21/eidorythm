# Vision

Eidorythm is a programmable media runtime written in Rust: a native, embeddable foundation for creating, editing, composing and rendering motion graphics.
Its tagline is "Form. Time. Computation."
This document states the long-term direction and separates it clearly from what exists today.
Every item under [Direction](#direction) is marked `planned` or `unsupported`; none of them is built.
The current state in detail is in [ROADMAP.md](ROADMAP.md), and how the code is organized is in [ARCHITECTURE.md](ARCHITECTURE.md).

## The idea

Many programmable media systems are built around a browser: a page or a component tree is laid out and painted by a browser engine, captured frame by frame, and encoded.
Eidorythm explores a different architecture, in which media is a computational object rather than a collection of rendered pixels:

- A project is a versioned, portable document, the Media IR, independent of any renderer, editor or authoring language.
- Time is exact: rational frame rates and timestamps, with no accumulated floating point error.
- A frame is a pure function of the project and a time, so any moment can be evaluated directly, in any order.
- Rendering is native, with no browser, WebView or JavaScript runtime in the pipeline.
- Code, command-line tools, coding agents and, eventually, visual editors all change the same document through the same typed, validated edit operations.

The aim is that a project written by an agent stays editable by a person, and a project edited by a person stays readable and editable by code.

## What exists today

Each item below is `implemented` unless marked otherwise; the code and tests behind it are described in the documents linked.

- A versioned JSON project format, `.eido`, with strict loading, semantic validation with structured errors, resource limits, a canonical form that round-trips byte for byte, and a generated JSON Schema ([MEDIA_IR.md](MEDIA_IR.md)).
- Exact rational time with frame rates such as 24, 30, 60 and 30000/1001, time offsets, repetition, half-open visibility intervals and nested compositions ([TEMPORAL_MODEL.md](TEMPORAL_MODEL.md)).
- Pure evaluation of a composition at an exact time, with linear, step and cubic Bezier easing of transforms, opacity, colors, sizes and text properties.
- Eight node kinds: group, rectangle, rounded rectangle, ellipse, path, single-line text in the bundled Inter Regular and SemiBold or a font asset, PNG image, and placed composition, with clipping to a rectangle or rounded rectangle.
- A backend-independent draw list rendered offscreen by a CPU backend on `vello_cpu` and, behind the `gpu` cargo feature, a GPU backend on Vello and wgpu ([RENDERING.md](RENDERING.md)).
  The GPU backend has been measured on one machine only (Apple M5, Metal), so on other GPUs and platforms it is `experimental`.
- Export of single PNG frames, PNG sequences, and H.264 MP4 video through an `ffmpeg` program installed by the user ([ADR 0003](adr/0003-mp4-export-through-ffmpeg.md)).
- Structured editing: eleven typed operations addressed by stable id, atomic batches, project revisions with conflict detection, in-memory undo and redo, and a structured diff ([EDITING_MODEL.md](EDITING_MODEL.md)).
- A Rust SDK to build, inspect, edit, save and render projects, and the `eidorythm` command-line tool with `init`, `validate`, `inspect`, `tree`, `patch`, `diff`, `frame`, `render`, `benchmark`, `doctor` and `schema`, each with a JSON output for tools and agents.
- A ten second, 1920 by 1080 flagship project, `examples/flagship.eido`, and five SDK demos (A to E): code to motion, direct editing, data to motion, native headless rendering and variations.
- Phase-by-phase benchmarks on the CPU, `eidorythm benchmark` and `cargo bench`, with one recorded run ([ADR 0005](adr/0005-benchmark-methodology.md)).
- Platforms: macOS on Apple Silicon is where everything is developed and tested.
  The CPU build and its tests also pass on Linux, and CI is configured for both; the GPU backend on Linux is `experimental` and untested.

## Direction

These are directions, not commitments with dates.
The order in which the next steps are planned is in [ROADMAP.md](ROADMAP.md).

### Media model

- Gradients, masks, blend modes beyond source-over, shadows and blur: `planned`.
- Multi-line text with wrapping and layout, and font discovery on the host system: `planned`.
- Layout and constraints between objects: `planned`.
- Video assets and audio, with an audio track synchronized to the frames: `planned`.
- Springs, expressions, procedural motion and motion paths: `planned`.
- Explicitly stateful simulations, such as physics or particles, through a separate mechanism that never pretends to be random-access deterministic: `planned`.
- HDR and wide-gamut color: `unsupported`, not yet planned in detail.

### Runtime and performance

- Incremental invalidation, so an edit re-evaluates and re-renders only what it changed: `planned`.
- Caching of shaped text and decoded assets across frames, dirty-region rendering, and parallel frame rendering where the semantics allow it: `planned`.
- Hardware video encoding and streaming frames to other encoders: `planned`.
- GPU render graphs and GPU-side effects: `planned`.

### Authoring and editing

- A visual inspector or editor that applies the same edit operations as code and agents, with no editor-only state: `planned`.
- An integration layer for agents, such as an MCP server exposing inspection, validation, editing and rendering: `planned`.
- A declarative authoring language with variables, functions and reusable components, only once the Media IR and its semantics are stable: `planned`.
- Provenance from evaluated values back to the code that produced them, and source-aware visual editing that proposes minimal source changes and surfaces ambiguity: `planned`, as research.
- Collaborative editing with merging of concurrent changes: `unsupported`; today concurrent writers are detected by revision, not merged.

### Platforms and embedding

- Windows: `unsupported`; the code avoids platform assumptions, but no Windows build is made or tested.
- iOS, through a shared native runtime embedded in Swift applications: `unsupported`, planned for later.
- WebAssembly with WebGPU in the browser: `unsupported`, planned for later.
- Stable embedding interfaces, a C ABI or UniFFI bindings for native applications: `planned`.
- Demo F, the same project running on desktop, mobile, browser and server: `unsupported` until those platforms exist; it will not be shown with mockups.

## Principles that stay

- The core runtime is a library that needs no GUI, no browser, no network connection and no API key.
- Authoring, evaluation, rendering and encoding stay separate, so each can be tested, measured and replaced on its own.
- Reproducibility is claimed only where it is demonstrated: evaluation is a pure function, CPU rendering is byte-identical on the same machine, and GPU output is compared with the CPU within a measured tolerance; identical pixels across machines are not claimed.
- Projects are untrusted input: sizes, depths, counts and asset paths are bounded, and nothing touches the network; the only other process ever started is the user's `ffmpeg`, for an MP4 export, the MP4 measurement of `benchmark` and the version check of `doctor`.
- Performance is measured, not asserted, with initialization, rendering and encoding reported apart, and no comparison with another system is published without a measured equivalent workload.
- Nothing unimplemented is described as working.

## What Eidorythm is not

Eidorythm does not aim to become a full video editor, a 3D suite, a game engine, a web browser or HTML and CSS engine, a video codec, a generative model, a cloud rendering service or a plugin marketplace.
It aims to be the small, correct runtime such tools could be built on.
