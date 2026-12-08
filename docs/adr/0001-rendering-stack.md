# ADR 0001: Rendering stack

- Status: Accepted
- Date: 2026-12-08

## Context

Eidorythm renders frames offscreen, never in a window.
The primary backend is Vello on wgpu, and a CPU reference backend serves as the correctness oracle and as the fallback when no GPU adapter exists.
Text is shaped by Parley from a bundled font so output does not depend on the fonts installed on a machine.
The toolchain is stable Rust 1.94.1 (`rust-version = "1.94"` in the workspace).

The Linebender crates share vocabulary types (`peniko` for colors, brushes and images, `kurbo` for geometry, `linebender_resource_handle` for font blobs).
If the renderers and the shaper resolve to different releases of those crates, the same value has two incompatible types and the backends drift apart.
So the versions must resolve to one lineage, and they were checked against crates.io on 2026-12-08 rather than taken from memory.

## Decision

### Resolved versions

Every version below is the one recorded in `Cargo.lock`.
Licenses are the SPDX expressions published on crates.io for exactly that version.

| Crate | Version | License (SPDX) | MSRV | Role |
| --- | --- | --- | --- | --- |
| `wgpu` | 30.0.2 | MIT OR Apache-2.0 | 1.87.0 | GPU API under Vello (feature `gpu`) |
| `vello` | 0.12.1 | Apache-2.0 OR MIT | 1.89 | GPU renderer (feature `gpu`) |
| `vello_cpu` | 0.5.0 | Apache-2.0 OR MIT | 1.89 | CPU reference renderer |
| `parley` | 0.13.0 | Apache-2.0 OR MIT | 1.88 | Text shaping and layout |
| `peniko` | 0.6.1 | Apache-2.0 OR MIT | 1.85 | Colors, image paints, font handle |
| `kurbo` | 0.13.1 | Apache-2.0 OR MIT | 1.85 | Geometry and paths |
| `png` | 0.18.1 | MIT OR Apache-2.0 | 1.73 | PNG encoding |
| `proptest` | 1.12.0 | MIT OR Apache-2.0 | 1.88 | Property tests (dev-dependency of `eidorythm-time`) |
| `pollster` | 1.0.3 | MIT OR Apache-2.0 | 1.69 | Blocks on wgpu futures in the GPU backend (feature `gpu`) |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | 1.71 | JSON output of the `probe` and `png_diff` examples (dev-dependency of `eidorythm-render`) |

The versions are declared once, in `[workspace.dependencies]` of the root `Cargo.toml`.

### Why these and not the newest releases

On 2026-12-08 the newest releases on crates.io were `wgpu` 31.0.1 and `parley` 0.14.0.
Neither is usable here:

- `vello` 0.12.1 depends on `wgpu ^30.0.0`, so the newest compatible `wgpu` is 30.0.2.
  Taking `wgpu` 31 would put two `wgpu` versions in the graph and the GPU backend could not hand its device to Vello.
- `parley` 0.14.0 declares `rust-version = 1.96`, newer than the stable 1.94.1 toolchain.
  `parley` 0.13.0 is the newest release that builds on it.

### One lineage

`cargo tree --workspace -d -e normal` shows exactly one version of each crate the backends exchange values through:

- `wgpu` 30.0.2, used by both `vello` and `eidorythm-render`.
- `peniko` 0.6.1, used by `vello`, `vello_cpu` (through `vello_common` and `glifo`) and `eidorythm-render`.
- `kurbo` 0.13.1, used by `peniko`, `vello_cpu` and `eidorythm-render`.
- `linebender_resource_handle` 0.1.1, whose `FontData` and `Blob` are the font handle of `parley`, `peniko`, `vello` and `vello_cpu` alike.

The duplicates that `cargo tree -d` does report are:

- `skrifa` 0.49.0 and 0.50.0, and with them `read-fonts` 0.46.0 and 0.47.0: `parley` 0.13 reads fonts with the older release, `vello` and `vello_cpu` with the newer.
  No `skrifa` type crosses between them: the shaper hands the renderers glyph ids, positions and the shared font blob, all of which are defined by the font file itself.
  The duplicate disappears once the toolchain allows `parley` 0.14.
- `miniz_oxide` 0.8.9 and 0.9.1, both inside `png`'s compression stack.
- `syn` 2 and 3, proc-macro build dependencies only.

### Feature gating

`eidorythm-render` has a `gpu` feature, enabled by default for the crate on its own, which is the only thing that enables the optional `vello`, `wgpu` and `pollster` dependencies.
`cargo tree -p eidorythm-render --no-default-features -e normal` contains no `wgpu` and no `vello` crate; only `vello_cpu` and its `vello_common` remain.

Within the workspace the GPU backend is opt-in at every step:

- The workspace dependencies on `eidorythm-render` and `eidorythm-sdk` in the root `Cargo.toml` are declared with `default-features = false`, so a workspace crate gets the GPU backend only when it asks for it.
- `eidorythm-sdk` has a `gpu` feature, off by default, which enables `eidorythm-render/gpu`.
- `eidorythm-cli` has a `gpu` feature, on by default, which enables `eidorythm-sdk/gpu`, so a plain `cargo build -p eidorythm-cli` includes the GPU backend.

`cargo build -p eidorythm-cli --no-default-features` builds a CPU-only binary, and `cargo tree -p eidorythm-cli --no-default-features -e normal` lists no `wgpu` and no `vello` crate; only `vello_cpu` and `vello_common` remain.
In that build `--backend auto` renders on the CPU and `--backend gpu` is `backend_unavailable` with a message that names the `gpu` feature.
Neither backend creates a window or a surface, and no window-creating crate such as `winit` is in the graph.

`vello_cpu` is built without default features, with `std`, `text` and `u8_pipeline` only: the crate encodes PNGs itself and renders single-threaded.
`parley` is built without its `system` feature, so no system font backend is even compiled in.

### CPU backend: `vello_cpu`

The CPU reference backend is `vello_cpu` 0.5.0.

Reasons:

- It is current and maintained in the same repository as `vello`, and resolves to the same `peniko`, `kurbo` and font handle, so both backends consume the draw list through the same conversion code (`Color::to_peniko`, `Rect::to_kurbo`, and one function each for rounded-rectangle, ellipse and clip outlines).
- It shares Vello's model: premultiplied compositing, source-over, isolated clip layers and the same image sampler options, so differences between the backends come down to rasterization, not semantics.
- It renders glyph runs directly from the shared font handle (`glyph_run`), so the glyphs Parley shaped reach both backends unchanged, with no outline extraction code of our own.
- It forbids `unsafe` code and is licensed Apache-2.0 OR MIT, like the rest of the stack.

Why not `tiny-skia` (0.12.0, BSD-3-Clause):

- It has no text support, so it would need a separate outline extraction path through `skrifa` and its own glyph cache.
- Its geometry, paint and transform types are its own, so every draw command would need a second conversion that could drift from the GPU one.
- It shares no type with `vello`, so nothing in the type system keeps the two backends describing the same scene.

The fallback to `tiny-skia` was not needed: `vello_cpu` works with the resolved lineage.

### Text

Text is shaped by Parley from Inter 4.1 Regular, bundled as `fixtures/fonts/Inter-Regular.ttf` and embedded with `include_bytes!`.
The shaper's font collection is created with `system_fonts: false` and holds only the bundled font.
A line is laid out once, and its glyph runs become `DrawCommand::GlyphRun`s with absolute positions, font size and normalized variation coordinates; every backend draws those same runs.
The static Inter Regular instance is bundled rather than the variable font, so no variation coordinates are needed and both backends render the same instance by construction.
Glyphs are drawn unhinted on both backends, which is Vello's default on the GPU.

