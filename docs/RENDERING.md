# Rendering

This document fixes how an evaluated scene becomes pixels.
A frame is made in four steps: the project is evaluated at an exact time (`eidorythm_eval::evaluate`), the image and font files the scene uses are loaded (`load_assets`), the scene is lowered to a backend-independent draw list (`lower`), and a renderer turns the list into an RGBA image.
Every rule below holds for every backend; where a rule belongs to one step, that step is named.

## Coordinates

The origin is the top-left corner of the canvas.
`x` grows to the right and `y` grows downward.
Coordinates, sizes, stroke widths, font sizes and clip rectangles are in pixels of the composition's canvas.
A pixel `(x, y)` covers the square from `(x, y)` to `(x + 1, y + 1)`, so a shape edge on an integer coordinate falls between two pixels.

## Color pipeline

Colors in the project file and in the evaluated scene are sRGB with straight (not premultiplied) alpha, as `f64` channels from 0 to 1.
Lowering converts each channel to 8 bits: the value is clamped to 0 to 1, multiplied by 255 and rounded to the nearest integer, with halves rounded away from zero, so 0.5 becomes 128.
No gamma conversion happens anywhere: sRGB values are used as they are.
Renderers composite on premultiplied values.
Source-over is the only blend mode.
The canvas starts fully transparent, so a pixel where nothing is drawn is `(0, 0, 0, 0)` in the output.
The output image, and every PNG written from it, is 8-bit sRGB RGBA with straight alpha.

## Draw order

Nodes are drawn in the order of the evaluated scene, which is the depth-first order of the project file: a node first, then its children, then its next sibling.
A later node covers an earlier one.
The children of a `group` or an instanced `composition` are drawn where the group stands in that order, so they cover nodes before the group and are covered by nodes after it.

## Visibility

A node is drawn only when it is visible at the evaluated time.
A node with an empty `visibility` list is always visible; otherwise it is visible only inside one of its intervals, measured on its parent's timeline.
A hidden node draws nothing, pushes no clip, and hides all of its descendants.
A node whose accumulated opacity is 0 draws nothing in the same way.

## Opacity

The opacity of a node is the product of its own opacity and the opacities of all its ancestors, clamped to 0 to 1.
Opacity applies to each drawn item on its own: the alpha of a fill, stroke or glyph color is multiplied by the opacity and rounded once to 8 bits, and every pixel of an image has its alpha multiplied by it.
There is no isolated group layer.
So where two children of a half-opaque group overlap, both are visible in the overlap and the overlap is darker than either child alone, instead of the group fading as one flat picture.
Likewise, where the stroke of a half-opaque shape overlaps its own fill (the inner half of the stroke), the stroke blends over the fill.
The `opacity` golden shows both effects.

## Clipping

A clip is a rectangle, or a rounded rectangle when its `corner_radius` is positive, in the node's local coordinates.
The node's world transform (including the output scale, see below) applies to it, so the clip of a rotated node is rotated too.
The clip of a `group` or `composition` node confines that node's descendants: it stays active for every following node that is deeper in the tree, and ends at the first node that is not.
The clip of any other node confines only that node's own fill, stroke, glyphs or image.
Nested clips intersect.
Clip edges are antialiased.

## Shapes and strokes

A `rect`, `rounded_rect` or `ellipse` occupies the box from its local origin to its `size`.
A rounded rectangle's corner radius is clamped to half the shorter side.
A `path` uses the points of its commands in local coordinates.
Shapes are filled with the non-zero fill rule.
A shape is filled first and then stroked on top.
A stroke is centered on the outline, so half of its width lies inside the shape and half outside.
The stroke width is in local units, so a scaled node has a scaled stroke; a width of 0 draws no stroke.

## Transforms

Every node has a world transform from its local coordinates to the canvas.
It is the affine matrix `[a, b, c, d, e, f]` mapping a point `(x, y)` to `(a * x + c * y + e, b * x + d * y + f)`, the order of `kurbo::Affine::new`.
A node's local transform is `translate(position) * rotate(rotation) * scale(scale) * translate(-anchor)`, so the anchor point lands on the position and rotation and scale happen about it.
Rotation is in degrees and clockwise on screen, because `y` grows downward.
A child's world transform is its parent's world transform applied after its own local transform.
A transform whose determinant is 0, or that is not finite, maps nothing onto an area: the node draws nothing, pushes no clip and hides its descendants.

