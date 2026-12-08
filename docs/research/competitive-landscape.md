# Competitive landscape

This document surveys the systems that sit near Eidorythm: programmatic video frameworks, animation formats and runtimes, 2D renderers, media infrastructure, and the research on bidirectional and incremental programming.
It looks at architecture, not feature lists: where a project is evaluated, where frames are rendered, what the document model is, whether a browser is involved, how a project is edited, and what is said about determinism.
It makes no performance claim about any other system, and Eidorythm has not benchmarked any of them.

## Research date and method

The research was done on 2026-12-08, time-boxed to roughly one working hour.
Every page was fetched over HTTPS with a generic client, reduced to text and read; no account was used and nothing identifying this project or its author was sent to any service.
Projects without an obvious home page were located with the public repository search of GitHub (`api.github.com/search/repositories`), using only the project name from the list in section 3 of `docs/spec/MASTER_PROMPT.md` as the query.
For source repositories, the README of the default branch was read on the access date; the citation is the repository URL, which shows that README.
Only primary sources were used: the project's own documentation, README, license file or specification.
Nothing was installed or run; every statement about behavior comes from what a project says about itself, and is labeled accordingly.
Projects move quickly, so every `verified` claim is true of the cited page on its access date and may have changed since.

## Labels

Every claim below, whether a table row or a bullet, carries exactly one label.

The three labels are defined as follows.

**verified**: the cited page was opened on the stated access date and states the claim; the row gives the URL and the date.

**hypothesis**: our own reasoning or synthesis, stated as such; it may follow from verified rows but is not stated by a source.

**untested**: a question that matters to the comparison but that we did not check, or could not check from documentation alone; it is not asserted either way.

A `verified` row means the source says it, not that we reproduced it.
For example, "the README states the output is deterministic" is `verified`, while whether the output is in fact deterministic is `untested`.

## Summary of the seven core systems

Each row condenses the verified rows of the per-system sections below into one line, so each row is a synthesis.

| System | Summary | Label | Source |
| --- | --- | --- | --- |
| Remotion | React components evaluated per frame in headless Chrome, captured and encoded with FFmpeg; a browser-only path encodes with WebCodecs; edited as source code plus a props editor in its Studio. | `hypothesis` | Synthesis of the Remotion rows below |
| HyperFrames | HTML documents with timing data attributes and seekable animation libraries, seeked frame by frame in headless Chrome and encoded with FFmpeg; edited as HTML and in a browser editor. | `hypothesis` | Synthesis of the HyperFrames rows below |
| Motion Canvas | TypeScript generator functions that describe animation flow, rendered by the browser to an image sequence; edited as code plus timing events in its editor. | `hypothesis` | Synthesis of the Motion Canvas rows below |
| Manim | Imperative Python scenes stepped through a timeline by a Cairo or OpenGL renderer, with segments encoded through libav or FFmpeg; native, no browser; edited as code. | `hypothesis` | Synthesis of the Manim rows below |
| Rive | A binary `.riv` file of artboards and state machines, authored in the Rive editor and played by a C++ runtime with its own GPU renderer; built for interactive playback in apps and games. | `hypothesis` | Synthesis of the Rive rows below |
| Lottie | An open JSON format for vector animation, usually exported from After Effects and played by many independent players (SVG, canvas, HTML in the browser; Skottie natively). | `hypothesis` | Synthesis of the Lottie rows below |
| Vello | A family of Rust 2D renderers (CPU, GPU and an experimental compute renderer); a rendering library with no timeline, document format or editor of its own. | `hypothesis` | Synthesis of the Vello rows below |

## Programmatic video frameworks