Font source:

- Release: Inter 4.1, <https://github.com/rsms/inter/releases/tag/v4.1>.
- Archive: <https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip>, SHA-256 `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e`.
- Font: `extras/ttf/Inter-Regular.ttf` from the archive, SHA-256 `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82`.
- License: SIL Open Font License 1.1, the archive's `LICENSE.txt` copied verbatim as `fixtures/fonts/Inter-LICENSE.txt`.

### Conventions

- Origin top-left, `y` down, pixel units.
- Input colors are straight-alpha 8-bit sRGB; compositing is premultiplied; output images are straight-alpha 8-bit sRGB RGBA.
- Source-over is the only blend mode.
- The probe scene has an opaque background, so the conversion from premultiplied to straight alpha cannot cause differences between backends.

### GPU backend

`GpuRenderer` requests a wgpu adapter with no compatible surface, opens a device, and starts a `vello::Renderer` with area antialiasing only.
It never creates a window, a surface or an event loop.
When no adapter exists, or the adapter cannot open a device, `GpuRenderer::new` returns `RenderError::NoAdapter` instead of panicking.
wgpu's default handler for uncaptured device errors panics, so the backend installs its own, collects those errors and returns them as `RenderError::Backend`.

A render translates the draw list into a `vello::Scene` through the same conversions the CPU backend uses: fills for shapes, a clip layer per `PushClip`, `draw_glyphs` with the shared font handle, size and normalized coordinates, and an image brush with the same paint transform and sampler.
Vello draws into an `Rgba8Unorm` texture with `STORAGE_BINDING`, `COPY_SRC` and `TEXTURE_BINDING` usages, on a transparent base color, like the CPU canvas.
The texture is copied into a buffer with rows padded to 256 bytes, the buffer is mapped and the padding is stripped.
Vello's last stage divides color by alpha before storing it, so the bytes read back are already straight-alpha sRGB, the encoding the CPU backend returns.
`adapter_info()` reports the adapter name, graphics API and device type straight from wgpu's `AdapterInfo`.

### Canvas size limit

Every renderer accepts 1 to 8192 pixels per side (`MAX_DIMENSION`) and at most 16777216 pixels in total (`MAX_PIXELS`, 4096 by 4096).
The total limit comes from Vello 0.12.1, which sizes its per-tile command list buffer at a fixed 2^23 words and reserves 64 words of it for every 16 by 16 pixel tile.
Above 2^17 tiles (about 33.5 million pixels) those reserved slots run past the end of the buffer, Vello reads garbage commands, and the GPU submission never completes.
On this machine, 6144 by 6144 and 8192 by 8192 hung that way, while 8192 by 4096, exactly 2^17 tiles, completed.
A hung submission cannot be cancelled: the process stays blocked even after a timeout, because dropping the wgpu device waits for the GPU, and later GPU work on the machine queues behind it.
So the limit has to stop such a canvas before it is submitted, and it applies to the CPU backend too, so a draw list that renders on one backend renders on the other.
At 16777216 pixels the reserved slots take about half of the buffer, and the other half stays free for tiles that need more commands; a compile-time assertion in the GPU backend checks this against Vello's constants.
The GPU backend also checks the device's texture and buffer limits before rendering, reports device errors before reading back, and gives up waiting for the GPU after 60 seconds with `RenderError::Backend`.

## CPU versus GPU tolerance

The thresholds are the constants in `eidorythm_render::tolerance`, which both the probe and the `cpu_gpu_within_tolerance` test apply:

| Measure | Threshold | Constant |
| --- | --- | --- |
| Largest difference of any channel of any pixel | 72 | `MAX_CHANNEL_DIFF_TOLERANCE` |
| Mean difference over every channel of every pixel | 0.15 | `MEAN_CHANNEL_DIFF_TOLERANCE` |

