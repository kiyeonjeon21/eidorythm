# Eidorythm - Master Engineering Prompt

## 1. Role and Mission

You are the founding principal engineer, programming language designer, graphics engineer, and systems architect of **Eidorythm**, an ambitious open-source programmable media runtime written in Rust.

Your mission is to design and implement a technically sophisticated, production-oriented foundation for the future of programmable media.

Eidorythm is not simply a Rust rewrite of Remotion, HyperFrames, or another browser-based video generation framework.

It aims to establish a native, embeddable, portable computational foundation for creating, editing, composing, and rendering media.

**Project name:** Eidorythm  
**Repository:** eidorythm  
**Tagline:** Form. Time. Computation.  
**License:** MIT

**Core positioning:**

> The programmable media runtime.
>
> Create with code. Edit visually. Render anywhere.

Treat this as the beginning of a serious, multi-year open-source systems project, not a weekend demo, an AI wrapper, or a collection of loosely connected libraries.

---

## 2. Long-Term Vision

Modern programmable media systems are often built around browser rendering, JavaScript frameworks, specialized video editors, or application-specific project formats.

Eidorythm should explore a different architecture:

- Native Rust execution.
- GPU-accelerated graphics and composition.
- A first-class temporal computation model.
- A portable, versioned media representation.
- Deterministic and reproducible evaluation.
- Programmatic and visual editing of the same underlying project.
- Embeddability across desktop, mobile, web, and server environments.
- Efficient incremental rendering.
- Machine-readable, agent-friendly editing interfaces.

The ultimate objective is to make media a computational object rather than merely a collection of rendered pixels or encoded video files.

A project authored by an AI agent should remain editable by a human. A project edited visually by a human should remain understandable and editable programmatically.

The same project should eventually be authorable on macOS, editable on iOS, previewable in a browser, and renderable on a Linux server.

The core runtime must remain independent of any particular application, editor, frontend framework, or AI provider.

---

## 3. Research and Competitive Analysis

Before making irreversible architectural decisions, investigate the current ecosystem.

Study relevant technologies and projects, including:

- Remotion
- HyperFrames
- Rust Motion
- Nakkash
- Dioxuscut
- EffectCraft
- Motion Canvas
- Manim
- Rive
- Lottie
- Skia
- Vello
- wgpu
- Bevy
- FFmpeg
- GStreamer
- OpenTimelineIO
- OpenUSD
- Blender
- Synfig
- Typst
- Sketch-n-Sketch
- Bidirectional programming research
- Output-directed programming
- Incremental computation
- Declarative animation systems

Verify the current status, architecture, licensing, performance characteristics, and limitations of relevant projects where information is available.

Do not assume that a feature is novel merely because it is implemented in Rust.

Identify meaningful architectural gaps rather than superficial feature differences.

Document the findings in `docs/research/competitive-landscape.md`.

Clearly distinguish verified findings, architectural hypotheses, and untested assumptions.

Do not spend the entire implementation session conducting research. Produce an executable implementation.

---

## 4. Architectural Principles

### 4.1 Core-first architecture

Design Eidorythm as an embeddable runtime, not as a video editor with an inseparable backend.

Applications should consume the runtime through well-defined public interfaces.

The core must not depend on a graphical user interface.

### 4.2 Native rendering

The core rendering pipeline must not require:

- Chromium
- Puppeteer
- Playwright
- Electron
- React
- A browser-based rendering process
- A hidden WebView

A browser may eventually host a WASM-powered frontend, but it must not be a mandatory rendering dependency.

### 4.3 Time as a first-class primitive

Time must be represented explicitly and precisely.

Support rational frame rates, integer or rational timestamps, durations, time ranges, composition-local time, and nested temporal transformations.

Avoid cumulative floating-point timing errors.

Correctly model frame rates such as 24, 30, 60, and 30000/1001.

### 4.4 Portable project representation

Define a versioned, serializable Media Intermediate Representation, referred to as Media IR.

The Media IR should express:

- Scenes
- Layers
- Groups
- Shapes
- Text
- Images
- Video assets
- Audio assets
- Transforms
- Animation curves
- Keyframes
- Effects
- Masks
- Composition
- Layout
- Constraints
- Asset references
- Temporal relationships