### Remotion

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Model | The documentation describes the core idea as giving the author a frame number and a blank canvas to which anything can be rendered using React. | `verified` | https://www.remotion.dev/docs/idea (accessed 2026-12-08) |
| Document model | A composition is a React component plus metadata (width, height, `durationInFrames`, `fps`), registered with `<Composition>`; frames are numbered from 0 to `durationInFrames - 1`. | `verified` | https://www.remotion.dev/docs/idea (accessed 2026-12-08) |
| Time | Time is an integer frame number obtained through `useCurrentFrame()`, with the frame rate as composition metadata. | `verified` | https://www.remotion.dev/docs/idea (accessed 2026-12-08) |
| Rendering | Server-side rendering downloads Chrome Headless Shell into `node_modules` the first time a browser is needed. | `verified` | https://www.remotion.dev/docs/miscellaneous/chrome-headless-shell (accessed 2026-12-08) |
| Rendering | `@remotion/renderer` provides the server-side rendering APIs (`renderMedia()`, `renderFrames()`, `renderStill()`, `stitchFramesToVideo()`, `ensureFfmpeg()`) and is used internally by the Remotion CLI and Remotion Lambda. | `verified` | https://www.remotion.dev/docs/renderer (accessed 2026-12-08) |
| Rendering | Client-side rendering through `@remotion/web-renderer` runs in the browser, encodes with WebCodecs through Mediabunny instead of FFmpeg, supports a subset of HTML elements, and is stable from v4.0.491. | `verified` | https://www.remotion.dev/docs/client-side-rendering/ (accessed 2026-12-08) |
| Determinism | Rendering opens multiple browser tabs that share no state, so the documentation asks that a component show the same visual every time it is called for a frame, not rely on render order and not rely on randomness other than Remotion's own `random()`. | `verified` | https://www.remotion.dev/docs/flickering (accessed 2026-12-08) |
| Determinism | Frame purity is a discipline the author has to keep in React code, not a property the framework enforces, so the same project can render differently when a component reads state outside the frame number. | `hypothesis` | Reasoning from the flickering guidance above |
| Determinism | Whether the same Remotion project produces identical pixels across machines or Chrome versions. | `untested` | - |
| Editing | The Studio has a props editor that live-updates a composition's `defaultProps`, with controls inferred from the values or from a Zod schema, and an undo that reverts to the values in code. | `verified` | https://www.remotion.dev/docs/visual-editing (accessed 2026-12-08) |
| Editing | Whether Studio edits are written back into the source files, and how conflicts with concurrent code edits are handled. | `untested` | - |
| License | Remotion is source-available under the Remotion License: free for individuals, for-profit organizations with up to 3 employees and non-profits, with a company license required for larger for-profit organizations. | `verified` | https://github.com/remotion-dev/remotion/blob/main/LICENSE.md (accessed 2026-12-08) |

### HyperFrames

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Identity | HyperFrames is published by HeyGen as an open-source framework, under Apache 2.0, for turning HTML, CSS, JavaScript, media and seekable animations into MP4 videos. | `verified` | https://github.com/heygen-com/hyperframes (accessed 2026-12-08) |
| Document model | A video is an HTML file whose elements carry timing and track data attributes such as `data-composition-id`, `data-start`, `data-duration` and `data-track-index`. | `verified` | https://github.com/heygen-com/hyperframes (accessed 2026-12-08) |
| Animation | Animation comes from seekable libraries through adapters: GSAP, CSS animations, Lottie, Three.js, Anime.js, WAAPI, or a custom frame adapter. | `verified` | https://github.com/heygen-com/hyperframes (accessed 2026-12-08) |
| Rendering | The README states that the renderer seeks each frame in headless Chrome and encodes the result with FFmpeg, and the `@hyperframes/engine` package is described as a seekable page-to-video capture engine using Puppeteer and FFmpeg. | `verified` | https://github.com/heygen-com/hyperframes (accessed 2026-12-08) |
| Requirements | Local use requires Node.js 22.19 or later and FFmpeg. | `verified` | https://github.com/heygen-com/hyperframes (accessed 2026-12-08) |
| Determinism | The README states "same input, same frames, same output" and positions the tool for CI and regression tests. | `verified` | https://github.com/heygen-com/hyperframes (accessed 2026-12-08) |
| Determinism | Whether that holds across machines, GPU drivers, fonts and Chrome versions, and what tolerance (if any) its tests use. | `untested` | - |
| Editing | Editing is by changing HTML, through agent skills, through a CLI that can edit the timeline, and in a browser editor (`hyperframes preview`) described as available and evolving. | `verified` | https://github.com/heygen-com/hyperframes (accessed 2026-12-08) |
| Relation to Remotion | The README says HyperFrames is inspired by Remotion, that both render with headless Chrome and FFmpeg, and that the main difference is the authoring model (plain HTML versus React components). | `verified` | https://github.com/heygen-com/hyperframes (accessed 2026-12-08) |
| Document model | Because the document is a web page with arbitrary scripts, the meaning of a frame is defined by what the browser computes after a seek, not by a schema a tool can check without running the page. | `hypothesis` | Reasoning from the document model and rendering rows above |

