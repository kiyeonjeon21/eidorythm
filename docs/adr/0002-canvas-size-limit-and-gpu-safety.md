# ADR 0002: Canvas size limit and GPU safety rule

- Status: Accepted
- Date: 2026-12-08

## Context

The GPU backend renders with Vello 0.12.1 on wgpu.
Vello sizes its per-tile command list buffer at a fixed 2^23 words, not derived from the canvas, and reserves 64 words of it for every 16 by 16 pixel tile.
Above 2^17 tiles, about 33.5 million pixels, those reserved slots run past the end of the buffer, Vello reads garbage commands, and the GPU submission never completes.
On the development machine (Apple M5, Metal) 6144 by 6144 and 8192 by 8192 canvases hung that way, while 8192 by 4096, exactly 2^17 tiles, completed.

A hung submission cannot be cancelled.
wgpu can stop waiting for it, but dropping the device waits for the GPU, so the process stays blocked, and later GPU work on the machine queues behind it.
A test, a benchmark or a user command that asks for a large canvas can therefore leave a process that never exits and a GPU that other programs cannot use until it recovers.

The CPU backend has no such failure, but a limit that applied to one backend only would let a project render on the CPU and fail on the GPU, and the two backends are meant to accept the same draw lists.

## Decision

### One limit for every renderer

Every renderer accepts a canvas of 1 to 8192 pixels per side and at most 16777216 pixels in total.
The values are the constants in `crates/eidorythm-render/src/renderer.rs`:

| Constant | Value | Meaning |
| --- | --- | --- |
| `MAX_DIMENSION` | 8192 | The largest width or height in pixels. |
| `MAX_PIXELS` | 4096 * 4096 = 16777216 | The largest `width * height`. |

`is_valid_size(width, height)` in the same file is the single check.
At 16777216 pixels the reserved slots take about half of Vello's buffer, and the other half stays free for tiles that need more commands.
A compile-time assertion in `crates/eidorythm-render/src/gpu.rs` checks against Vello's constants that the largest accepted canvas, counting partial edge tiles as whole ones, leaves at least a quarter of the buffer free.

The project format repeats the same values as `MAX_CANVAS_DIMENSION` and `MAX_CANVAS_PIXELS` in `crates/eidorythm-scene/src/limits.rs`, so validation rejects a composition whose canvas the renderers would refuse, with `limit_canvas_size`.

### The size is checked before any GPU work

The order of checks guarantees that an oversized canvas never reaches a GPU device:

1. Validation rejects a composition canvas outside the limits (`limit_canvas_size`) before anything is evaluated.
2. `Backend::select` in `crates/eidorythm-sdk/src/backend.rs` calls `check_size` on the output size first, and only then opens the GPU, so `frame`, `render` and the SDK report `limit_canvas_size` for an oversized `--width` and `--height` without creating a wgpu instance.
3. `eidorythm benchmark` checks its canvas size, and the size of the GPU sample when one is asked for, before it loads the project or opens anything (`check_options` in `crates/eidorythm-sdk/src/benchmark.rs`).
4. `GpuRenderer::render` rejects an invalid size again on its own, and checks the device's texture and buffer limits before rendering.

The GPU backend also gives up waiting for a submission after 60 seconds (`GPU_WAIT_TIMEOUT`) and reports `RenderError::Backend`; this only reports a hang, it cannot end one, which is why the size check comes first.

### GPU safety rule for tests, benchmarks and development

- Every GPU render stays within `MAX_DIMENSION` and `MAX_PIXELS`.
- GPU runs stay few and small, and the CPU backend is the default for every test, benchmark and documented quick-start command.
- The default `cargo test --workspace` opens one GPU device, in `cpu_gpu_within_tolerance`, at 800 by 600 and 320 by 240.
  CI skips that one test and opens no GPU device.
- The whole-project comparisons render at most 960 by 540 and are opt-in (`#[ignore]`).
- The 4096 by 4096 comparison, `cpu_gpu_within_tolerance_at_size_limit`, fills half of Vello's command buffer and is opt-in and run only on its own.
- The GPU sample of `eidorythm benchmark --backend gpu` renders 4 frames (`GPU_SAMPLE_FRAMES`) at 960 by 540 (`GPU_SAMPLE_SIZE`) unless `--width` and `--height` are given, and those are checked against the limits first.
- No GPU render is run to stress the GPU or to search for its limits, nothing loops over canvas sizes on the GPU, and GPU processes are never run in parallel.
- A GPU process that does not exit within about two minutes is treated as hung: no further GPU work is started and the hang is reported.

## Consequences

- The largest canvas is 4096 by 4096 or an equal area of another shape, such as 8192 by 2048; 8K UHD (7680 by 4320) is refused on both backends.
- A project that is valid renders on either backend, and a size refused on one is refused on the other with the same `limit_canvas_size` diagnostic.
- `eidorythm doctor` reports both limits, so a tool can read them instead of hard-coding them.
- Raising either limit needs a Vello release whose command buffer grows with the canvas, or tiled rendering of large canvases, together with a new measurement on real hardware; the constants, the compile-time assertion and this record change together.
- Upgrading Vello means checking `VELLO_TILE_SIZE`, `VELLO_PTCL_INITIAL_WORDS` and `VELLO_PTCL_WORDS` in `gpu.rs` against the new release.