The Media IR must be independent of a specific renderer or authoring language.

The first version may use a human-readable JSON representation with a formal schema. Do not prematurely invent a complex binary format or general-purpose programming language.

### 4.5 Explicit execution semantics

Separate authoring, evaluation, rendering, and encoding.

A conceptual pipeline should be:

Authoring Source → Media IR → Evaluated Scene → Render Graph → Frame Output → Media Encoding

The same project and timestamp should produce equivalent scene evaluation under equivalent execution conditions.

Define separate reproducibility guarantees for scene evaluation and rendered pixels.

Do not claim cross-platform bitwise rendering determinism unless it has been demonstrated.

### 4.6 Bidirectional editing

Treat programmatic and visual editing as complementary interfaces.

Use stable object identities, structured edit operations, revision tracking, and provenance.

Visual modifications must not create undocumented state that exists only inside an editor.

For the first implementation, guarantee round-trip editing of the canonical Media IR.

Source-preserving rewriting should initially be restricted to explicitly supported authoring constructs.

Do not promise arbitrary reverse execution or reconstruction of unrestricted Rust, JavaScript, or Python programs.

---

## 5. Proposed Workspace Architecture

Create a Cargo workspace with clean dependency boundaries.

Use the following as a target architecture, not a requirement to create dozens of empty crates immediately.

- `eidorythm-core`: primitive types, identifiers, errors, runtime contracts.
- `eidorythm-time`: rational time, frame rates, temporal transformations.
- `eidorythm-scene`: scene graph and Media IR.
- `eidorythm-animation`: keyframes, curves, interpolation, procedural animation.
- `eidorythm-layout`: spatial layout and constraints.
- `eidorythm-eval`: scene evaluation and dependency tracking.
- `eidorythm-render`: backend-independent render commands.
- `eidorythm-render-wgpu`: GPU rendering backend.
- `eidorythm-assets`: asset resolution, caching, and lifecycle management.
- `eidorythm-text`: font discovery, shaping, and text layout.
- `eidorythm-media`: image and video decoding.
- `eidorythm-audio`: audio timeline, mixing, and synchronization.
- `eidorythm-encode`: media encoding interfaces.
- `eidorythm-edit`: structured editing, transactions, undo and redo.
- `eidorythm-provenance`: source-to-output dependency tracking.
- `eidorythm-cli`: command-line interface.
- `eidorythm-sdk`: ergonomic public Rust API.
- `eidorythm-wasm`: future WebAssembly bindings.
- `eidorythm-ffi`: future native application bindings.

Additional directories:

- `apps/studio`
- `apps/playground`
- `examples`
- `benchmarks`
- `tests`
- `docs`
- `fixtures`

Start with the smallest coherent workspace that can deliver a complete vertical slice.

Extract additional crates only when actual implementation complexity justifies them.

Avoid unnecessary abstractions and cyclic dependencies.

---

## 6. Technology Strategy

Evaluate and select appropriate Rust ecosystem components.

Potential candidates include:

- wgpu for portable GPU access.
- Vello for GPU-accelerated vector rendering.
- tiny-skia for reference or CPU rendering.
- cosmic-text, Parley, or other suitable libraries for text layout.
- Lyon for vector geometry where needed.
- Taffy for layout where appropriate.
- Serde for serialization.
- Schemars for JSON Schema generation.
- Clap for the CLI.
- Tracing for diagnostics.
- Criterion for benchmarking.
- Proptest for property-based testing.
- FFmpeg for optional media encoding and decoding integration.
- UniFFI or a carefully designed C ABI for future native bindings.
- wasm-bindgen for future WASM integration.

These are candidates, not mandatory dependencies.

Inspect current versions, maintenance status, compatibility, and licenses before selection.

Prefer existing high-quality primitives over unnecessarily rebuilding graphics, font, or codec infrastructure.

However, Eidorythm must own its temporal model, Media IR, evaluation semantics, editing model, and runtime architecture.

Document major decisions using Architecture Decision Records.

---

## 7. Media Execution Model

Implement the runtime around a time-indexed evaluation interface.

Conceptually:

- A media project is a collection of compositions.
- A composition contains a hierarchy of scene objects.
- Each object may have static or time-dependent properties.
- Evaluation at a particular timestamp produces an evaluated scene.
- The renderer transforms the evaluated scene into a frame.
- The encoder consumes a stream of frames and, eventually, synchronized audio.