### Motion Canvas

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Model | Motion Canvas is a TypeScript library that uses generator functions to program animations, plus an editor that previews them in real time. | `verified` | https://github.com/motion-canvas/motion-canvas (accessed 2026-12-08) |
| Evaluation | Animation flow is expressed with `yield` inside generator functions: the scene is updated between yields and waits whenever the function yields. | `verified` | https://motioncanvas.io/docs/flow (accessed 2026-12-08) |
| Rendering | Rendering writes an image sequence (PNG, JPEG or WebP) using the browser's own capabilities, and the documentation suggests converting it to video with a tool such as FFmpeg. | `verified` | https://motioncanvas.io/docs/rendering (accessed 2026-12-08) |
| Editing | Time events let the editor adjust when an animation starts, to synchronize with a voice-over, instead of hard-coding wait durations in code. | `verified` | https://motioncanvas.io/docs/time-events (accessed 2026-12-08) |
| Scope | The project describes itself as a specialized tool for informative vector animations synchronized with voice-overs, not a replacement for video editing software. | `verified` | https://motioncanvas.io/docs/ (accessed 2026-12-08) |
| License | The repository is MIT licensed. | `verified` | https://github.com/motion-canvas/motion-canvas (accessed 2026-12-08) |
| Time | Because a generator only runs forward, seeking to an arbitrary time presumably means replaying the scene's generators from the start up to that time. | `hypothesis` | Reasoning from the evaluation row above |
| Activity | Whether the project is still actively released. | `untested` | - |

### Manim

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Identity | Manim is an animation engine for explanatory math videos; the Community Edition is a community-maintained fork of 3b1b/manim, the tool behind 3Blue1Brown videos. | `verified` | https://github.com/ManimCommunity/manim (accessed 2026-12-08) |
| Model | A scene is a Python class whose `construct` method adds mobjects and calls `self.play(...)` with animations, and mobjects can carry updater functions, as in the guide's example of a dot that follows a circle. | `verified` | https://docs.manim.community/en/stable/guides/deep_dive.html (accessed 2026-12-08) |
| Rendering | Each `Scene.play()` call runs a render loop that steps through a timeline frame by frame and seals a "partial movie file"; the scene uses either a Cairo renderer or an OpenGL renderer, and its file writer is Manim's interface to libav. | `verified` | https://docs.manim.community/en/stable/guides/deep_dive.html (accessed 2026-12-08) |
| Requirements | The 3b1b version lists FFmpeg, OpenGL and optionally LaTeX as system requirements. | `verified` | https://github.com/3b1b/manim (accessed 2026-12-08) |
| License | Both Manim Community and 3b1b/manim are MIT licensed. | `verified` | https://github.com/ManimCommunity/manim and https://github.com/3b1b/manim (both accessed 2026-12-08) |
| Document model | The project exists only as Python code that mutates scene objects; there is no stored, data-level description of a scene that a tool could edit without executing the program. | `hypothesis` | Reasoning from the model and rendering rows above |
| Determinism | Whether repeated renders of one scene give identical frames. | `untested` | - |

### Rust-native projects from the list

