# Reference

This document is the detailed reference for working with Eidorythm from a checkout: the checks, every command of the `eidorythm` tool, the flagship project, editing and the SDK, the demos, the benchmarks, the golden tests and the two render examples.
The [README](../README.md) is the introduction; this page is where the details live.
The rules of the format, time, rendering and editing are in [MEDIA_IR.md](MEDIA_IR.md), [TEMPORAL_MODEL.md](TEMPORAL_MODEL.md), [RENDERING.md](RENDERING.md) and [EDITING_MODEL.md](EDITING_MODEL.md), and how the crates fit together is in [ARCHITECTURE.md](ARCHITECTURE.md).

Every command below runs from the repository root.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --no-default-features -- -D warnings
cargo test --workspace
cargo test -p eidorythm-render --no-default-features
```

`cargo test --workspace` compares the GPU backend with the CPU backend on the probe scene at 800 by 600 and 320 by 240 (`cpu_gpu_within_tolerance`).
Every other test that renders, including every SDK and CLI test and the tests inside the Demo C and Demo E examples, renders on the CPU backend, so `cargo test --workspace -- --skip cpu_gpu_within_tolerance` opens no GPU device.

The CI workflow, [`.github/workflows/ci.yml`](../.github/workflows/ci.yml), runs on macOS and Ubuntu on every push and pull request.
It installs Rust 1.94.1 with rustfmt and clippy, and runs the two `cargo clippy` commands and `cargo fmt` above, `cargo test --workspace -- --skip cpu_gpu_within_tolerance` and `cargo test -p eidorythm-render --no-default-features`.
It skips `cpu_gpu_within_tolerance` because that is the one default test that opens a GPU device, and CI is meant to run on the CPU backend only.
Benchmarks are not part of the tests or of CI (see [Benchmarks](#benchmarks)).

Two kinds of GPU comparison are opt-in.
The `project_cpu_gpu_` tests render whole projects, every golden fixture at its own size and the flagship at 960 by 540 at 1, 2.5, 4.5 and 8.5 seconds, through evaluation, asset loading and `lower` on both backends with one GPU device, and compare each pair against the CPU-versus-GPU tolerance:

```sh
cargo test -p eidorythm-render --test gpu_compare -- --ignored project_cpu_gpu
```

The comparison at the largest accepted canvas, 4096 by 4096, is opt-in because it pushes Vello close to the limit where a GPU submission hangs.
The filter above does not run it; it runs only with a bare `--ignored`, or with its own name:

```sh
cargo test -p eidorythm-render --test gpu_compare -- --ignored cpu_gpu_within_tolerance_at_size_limit
```

GPU work follows these safety limits, recorded in [ADR 0002](adr/0002-canvas-size-limit-and-gpu-safety.md):

- Every canvas stays within `MAX_DIMENSION` (8192 pixels per side) and `MAX_PIXELS` (16777216 pixels in total, 4096 by 4096).
  Both backends refuse a larger canvas with `limit_canvas_size` before any GPU work starts, because Vello 0.12.1 hangs on it and a hung GPU submission cannot be cancelled.
- GPU test runs stay few and small: the default comparison and the `project_cpu_gpu_` tests use canvases of at most 960 by 540, and the CPU backend is the default for every new test.
- The 4096 by 4096 comparison fills half of Vello's command buffer, so it is never run casually, and only on its own.
- No GPU render is run to stress the GPU or to find its limits, and GPU processes are never run in parallel.

## CLI

The `eidorythm` tool has these commands, each described below:

| Command | What it does |
| --- | --- |
| `init <dir>` | Writes a small starter project to `<dir>/project.eido`. |
| `validate <file>` | Loads and checks a project and reports every problem found. |
| `inspect <file>` | Summarizes a project, or evaluates it at one time with `--time`. |
| `tree <file>` | Prints the compositions and their node hierarchy. |
| `patch <file> <edits.json>` | Applies an edit batch to a project file in place, atomically. |
| `diff <before> <after>` | Lists the structured differences between two projects. |
| `frame <file>` | Renders one moment of a composition to a PNG file. |
| `render <file>` | Renders frames to an H.264 MP4 video or a PNG sequence. |
| `benchmark` | Times each phase of working with the built-in flagship workload. |
| `doctor` | Reports the GPU adapter, the backends, FFmpeg and the canvas limits. |
| `schema` | Prints the JSON Schema of the `.eido` format, or of an edits file with `--edits`. |

```sh
cargo run -p eidorythm-cli -- init my-project
cargo run -p eidorythm-cli -- validate fixtures/projects/valid/comprehensive.eido --json
cargo run -p eidorythm-cli -- inspect fixtures/projects/valid/comprehensive.eido --json
cargo run -p eidorythm-cli -- inspect fixtures/projects/valid/comprehensive.eido --time 1.25 --json
cargo run -p eidorythm-cli -- tree fixtures/projects/valid/comprehensive.eido
cp examples/flagship.eido copy.eido
cargo run -p eidorythm-cli -- patch copy.eido examples/flagship-edit.json --json
cargo run -p eidorythm-cli -- diff examples/flagship.eido copy.eido --json
cargo run -p eidorythm-cli -- frame examples/flagship.eido --time 2.5 --output frame.png
cargo run -p eidorythm-cli -- frame examples/flagship.eido --time 2.5 --backend cpu --output frame.png
cargo run --release -p eidorythm-cli -- render examples/flagship.eido --output flagship.mp4
cargo run --release -p eidorythm-cli -- render examples/flagship.eido --frames 0..30 --output frames
cargo run --release -p eidorythm-cli -- benchmark
cargo run -p eidorythm-cli -- doctor
cargo run -p eidorythm-cli -- schema
cargo run -p eidorythm-cli -- schema --edits
```

Use a release build, `cargo run --release`, for full renders and for `benchmark`: the debug build is unoptimized and meant for development.

- `init <dir>`: creates `<dir>` if needed and writes a small starter project to `<dir>/project.eido` in canonical form; an existing file is never overwritten.
- `validate <file>`: loads and checks a project and reports every problem found; with `--json` it prints `{"valid": .., "errors": [..]}`.
- `inspect <file>`: lists the assets and, for each composition, its canvas size, frame rate, duration, frame count and every node with its kind, id and name, if it has one.
- `inspect <file> --time <t>`: evaluates a composition at time `<t>` in seconds and prints every node back to front with its name, if it has one, its visibility, accumulated opacity, world transform and resolved values; with `--json` the document is the evaluated scene with the keys `composition`, `time`, `width`, `height` and `nodes`.
  Each node carries its nesting `depth`, 1 for a top-level node, and the text output indents each node by it.
- `--composition <id>`: chooses the composition `inspect --time` evaluates; it defaults to the first composition and requires `--time`.
- `tree <file>`: prints each composition and its nodes as an indented hierarchy, or as nested JSON with `--json`.
- `patch <file> <edits.json>`: applies the edit batch in `<edits.json>` to the project atomically and rewrites `<file>` in canonical form with its `revision` raised by one; a rejected batch leaves the file byte for byte as it was (see [Editing and the SDK](#editing-and-the-sdk)).
- `diff <before> <after>`: lists the structured differences between two projects, with nodes, assets and compositions matched by id; with `--json` it prints `{"changes": [..]}`.
- `frame <file> --time <t> --output <png>`: renders the composition at time `<t>` in seconds on the selected backend and writes it as an 8-bit RGBA PNG; an existing file at `<png>` is replaced.
- `render <file> --output <mp4 or dir>`: renders frames of a composition to an H.264 MP4 video or a directory of PNG files (see [render](#render)).
- `benchmark`: measures initialization, evaluation, rendering, encoding and an incremental edit of the built-in flagship workload, each on its own (see [benchmark](#benchmark)).
- `doctor`: reports the GPU adapter, the backends, FFmpeg and the canvas limits (see [doctor](#doctor)).
- `schema`: prints the JSON Schema of the `.eido` format, and `schema --edits` the JSON Schema of an edits file for `patch`.

`inspect`, `inspect --time` and `tree` show a node's optional name (see `docs/MEDIA_IR.md`) right after its id.
In text the name is written as a JSON string, so spaces and quotes in it stay unambiguous, and with `--json` the node object has a `name` key right after `id`.
A node without a name is printed exactly as before names existed, with no name in the text and no `name` key.
After `patch` with `{"operations": [{"op": "set_name", "node_id": "intro_title_1", "name": "Bar 1 fill"}]}` on a copy of the flagship, `tree copy.eido` prints these lines inside the `intro` group:

```text
    text intro_eyebrow
    text intro_title_1 "Bar 1 fill"
    text intro_title_2