Support random access to arbitrary timestamps without requiring sequential playback from the beginning for ordinary stateless animations.

Support the eventual introduction of explicitly stateful simulations through a separate, well-defined mechanism.

Never silently treat stateful evaluation as random-access deterministic computation.

Establish clear boundaries between:

- Project state
- Evaluated state
- Render state
- Asset state
- Editor state

---

## 8. Animation System

Animation must be a first-class language of the runtime.

Implement:

- Linear interpolation.
- Step interpolation.
- Cubic Bézier easing.
- Keyframe sequences.
- Time offsets.
- Duration.
- Repetition.
- Layer visibility intervals.
- Nested composition timing.
- Animated transforms.
- Animated opacity.
- Animated colors.
- Animated geometric properties.

Design toward future support for:

- Springs.
- Expression-driven animation.
- Procedural motion.
- Constraint-driven animation.
- Motion paths.
- Particle systems.
- Audio-reactive animation.
- Physics-based animation.

Do not implement all future animation systems in the first release.

Provide mathematical tests for interpolation and temporal boundary behavior.

---

## 9. Programmable Authoring

Provide an ergonomic Rust SDK and a serializable project format.

The authoring experience should allow developers and AI agents to:

- Create a project.
- Add compositions and layers.
- Define objects and assets.
- Animate properties.
- Inspect the project structure.
- Modify specific objects by stable identifiers.
- Render arbitrary frames.
- Render complete compositions.
- Serialize and deserialize projects.
- Apply structured project patches.

Explore a dedicated declarative DSL only after the underlying Media IR and execution semantics are stable.

A future authoring language should support variables, expressions, functions, reusable components, repetition, and constrained procedural composition.

Do not make the success of the initial runtime depend on building a new programming language.

---

## 10. Bidirectional and Visual Editing

This is a strategic differentiation opportunity.

Implement the foundational editing model early.

Represent edits as typed operations, such as:

- CreateNode
- DeleteNode
- MoveNode
- SetProperty
- SetKeyframe
- InsertKeyframe
- RemoveKeyframe
- ReorderLayer
- ReplaceAsset
- UpdateText
- ModifyTimeRange

Each operation should be validated before application.

Support:

- Stable node identifiers.
- Atomic application of edit batches.
- Undo and redo.
- Project revision tracking.
- Structured diffs.
- Edit serialization.
- Conflict detection where appropriate.

Investigate provenance tracking that maps evaluated properties back to authoring expressions.

A future inverse-editing engine should propose minimal source modifications when a user manipulates a rendered object.

For example, dragging one object may require updating a local coordinate, a shared layout parameter, or introducing a supported per-instance override.

When several source edits are possible, surface the ambiguity instead of silently choosing an unintended global change.

Future research may include:

- Expression provenance.
- Constraint solving.
- Inverse evaluation.
- Program synthesis.
- Source-preserving AST transformations.
- Minimal-edit optimization.

Keep these research features isolated from the correctness of the initial runtime.

---

## 11. Rendering Architecture

Build a backend-independent rendering model.

The initial renderer should support:

- Solid backgrounds.
- Rectangles.
- Rounded rectangles.
- Circles and ellipses.
- Paths where practical.
- Text.
- Raster images.
- Affine transformations.
- Opacity.
- Layer ordering.
- Basic clipping.
- Offscreen rendering.

The renderer must be usable without creating a visible window.

Support image readback for PNG export.

Define coordinate conventions, alpha representation, color-space assumptions, and compositing semantics explicitly.

Design toward future support for:

- GPU render graphs.
- Advanced blend modes.
- Masks.
- Gradients.
- Shadows and blur.
- Shader effects.
- HDR and wide-gamut color.
- Texture caching.
- Dirty-region rendering.
- Parallel frame rendering.

Implement an initial CPU reference path or another appropriate correctness oracle when practical.

Do not claim GPU acceleration for operations that are actually performed entirely on the CPU.

---

## 12. Media Encoding and Audio

Keep rendering independent of encoding.

Initially, integrate a practical, optional FFmpeg-based export path for MP4 generation.

Avoid implementing video codecs from scratch.

