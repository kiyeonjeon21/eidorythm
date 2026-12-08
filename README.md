# Eidorythm

Eidorythm is at milestone M6: on top of the M1 foundations of a Rust media renderer, the M2 project file format and command-line tool, the M3 evaluation of a composition at an exact point in time, the M4 rendering of one moment to a PNG file and the M5 flagship project, it renders whole projects on the GPU or the CPU, exports them as PNG sequences and H.264 MP4 video, and reports the rendering environment of the machine.

## What exists

- `crates/eidorythm-time`: exact rational time with normalized integer timestamps, durations, half-open ranges, frame rates, frame and time conversion, decimal parsing without floats, and time remapping, all with checked arithmetic.
- `crates/eidorythm-render`: a backend-independent draw list, a `Renderer` trait, a CPU backend on `vello_cpu`, and an offscreen GPU backend on Vello and wgpu behind the `gpu` cargo feature.
- Text is shaped by Parley from the bundled Inter Regular and Inter SemiBold fonts in `fixtures/fonts`, with optional letter spacing.
- A `probe` example renders one fixed scene on both backends and compares them, and a `png_diff` example compares two PNG files against the CPU-versus-GPU tolerance (see [png_diff](#png_diff)).
- `crates/eidorythm-scene`: the `.eido` Media IR, a versioned JSON project format with assets, compositions and eight node kinds, strict loading, semantic validation with structured errors and resource limits, canonical lossless saving, and a JSON Schema generated from the data model.
- `crates/eidorythm-eval`: pure evaluation of a composition at an exact time, with linear, step and cubic Bezier easing, time offsets, repetition, half-open visibility intervals and nested compositions, resolving world transforms, accumulated opacity, draw order and visibility into one flat scene.
- Lowering in `eidorythm-render`: an evaluated scene becomes a draw list of fills, strokes, clips, glyph runs and images, each with its world transform and accumulated opacity.
- Asset loading in `eidorythm-render`: the PNG images and fonts an evaluated scene draws are read relative to the project file, with a size limit per file.
- Golden-image tests, one per primitive, render small projects from `fixtures/golden` and compare them with committed PNGs.
- `crates/eidorythm-sdk`: the facade the command-line tool is built on.
  It loads and evaluates a project, selects a backend once and renders frames on it, exports PNG sequences and MP4 video (through an `ffmpeg` process) while holding one frame in memory at a time, and reports the rendering environment.
  Its `gpu` cargo feature, off by default, enables the GPU backend.
- `crates/eidorythm-cli`: the `eidorythm` command-line tool on top of `eidorythm-sdk`.
  Its `gpu` cargo feature, on by default, enables the GPU backend.
- `examples/flagship.eido`: a 10 second, 1920 by 1080 motion graphics piece made of original vector shapes and text in the bundled fonts (see [Flagship](#flagship)).
- Valid and deliberately broken example projects in `fixtures/projects`.

Neither backend opens a window.
`frame` and `render` render on the GPU when one is usable and on the CPU otherwise, or on the backend `--backend` names, and always report the backend that actually rendered (see [Backends](#backends)).
How frames are rendered and exported, and the conventions every backend follows, are described in `docs/RENDERING.md`.
The rendering stack, its versions and licenses, and the CPU-versus-GPU tolerance are recorded in `docs/adr/0001-rendering-stack.md`.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --no-default-features -- -D warnings
cargo test --workspace
```

`cargo test --workspace` compares the GPU backend with the CPU backend on the probe scene at 800 by 600 and 320 by 240 (`cpu_gpu_within_tolerance`).
Every other test that renders, including every SDK and CLI test, renders on the CPU backend, so `cargo test --workspace -- --skip cpu_gpu_within_tolerance` opens no GPU device.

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

GPU work follows these safety limits:

- Every canvas stays within `MAX_DIMENSION` (8192 pixels per side) and `MAX_PIXELS` (16777216 pixels in total, 4096 by 4096).
  Both backends refuse a larger canvas with `limit_canvas_size` before any GPU work starts, because Vello 0.12.1 hangs on it and a hung GPU submission cannot be cancelled.
- GPU test runs stay few and small: the default comparison and the `project_cpu_gpu_` tests use canvases of at most 960 by 540, and the CPU backend is the default for every new test.
- The 4096 by 4096 comparison fills half of Vello's command buffer, so it is never run casually, and only on its own.
- No GPU render is run to stress the GPU or to find its limits, and GPU processes are never run in parallel.

## CLI

```sh
cargo run -p eidorythm-cli -- init my-project
cargo run -p eidorythm-cli -- validate fixtures/projects/valid/comprehensive.eido --json
cargo run -p eidorythm-cli -- inspect fixtures/projects/valid/comprehensive.eido --json
cargo run -p eidorythm-cli -- inspect fixtures/projects/valid/comprehensive.eido --time 1.25 --json
cargo run -p eidorythm-cli -- tree fixtures/projects/valid/comprehensive.eido
cargo run -p eidorythm-cli -- frame examples/flagship.eido --time 2.5 --output frame.png
cargo run -p eidorythm-cli -- frame examples/flagship.eido --time 2.5 --backend cpu --output frame.png
cargo run --release -p eidorythm-cli -- render examples/flagship.eido --output flagship.mp4
cargo run --release -p eidorythm-cli -- render examples/flagship.eido --frames 0..30 --output frames
cargo run -p eidorythm-cli -- doctor
cargo run -p eidorythm-cli -- schema
```

Use a release build, `cargo run --release`, for full renders: the debug build is unoptimized and meant for development.

- `init <dir>`: creates `<dir>` if needed and writes a small starter project to `<dir>/project.eido` in canonical form; an existing file is never overwritten.
- `validate <file>`: loads and checks a project and reports every problem found; with `--json` it prints `{"valid": .., "errors": [..]}`.
- `inspect <file>`: lists the assets and, for each composition, its canvas size, frame rate, duration, frame count and every node with its id and kind.
- `inspect <file> --time <t>`: evaluates a composition at time `<t>` in seconds and prints every node back to front with its visibility, accumulated opacity, world transform and resolved values; with `--json` the document is the evaluated scene with the keys `composition`, `time`, `width`, `height` and `nodes`.
  Each node carries its nesting `depth`, 1 for a top-level node, and the text output indents each node by it.
- `--composition <id>`: chooses the composition `inspect --time` evaluates; it defaults to the first composition and requires `--time`.
- `tree <file>`: prints each composition and its nodes as an indented hierarchy, or as nested JSON with `--json`.
- `frame <file> --time <t> --output <png>`: renders the composition at time `<t>` in seconds on the selected backend and writes it as an 8-bit RGBA PNG; an existing file at `<png>` is replaced.
- `render <file> --output <mp4 or dir>`: renders frames of a composition to an H.264 MP4 video or a directory of PNG files (see [render](#render)).
- `doctor`: reports the GPU adapter, the backends, FFmpeg and the canvas limits (see [doctor](#doctor)).
- `schema`: prints the JSON Schema of the `.eido` format.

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
GPU output is compared with the CPU output against the CPU-versus-GPU tolerance of `docs/adr/0001-rendering-stack.md`, and is not claimed to be byte for byte identical to it.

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

An MP4 video is encoded like this:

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
cargo build --release -p eidorythm-cli --no-default-features
```

This builds an `eidorythm` binary without the `gpu` feature and with no GPU dependency: `cargo tree -p eidorythm-cli --no-default-features -e normal` lists no `wgpu` and no `vello` crate other than `vello_cpu` and `vello_common`.
In it, `--backend auto` always renders on the CPU, `--backend gpu` fails with `backend_unavailable` and a message that names the `gpu` feature, and `doctor` reports the GPU as unavailable with a reason that names the feature.

### JSON output, errors and exit codes

`init`, `validate`, `inspect`, `tree`, `frame`, `render` and `doctor` take `--json`, which makes them print exactly one JSON document on stdout, also on failure.
A failure is `{"errors": [..]}` (with `"valid": false` for `validate`), and each error has a `code`, a JSON Pointer `path`, a `node_id` (or `null`) and a `message`.
Without `--json`, problems are printed on stderr as `error[code] path (node "id"): message` lines.

`--time` is exact and never goes through a floating point number: it accepts an integer (`2`), a fraction (`1001/500`) or a decimal (`2.002`), and `1001/500` and `2.002` give the same output.
A negative time is written with an equals sign, as in `--time=-1`, so that it is not read as an option.
A time that cannot be parsed is a bad argument.

The CLI exits 0 on success, 1 when the project is invalid, a file cannot be read or written, the evaluation fails (an unknown composition, or a time below 0 or at or after the composition's duration), or rendering or export fails, and 2 for bad arguments.
`frame` and `render` also exit 1 when an image or font file a frame needs is missing or unreadable (`asset_unreadable`), when such a file does not decode (`asset_decode_failed`), when the requested size is outside the renderer limits (`limit_canvas_size`), when the scene cannot be rendered (`render_failed`), when `--backend gpu` cannot be used (`backend_unavailable`), and when a file cannot be written (`io_error`), for example because the output directory of `frame` does not exist.
`render` also exits 1 when MP4 output is asked for and no `ffmpeg` is on `PATH` (`ffmpeg_not_found`), when FFmpeg cannot be started, stops accepting frames or exits with a failure status (`ffmpeg_failed`), for an odd MP4 size (`value_out_of_range`), for an empty frame range, a range that ends after the composition's last frame, or a duration that is not positive or is longer than the composition (`time_out_of_range`), and for more than 216000 frames (`limit_frame_count`).
A time outside the composition is `time_out_of_range` and an unknown composition id is `unknown_composition`.
`frame` writes the PNG to a temporary file beside the output and renames it into place only after rendering succeeded, so a failed `frame` leaves no output file behind.
Passing only one of `--width` and `--height`, a malformed `--frames` range, and `--duration` together with `--frames` are bad arguments.

The format, its error codes and limits are described in `docs/MEDIA_IR.md`, and how time is stored and evaluated in `docs/TEMPORAL_MODEL.md`.

## Flagship

`examples/flagship.eido` is one composition, `flagship`, of 1920 by 1080 pixels at 30 frames per second, lasting exactly 10 seconds.
It has 300 frames, so the last frame starts at 299/30 seconds (about 9.967 s), and `--time 10` is already past the end.
`render examples/flagship.eido --output flagship.mp4` writes all 300 frames as a 10 second, 1920 by 1080, 30 fps H.264 video.
It uses no asset files: every shape is an original vector shape and all text uses the bundled Inter fonts (`font: null`).
Body text, labels and the tagline are set in Inter Regular (`font_weight: regular`).
The two headline lines, the chart title and the wordmark are set in Inter SemiBold (`font_weight: semibold`) with slightly tightened `letter_spacing`, and the eyebrow line is tracked out with positive `letter_spacing`.

| Segment | Start | End | What plays |
| --- | --- | --- | --- |
| Intro | 0 s | 3 s | An orbit of a ring, a rotating rounded square, a dot and a triangle is on screen from the first frame; the eyebrow line, the two title lines and the subtitle slide and fade in from 0.1 s to 1.8 s, and the whole intro fades out from 2.6 s. |
| Chart | 3 s | 7 s | A bar chart of five weeks: the title, grid, axis and labels, with a 0 label at the baseline, appear from 3 s; the five bars, each with rounded top corners and a square bottom on the axis, rise from the baseline one after another from 3.5 s to 5.5 s, each value appears as its bar finishes, the last bar turns from blue to coral from 5.5 s to 5.9 s, and the chart fades out from 6.6 s. |
| End card | 7 s | 10 s | The mark, an abstract symbol of a diamond inside a thin orbit ring on a rounded tile, spins and scales in, the word Eidorythm slides in beside it and the tagline `Form. Time. Computation.` fades in by 8.5 s; a small dot keeps circling the orbit at a steady speed until the last frame, so the card never freezes while the wordmark and tagline stay still. |

A thin progress line along the bottom edge grows across the whole 10 seconds.
The intro, the chart and the end card are groups shown through the `visibility` intervals `[0, 3)`, `[3, 7)` and `[7, 10)`.
The chart and the end card have a `time_offset` of 3 and 7 seconds, so their keyframes are written in their own local time.
Each bar is a group clipped to the bar's final box, whose bottom edge lies on the axis at y 900, holding a `rounded_rect` that is taller than the box by its corner radius and slides up from below the baseline.
Its top corners therefore stay circular at every frame, and the clip cuts its bottom square on the axis.

The background is the first node, `background`, a 1920 by 1080 `rect` whose `fill` is the single background color of the piece (`/compositions/0/nodes/0/content/fill/static`, `r` 0.043, `g` 0.059, `b` 0.118).
Changing that one value changes the background of every frame.

The file is stored in canonical form: loading it and saving it with `to_canonical_string` gives the same bytes, which `cargo test -p eidorythm-render --test flagship` checks.
The same test checks that the frames are not blank, differ over time and show the bars growing, that the display text is semibold with negative letter spacing and the eyebrow has positive letter spacing, that every bar is clipped on the baseline around a rounded fill, that the 0 label matches the 10 label, and that the tagline is `Form. Time. Computation.`.
It also checks that something in the end card changes on every frame from 7.5 s to the last frame, and that this motion stays subtle: fewer than 5 percent of the pixels change from 8 s to the last frame, and the wordmark and tagline stay fully opaque within 8 pixels of their place from 8.5 s on.

## Golden tests

Each rendering primitive has a golden-image test that renders a small project from `fixtures/golden` on the CPU backend and compares it with the PNG committed beside it, within the tolerance stated in `docs/RENDERING.md`:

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

## License

MIT, see `LICENSE`.
The bundled Inter fonts are under the SIL Open Font License 1.1, see `fixtures/fonts/Inter-LICENSE.txt`.