An image pair is within tolerance when both measures are at or below their thresholds.

### Measurements

Measured with the probe on an Apple M5 (Metal, integrated GPU) on 2026-12-08:

| Size | Max channel diff | Mean channel diff |
| --- | --- | --- |
| 800x600 | 55 | 0.0459 |
| 320x240 | 50 | 0.0720 |
| 640x480 | 43 | 0.0431 |
| 1024x768 | 55 | 0.0422 |
| 1920x1080 | 59 | 0.0315 |
| 100x75 | 12 | 0.0825 |
| 4096x4096 | 71 | 0.0222 |

Repeated runs give identical numbers.
4096x4096 is the largest canvas the size limits accept.
The opt-in `cpu_gpu_within_tolerance_at_size_limit` test compares it, run on its own with `cargo test -p eidorythm-render --test gpu_compare -- --ignored cpu_gpu_within_tolerance_at_size_limit`.
It is not part of the default `cargo test --workspace`, because it fills half of Vello's command buffer and a GPU hang there cannot be cancelled.
Its maximum of 71 leaves a margin of only 1 below the threshold; the maximum tends to grow with the canvas size, so it is the measure most likely to need revisiting.
At 800x600, 36342 of 480000 pixels differ at all, and 34057 of those by exactly 1.

### Whole-project measurements

Whole projects go through evaluation, asset loading and `lower` once and the same draw list is rendered on both backends.
Measured on the same Apple M5 (Metal, integrated GPU) on 2026-12-08.

The flagship frame at 2.5 s, rendered at 1920x1080 by `frame --backend cpu` and `frame --backend gpu` and compared with the `png_diff` example:

| Case | Size | Max channel diff | Mean channel diff |
| --- | --- | --- | --- |
| `flagship.eido` at 5/2 s | 1920x1080 | 58 | 0.02799 |

The cases of the opt-in `project_cpu_gpu_` tests (`cargo test -p eidorythm-render --test gpu_compare -- --ignored project_cpu_gpu`), with the means as the run printed them:

| Case | Size | Max channel diff | Mean channel diff |
| --- | --- | --- | --- |
| `shapes` at 1/2 s | 192x128 | 61 | 0.05609 |
| `stroke` at 1/2 s | 192x128 | 85 | 0.13643 |
| `clip` at 1/2 s | 192x128 | 41 | 0.03525 |
| `opacity` at 1/2 s | 192x112 | 9 | 0.06036 |
| `layer_order` at 1/2 s | 128x128 | 42 | 0.07307 |
| `transform` at 1/2 s | 192x128 | 31 | 0.04397 |
| `text` at 1/2 s | 224x96 | 38 | 0.03375 |
| `text_style` at 1/2 s | 256x112 | 55 | 0.04109 |
| `image` at 1/2 s | 160x96 | 3 | 0.24650 |
| `flagship.eido` at 1 s | 960x540 | 49 | 0.02361 |
| `flagship.eido` at 5/2 s | 960x540 | 47 | 0.02366 |
| `flagship.eido` at 9/2 s | 960x540 | 51 | 0.01172 |
| `flagship.eido` at 17/2 s | 960x540 | 88 | 0.00677 |

The 1920x1080 flagship frame is within both thresholds.
Three cases of the `project_cpu_gpu_` run are not:

- `stroke` and the flagship at 17/2 s exceed the maximum of 72, with 85 and 88, while their means stay below the threshold, so the excess is confined to few pixels.
- `image` exceeds the mean of 0.15 with 0.24650, while no channel differs by more than 3: small differences spread over the three bilinearly sampled images, which cover almost half of the canvas.

The `project_cpu_gpu_` tests assert the tolerance for every case, so these thresholds, or how these cases are compared, have to be revisited for whole projects.

### Why the backends differ