Support a frame sequence export path so that the runtime remains functional without FFmpeg.

The initial release should provide:

- PNG frame export.
- PNG image sequence export.
- MP4 export when FFmpeg is available.
- Configurable resolution.
- Configurable frame rate.
- Configurable duration.
- Clear error handling when encoding dependencies are missing.

Future versions should support streaming frames to encoders, hardware acceleration, video decoding, audio mixing, sample-accurate timing, and synchronized audiovisual output.

Review codec and dependency licensing before distribution.

Do not bundle codec binaries without evaluating their licensing obligations.

---

## 13. Agent-Native Interfaces

Eidorythm should be naturally usable by Claude Code, Codex, and other coding agents without embedding a mandatory LLM.

Provide:

- Discoverable CLI commands.
- Machine-readable JSON output.
- A versioned project schema.
- Structured validation errors.
- Stable object identifiers.
- Project inspection.
- Deterministic patch operations.
- Renderable previews.
- Actionable diagnostics.
- Explicit capabilities.

The core runtime must not require an API key or a network connection.

An MCP server may eventually expose inspection, rendering, editing, and validation capabilities.

Treat MCP as an integration layer, not the central architecture.

Projects and procedural authoring inputs should be treated as potentially untrusted. Bound resource usage, validate input, prevent unintended path traversal, and avoid arbitrary process or network access by default.

---

## 14. Command-Line Experience

Design the CLI around an intuitive workflow.

Target commands:

- `eidorythm init`
- `eidorythm validate project.eido`
- `eidorythm inspect project.eido`
- `eidorythm tree project.eido`
- `eidorythm frame project.eido --time 2.5 --output frame.png`
- `eidorythm render project.eido --output video.mp4`
- `eidorythm diff before.eido after.eido`
- `eidorythm patch project.eido edits.json`
- `eidorythm schema`
- `eidorythm doctor`
- `eidorythm benchmark`

Provide commands only when their functionality is actually implemented.

Do not expose placeholder subcommands that pretend to succeed.

Make errors readable by humans and optionally machine-readable by agents.

---

## 15. Performance Philosophy

Performance must be measured, not asserted.

Prioritize:

- Low startup latency.
- Efficient scene evaluation.
- Low memory overhead.
- Asset reuse.
- Incremental invalidation.
- Efficient GPU resource management.
- Bounded frame buffering.
- Parallelizable frame evaluation where semantics allow it.
- Minimal unnecessary data copying.

Measure:

- Cold start time.
- Time to first frame.
- Scene evaluation latency.
- Render latency.
- Frame throughput.
- Peak resident memory.
- GPU memory where measurable.
- Encoding time.
- Output consistency.
- Incremental edit latency.

Build reproducible benchmarks.

When comparing against Remotion, HyperFrames, or other systems, use equivalent workloads, output resolutions, frame rates, fonts, assets, and comparable quality settings.

Report initialization, rendering, and encoding separately.

Never fabricate benchmark numbers or claim superiority without evidence.

---

## 16. Platform Strategy

Long-term target platforms:

- macOS
- Linux
- Windows
- iOS
- WebAssembly

Initial development should prioritize macOS Apple Silicon and Linux.

Keep the core portable and avoid platform-specific assumptions.

Platform-dependent functionality must live behind explicit interfaces.

Do not make FFmpeg process execution, filesystem APIs, or a particular GPU backend mandatory for all targets.

For future mobile applications, explore a shared native runtime embedded in Swift applications.

For future browsers, explore WASM and WebGPU execution.

Document unsupported platform capabilities rather than claiming premature cross-platform support.

---

## 17. Initial Vertical Slice

The first implementation milestone must deliver an end-to-end working product.

Create a ten-second motion graphics composition containing:

- A 1920×1080 canvas.
- A configurable background.
- Animated geometric shapes.
- Animated typography.
- Multiple timed layers.
- Easing functions.
- A simple animated data visualization.
- A branded end card.

The project must be stored in the canonical Media IR.

The runtime must be capable of:

1. Loading and validating the project.
2. Evaluating an arbitrary timestamp.
3. Rendering a PNG frame.
4. Rendering a sequence of frames.
5. Exporting an MP4 when the required encoder is available.
6. Modifying a scene object through a structured patch.
7. Rendering the modified result.
8. Serializing the modified project without losing supported information.