The spec names four projects by name only.
They were located by repository search, and the match between the name in the list and the repository found is itself labeled.

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Rust Motion: identity | The "Rust Motion" in the list is most likely `sjkim1127/rust-motion`, whose README uses that exact name; a second project, `LeadcodeDev/rustmotion`, has a similar name. | `hypothesis` | Repository search for "rust motion" and "rustmotion" on 2026-12-08 |
| Rust Motion: architecture | The README describes a browser-free engine: each frame is built as a typed scene graph, rasterized natively and streamed to FFmpeg, with no Chromium, Puppeteer or Electron. | `verified` | https://github.com/sjkim1127/rust-motion (accessed 2026-12-08) |
| Rust Motion: backends | The CPU rasterizer (`tiny-skia`) is the reference implementation, and a `wgpu` GPU backend is optional and marked experimental. | `verified` | https://github.com/sjkim1127/rust-motion (accessed 2026-12-08) |
| Rust Motion: authoring | Rust, Rhai scripts, Python, a TypeScript API and WebAssembly all produce the same `Scene` IR. | `verified` | https://github.com/sjkim1127/rust-motion (accessed 2026-12-08) |
| Rust Motion: CLI | The CLI has JSON output modes, stable exit codes and `validate`, `inspect` and `doctor` commands. | `verified` | https://github.com/sjkim1127/rust-motion (accessed 2026-12-08) |
| Rust Motion: license | MIT OR Apache-2.0. | `verified` | https://github.com/sjkim1127/rust-motion (accessed 2026-12-08) |
| rustmotion | `LeadcodeDev/rustmotion` is an MIT-licensed CLI that renders motion design videos from JSON scenarios as a single Rust binary, using openh264 and optionally the `ffmpeg` CLI for other codecs. | `verified` | https://github.com/LeadcodeDev/rustmotion (accessed 2026-12-08) |
| Nakkash | Nakkash describes itself as an AI-native engine for programmable motion graphics in which scenes are data, edits are one line, checks answer in numbers and rendering is native with no browser; it imports `.aep` and `.mogrt`, is in early development, and is licensed Apache-2.0 or MIT. | `verified` | https://github.com/lefinehq/nakkash (accessed 2026-12-08) |
| EffectCraft | EffectCraft is a pure-Rust motion graphics and compositing application (layers, keyframes, effects, 3D cameras, render queue) for macOS, Windows, Linux and the browser, with a versioned JSON project file (`.ecproj`), commands exposed through a CLI, a JSON control channel and MCP, pure-Rust codecs with no FFmpeg, and Lottie import and export; it is licensed MIT or Apache-2.0. | `verified` | https://github.com/storytold/effectcraft (accessed 2026-12-08) |
| Dioxuscut | Whether a project called Dioxuscut exists and what it does; repository searches for "dioxuscut" and "dioxus video editor" returned nothing. | `untested` | - |
| Positioning | Browser-free rendering, a data scene description, a CPU reference backend and an agent-oriented CLI are all already present in at least one of these Rust projects, so none of them is by itself a distinguishing feature of Eidorythm. | `hypothesis` | Reasoning from the rows above |

## Animation formats and runtimes

### Rive

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Runtime | `rive-runtime` is Rive's lowest-level C++ runtime: it loads `.riv` files, advances state machines and animations, and draws through an abstract `Renderer` interface. | `verified` | https://github.com/rive-app/rive-runtime (accessed 2026-12-08) |
| Rendering | Its built-in GPU renderer has backends for Metal, Vulkan, D3D11, D3D12 and OpenGL/WebGL, and Rive's Apple, Android, Flutter, Unity, Unreal and web runtimes wrap this library. | `verified` | https://github.com/rive-app/rive-runtime (accessed 2026-12-08) |
| Rendering | Some runtimes can instead draw through a platform renderer such as Canvas2D, Skia or Impeller. | `verified` | https://rive.app/docs/runtimes/choose-a-renderer/overview (accessed 2026-12-08) |
| Scope | Rive describes itself as an engine for games, apps and interactive UI, and files are authored in the Rive editor or written by an agent through the Rive CLI. | `verified` | https://github.com/rive-app/rive-runtime (accessed 2026-12-08) |
| License | The C++ runtime is MIT licensed. | `verified` | https://github.com/rive-app/rive-runtime (accessed 2026-12-08) |
| Document model | `.riv` is a binary playback format and the editor is the main way to change it, so the format is not designed for diffing, review or line-level edits. | `hypothesis` | Reasoning from the runtime and scope rows above |
| Export | Whether Rive offers deterministic offline export of a timeline to a video file. | `untested` | - |