## Text

Text is shaped by Parley into glyph runs with fixed positions, so every backend draws the same glyphs at the same places.
Two static Inter 4.1 files are bundled and embedded in the renderer: Inter Regular (`fixtures/fonts/Inter-Regular.ttf`) and Inter SemiBold (`fixtures/fonts/Inter-SemiBold.ttf`).
Both are under the SIL Open Font License 1.1 of The Inter Project Authors, in `fixtures/fonts/Inter-LICENSE.txt`.
A `text` node with `font: null` uses the bundled file its `font_weight` names: `regular` picks Inter Regular and `semibold` picks Inter SemiBold.
A text node that names a font asset uses that TrueType or OpenType file instead, and the bundled weights do not apply to it.
The file itself decides the face, so its `font_weight` must be `regular`.
Each text node is shaped with exactly one font file, so no family or weight matching takes place.
System fonts are never discovered or used.
The text is laid out as a single line without wrapping, and the top-left corner of the line box is at the node's local origin.
The font size is in local units.
The letter spacing is in local units too, the same unit as the font size.
Parley adds it to the advance after every character, the last one included, so the line's layout box grows by the spacing once per character.
A positive spacing widens the line and a negative one tightens it; the first glyph stays at the origin either way.
A spacing of 0 leaves the layout exactly as it is without letter spacing.
Glyphs are drawn without hinting.
Empty text, a font size of 0 or less, and text that shapes to no glyphs draw nothing.

## Images

Image assets must be PNG files.
Any PNG color type and bit depth is accepted and converted to 8-bit straight-alpha RGBA.
The image is stretched over the box from the node's local origin to its `size`, non-uniformly if the aspect ratios differ.
It is sampled bilinearly and clamped at its edges.
An asset path is resolved relative to the directory of the project file.
An asset file larger than 64 MiB (`MAX_ASSET_BYTES`) is refused, and so is an image larger than the renderer limits below.
Only the assets the evaluated scene refers to are loaded.

## Output size and the resolution override

A frame is rendered at the composition's canvas size unless another output size is requested.
Each side must be from 1 to 8192 pixels (`MAX_DIMENSION`), with at most 4096 x 4096 pixels in total (`MAX_PIXELS`).
The limits hold for both backends and are checked before any GPU work starts; why they have these values is recorded in [ADR 0002](adr/0002-canvas-size-limit-and-gpu-safety.md).
`eidorythm doctor` reports both values under `limits`.
With a different output size, the whole scene is scaled from the canvas to the output size after every node's own transform: a 1920 x 1080 composition rendered at 960 x 540 draws everything at half size.
If the output aspect ratio differs from the canvas, the scale is non-uniform and the picture is stretched.

## Backends

There are two backends, and both render every draw command:

- The CPU backend (`CpuRenderer`, on `vello_cpu`, reported as `vello_cpu` of kind `cpu`) is the correctness oracle and is always available.
- The GPU backend (`GpuRenderer`, Vello on wgpu, reported as `vello` of kind `gpu`) renders offscreen into a texture and reads it back.
  It exists only in builds with the `gpu` cargo feature.

No backend opens a window.

A whole project reaches both backends the same way: the project is evaluated at a time, its assets are loaded, and the one `lower` step turns the evaluated scene into a draw list that either backend renders.
Nothing about a project is specific to a backend, so the GPU output differs from the CPU output only by rasterization.
The GPU backend flattens every outline into the same line segments the CPU backend rasterizes and draws images with the CPU backend's own image code before Vello composites them, so what remains is how each computes antialiasing coverage and rounds colors, a level or a few on edge and translucent pixels.
The CPU-versus-GPU tolerance, and the differences measured on whole projects, are recorded in `docs/adr/0001-rendering-stack.md`.