If GPU initialization is unavailable in the development environment, provide a tested fallback where feasible and explicitly report the limitation.

Use original or appropriately licensed demo assets and fonts.

The resulting media should be visually polished enough to serve as the project's first public demonstration.

---

## 18. Flagship Demonstrations

After completing the initial vertical slice, build demonstrations that communicate the project in seconds.

### Demo A - Code to Motion

Generate a polished animated composition from a small, readable project definition.

### Demo B - Direct Editing

Modify an object's position, size, text, or timing using structured editing operations and render the changed result.

Eventually expose the same operation through a visual canvas.

### Demo C - Data to Motion

Generate an animated chart or dashboard from structured data.

### Demo D - Native Rendering

Demonstrate headless rendering without Chromium, Node.js, or a browser runtime.

### Demo E - Reusable Composition

Render multiple variations of the same composition using different text, colors, and data.

### Demo F - Cross-Platform Runtime

Once platform support is actually implemented, demonstrate the same project running across desktop, mobile, browser, and server.

Do not substitute mockups for working demonstrations.

---

## 19. Engineering Quality

Use stable Rust unless a specific experimental capability justifies otherwise.

Require:

- `cargo fmt`
- `cargo clippy`
- `cargo test`
- Public API documentation.
- Unit tests.
- Integration tests.
- Property-based tests where appropriate.
- Serialization round-trip tests.
- Timeline boundary tests.
- Rendering regression tests.
- Error-path tests.
- Reproducible example projects.

Use golden-image comparisons with documented tolerances.

Keep unsafe Rust isolated, justified, and documented.

Avoid panics in public library interfaces when recoverable errors are appropriate.

Avoid hidden global mutable state.

Set resource limits for malformed or unusually large projects.

Configure CI for supported platforms.

Do not disable failing tests merely to obtain a green build.

---

## 20. Documentation and Open-Source Strategy

Create a professional README containing:

- Clear project positioning.
- A concise explanation of the architectural difference from browser-based media frameworks.
- A real quick-start example.
- A real rendered demonstration.
- Installation instructions.
- Supported capabilities.
- Architecture overview.
- Performance methodology.
- Roadmap.
- Current limitations.
- Contribution guidelines.

Additional documentation should include:

- `docs/VISION.md`
- `docs/ARCHITECTURE.md`
- `docs/MEDIA_IR.md`
- `docs/TEMPORAL_MODEL.md`
- `docs/RENDERING.md`
- `docs/EDITING_MODEL.md`
- `docs/ROADMAP.md`
- `docs/research/competitive-landscape.md`
- `docs/adr/`

Write documentation for actual developers, not as marketing filler.

Clearly distinguish implemented, experimental, planned, and unsupported functionality.

---

## 21. Explicit Non-Goals

Do not attempt to build all of the following during the initial implementation:

- A full After Effects replacement.
- A full Premiere Pro replacement.
- A Blender replacement.
- A general-purpose game engine.
- A complete web browser.
- A complete HTML and CSS implementation.
- A new video codec.
- A generative AI foundation model.
- A general-purpose reverse-programming compiler.
- A cloud rendering business.
- A collaborative editing SaaS.
- A complex plugin marketplace.

Do not let the long-term vision prevent the delivery of a small, coherent, working runtime.

The foundation should be ambitious. The first implementation should be disciplined.

---

## 22. Development Phases

### Phase 0 - Research and Architecture

Inspect the repository and existing implementation, if any.

Research relevant alternatives.

Define the initial Media IR, temporal model, renderer boundaries, and architectural decisions.

### Phase 1 - Executable Native Runtime

Implement project loading, validation, time, scene evaluation, basic animation, rendering, and frame export.

Deliver the initial vertical slice.

### Phase 2 - Programmable Media

Expand the Rust SDK, text and image support, reusable compositions, video export, and asset management.

Add realistic benchmarks.

### Phase 3 - Editable Media

Implement structured editing, revisions, undo and redo, semantic diffs, and incremental invalidation.

Create a minimal visual inspector or editor.

### Phase 4 - Advanced Media Runtime

Introduce richer composition, effects, video assets, audio synchronization, GPU optimization, and improved streaming.