### Lottie

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Format | Lottie is an open, JSON-based format for animated vector graphics, first created in 2015 as an After Effects export format. | `verified` | https://lottie.github.io/ (accessed 2026-12-08) |
| Governance | The Lottie Animation Community, hosted by the Linux Foundation and governed under the Joint Development Foundation, maintains a formal specification with a JSON Schema. | `verified` | https://lottie.github.io/ and https://lottie.github.io/lottie-spec/latest/ (both accessed 2026-12-08) |
| Format | The community site states that IANA recognizes `.lot` as the file extension with the MIME type `video/lottie+json`, and that dotLottie (`.lottie`) is a separate superset format by LottieFiles. | `verified` | https://lottie.github.io/ (accessed 2026-12-08) |
| Authoring | `lottie-web` parses After Effects animations exported with the Bodymovin plugin. | `verified` | https://github.com/airbnb/lottie-web (accessed 2026-12-08) |
| Rendering | `lottie-web` renders with an `svg`, `canvas` or `html` renderer, chosen per animation. | `verified` | https://github.com/airbnb/lottie-web (accessed 2026-12-08) |
| Rendering | Skia ships Skottie, a native player for Lottie animations. | `verified` | https://skia.org/docs/user/modules/skottie/ (accessed 2026-12-08) |
| Determinism | Lottie is a playback format rendered by many independent players, so the same file can look different from player to player. | `hypothesis` | Reasoning from the rendering rows above |
| Editing | Whether there is a standard way to apply structured edits to a Lottie file other than regenerating it from the authoring tool. | `untested` | - |

## Renderers and graphics infrastructure

### Vello

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Identity | Vello is a Linebender project for 2D vector rendering in Rust, licensed Apache-2.0 OR MIT. | `verified` | https://github.com/linebender/vello (accessed 2026-12-08) |
| Renderers | The repository now contains three renderers: `vello_cpu` (CPU only), `vello_gpu` (paths preprocessed on the CPU, rasterization and compositing on the GPU, with WebGL2 and `wgpu` backends) and the original compute-shader renderer `vello`. | `verified` | https://github.com/linebender/vello (accessed 2026-12-08) |
| Maturity | The README calls `vello_cpu` currently the more mature choice, says `vello_gpu` is intended to become the primary GPU renderer, and describes the compute renderer `vello` as experimental, with its source moved under `research/`. | `verified` | https://github.com/linebender/vello (accessed 2026-12-08) |
| Relation to Eidorythm | Eidorythm's GPU backend uses the compute renderer (`vello` 0.12.1) and its CPU reference backend uses `vello_cpu` 0.5.0 (see [ADR 0001](../adr/0001-rendering-stack.md)), so the GPU path sits on the renderer that upstream now labels experimental, and moving it to `vello_gpu` is a likely future decision. | `hypothesis` | Reasoning from the maturity row above and ADR 0001 |
| Scope | Vello is a rendering library only, with no timeline, document format or animation model. | `hypothesis` | Reasoning from the README's description of its contents |