The `frame` and `render` commands, and `Backend::select` in `eidorythm-sdk` that they call, choose the backend from `--backend auto|gpu|cpu`:

- `auto` uses the GPU backend when the build has the `gpu` feature and a GPU adapter and device open, and the CPU backend otherwise.
- `gpu` uses the GPU backend, and is the error `backend_unavailable` when the build lacks the `gpu` feature or no adapter or device opens.
- `cpu` uses the CPU backend and never initializes a GPU.

The output size is checked against `MAX_DIMENSION` and `MAX_PIXELS` before the backend is chosen, so an oversized canvas is `limit_canvas_size` and no GPU work starts for it; `GpuRenderer::render` rejects an invalid size again on its own.
`benchmark` takes `--backend cpu|gpu` instead, with `cpu` as the default and no `auto` (see [Benchmark](#benchmark)).
The backend is chosen once per command, before the first frame, and never changes during it.
One render owns one backend: a GPU render creates one wgpu device and one Vello renderer and reuses them for every frame, while the target texture and readback buffer of a frame are released when that frame is done.
Every command reports the backend that actually rendered.

## Determinism

Rendering the same evaluated scene at the same size with the CPU backend on the same machine gives identical pixels, and the same PNG bytes.
Byte-identical output is claimed for the CPU backend only, that is for `--backend cpu`, or for `auto` where it falls back to the CPU.
GPU output is compared with the CPU output within the CPU-versus-GPU tolerance, and is not claimed to be byte for byte identical to it or to an earlier GPU run.
Lowering is pure: it reads no file, clock or random source.
Identical output across different machines is not claimed; a different CPU may round antialiased edges or bilinear samples slightly differently, which is what the golden tolerance allows for.

## Video and sequence export

`render` (and `export_png_sequence` and `export_mp4` in `eidorythm-sdk`) renders a range of frames of one composition.

### Frame timing

The output frame rate is the composition's own unless `--fps` gives another one.
Frame `k` shows the composition at exactly `k / fps` seconds, computed with exact rational arithmetic and never through a float, so frame 6 at 30 fps is the time `1/5`.
A composition has `ceil(duration * fps)` frames, the frames whose time is before its end: the flagship has 300 frames at 30 fps and 600 at 60 fps.
`--duration d` renders the frames `0..ceil(d * fps)`, and `--frames START..END` renders the half-open range of frame indices at the output frame rate.
A different `--fps` resamples the composition: it changes how many frames are taken from it, not the speed or the length of its motion.
An empty range, a range that ends after the last frame, or a duration that is not positive or is longer than the composition is `time_out_of_range`, and more than `MAX_FRAMES` (216000) frames is `limit_frame_count`.

### PNG sequences

A PNG sequence is a directory, created with its parents if it is missing, holding one 8-bit RGBA PNG per frame named `frame_{index:06}.png` after the output frame index, so the names sort in frame order and `--frames 60..84` writes `frame_000060.png` to `frame_000083.png`.
Each file is written through a temporary file and renamed into place.
A frame of a sequence is the same image `frame` renders at the same time and size, byte for byte on the CPU backend.
A sequence needs no FFmpeg.

From the SDK, `export_png_sequence` calls its progress callback after every frame, the last one included, and a callback that returns `ControlFlow::Break(())` cancels the export.
No further frame is rendered, the callback is not called again, and every frame file that export wrote is removed, so the export fails with `cancelled` and leaves none of its frames behind.
A frame that replaced an existing file is removed too, and the earlier file cannot be restored.
The directory and every other file in it are left as they are.
A failure other than a cancellation keeps the frames written before it.

### MP4 encoding

An output path ending in `.mp4` is encoded by the `ffmpeg` program, run as a child process.
Why FFmpeg runs as a separate program and how its buffering is bounded is recorded in [ADR 0003](adr/0003-mp4-export-through-ffmpeg.md).
It is looked up only on `PATH`, as the first directory there holding an executable `ffmpeg`; when there is none the export is `ffmpeg_not_found` before any frame is rendered, and nothing is written.

- Every frame is composited over opaque black, each channel becoming `c * a / 255` rounded to the nearest integer, because the video has no alpha channel.
  A frame with an opaque background, such as every frame of the flagship, is unchanged by it.
- The composited frame is piped to FFmpeg's stdin as raw 8-bit RGB.
- FFmpeg encodes it as H.264 with `libx264` in the `yuv420p` pixel format, at the exact output frame rate given as a fraction, with no audio track, into an MP4 file with the index at the front (`+faststart`).
- `yuv420p` stores color at half resolution in both directions, so the width and height must be even; an odd size is `value_out_of_range` before anything is rendered.
- FFmpeg writes to a hidden temporary file beside the output, `.<name>.<pid>.tmp`, which is renamed onto the output only after FFmpeg exits with status 0.
  If a frame cannot be rendered, FFmpeg stops accepting frames or exits with a failure status, FFmpeg is stopped, the temporary file is removed and an existing output file is left as it was; an FFmpeg failure is `ffmpeg_failed`, with the end of what FFmpeg wrote on stderr in its message.
  So a failed or interrupted encode never leaves a file at the output path.
- From the SDK, `export_mp4` calls its progress callback after every frame, the last one included, and a callback that returns `ControlFlow::Break(())` cancels the export with `cancelled`.
  FFmpeg's stdin is closed, FFmpeg is killed and waited for, the temporary file is removed and an existing output file is left as it was, the same cleanup as a failure.

### Bounded buffering

An export never collects its frames.
The backend is selected and the assets are loaded once, and then each frame is evaluated, lowered, rendered and handed to the PNG writer or to FFmpeg before the next frame is evaluated, so one rendered frame is held in memory at a time, however long the export.
FFmpeg's stderr is drained on a separate thread that keeps only its last 4096 bytes, so FFmpeg never blocks on a full pipe.

## Benchmark

`eidorythm benchmark` measures how long each phase of working with the flagship takes, on the CPU backend unless asked otherwise.
The method, and why initialization, rendering and encoding are timed apart, is recorded in [ADR 0005](adr/0005-benchmark-methodology.md).

```sh
cargo run --release -p eidorythm-cli -- benchmark --json
```

The workload is built into the binary: `examples/flagship.eido` and the edit batch `examples/flagship-edit.json`, so the command reads no file and can run from any directory.
It times, each on its own:

- initialization: loading and validating the project, creating the CPU backend and loading assets, measured once;
- the time to the first frame, from the start of initialization until the first sample frame is rendered in memory;
- scene evaluation at each sample time;
- rendering each evaluated sample on the CPU, lowering and rasterizing, without evaluation or encoding;
- PNG encoding of each rendered sample in memory;
- MP4 encoding of the sample frames through `ffmpeg`, as the whole pipeline, the part spent rendering, and the rest, reported as `encode_ms`;
- an incremental edit: applying the edit batch to a fresh copy, evaluating the edited project at 1.5 s and rendering that frame, 20 times;
- the peak resident set size of the process.

Options:

- `--frames N`: the number of sample frames, spread evenly over the composition, from 1 to 1000; 60 by default.
- `--width W --height H`: the size of every frame; the flagship's 1920 by 1080 by default.
  The size is checked against `MAX_DIMENSION` and `MAX_PIXELS` before anything runs.
- `--backend cpu|gpu`: `cpu`, the default, never selects or initializes a GPU.
  `gpu` adds a small GPU sample after the CPU measurements: 4 frames at 960 by 540, or at `--width` and `--height`.
- `--json`: prints one JSON document on stdout instead of text.

When a part cannot be measured the command still exits 0 and reports why:

- without `ffmpeg` on `PATH`, for an odd frame size, or when FFmpeg fails, `encoding.mp4` is `{"status": "skipped", "reason": ...}`;
- with `--backend gpu` on a build without the `gpu` feature, or where no GPU adapter or device opens, `gpu` is `{"status": "skipped", "reason": ...}` and the CPU figures stand;
- without `--backend gpu`, `gpu` is `{"status": "not_requested"}`.

An oversized `--width` and `--height` is `limit_canvas_size` and exits 1, and a `--frames` outside 1 to 1000 is a usage error that exits 2.

The JSON keys are listed in [ADR 0005](adr/0005-benchmark-methodology.md) and in [benchmarks/README.md](benchmarks/README.md), which also holds the one recorded run, with its machine and commit, that every quoted figure comes from.
The Criterion benchmarks, `cargo bench -p eidorythm-sdk --bench flagship`, sample `load_validate`, `evaluate`, `render_frame_cpu` and `edit_reevaluate` statistically on the CPU backend.
Neither runs in `cargo test` or in CI.

## CPU versus GPU comparison tests

The default `cargo test --workspace` compares the two backends only on the fixed probe scene, at 800 by 600 and 320 by 240 (`cpu_gpu_within_tolerance`).
Every other default test that renders uses the CPU backend.
CI (`.github/workflows/ci.yml`, on macOS and Linux) runs `cargo test --workspace -- --skip cpu_gpu_within_tolerance`, so it opens no GPU device.

The `project_cpu_gpu_` tests in `crates/eidorythm-render/tests/gpu_compare.rs` compare whole projects and are opt-in (`#[ignore]`):

- `project_cpu_gpu_golden_fixtures` renders every golden fixture at its own size at 1/2 s.
- `project_cpu_gpu_flagship` renders the flagship at 960 by 540 at 1, 5/2, 9/2 and 17/2 s.

Each case is evaluated, its assets loaded and its scene lowered once, and that one draw list is rendered on the CPU backend and on one GPU device shared by all cases of the test; the two images must be within the CPU-versus-GPU tolerance.
No case renders a canvas larger than 960 by 540, and the two tests take turns, so they never hold GPU devices at the same time.
Run them with:

```sh
cargo test -p eidorythm-render --test gpu_compare -- --ignored project_cpu_gpu
```

This filter does not run `cpu_gpu_within_tolerance_at_size_limit`, the 4096 by 4096 comparison, which is never run casually because it fills half of Vello's command buffer.
GPU runs stay few and small and always within `MAX_DIMENSION` and `MAX_PIXELS`, and no GPU render is run to find limits or to stress the GPU.

## Golden images

Golden tests render one small project per primitive and compare the result with a committed PNG.
Each case is a canonical `.eido` project in `fixtures/golden/` with its golden `<case>.png` beside it: `shapes`, `stroke`, `clip`, `opacity`, `layer_order`, `transform`, `text`, `text_style` and `image`.
The `image` case reads its PNG asset from `fixtures/golden/assets/`.
The `text_style` case draws a regular line at letter spacing 0, a semibold line with negative spacing and an uppercase regular line with positive spacing.
Each test loads and validates the project, evaluates its composition `main` at 1/2 s, loads its assets, lowers it at the canvas size and renders it on the CPU backend.
A render passes when it stays within both golden tolerances, defined in `crates/eidorythm-render/src/tolerance.rs`:

- `GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE = 8`: no channel of any pixel may differ by more than 8 levels of 255.
- `GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE = 0.02`: the mean absolute difference over every channel of every pixel may be at most 0.02.

A re-render on the machine that produced the goldens is identical, a difference of 0.
The maximum leaves room for a few levels of rounding on edge pixels on another machine, while a moved edge, a missing item or a wrong color differs by far more.
The mean catches small changes spread over the whole image, such as a background off by 3 levels, which stay under the maximum.
These limits are much tighter than the CPU-versus-GPU ones (72 and 0.15), which cover two different rasterizers.

Run the golden tests with:

```sh
cargo test -p eidorythm-render --test golden
```

A missing golden fails the test with a message that names the regeneration command.
When a render differs beyond the tolerance, the test writes the render as `golden-<case>-actual.png` under Cargo's target temporary directory for inspection, never into the repository.

Normal test runs only read the goldens.
To regenerate them after an intended change, run:

```sh
EIDORYTHM_UPDATE_GOLDENS=1 cargo test -p eidorythm-render --no-default-features --test golden
```

Only with `EIDORYTHM_UPDATE_GOLDENS=1` do the tests write the PNGs, over the goldens, instead of comparing.
View every regenerated PNG to confirm it shows what its case claims before committing it.