```

`inspect copy.eido` lists the node as `  text intro_title_1 "Bar 1 fill"`, and `inspect copy.eido --time 1.5` starts its line with `    text intro_title_1 "Bar 1 fill": visible`.
With `--json`, `tree` and `inspect` give the node as `{"id": "intro_title_1", "name": "Bar 1 fill", "kind": "text", ..}`, and `inspect --time` gives the evaluated node as `{"id": "intro_title_1", "name": "Bar 1 fill", "instance_path": [], ..}`.

### frame

`frame` takes these options:

- `--time <t>`: the time to render, required.
- `--output <png>`: the PNG file to write, required; its directory must exist.
- `--composition <id>`: the composition to render, by default the first one; it is rendered at its own canvas size.
- `--width <px>` and `--height <px>`: the size of the image, given together; the canvas is scaled to fit, and each side may be 1 to 8192 pixels with at most 16777216 pixels in total.
- `--backend auto|gpu|cpu`: the backend that renders, `auto` by default (see [Backends](#backends)).
- `--json`: prints one JSON document with the keys `output` (the written path), `composition`, `time` (exact, as in `"5/2"`), `width`, `height` and `backend`, the backend that rendered: `{"name": "vello", "kind": "gpu"}` for the GPU backend or `{"name": "vello_cpu", "kind": "cpu"}` for the CPU backend.

Without `--json`, `frame` prints one line such as `wrote frame.png (1920x1080, backend vello_cpu on the CPU)`, or `backend vello on the GPU` when the GPU rendered.

### Backends

`frame` and `render` take `--backend auto|gpu|cpu`, `auto` by default:

- `auto` renders on the GPU backend (`vello`) when the binary was built with the `gpu` feature and a GPU adapter and device open, and on the CPU backend (`vello_cpu`) otherwise.
- `gpu` renders on the GPU backend, and fails with `backend_unavailable` when it cannot: in a build without the `gpu` feature, where the message names the feature, or when no adapter or device opens.
- `cpu` renders on the CPU backend, which is always available and never initializes a GPU.

The backend is chosen once, before the first frame, and renders every frame of the command; nothing switches backends midway, and a GPU render creates one device and one renderer for all its frames.
The requested size is checked against the renderer limits before the backend is chosen, so an oversized canvas is `limit_canvas_size` and never reaches the GPU.
With `--backend cpu`, the same project, time and size give byte-identical PNGs on the same machine.
GPU output is compared with the CPU output against the CPU-versus-GPU tolerance of [ADR 0001](adr/0001-rendering-stack.md), and is not claimed to be byte for byte identical to it.

`benchmark` has its own `--backend cpu|gpu`, `cpu` by default, which never opens a GPU (see [benchmark](#benchmark)).

### render

`render <file> --output <path>` renders frames of a composition, one at a time:

- A path ending in `.mp4`, in any letter case, is one H.264 MP4 video, encoded by the `ffmpeg` program.
- Any other path is a directory of PNG files, created with its parents if it is missing; a sequence needs no FFmpeg.

It takes these options:

- `--output <path>`: the MP4 file or PNG directory to write, required.
- `--composition <id>`: the composition to render, by default the first one.
- `--width <px>` and `--height <px>`: the size of every frame, given together, with the same limits as `frame`; MP4 output needs an even width and height.
- `--fps <rate>`: the output frame rate, as an integer (`60`), a fraction (`30000/1001`) or a decimal; by default the composition's own frame rate.
  A rate that is not a positive number is a bad argument.
- `--duration <seconds>`: renders only the frames that start before this time from the start of the composition, instead of all of it.
  It is exact like `--time`, must be positive, and may not be longer than the composition.
- `--frames START..END`: renders the frames from `START` up to but not including `END`, counted at the output frame rate, as in `--frames 0..30`.
  The range may not be empty and may not end after the composition's last frame.
  `--frames` and `--duration` together are a bad argument.
- `--backend auto|gpu|cpu`: the backend that renders every frame, `auto` by default (see [Backends](#backends)).
- `--json`: prints one JSON document instead of the text line.

Without `--duration` or `--frames`, every frame of the composition is rendered.

Frame `k` shows the composition at exactly `k / fps` seconds, where `fps` is the output frame rate, computed with exact rational arithmetic.
A composition has `ceil(duration * fps)` frames, the frames whose time is before its end, and `--duration d` renders the frames `0..ceil(d * fps)`.
`--fps` resamples the composition: it changes how many frames are taken, not the speed or the length of the motion.
So the flagship has 300 frames at its own 30 fps and 600 frames at `--fps 60`, and lasts 10 seconds either way.

A PNG sequence names each file `frame_{index:06}.png` after its output frame index, zero-padded to six digits, so the names sort in frame order: frame 60 is `frame_000060.png`, and `--frames 60..84` writes `frame_000060.png` to `frame_000083.png`.
Each PNG is 8-bit RGBA, written through a temporary file and renamed into place, and replaces a file of the same name; other files in the directory are left alone.
A frame of a sequence rendered with `--backend cpu` is byte-identical to `frame --backend cpu` at the same time and size.

An MP4 video is encoded like this (the reasons are in [ADR 0003](adr/0003-mp4-export-through-ffmpeg.md)):

- H.264 through `libx264`, in the `yuv420p` pixel format, at exactly the output frame rate, with no audio track.
- A video has no alpha channel, so every frame is composited over opaque black before it is encoded; the flagship has an opaque background, so this changes nothing there.
- `yuv420p` needs an even width and height, so an odd size is refused with `value_out_of_range` before anything is rendered; the message says the size must be even, and a PNG sequence of the same size works.
- Frames are piped to FFmpeg one at a time, so only one rendered frame is held in memory, however long the video.
- FFmpeg writes to a hidden temporary file beside the output, `.<name>.<pid>.tmp`, which is renamed onto the output only after FFmpeg exits with status 0.
  On any failure the temporary file is removed and an existing file at the output path is left as it was, so a failed or interrupted encode never leaves a file at the output path.
- The output's directory must exist; otherwise FFmpeg cannot create its temporary file, and the render fails with `ffmpeg_failed`.
- FFmpeg is looked up only on `PATH`, as the first directory there holding an executable `ffmpeg`; it is never downloaded or searched for anywhere else.
  Without it, an MP4 render fails with `ffmpeg_not_found` before anything is rendered and writes nothing, while a PNG sequence still works.

With `--json`, `render` prints one JSON document with the keys:

- `output`: the written MP4 file or PNG directory, as given.
- `format`: `mp4` or `png_sequence`.
- `composition`: the id of the rendered composition.
- `width` and `height`: the size of every frame in pixels.
- `frame_rate`: the exact output frame rate as a string, such as `"30"` or `"30000/1001"`.
- `frame_count`: the number of rendered frames.
- `backend`: the backend that rendered, with `name` and `kind` as in `frame`.

Without `--json`, `render` prints one line such as `wrote flagship.mp4 (300 frames, 1920x1080, 30 fps, backend vello_cpu on the CPU)`.
When stderr is a terminal and `--json` is not given, it also keeps a `rendered frame N of M` progress line on stderr.

Everything that can be checked up front is checked before anything is written or any GPU work starts: the project, the composition, the size, the frame rate and range, the even size and FFmpeg for MP4 output, and then the backend.
A render that fails in the middle of a PNG sequence keeps the frames it wrote before the failure.

### benchmark

`benchmark` measures one fixed workload phase by phase and prints the figures.
The workload is built into the binary, so the command reads no file and runs from any directory: the flagship project [`examples/flagship.eido`](../examples/flagship.eido) and the edit batch [`examples/flagship-edit.json`](../examples/flagship-edit.json), which changes the text of `intro_title_1`.
How and why it measures this way is recorded in [ADR 0005](adr/0005-benchmark-methodology.md), and one recorded run, with its machine and commit, is in [benchmarks/](benchmarks/README.md).

```sh
cargo run --release -p eidorythm-cli -- benchmark
cargo run --release -p eidorythm-cli -- benchmark --json
cargo run --release -p eidorythm-cli -- benchmark --frames 4 --width 320 --height 180 --json
```

It takes these options:

- `--frames <n>`: the number of sample frames, from 1 to 1000, 60 by default.
  The samples are the frame indices `i * frames / n` of the composition at its own 30 fps, so they spread evenly over the intro, the chart and the end card.
  A count outside 1 to 1000 is a bad argument.
- `--width <px>` and `--height <px>`: the size of every frame, given together; the flagship's 1920 by 1080 by default.
  The size is checked against `MAX_DIMENSION` and `MAX_PIXELS` before anything runs, so an oversized one is `limit_canvas_size`.
- `--backend cpu|gpu`: `cpu`, the default, measures everything on the CPU backend and never selects, opens or initializes a GPU.
  `gpu` measures the same on the CPU and then adds a small GPU sample: 4 frames spread over the composition, at 960 by 540, or at `--width` and `--height` when they are given.
- `--json`: prints one JSON document on stdout instead of the text.

The edit is applied 20 times, on a fresh copy of the project each time, and the edited project is evaluated and rendered at 1.5 s, where the edited title is on screen.
Every duration is wall-clock time in milliseconds.

With `--json` it prints one document with these keys:

- `workload`: what was measured: `project` (`"flagship"`), `composition`, `width`, `height`, `frame_rate` (exact, as a string such as `"30"`), `frames` (the number of sample frames) and `edit_samples`.
- `backend`: the backend every CPU measurement ran on, `{"name": "vello_cpu", "kind": "cpu"}`.
- `initialization`: measured once, `samples` 1: `load_validate_ms` (parsing and validating the project), `backend_ms` (creating the CPU backend), `assets_ms` (loading the image and font files the composition uses; the flagship declares none) and `total_ms`, the sum of the three.
- `time_to_first_frame_ms`: from the start of initialization until the first sample frame is rendered in memory.
- `evaluation`: evaluating the composition at each sample time, without rendering.
- `render`: lowering and rasterizing each evaluated sample on the CPU, without evaluation or encoding, plus `frames_per_second`, which is `1000 / mean_ms`.
- `encoding.png`: encoding each rendered sample as a PNG in memory, without writing a file.
- `encoding.mp4`: the sample frames rendered and piped to `ffmpeg` and encoded as H.264 into a temporary directory that is removed afterwards, as `{"status": "measured", "frames", "total_ms", "render_ms", "encode_ms"}`.
  `total_ms` is the whole pipeline from starting FFmpeg to the finished file, `render_ms` the part spent evaluating and rendering the frames, and `encode_ms` the rest: converting and piping the frames and FFmpeg's encoding.
- `incremental_edit`: applying the edit batch (which validates the edited project), evaluating and rendering, per sample, with `apply_ms`, `evaluate_ms` and `render_ms`, the means of the three parts.
- `peak_rss_bytes`: the peak resident set size of the process at the end of the run, through `getrusage`, without the `ffmpeg` child process; `null` where it cannot be read.
- `gpu`: `{"status": "not_requested"}` without `--backend gpu`, or `{"status": "measured", "backend", "width", "height", "frames", "mean_ms", "frames_per_second"}` for the GPU sample.

`evaluation`, `render`, `encoding.png` and `incremental_edit` each report `samples`, `mean_ms`, `median_ms`, `min_ms` and `max_ms`; the median of an even count is the mean of the two middle samples.

A part that cannot be measured is reported as skipped, with a reason, and the command still exits 0:

- `encoding.mp4` is `{"status": "skipped", "reason": ..}` without `ffmpeg` on `PATH`, for an odd width or height, or when FFmpeg fails.
- `gpu` is `{"status": "skipped", "reason": ..}` with `--backend gpu` in a build without the `gpu` feature, where the reason names the feature, or where no GPU adapter or device opens; the CPU figures stand.

Without `--json` it prints the same figures as text, one phase per line, from `workload: flagship (composition flagship), 1920x1080 at 30 fps, 60 frames, 20 edit samples` and `backend: vello_cpu on the CPU` through lines such as `render: mean .. ms, median .. ms, min .. ms, max .. ms (60 samples), .. frames per second` to `peak memory: ..` and `GPU: not requested`.

### Criterion benchmarks

```sh
cargo bench -p eidorythm-sdk --bench flagship
```

The Criterion benchmarks in [`crates/eidorythm-sdk/benches/flagship.rs`](../crates/eidorythm-sdk/benches/flagship.rs) sample four operations on the same workload statistically, on the CPU backend only:

- `load_validate`: parsing and validating the flagship.
- `evaluate`: evaluating it at 5 s.
- `render_frame_cpu`: rendering one 1920 by 1080 frame at 5 s on the CPU.
- `edit_reevaluate`: applying the edit batch to a fresh copy, then evaluating it at 2 s.

`cargo bench` from the root runs them too.
Criterion prints a time estimate for each and writes its reports under `target/criterion`; the results are not recorded in the repository.

### doctor

`doctor` reports what this machine and build can render with.
It renders nothing and always exits 0.
With the `gpu` feature it asks wgpu for an adapter and opens and closes a device, without starting Vello, and when FFmpeg is on `PATH` it runs `ffmpeg -version`.
With `--json` it prints one JSON document with the keys:

- `gpu`: `{"available": true, "adapter": {"name", "backend", "device_type"}}` with the adapter wgpu reports, where `backend` is the graphics API (`Metal` on macOS), or `{"available": false, "reason": ..}`.
  In a build without the `gpu` feature the reason names the feature.
- `backends`: `selected`, the backend `--backend auto` picks now, and `cpu`, the CPU backend, each with `name` and `kind` as in `frame`.
- `ffmpeg`: `{"available": true, "path": .., "version": ..}` with the path found on `PATH` and the version FFmpeg reports (`null` when it cannot be read), or `{"available": false}`.
- `limits`: `max_dimension`, 8192, and `max_pixels`, 16777216.

On an Apple M5 with FFmpeg 8.1 from Homebrew, `doctor --json` prints:

```json
{
  "gpu": {
    "available": true,
    "adapter": {
      "name": "Apple M5",
      "backend": "Metal",
      "device_type": "IntegratedGpu"
    }
  },
  "backends": {
    "selected": {
      "name": "vello",
      "kind": "gpu"
    },
    "cpu": {
      "name": "vello_cpu",
      "kind": "cpu"
    }
  },
  "ffmpeg": {
    "available": true,
    "path": "/opt/homebrew/bin/ffmpeg",
    "version": "8.1"
  },
  "limits": {
    "max_dimension": 8192,
    "max_pixels": 16777216
  }
}
```

Without `--json`, `doctor` prints the same facts as lines such as `GPU: Apple M5 (Metal, IntegratedGpu)`, `selected backend: vello on the GPU`, `CPU backend: vello_cpu on the CPU`, `FFmpeg: /opt/homebrew/bin/ffmpeg, version 8.1`, `max dimension: 8192 pixels per side` and `max pixels: 16777216 per frame`.

### CPU-only build

```sh
cargo build --release -p eidorythm-cli --no-default-features --target-dir target/cpu-only
```

This builds an `eidorythm` binary, `target/cpu-only/release/eidorythm`, without the `gpu` feature and with no GPU dependency: `cargo tree -p eidorythm-cli --no-default-features -e normal` lists no `wgpu` and no `vello` crate other than `vello_cpu` and `vello_common`.
The separate `--target-dir` keeps it from replacing the default build in `target/release`.
In it, `--backend auto` always renders on the CPU, `--backend gpu` fails with `backend_unavailable` and a message that names the `gpu` feature, `benchmark --backend gpu` reports the GPU sample as skipped with that reason, and `doctor` reports the GPU as unavailable with a reason that names the feature.

### JSON output, errors and exit codes

`init`, `validate`, `inspect`, `tree`, `patch`, `diff`, `frame`, `render`, `benchmark` and `doctor` take `--json`, which makes them print exactly one JSON document on stdout, also on failure.
A failure is `{"errors": [..]}` (with `"valid": false` for `validate`), and each error has a `code`, a JSON Pointer `path`, a `node_id` (or `null`) and a `message`.
Without `--json`, problems are printed on stderr as `error[code] path (node "id"): message` lines.

`--time` is exact and never goes through a floating point number: it accepts an integer (`2`), a fraction (`1001/500`) or a decimal (`2.002`), and `1001/500` and `2.002` give the same output.
A negative time is written with an equals sign, as in `--time=-1`, so that it is not read as an option.
A time that cannot be parsed is a bad argument.

The CLI exits 0 on success, 1 when the project is invalid, a file cannot be read or written, the evaluation fails (an unknown composition, or a time below 0 or at or after the composition's duration), or rendering or export fails, and 2 for bad arguments.
`frame` and `render` also exit 1 when an image or font file a frame needs is missing or unreadable (`asset_unreadable`), when such a file does not decode (`asset_decode_failed`), when the requested size is outside the renderer limits (`limit_canvas_size`), when the scene cannot be rendered (`render_failed`), when `--backend gpu` cannot be used (`backend_unavailable`), and when a file cannot be written (`io_error`), for example because the output directory of `frame` does not exist.
`render` also exits 1 when MP4 output is asked for and no `ffmpeg` is on `PATH` (`ffmpeg_not_found`), when FFmpeg cannot be started, stops accepting frames or exits with a failure status (`ffmpeg_failed`), for an odd MP4 size (`value_out_of_range`), for an empty frame range, a range that ends after the composition's last frame, or a duration that is not positive or is longer than the composition (`time_out_of_range`), and for more than 216000 frames (`limit_frame_count`).
A time outside the composition is `time_out_of_range` and an unknown composition id is `unknown_composition`.
`patch` also exits 1 when the edits file cannot be read (`io_error`), is not JSON (`invalid_json`) or is not an edit batch (`invalid_edit`), when an operation cannot apply (such as `unknown_node`, `unknown_property`, `unknown_keyframe`, `wrong_node_kind`, `invalid_value` or `invalid_target`) or would leave the project invalid (with the validation code), and when the batch was written against another revision (`revision_conflict`); every error of an operation has the path `/operations/<index>`.
`diff` exits 0 whether or not the projects differ, and 1 when either file cannot be read or is invalid.
`benchmark` exits 0 when it measured, also when the MP4 or GPU part was skipped, 1 for a size outside the renderer limits (`limit_canvas_size`) or a failure while rendering, and 2 for a `--frames` outside 1 to 1000.
`frame` writes the PNG to a temporary file beside the output and renames it into place only after rendering succeeded, so a failed `frame` leaves no output file behind.
Passing only one of `--width` and `--height`, a malformed `--frames` range, and `--duration` together with `--frames` are bad arguments.

The format, its error codes and limits are described in [MEDIA_IR.md](MEDIA_IR.md), how time is stored and evaluated in [TEMPORAL_MODEL.md](TEMPORAL_MODEL.md), and how projects are edited in [EDITING_MODEL.md](EDITING_MODEL.md).

## Flagship

[`examples/flagship.eido`](../examples/flagship.eido) is one composition, `flagship`, of 1920 by 1080 pixels at 30 frames per second, lasting exactly 10 seconds.
It has 300 frames, so the last frame starts at 299/30 seconds (about 9.967 s), and `--time 10` is already past the end.
`render examples/flagship.eido --output flagship.mp4` writes all 300 frames as a 10 second, 1920 by 1080, 30 fps H.264 video.
It uses no asset files: every shape is an original vector shape and all text uses the bundled Inter fonts (`font: null`).
Body text, labels and the tagline are set in Inter Regular (`font_weight: regular`).
The two headline lines, the chart title and the wordmark are set in Inter SemiBold (`font_weight: semibold`) with slightly tightened `letter_spacing`, and the eyebrow line is tracked out with positive `letter_spacing`.

| Segment | Start | End | What plays |
| --- | --- | --- | --- |
| Intro | 0 s | 3 s | An orbit of a ring, a rotating rounded square, a dot and a triangle is on screen from the first frame; the eyebrow line, the two title lines and the subtitle slide and fade in from 0.1 s to 1.8 s, and the whole intro eases out from 2.5 s and is fully transparent on frame 89 (89/30 s), its last visible frame. |
| Chart | 3 s | 7 s | A bar chart of five weeks: the title, grid, axis and labels, with a 0 label at the baseline, fade in from 0 from 3 s; the five bars, each with rounded top corners and a square bottom on the axis, rise from the baseline one after another from 3.5 s to 5.5 s, each value appears as its bar finishes, the last bar turns from blue to coral from 5.5 s to 5.9 s, and the whole chart eases out from 6.5 s and is fully transparent on frame 209 (209/30 s), its last visible frame. |
| End card | 7 s | 10 s | The mark, an abstract symbol of a diamond inside a thin orbit ring on a rounded tile, spins and scales in from nothing, the word Eidorythm slides in beside it and the tagline `Form. Time. Computation.` fades in by 8.5 s; a small dot keeps circling the orbit at a steady speed until the last frame, so the card never freezes while the wordmark and tagline stay still. |

A thin progress line along the bottom edge grows across the whole 10 seconds.
The intro, the chart and the end card are groups shown through the `visibility` intervals `[0, 3)`, `[3, 7)` and `[7, 10)`.
The chart and the end card have a `time_offset` of 3 and 7 seconds, so their keyframes are written in their own local time: the chart's fade-out runs from local 7/2 s to 119/30 s.
Each outgoing fade ends one frame before its interval does, so the last frame on which a segment is visible already shows it at opacity 0, and the next segment takes over from an empty background instead of cutting away a half-visible one.
Each fade lasts 14 frames and uses the ease-in-out curve `cubic_bezier(0.4, 0, 0.2, 1)`, whose slope is 0 at its end, so the opacity changes by at most about 0.19 between two frames and creeps into 0 (0.029, 0.012, 0.003, 0) instead of dropping from a visible value.
Each bar is a group clipped to the bar's final box, whose bottom edge lies on the axis at y 900, holding a `rounded_rect` that is taller than the box by its corner radius and slides up from below the baseline.
Its top corners therefore stay circular at every frame, and the clip cuts its bottom square on the axis.

The background is the first node, `background`, a 1920 by 1080 `rect` whose `fill` is the single background color of the piece (`/compositions/0/nodes/0/content/fill/static`, `r` 0.043, `g` 0.059, `b` 0.118).
Changing that one value changes the background of every frame.

The file is stored in canonical form: loading it and saving it with `to_canonical_string` gives the same bytes, which `cargo test -p eidorythm-render --test flagship` checks.
The same test checks that the frames are not blank, differ over time and show the bars growing, that the display text is semibold with negative letter spacing and the eyebrow has positive letter spacing, that every bar is clipped on the baseline around a rounded fill, that the 0 label matches the 10 label, and that the tagline is `Form. Time. Computation.`.
It also checks that something in the end card changes on every frame from 7.5 s to the last frame, and that this motion stays subtle: fewer than 5 percent of the pixels change from 8 s to the last frame, and the wordmark and tagline stay fully opaque within 8 pixels of their place from 8.5 s on.
`flagship_outgoing_fades_reach_zero_before_their_interval_ends` guards the scene changes: it reads every visibility interval of every node from the loaded project, on the composition timeline, takes the last frame inside each interval that ends before the composition does, evaluates the project there, and requires the node and each of its visible descendants to have an accumulated opacity of at most 0.005.
Nothing in it is specific to the current file, so a new segment or a moved interval is checked the same way.
`flagship_outgoing_fades_step_down_in_small_steps` walks the same intervals frame by frame: over the frames before the last one on which the opacity never rises, no step may exceed 0.25, and the frame before the opacity reaches 0.005 may be at most 0.05, so a fade that is steep at its end fails even when its last frame is at 0.

The intro's fade starts at 2.5 s, where it is still at opacity 1, and the chart's starts at 6.5 s, so the M8 fix of the fades left the frames at 2.5 s and 6 s unchanged.
`inspect` shows the fix directly:

```sh
cargo run --release -p eidorythm-cli -- inspect examples/flagship.eido --time 89/30 --json
cargo run --release -p eidorythm-cli -- inspect examples/flagship.eido --time 209/30 --json
```

At 89/30 s `intro` and every node in it have `opacity` 0, and at 209/30 s so do `chart` and every node in it.

## Editing and the SDK

Projects are changed through structured edits: typed operations that name nodes and assets by their stable id, grouped into a batch that applies atomically and raises the project `revision` by exactly one.
The twelve operations are `create_node`, `delete_node`, `move_node`, `set_property`, `set_keyframe`, `insert_keyframe`, `remove_keyframe`, `reorder_layer`, `replace_asset`, `update_text`, `modify_time_range` and `set_name`.
An edits file is one JSON batch, `{"base_revision": <revision, optional>, "operations": [{"op": "<name>", ..}]}`, and a batch with a `base_revision` applies only to a project at that revision, otherwise it is rejected with `revision_conflict`.
[EDITING_MODEL.md](EDITING_MODEL.md) describes every operation with a working example, the property names, keyframe addressing, validation, every error code, revisions, undo and redo, and the diff format, and [ADR 0004](adr/0004-structured-editing-model.md) records why editing works this way.

### Patch and diff

[`examples/flagship-edit.json`](../examples/flagship-edit.json) is a batch of one operation that changes the first title line of the flagship:

```json
{
  "operations": [
    {
      "op": "update_text",
      "node_id": "intro_title_1",
      "text": "Every edit,"
    }
  ]
}
```

Apply it to a copy of the flagship, so the committed file stays as it is:

```sh
cp examples/flagship.eido copy.eido
cargo run -p eidorythm-cli -- patch copy.eido examples/flagship-edit.json --json
```

`patch` rewrites `copy.eido` in canonical form and prints one JSON document with the patched `file`, the new `revision` and the `changes`, in the same form as `diff`:

```json
{
  "file": "copy.eido",
  "revision": 1,
  "changes": [
    {
      "kind": "changed",
      "path": "/revision",
      "id": null,
      "before": 0,
      "after": 1
    },
    {
      "kind": "changed",
      "path": "/compositions/0/nodes/1/content/children/7/content/text",
      "id": "intro_title_1",
      "before": "Every frame,",
      "after": "Every edit,"
    }
  ]
}
```

`diff` compares the original with the copy and lists the same two changes, the revision bump and the one edited property of the one edited node:

```sh
cargo run -p eidorythm-cli -- diff examples/flagship.eido copy.eido --json
cargo run -p eidorythm-cli -- diff examples/flagship.eido copy.eido
```

Its JSON is `{"changes": [..]}`, where each change has the keys `kind` (`added`, `removed`, `moved`, `reordered` or `changed`), `path` (a JSON Pointer into the project), `id` (the node, asset or composition id, or `null` for `/revision` and `/version`), `before` and `after`.
Without `--json` it prints one line per change, such as `changed /revision: 0 -> 1`.
The flagship compared with itself gives `{"changes": []}`, or `the projects are identical` without `--json`.

The edit shows up in a rendered frame:

```sh
cargo run -p eidorythm-cli -- frame examples/flagship.eido --time 1.5 --backend cpu --width 960 --height 540 --output before.png
cargo run -p eidorythm-cli -- frame copy.eido --time 1.5 --backend cpu --width 960 --height 540 --output after.png
cargo run --release -p eidorythm-render --example png_diff -- before.png after.png
```

`png_diff` reports `"within_tolerance": false` and exits 1, because the title reads `Every edit,` in `after.png`.

A batch that cannot apply changes nothing.
For example, a batch whose second operation is `update_text` on the rectangle `background` exits 1 and leaves `copy.eido` byte for byte as it was; with `--json` it prints:

```json
{
  "errors": [
    {
      "code": "wrong_node_kind",
      "path": "/operations/1",
      "node_id": "background",
      "message": "the node \"background\" at /compositions/0/nodes/0 is a rect node, not a text node"
    }
  ]
}
```

Without `--json`, stdout stays empty and stderr has the line `error[wrong_node_kind] /operations/1 (node "background"): the node "background" at /compositions/0/nodes/0 is a rect node, not a text node`.
A missing argument, as in `patch copy.eido`, is a bad argument and exits 2.

`cargo run -p eidorythm-cli -- schema --edits` prints the JSON Schema of an edits file, which names all twelve operations, so a tool or an agent can write edits without reading the source.

### Building projects in code

`eidorythm-sdk` builds, inspects, edits, saves and renders projects from Rust.
`ProjectBuilder` and `NodeBuilder` create compositions, nodes of every kind and assets with caller-chosen ids, and `animate` keyframes any animatable property at exact times.
This is the crate-level example of [`crates/eidorythm-sdk/src/lib.rs`](../crates/eidorythm-sdk/src/lib.rs), which `cargo test -p eidorythm-sdk --doc` runs:

```rust
use eidorythm_sdk::{
    Backend, BackendChoice, Duration, Easing, FrameRate, NodeBuilder, ProjectBuilder,
    Timestamp, animate, render_frame_at, rgb, vec2,
};