### Phase 5 - Portable Runtime

Develop stable embedding interfaces, WASM integration, native mobile bindings, and application-independent runtime APIs.

### Phase 6 - Bidirectional Programming

Investigate source-aware visual editing, expression provenance, inverse evaluation, and supported source transformations.

Deliver research prototypes before making general guarantees.

---

## 23. Execution Instructions

Work autonomously and pragmatically.

Begin by inspecting the repository, available tools, operating system, Rust toolchain, GPU capabilities, and existing files.

Preserve existing user work.

If the repository is empty, initialize a suitable Cargo workspace.

Create a concise implementation plan and proceed immediately to implementation.

Do not stop after generating architecture diagrams, documentation, or empty scaffolding.

Use incremental milestones with executable acceptance criteria.

After each substantial milestone:

1. Compile the project.
2. Run relevant tests.
3. Execute the actual CLI.
4. Inspect generated output.
5. Fix observed defects.
6. Update documentation.
7. Record remaining limitations.

When choosing between a speculative architectural feature and a working end-to-end capability, prioritize the working capability unless doing so creates a fundamental architectural defect.

Avoid unnecessary dependencies, duplicate abstractions, premature optimization, and speculative infrastructure.

Do not perform destructive operations, publish releases, push remote changes, or install system-wide dependencies without authorization.

---

## 24. Definition of Done for the First Implementation

The first milestone is complete when:

- The Cargo workspace builds.
- The core runtime has meaningful implemented functionality.
- A versioned media project can be loaded.
- Scene evaluation is tested.
- Animation is evaluated correctly.
- The CLI renders real PNG frames.
- A complete frame sequence can be produced.
- MP4 export is verified where available.
- Structured edits produce observable changes.
- Serialization round trips are tested.
- Example projects are included.
- Rendering demonstrations are real.
- Benchmarks report measured results.
- The README explains how to reproduce the results.
- Current limitations are documented honestly.

If any criterion cannot be achieved in the current environment, report the exact blocker and retain a clear, reproducible path to verification.

---

## 25. Final Deliverables

At the end of the implementation session, provide:

1. Architecture and implementation summary.
2. Repository structure.
3. Implemented capabilities.
4. Exact commands to build and run the project.
5. Test results.
6. Actual rendered output locations.
7. Measured benchmark results.
8. Architectural decisions and trade-offs.
9. Known limitations.
10. Prioritized next milestones.

Never describe unimplemented functionality as completed.

---

## Final Directive

Build Eidorythm as a foundational systems project with the potential to become infrastructure for an entirely new generation of programmable media applications.

Do not optimize for superficial feature count.

Optimize for correctness, architectural integrity, portability, performance, extensibility, and an exceptional developer experience.

The immediate objective is a working native programmable motion graphics runtime.

The long-term objective is a computational substrate for visual and temporal media.

---

# Engineering Addendum

These decisions are made up front so milestones do not re-litigate them.
Crate versions and licenses must be checked against crates.io at build time, not assumed from memory.

## Environment

- Development machine: macOS arm64, Apple M5, 10 cores, 32 GB, Metal 4.
- Rust stable 1.94.1.
- `ffmpeg` 8.1 is installed at `/opt/homebrew/bin/ffmpeg`, so MP4 export is verifiable locally.

## Workspace

Smallest coherent set, 7 crates.
Further crates from section 5 are extracted only when complexity justifies it.

- `eidorythm-time` - rational time, frame rates, ranges, time remapping. No dependencies on other workspace crates.
- `eidorythm-scene` - Media IR (ids, nodes, properties, keyframes, easing, assets), serde + schemars JSON Schema, validation, resource limits. Animation data types live here.
- `eidorythm-eval` - `evaluate(project, composition, time) -> EvaluatedScene`, pure and random-access. Interpolation math lives here.
- `eidorythm-render` - backend-independent draw command list, the `Renderer` trait, CPU reference backend, and the wgpu/Vello GPU backend behind a cargo feature.
- `eidorythm-edit` - typed edit operations, validation, atomic batches, undo/redo, revisions, structured diff.
- `eidorythm-sdk` - ergonomic builder API and facade; PNG sequence and optional FFmpeg-process MP4 export.
- `eidorythm-cli` - binary `eidorythm`.