- Edge antialiasing: the two rasterizers compute the coverage of pixels crossed by an outline differently.
  Where a curve runs almost parallel to a pixel row, such as the top and bottom of the ellipses and the corners of the rounded rectangles and of the clip, coverage can differ by a fifth of a pixel.
  These few hundred pixels per shape produce the largest differences, up to 55 on glyph and shape edges at 800x600.
- Coverage and color quantization: `vello_cpu` runs its `u8` pipeline, which rounds coverage and premultiplied color to 8 bits at each step, while Vello on the GPU computes in 32-bit floats and rounds once.
  This moves interior pixels of the semi-transparent overlap and the bilinearly sampled image by 1, at most 2, and accounts for most differing pixels.
- Nothing else differs: both backends draw the same outlines, the same glyph runs, the same colors in sRGB and the same image sampling, so interiors of opaque shapes are identical.

### Why these thresholds

The mean is the primary signal.
The threshold of 0.15 is about twice the largest mean measured, at 320x240.
A real defect moves the mean far more: a missing or misplaced item of about 30x30 pixels in a clearly wrong color already pushes the mean of an 800x600 image past 0.15, and a missing line of text or a wrong fill color pushes it past 1.
The maximum of 72 is about 30% above the 55 measured at the probe sizes and above the 59 measured at 1920x1080, and stays far below 255, so a pixel that is wrong outright, not merely antialiased differently, still fails.

## Probe command

The probe is a Cargo example, not a CLI subcommand:

```sh
cargo run -p eidorythm-render --example probe -- --out-dir <dir> --width 800 --height 600
```

Options:

- `--out-dir <dir>`: where `cpu.png` and `gpu.png` are written; created if missing; defaults to `target/probe`.
- `--width <px>` and `--height <px>`: canvas size, 1 to 8192 each and at most 16777216 pixels (4096 by 4096) in total; default 800 by 600.
- `--force-no-gpu`: skip the GPU backend as if no adapter existed.

It renders `probe_draw_list` on the CPU backend and writes `cpu.png`, then renders it on the GPU backend and writes `gpu.png`.
It prints exactly one JSON document on stdout; every other message goes to stderr.
The schema is fixed:

```text
{
  "width": u32,
  "height": u32,
  "cpu": {"backend": "vello_cpu", "path": "<dir>/cpu.png"},
  "gpu": {"available": true, "backend": "vello", "path": "<dir>/gpu.png",
          "adapter": {"name": str, "backend": "Metal", "device_type": str}}
      or {"available": false, "reason": str},
  "diff": null
      or {"max_channel_diff": 0-255, "mean_channel_diff": float,
          "tolerance": {"max_channel_diff": int, "mean_channel_diff": float},
          "within_tolerance": bool}
}
```

`gpu.adapter.backend` is the graphics API wgpu reports, `Metal` on macOS.

### Fallback

Without a usable GPU the probe still renders and writes `cpu.png`, writes no `gpu.png` and removes one left by an earlier run, reports `"available": false` with a reason, sets `diff` to null, prints a line starting with `GPU unavailable:` on stderr and exits 0.
The reason contains `feature` when the example was built without the `gpu` feature (`--no-default-features`), `forced` with `--force-no-gpu`, and `adapter` when no adapter exists or it cannot open a device.

### Exit codes

- 0: success, including the CPU-only fallback.
- 1: a render, comparison or file write failed, or the images differ by more than the tolerance; in the last case the JSON is still printed with `within_tolerance` false.
- 2: bad arguments.

## Consequences

- Upgrading any crate in the table means re-running `cargo tree -d` and keeping `wgpu`, `peniko`, `kurbo` and the font handle on one version each.
- Moving to `parley` 0.14 requires a toolchain of Rust 1.96 or newer, and removes the duplicate `skrifa`.
- A build without the `gpu` feature carries no GPU dependency and still renders every draw command on the CPU.
- The tolerance was measured on one machine; other GPUs or a change to either rasterizer may need it re-measured with the probe, and the constants and this record change together.