let project = ProjectBuilder::new()
    .composition("main", 160, 90, FrameRate::FPS_30, Duration::from_secs(2))
    .node("main", NodeBuilder::rect("background", (160.0, 90.0)).fill(rgb(0.07, 0.08, 0.1)))
    .node(
        "main",
        NodeBuilder::ellipse("ball", (30.0, 30.0))
            .fill(rgb(0.95, 0.45, 0.2))
            .position(animate([
                (Timestamp::ZERO, vec2(10.0, 30.0), Easing::Linear),
                (Timestamp::from_secs(2), vec2(120.0, 30.0), Easing::Linear),
            ])),
    )
    .build()
    .map_err(|errors| errors[0].clone())?;

let mut backend = Backend::select(BackendChoice::Cpu, 160, 90)?;
let time = Timestamp::from_secs(1);
let image = render_frame_at(&project, ".".as_ref(), None, time, None, &mut backend)?;
assert_eq!((image.width, image.height), (160, 90));
assert_eq!(backend.info().name, "vello_cpu");
```

`build` validates the project and returns every problem as a diagnostic.
From there:

- `NodeBuilder::name` gives a node a human-readable name, separate from its id; `build` reports an invalid name with `invalid_name`.
- `find_node`, `list_nodes` and `composition_ids` inspect a project, and `modify_node` changes one node by its id, keeping the change only if the project stays valid.
  Each `NodeInfo` from `list_nodes` carries the node's `id`, its `name` as an `Option<&str>`, its `kind`, `composition`, `parent` and `depth`.
- `apply_edits` applies an `EditBatch` of typed `EditOperation`s and `apply_patch_str` applies a batch from its JSON text; both are atomic, raise the revision by one and return the changes.
- `EditHistory` keeps in-memory undo and redo, and `diff` compares two projects.
- `node_properties(&node)` and `properties_of(&project, id)` list every property of one node that an edit operation addresses, as `PropertyEntry` values.
  An entry holds the `key` to edit the property by (a dotted `PropertyName`, or a `NodeField`: `name`, `content.text`, `time_offset`, `visibility` or `repeat`), the `operations` that accept it now, whether it is `animatable` and `nullable`, its `value_type` and its current `value` in the JSON form it has in a `.eido` document.
  The `PropertyName` entries come first, in `PropertyName::ALL` order, followed by the `NodeField` entries in `NodeField::ALL` order, and a name the catalogue does not list is rejected by `set_property` with `unknown_property`.
  `properties_of` finds the node in any composition at any depth, and returns a diagnostic with the code `unknown_node` when no node has the id.
- `sample_property(&project, composition, time, instance_path, node_id, property)` returns the own value of one animatable property of a node at an exact composition time, as a `SampledValue` in the JSON form `insert_keyframe` takes.
  The own value is the property at the node's local time, after the time offsets and repetition of the node and its ancestors and after keyframe easing.
  It is never combined with an ancestor, so it is defined under an ancestor of opacity 0, and visibility is not consulted.
  `composition` defaults to the first composition, and `instance_path` is the exact list of the `composition` node ids the node is reached through, outermost first, as `EvaluatedNode::instance_path` reports it; it is empty for a node of the composition itself and is never completed by search.
  A failure is a diagnostic whose `node_id` names the node it is about, with the code `unknown_node` for a node id or path element that is not reached, `unknown_property` for a property the node does not have, that is not animatable or whose value is `null`, `unknown_composition` for an unknown composition, `time_out_of_range` for a time outside the composition, and otherwise the code `evaluate` would report.
- `project_to_string` writes the canonical `.eido` text, `save_project` writes it to a file and `load_project` reads and validates one.
- `render_frame_at` renders one frame, `write_png_file` writes it, and `render_composition` renders a whole composition to a PNG sequence or an MP4.
- `plan_export` checks an export, and `export_png_sequence` and `export_mp4` render it, calling a progress callback with the frames done and the total after every frame, the last one included.
  The callback returns `std::ops::ControlFlow`: `ControlFlow::Continue(())` goes on, and `ControlFlow::Break(())` cancels the export, which then calls the callback no more, removes what it wrote and returns a diagnostic with the code `cancelled`.
  A cancelled PNG sequence loses every frame file that export wrote, including any that replaced an existing file, and a cancelled MP4 leaves an existing output file as it was.
- `run_benchmark` runs the measurement behind the `benchmark` command on any project text and edit batch.

### Demos

Five examples show the SDK at work.
Each builds its project in code, renders on the CPU backend, prints `backend: vello_cpu` and one `wrote <path>` line per file, and writes to `target/demos/<name>/`, or to the directory given as its first argument.

- Demo A, code to motion: an animated title card written with the builder, with eased motion, a growing accent line and tiles that pop in and turn.

  ```sh
  cargo run -p eidorythm-sdk --example demo_a_code_to_motion
  ```

  It writes `target/demos/demo_a_code_to_motion/`: `project.eido`, `frame_early.png` at 0.4 s and `frame_late.png` at 2.5 s, the whole 3 second animation as a PNG sequence at 4 frames per second in `frames/` (`frame_000000.png` to `frame_000011.png`), all 960 by 540, and `demo_a.mp4`, 72 frames at 24 fps.
  The MP4 needs `ffmpeg` on `PATH`; without it the demo prints `skipped MP4: ffmpeg not found`, writes no video and still exits 0.

- Demo B, direct editing: builds a project, renders it, then changes it with one atomic batch of typed operations (`set_property` on position, size and fill, `update_text` and `modify_time_range`) instead of rebuilding it, renders the same time again and prints the revision bump and the structured diff.

  ```sh
  cargo run -p eidorythm-sdk --example demo_b_direct_editing
  ```

  It writes `target/demos/demo_b_direct_editing/`: `before.png` and `after.png`, both at 1.5 s and 960 by 540, and `before.eido` and `after.eido`.

- Demo C, data to motion: reads the records of [`crates/eidorythm-sdk/examples/data/chart.json`](../crates/eidorythm-sdk/examples/data/chart.json) and turns them into an animated bar chart with one bar `bar_<i>`, one label `label_<i>` and one value `value_<i>` per record, growing in one after another.
  One y scale places the bars, the gridlines `guide_<n>` and their value labels `tick_<n>`, from `tick_0` at the baseline up: it runs from 0 to the first round tick at or above the largest value, in at most five steps of 1, 2, 2.5 or 5 times a power of ten.
  Each bar is as tall as its value relative to the top of that scale, not to the largest value, so a bar ends exactly where the labels say its value is: with the shipped data the scale runs 0, 20, 40, 60, 80 and 100, and the Fri bar of 96 ends just under the line labeled 100.
  The tick labels stand right-aligned in the margin left of the plot, each centered on its line, in the flagship chart's tick style (Inter Regular in a muted blue-grey) at half its size for the 960 by 540 canvas; they are measured with the renderer's own text shaper, so they line up exactly.
  Change the data file and the chart and its scale follow.

  ```sh
  cargo run -p eidorythm-sdk --example demo_c_data_to_motion
  ```

  It writes `target/demos/demo_c_data_to_motion/`: `chart.eido`, `early.png` at 0.5 s and `late.png` at 2.5 s, both 960 by 540.
  The test `tick_labels_match_their_gridlines`, inside the example and run by `cargo test --workspace`, checks for the shipped data and two other data sets that every tick label's number is the value its gridline stands for: the line for value `v` lies at the baseline minus the height of a bar of value `v`.

- Demo D, native rendering: builds a project in memory and renders it on the CPU in the same process, with no browser, no Node.js, no window and no FFmpeg; it reads no environment variable and no file, so it runs with an empty environment, as in `env -i HOME="$HOME" PATH=/nonexistent target/debug/examples/demo_d_native_rendering` after a build.

  ```sh
  cargo run -p eidorythm-sdk --example demo_d_native_rendering
  ```

  It writes `target/demos/demo_d_native_rendering/`: `frame.png` at 1 s, `frame_start.png` at 0 s and `frame_end.png` at 1.9 s, all 640 by 360.

- Demo E, variations: one building function makes the whole composition from a variation's text, colors and bar data, and is called for three variations: a light one, "Spring launch" on cream with green accents, a dark one, "Night shift" on deep navy with violet accents, and a warm one, "Quarterly report" on orange with dark warm brown ink and a cream accent.
  The title is drawn in the variation's ink and the subtitle in the same ink at 0.75 opacity.

  ```sh
  cargo run -p eidorythm-sdk --example demo_e_variations
  ```

  It writes `target/demos/demo_e_variations/`: `variation_1.png` to `variation_3.png`, all at 2 s and 960 by 540, and `variation_1.eido` to `variation_3.eido`.
  The test `every_variation_meets_wcag_aa_contrast`, inside the example and run by `cargo test --workspace`, computes the WCAG 2.x contrast ratio of the title and of the subtitle (its ink composited over the background at 0.75 opacity, in sRGB as the renderer blends) against the background of each variation from the colors in the source, and requires at least 4.5:1, the WCAG AA level for body text.
  "Quarterly report" reaches about 7.5:1 for the title and 4.8:1 for the subtitle.

The `.eido` files the demos save are canonical and load with every command of the CLI, for example `cargo run -p eidorythm-cli -- tree target/demos/demo_c_data_to_motion/chart.eido`.
The tests inside Demos C and E run as part of `cargo test --workspace` because the two examples are declared with `test = true` in [`crates/eidorythm-sdk/Cargo.toml`](../crates/eidorythm-sdk/Cargo.toml).

## Benchmarks

`eidorythm benchmark` (see [benchmark](#benchmark)) and the Criterion benchmarks (see [Criterion benchmarks](#criterion-benchmarks)) both measure the flagship workload on the CPU backend by default.
Neither runs in `cargo test` or in CI.
The one recorded run, with its machine, OS, toolchain, FFmpeg version, commands and commit, is described in [benchmarks/README.md](benchmarks/README.md), and its raw JSON is [benchmarks/flagship-cpu.json](benchmarks/flagship-cpu.json).

## Golden tests

Each rendering primitive has a golden-image test that renders a small project from `fixtures/golden` on the CPU backend and compares it with the PNG committed beside it, within the tolerance stated in [RENDERING.md](RENDERING.md):

```sh
cargo test -p eidorythm-render --test golden
```

After an intended change in rendering, the goldens are regenerated with the command below; normal test runs never write into the repository.

```sh
EIDORYTHM_UPDATE_GOLDENS=1 cargo test -p eidorythm-render --no-default-features --test golden
```

## Probe

```sh
cargo run -p eidorythm-render --example probe -- --out-dir <dir> --width 800 --height 600
```

It writes `<dir>/cpu.png` and, when a GPU adapter is available, `<dir>/gpu.png`, and prints one JSON report on stdout with the adapter, the backends used and the channel differences between the two images.

- `--out-dir <dir>`: output directory, created if missing; defaults to `target/probe`.
- `--width <px>` and `--height <px>`: image size, 1 to 8192 each and at most 16777216 pixels (4096 by 4096) in total; default 800 by 600.
- `--force-no-gpu`: render on the CPU only, as if no GPU were available.

Without a GPU, or when built with `--no-default-features`, the probe still writes `cpu.png`, says on stderr that the GPU is unavailable, and exits 0.
It exits 1 when rendering or writing fails or the images differ by more than the tolerance, and 2 for bad arguments.

## png_diff

```sh
cargo run --release -p eidorythm-render --example png_diff -- cpu.png gpu.png
```

It compares two PNG files of the same size channel by channel, for example a frame rendered with `--backend cpu` and the same frame rendered with `--backend gpu`, and uses only the CPU.
It prints one JSON document on stdout with the keys `max_channel_diff` (0 to 255), `mean_channel_diff`, `tolerance` (the CPU-versus-GPU thresholds, `{"max_channel_diff": 72, "mean_channel_diff": 0.15}`) and `within_tolerance`.
It exits 0 when the images are within the tolerance, 1 when they differ by more than it allows (the JSON is still printed), differ in size, or a file cannot be read or decoded, and 2 for a wrong number of arguments.