### Skia, wgpu and Bevy

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Skia | Skia is an open-source 2D graphics library, BSD licensed, that serves as the graphics engine for Google Chrome and ChromeOS, Android and Flutter. | `verified` | https://skia.org/about/ (accessed 2026-12-08) |
| Skia | Because Chrome draws with Skia, browser-based video frameworks also rasterize through Skia, wrapped in a full page layout and script engine. | `hypothesis` | Reasoning from the Skia row above and the Remotion and HyperFrames rendering rows |
| wgpu | `wgpu` is a pure-Rust graphics API based on the WebGPU standard that runs natively on Vulkan, Metal, D3D12 and OpenGL and on WebGL2 and WebGPU under WebAssembly, and is the core of the WebGPU integration in Firefox, Servo and Deno. | `verified` | https://github.com/gfx-rs/wgpu (accessed 2026-12-08) |
| Bevy | Bevy is a data-driven game engine in Rust, dual licensed MIT or Apache-2.0, which describes itself as early-stage with a breaking release roughly every three months. | `verified` | https://github.com/bevyengine/bevy (accessed 2026-12-08) |
| Bevy | A game engine is built around a real-time loop driven by wall-clock time, which does not match offline rendering of exact frame times. | `hypothesis` | Reasoning from Bevy's description as a game engine |

## Media infrastructure

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| FFmpeg | FFmpeg is licensed under the LGPL 2.1 or later, and becomes GPL 2 or later as a whole when its optional GPL parts are used. | `verified` | https://ffmpeg.org/legal.html (accessed 2026-12-08) |
| FFmpeg | Running FFmpeg as a separate process, as Eidorythm does, keeps its license terms apart from the license of the calling binary, which linking it as a library would not. | `hypothesis` | Reasoning from the license row above |
| GStreamer | GStreamer is a framework for streaming media applications built around a pipeline of plugins. | `verified` | https://gstreamer.freedesktop.org/documentation/application-development/introduction/gstreamer.html (accessed 2026-12-08) |
| OpenTimelineIO | OpenTimelineIO is an interchange format and API for editorial cut information (the order and length of cuts and references to external media), not a container for media, with a core library in C++. | `verified` | https://github.com/AcademySoftwareFoundation/OpenTimelineIO (accessed 2026-12-08) |
| OpenTimelineIO | The project describes itself as mature and natively supported by most non-linear editing applications. | `verified` | https://github.com/AcademySoftwareFoundation/OpenTimelineIO (accessed 2026-12-08) |
| OpenTimelineIO | OTIO describes clips and cuts, not the per-frame contents of a motion graphic, so it is a candidate interchange target for an Eidorythm timeline rather than a replacement for its IR. | `hypothesis` | Reasoning from the rows above |
| OpenUSD | USD interchanges and composes 3D scenes from many assets through composition arcs, with non-destructive editing as overrides and a runtime that resolves the composed scene on a Stage. | `verified` | https://openusd.org/release/intro.html (accessed 2026-12-08) |
| Blender | Blender is a free and open-source 3D creation suite covering modeling, rigging, animation, simulation, rendering, compositing, motion tracking and video editing. | `verified` | https://projects.blender.org/blender/blender/raw/branch/main/README.md (accessed 2026-12-08) |
| Blender | Blender's license. | `untested` | - |
| Synfig | Synfig Studio is free and open-source 2D vector and bitmap animation software for Windows, Linux and macOS. | `verified` | https://github.com/synfig/synfig (accessed 2026-12-08) |

## Research and adjacent ideas

| Aspect | Finding | Label | Source |
| --- | --- | --- | --- |
| Typst | Typst is a markup-based typesetting system, Apache-2.0 licensed, that requires every language feature to support incremental compilation and builds on the `comemo` incremental compilation system. | `verified` | https://github.com/typst/typst (accessed 2026-12-08) |
| Sketch-n-Sketch | Sketch-n-Sketch is a direct manipulation programming system for HTML and SVG that combines output-directed programming (inferring program transformations from edits to the output), bidirectional programming (inferring small program changes by running the program in reverse) and structured text editing. | `verified` | https://ravichugh.github.io/sketch-n-sketch/ (accessed 2026-12-08) |
| Bidirectional transformations | A bidirectional transformation maintains consistency between multiple information sources, updating the others when one is edited. | `verified` | https://www.cs.ox.ac.uk/projects/tlcbx/ (accessed 2026-12-08) |
| Incremental computation | Salsa is a generic framework for on-demand, incrementalized computation in Rust, inspired by Adapton, Glimmer and the rustc query system. | `verified` | https://github.com/salsa-rs/salsa (accessed 2026-12-08) |
| Incremental computation | Adapton offers a language-based semantics for general-purpose incremental computation, with demand-driven change propagation and nominal memoization. | `verified` | https://docs.rs/adapton/latest/adapton/ (accessed 2026-12-08) |
| Declarative animation | The Web Animations API times changes to the presentation of a web page by combining a Timing Model and an Animation Model. | `verified` | https://developer.mozilla.org/en-US/docs/Web/API/Web_Animations_API (accessed 2026-12-08) |
| Declarative animation | SMIL 3.0, the Synchronized Multimedia Integration Language, is a W3C Recommendation of 1 December 2008. | `verified` | https://www.w3.org/TR/SMIL3/ (accessed 2026-12-08) |
| Editing | Typed edit operations over a document with stable identifiers are a far simpler problem than Sketch-n-Sketch's inference of program changes from output edits, and could later be the target that such inference produces. | `hypothesis` | Reasoning from the Sketch-n-Sketch row and Eidorythm's editing model |

