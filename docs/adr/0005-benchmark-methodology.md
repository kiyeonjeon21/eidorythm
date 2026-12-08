# ADR 0005: Benchmark methodology

- Status: Accepted
- Date: 2026-12-08

## Context

Performance claims are easy to make and hard to check.
A single "frames per second" figure hides where time goes: a run that starts a GPU device, parses a project, renders and encodes a video mixes costs that change for different reasons and on different machines.
A benchmark that opens the GPU by default also falls under the GPU safety rule of [ADR 0002](0002-canvas-size-limit-and-gpu-safety.md), and a number that cannot be traced to a machine and a commit cannot be reproduced.

So the project needs a measurement that separates the phases, runs safely on any machine, and leaves a record that every quoted number can be traced back to.

## Decision

### Two tools, one workload

- `eidorythm benchmark`, implemented by `run_benchmark` in `crates/eidorythm-sdk/src/benchmark.rs`, times each phase of one run with `std::time::Instant` and prints the figures as text or, with `--json`, as one JSON document.
- The Criterion benchmarks in `crates/eidorythm-sdk/benches/flagship.rs`, run by `cargo bench`, sample four operations statistically: `load_validate`, `evaluate` (at 5 s), `render_frame_cpu` (one 1920 by 1080 frame at 5 s) and `edit_reevaluate` (apply the edit to a fresh copy, then evaluate at 2 s).

Both use the same workload, compiled in with `include_str!` so neither reads a file: the flagship project `examples/flagship.eido` and the edit batch `examples/flagship-edit.json`, which changes the text of `intro_title_1`.

### What `eidorythm benchmark` measures

Every duration is wall-clock time in milliseconds, to the nanosecond.

| JSON key | What is timed |
| --- | --- |
| `initialization.load_validate_ms` | Parsing and validating the project text. |
| `initialization.backend_ms` | Creating the CPU backend. |
| `initialization.assets_ms` | Loading the image and font files the composition uses (the flagship declares none). |
| `initialization.total_ms` | The sum of the three. |
| `time_to_first_frame_ms` | From the start of initialization until the first sample frame is rendered in memory, which adds evaluating and rendering that frame. |
| `evaluation` | Evaluating the composition at each sample time, without rendering. |
| `render` | Lowering and rasterizing each evaluated sample on the CPU, without evaluation or encoding; `frames_per_second` is `1000 / mean_ms`. |
| `encoding.png` | Encoding each rendered sample as a PNG in memory, without writing a file. |
| `encoding.mp4` | The sample frames rendered and piped to `ffmpeg` and encoded as H.264 into a temporary directory that is removed afterwards. |
| `incremental_edit` | On a fresh, untimed copy of the project: applying the edit batch (which validates the edited project), evaluating at 1.5 s where the edited title is shown, and rendering that frame. |
| `peak_rss_bytes` | The peak resident set size of the benchmark process at the end of the run, through `getrusage`; it does not include the `ffmpeg` child process, and is `null` where it cannot be read safely. |

The `--frames` sample frames (60 by default, 1 to 1000) are the frame indices `i * frames / count` of the composition at its own frame rate, so they spread evenly over the intro, the chart and the end card.
The edit is applied 20 times (`DEFAULT_EDIT_SAMPLES`).
Phases with many samples report `samples`, `mean_ms`, `median_ms`, `min_ms` and `max_ms`; the median of an even count is the mean of the two middle samples.
`--width` and `--height` change the canvas of every frame; the default is the flagship's 1920 by 1080.

### Initialization, rendering and encoding are kept apart

- Each phase has its own timer around exactly that phase, and nothing is counted twice: `render` excludes evaluation, and `encoding.png` excludes rendering.
- The MP4 measurement cannot time FFmpeg's work directly, because FFmpeg encodes in another process while frames are still being rendered.
  It therefore times the whole pipeline, `total_ms`, from starting FFmpeg to the finished file, and inside it the time spent evaluating and rendering the frames, `render_ms`.
  `encode_ms` is `total_ms - render_ms`: starting FFmpeg, converting each frame to RGB, piping it, and waiting for FFmpeg to finish the file.
- `incremental_edit` reports the per-sample total and the means of its three parts, `apply_ms`, `evaluate_ms` and `render_ms`.

### CPU by default, GPU opt-in and small

- Every measurement of the default run is on the CPU backend (`vello_cpu`), and the default run never selects, opens or initializes a GPU: the GPU opener is called only for the GPU sample.
- `--backend gpu` adds a GPU sample after the CPU measurements: 4 frames (`GPU_SAMPLE_FRAMES`) spread over the composition, at 960 by 540 (`GPU_SAMPLE_SIZE`) or at `--width` and `--height`.
  The size is checked against `MAX_DIMENSION` and `MAX_PIXELS` before the project is loaded, so an oversized request is `limit_canvas_size` and no GPU work starts.
- Without a usable GPU, because the build lacks the `gpu` feature or no adapter or device opens, the sample is reported as `{"status": "skipped", "reason": ...}`, the CPU figures stand, and the command exits 0.
- Without `ffmpeg` on `PATH`, for an odd canvas size, or when FFmpeg fails, `encoding.mp4` is `{"status": "skipped", "reason": ...}` and the command exits 0.
- `gpu` is `{"status": "not_requested"}` when the sample was not asked for.

### Recorded runs

Numbers quoted in the README or the docs come only from a recorded run under [docs/benchmarks/](../benchmarks/README.md):

- the raw `eidorythm benchmark --json` output, saved byte for byte;
- beside it, the machine, CPU, memory, OS, `rustc` version, FFmpeg version, build profile, the exact commands, the date and the full commit hash, built from a clean working tree at that commit;
- a release build, and a warm-up run that is discarded before the recorded run.

Criterion estimates are not recorded or quoted; `cargo bench` is the way to get statistically sampled figures on one's own machine.

### What is not done

- No other system is benchmarked, and no comparison with another system is published without a measured equivalent workload: the same scene, resolution, frame rate, fonts, assets and comparable quality settings.
- Benchmarks are not part of `cargo test` or CI, and CI does not gate on performance.
- No GPU benchmark runs above the canvas limits, loops over sizes on the GPU, or stresses the GPU.

## Consequences

- Each figure answers one question, so a change in parsing, rendering or encoding shows up in its own field.
- The default command is safe on any machine, including CI runners and machines without a GPU or FFmpeg, and always prints CPU figures.
- A recorded run is a single run, enough to show the size of each phase but not to detect small changes; Criterion covers that, without a committed record.
- Figures depend on the machine, its power and thermal state and the FFmpeg build, so a record is only comparable with runs on the same machine; the recorded commit makes the workload exact.
- The JSON keys are part of the command's interface, documented here and in [docs/benchmarks/README.md](../benchmarks/README.md), and tests in `crates/eidorythm-cli/tests/cli.rs` and `crates/eidorythm-sdk/src/benchmark.rs` check their shape and both skip paths without opening a GPU device.
