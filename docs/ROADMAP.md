# Roadmap

This document records what the milestones so far delivered and what comes next, in priority order.
Every item carries one status:

- `implemented`: built, tested and usable today.
- `experimental`: built and tested in a narrow setting, with known gaps in where it has been checked.
- `planned`: intended, not built.
- `unsupported`: not built and not available; using it is not possible today.

The long-term direction behind these items is in [VISION.md](VISION.md).

## Delivered

| Milestone | What it delivered | Status |
| --- | --- | --- |
| M1 | The workspace, exact rational time (`eidorythm-time`), the backend-independent draw list, the CPU backend on `vello_cpu`, the offscreen GPU backend on Vello and wgpu, the CPU-versus-GPU probe and tolerance, and the canvas size limit that keeps the GPU from hanging. | `implemented` |
| M2 | The `.eido` Media IR (`eidorythm-scene`): strict loading, semantic validation, resource limits, canonical saving and the JSON Schema; the `eidorythm` tool with `init`, `validate`, `inspect`, `tree` and `schema`. | `implemented` |
| M3 | Pure evaluation of a composition at an exact time (`eidorythm-eval`), with easing, offsets, repetition, visibility intervals and nested compositions; `inspect --time`. | `implemented` |
| M4 | Paths, strokes, transforms and opacity in the renderer, lowering evaluated scenes to draw lists with loaded assets, golden-image tests per primitive, and the `frame` command. | `implemented` |
| M5 | The ten second, 1920 by 1080 flagship project, with text weights and letter spacing and Inter SemiBold bundled. | `implemented` |
| M6 | The SDK crate (`eidorythm-sdk`), backend selection with `--backend` (`auto`, `gpu` or `cpu`), `render` to PNG sequences and H.264 MP4 through `ffmpeg`, `doctor`, the `png_diff` example and opt-in whole-project CPU-versus-GPU tests, and the GPU backend drawing the same geometry and image pixels as the CPU backend. | `implemented` |
| M7 | Project revisions and structured editing (`eidorythm-edit`): eleven typed operations, atomic batches, undo and redo, structured diff; `patch`, `diff` and `schema --edits`; the SDK builder, inspection and edit helpers; Demos A to E. | `implemented` |
| M8 | The flagship's outgoing fades reaching 0 on their last visible frame, a readable Demo E variant 3 and a labeled y scale in Demo C, each with a regression test; the `benchmark` command and Criterion benchmarks with a recorded run; CI for macOS and Linux; the research survey, ADRs 0002 to 0005 and this documentation set. | `implemented` |

## Current capabilities

| Capability | Status | Notes |
| --- | --- | --- |
| Loading, validating and canonically saving `.eido` projects | `implemented` | [MEDIA_IR.md](MEDIA_IR.md) |
| Exact time, keyframes, easing, offsets, repetition, visibility, nested compositions | `implemented` | [TEMPORAL_MODEL.md](TEMPORAL_MODEL.md) |
| CPU rendering on `vello_cpu` | `implemented` | Byte-identical output on the same machine; goldens within a documented tolerance on other machines. |
| GPU rendering on Vello and wgpu | `experimental` | Measured within tolerance of the CPU on one machine (Apple M5, Metal); not tested on Linux or other GPUs. |
| PNG frames and PNG sequences | `implemented` | [RENDERING.md](RENDERING.md) |
| MP4 export | `implemented` | H.264 through a user-installed `ffmpeg`; fixed encoder settings, no audio ([ADR 0003](adr/0003-mp4-export-through-ffmpeg.md)). |
| Structured editing, revisions, undo and redo, diff | `implemented` | [EDITING_MODEL.md](EDITING_MODEL.md); undo history in memory only. |
| Rust SDK and the `eidorythm` command-line tool | `implemented` | Every command has a JSON output. |
| `eidorythm benchmark` and `cargo bench` | `implemented` | CPU by default; the GPU sample is opt-in and small ([ADR 0005](adr/0005-benchmark-methodology.md)). |
| macOS on Apple Silicon | `implemented` | Where everything is developed and tested. |
| Linux | `experimental` | The CPU build, clippy and every test pass in a Linux container, and CI is configured for Ubuntu; GPU rendering on Linux is untested. |
| Canvases up to 8192 per side and 16777216 pixels | `implemented` | Larger canvases are refused on both backends ([ADR 0002](adr/0002-canvas-size-limit-and-gpu-safety.md)). |

## Next steps

In priority order.
Each is `planned`; none is built.

| Priority | Step | Status | Why |
| --- | --- | --- | --- |
| 1 | Run the CI workflow on hosted macOS and Ubuntu runners and keep it green. | `planned` | The workflow exists and its commands pass locally and in a Linux container, but it has not run on GitHub's runners yet. |
| 2 | Measure the GPU backend against the CPU on Linux and on more GPUs, within the size limits, and re-check the tolerance. | `planned` | The tolerance was measured on one machine only. |
| 3 | Incremental evaluation and rendering: invalidate only what an edit changed, and cache shaped text and decoded assets across frames. | `planned` | Today every edit re-evaluates and re-renders a whole frame; `benchmark` reports that cost as `incremental_edit`. |
| 4 | Parallel frame rendering for exports, keeping memory bounded. | `planned` | Exports render one frame at a time today. |
| 5 | Richer media: gradients, masks, blend modes, multi-line text with wrapping. | `planned` | The node kinds cover shapes, single-line text and images only. |
| 6 | Video and audio assets, and an audio track in MP4 output. | `planned` | Exports are video only. |
| 7 | A minimal visual inspector or editor on top of the edit operations. | `planned` | Editing is by code, JSON batches and the CLI today. |
| 8 | An agent integration layer, such as an MCP server over inspection, validation, editing and rendering. | `planned` | The CLI's JSON output already serves agents. |
| 9 | Embedding interfaces: a C ABI or UniFFI bindings, and WebAssembly with WebGPU. | `planned` | Needed before any mobile or browser target. |
| 10 | Provenance and source-aware editing research. | `planned` | Kept apart from the correctness of the runtime. |

## Not built

These are `unsupported` today, and none of them should be read as working:

- Demo F, the same project running on desktop, mobile, browser and server.
- Windows, iOS and WebAssembly targets; no build for them is made or tested.
- Audio, and video assets inside a project.
- A visual editor, studio or playground application.
- FFI or WASM bindings.
- Gradients, masks, blend modes other than source-over, shadows, blur and shader effects.
- Multi-line text, text wrapping and system font discovery.
- Canvases larger than 8192 pixels per side or 16777216 pixels in total.
- Persistent undo history and merging of concurrent edits.
- Hardware video encoding, other codecs and containers, and alpha in video output.
- Benchmarks of, or comparisons with, other systems.