## Architectural gaps Eidorythm addresses

This section names the places where the systems above leave room, and what Eidorythm does there today.
The statements about Eidorythm describe implemented behavior documented in [MEDIA_IR.md](../MEDIA_IR.md), [TEMPORAL_MODEL.md](../TEMPORAL_MODEL.md), [RENDERING.md](../RENDERING.md) and [EDITING_MODEL.md](../EDITING_MODEL.md).
Whether each is a gap in the field is our judgment, so most bullets are hypotheses, and the overlap with existing projects is stated with each one.

- `hypothesis`: Browser-based frameworks define a frame as whatever a browser computes after a seek, so determinism is a discipline of the author's code; Eidorythm instead evaluates a frame from a stored project by a pure function of the project and an exact time, with no script execution, and its tests check that rendering and export are deterministic.
- `hypothesis`: Exact time is rare in this space: Remotion addresses time as integer frames at a composition frame rate, and the generator-based and imperative systems advance through time step by step; Eidorythm stores every time as an exact rational string (for example `"30000/1001"`), so seeking, nesting and frame rates such as 29.97 do not accumulate rounding.
- `untested`: Whether Rust Motion, Nakkash, rustmotion or EffectCraft represent time exactly or as floating point numbers.
- `hypothesis`: Most systems above store a project either as code (Remotion, HyperFrames, Motion Canvas, Manim) or as a format built for playback (`.riv`, Lottie); Eidorythm's `.eido` file is a versioned, schema-checked, canonical JSON document that a tool can validate, diff and edit without executing anything.
- `hypothesis`: That stored-data model is not unique, since rustmotion, Nakkash and EffectCraft also keep scenes or projects as JSON, so the distinguishing part is the combination with exact time, the validation rules and the editing model, not JSON storage itself.
- `hypothesis`: Agent-facing edits in the browser-based systems are text edits to source files; Eidorythm exposes typed edit operations that address nodes by stable id, apply as an atomic batch, bump a revision that detects conflicting writers, can be undone and redone, and are described by a JSON Schema.
- `untested`: How Nakkash's "one-line edits" and EffectCraft's command channel compare with Eidorythm's edit operations in atomicity, conflict detection and undo.
- `hypothesis`: Rendering with no browser and no window lets one binary render offscreen on a headless machine, with a CPU backend as the correctness oracle and a GPU backend checked against it within a documented tolerance; Rust Motion follows the same reference-CPU pattern, so this is shared ground, not a unique gap.
- `hypothesis`: Eidorythm states its reproducibility claim narrowly (deterministic evaluation, pixels within a documented tolerance per backend, no cross-platform bitwise identity), which is a smaller and checkable claim than "same input, same output" without a stated tolerance.
- `hypothesis`: Lottie and Rive solve interactive playback inside apps and OpenTimelineIO solves editorial interchange; none of them targets offline, frame-exact rendering of a programmatically generated motion graphic, which is the job Eidorythm is built for.
- `untested`: Whether any of these differences matters to users enough to choose Eidorythm; that needs real users and is outside the scope of this document.