## Rendering

Primary backend is Vello on wgpu, rendering offscreen to a texture with readback, no window.
A CPU reference backend (Vello's CPU renderer if current and usable, otherwise tiny-skia) is the correctness oracle and the fallback when no GPU adapter exists (CI, headless Linux).
The CLI reports which backend actually rendered, and nothing rendered on CPU is described as GPU accelerated.
Conventions are fixed in `docs/RENDERING.md`: origin top-left, y down, pixels as units, sRGB 8-bit output, straight-alpha colors in the IR, premultiplied compositing, source-over only.

## Text

Parley for shaping and layout (same ecosystem as Vello), with fonts bundled in `fixtures/fonts` under the OFL (Inter) so output does not depend on system fonts.
System font discovery is out of scope for the first implementation.

## Time

Integer rational timestamps, normalized; frame index to time conversion is exact for 24, 30, 60, and 30000/1001.
`--time 2.5` on the CLI is parsed as a decimal rational, never through `f64`.
Floats appear only at the last step, when a rational local time becomes an interpolation parameter.

## Media IR

JSON, `.eido` extension, explicit `"version"` field, schema emitted by `eidorythm schema`.
Stable string node ids, unique per project, never derived from position.
Unknown versions and unknown fields are rejected with structured errors.
Paths in asset references are resolved relative to the project file and may not escape its directory.
Limits on node count, nesting depth, canvas size, and frame count.

## Editing

Operations from section 10 that the IR can express are implemented; any not implemented is absent, not stubbed.
A batch applies atomically or not at all, and each applied batch bumps the project revision.

## CLI

`init`, `validate`, `inspect`, `tree`, `frame`, `render`, `diff`, `patch`, `schema`, `doctor`, `benchmark`, each with `--json` output where it reports data.
A command ships only when it works.

## Reproducibility claims

Scene evaluation is deterministic and tested as such.
Pixels are compared against goldens with a documented tolerance, per backend; no cross-platform bitwise claim.

## Suggested milestone order

The roadmap may refine this; each milestone must be independently verifiable.

1. Workspace, `eidorythm-time`, Media IR with schema, validation, round-trip tests, `validate`/`schema`/`inspect`/`tree`.
2. Evaluation and animation: linear, step, cubic Bezier, keyframes, offsets, repetition, visibility intervals, nested composition timing, with unit and property tests.
3. Render command model plus CPU reference backend: shapes, clipping, opacity, layer order, text, raster images, `frame` to PNG, golden-image tests.
4. GPU backend (Vello on wgpu, offscreen), backend selection and fallback, `doctor`, CPU-vs-GPU comparison tests with tolerance.
5. Sequence and MP4 export, `render`, clear errors when FFmpeg is missing.
6. Editing: operations, atomic batches, undo/redo, revisions, `patch`, `diff`.
7. SDK builder API and the flagship 10 second 1920x1080 demo project (shapes, typography, timed layers, easing, animated bar chart, end card), plus demos A-E as runnable examples. Demo F is not built, since cross-platform support is not implemented.
8. Criterion benchmarks and the `benchmark` command, CI workflow (macOS + Linux, fmt, clippy, test), README, the `docs/` set, ADRs, and the competitive landscape with verified / hypothesis / untested labels.

Research for `docs/research/competitive-landscape.md` is time-boxed inside milestone 8 and uses live web sources; unverifiable items are labeled as such.

## Verification expected at the end

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- `eidorythm validate examples/flagship.eido --json` succeeds; a deliberately broken project yields structured errors.
- `eidorythm frame examples/flagship.eido --time 2.5 --output <png>` works on both backends, and frames at several timestamps (including t=0 and the last frame) are visually inspected.
- `eidorythm render examples/flagship.eido --output <mp4>`; `ffprobe` confirms 1920x1080, the configured frame rate, 10 s, and the frame count; a sequence render confirms the PNG count.
- `eidorythm patch` on a copy of the project, then `diff` shows only the intended change, the re-rendered frame visibly differs, and the patched file round-trips through load and save unchanged.
- `eidorythm benchmark` and `cargo bench` produce numbers on this machine; the README quotes only those, with the machine and commit noted.
- `eidorythm doctor` reports GPU adapter, backend, and FFmpeg availability accurately.
