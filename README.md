# Eidorythm

Eidorythm is at milestone M4: on top of the M1 foundations of a Rust media renderer, the M2 project file format and command-line tool and the M3 evaluation of a composition at an exact point in time, it renders one moment of a project to a PNG file.

## What exists

- `crates/eidorythm-time`: exact rational time with normalized integer timestamps, durations, half-open ranges, frame rates, frame and time conversion, decimal parsing without floats, and time remapping, all with checked arithmetic.
- `crates/eidorythm-render`: a backend-independent draw list, a `Renderer` trait, a CPU backend on `vello_cpu`, and an offscreen GPU backend on Vello and wgpu behind the `gpu` cargo feature (on by default).
- Text is shaped by Parley from the bundled Inter Regular and Inter SemiBold fonts in `fixtures/fonts`, with optional letter spacing.
- A `probe` example renders one fixed scene on both backends and compares them.
- `crates/eidorythm-scene`: the `.eido` Media IR, a versioned JSON project format with assets, compositions and eight node kinds, strict loading, semantic validation with structured errors and resource limits, canonical lossless saving, and a JSON Schema generated from the data model.
- `crates/eidorythm-eval`: pure evaluation of a composition at an exact time, with linear, step and cubic Bezier easing, time offsets, repetition, half-open visibility intervals and nested compositions, resolving world transforms, accumulated opacity, draw order and visibility into one flat scene.
- Lowering in `eidorythm-render`: an evaluated scene becomes a draw list of fills, strokes, clips, glyph runs and images, each with its world transform and accumulated opacity.
- Asset loading in `eidorythm-render`: the PNG images and fonts an evaluated scene draws are read relative to the project file, with a size limit per file.
- Golden-image tests, one per primitive, render small projects from `fixtures/golden` and compare them with committed PNGs.
- `crates/eidorythm-cli`: the `eidorythm` command-line tool over `eidorythm-scene`, `eidorythm-eval` and `eidorythm-render`.
- `examples/flagship.eido`: a 10 second, 1920 by 1080 motion graphics piece made of original vector shapes and text in the bundled fonts (see [Flagship](#flagship)).
- Valid and deliberately broken example projects in `fixtures/projects`.

Neither backend opens a window.
The `frame` command renders on the CPU backend only and never initializes a GPU.
How frames are rendered, and the conventions every backend follows, are described in `docs/RENDERING.md`.
The rendering stack, its versions and licenses, and the CPU-versus-GPU tolerance are recorded in `docs/adr/0001-rendering-stack.md`.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo test --workspace` compares the GPU backend with the CPU backend at 800 by 600 and 320 by 240.
The comparison at the largest accepted canvas, 4096 by 4096, is opt-in because it pushes Vello close to the limit where a GPU submission hangs:

```sh
cargo test -p eidorythm-render --test gpu_compare -- --ignored
```

## CLI

```sh
cargo run -p eidorythm-cli -- init my-project
cargo run -p eidorythm-cli -- validate fixtures/projects/valid/comprehensive.eido --json
cargo run -p eidorythm-cli -- inspect fixtures/projects/valid/comprehensive.eido --json
cargo run -p eidorythm-cli -- inspect fixtures/projects/valid/comprehensive.eido --time 1.25 --json
cargo run -p eidorythm-cli -- tree fixtures/projects/valid/comprehensive.eido
cargo run -p eidorythm-cli -- frame examples/flagship.eido --time 2.5 --output frame.png
cargo run -p eidorythm-cli -- schema
```

- `init <dir>`: creates `<dir>` if needed and writes a small starter project to `<dir>/project.eido` in canonical form; an existing file is never overwritten.
- `validate <file>`: loads and checks a project and reports every problem found; with `--json` it prints `{"valid": .., "errors": [..]}`.
- `inspect <file>`: lists the assets and, for each composition, its canvas size, frame rate, duration, frame count and every node with its id and kind.
- `inspect <file> --time <t>`: evaluates a composition at time `<t>` in seconds and prints every node back to front with its visibility, accumulated opacity, world transform and resolved values; with `--json` the document is the evaluated scene with the keys `composition`, `time`, `width`, `height` and `nodes`.
  Each node carries its nesting `depth`, 1 for a top-level node, and the text output indents each node by it.
- `--composition <id>`: chooses the composition `inspect --time` evaluates; it defaults to the first composition and requires `--time`.
- `tree <file>`: prints each composition and its nodes as an indented hierarchy, or as nested JSON with `--json`.
- `frame <file> --time <t> --output <png>`: renders the composition at time `<t>` in seconds on the CPU backend and writes it as an 8-bit RGBA PNG; an existing file at `<png>` is replaced.
- `schema`: prints the JSON Schema of the `.eido` format.

`frame` takes these options:

- `--time <t>`: the time to render, required.
- `--output <png>`: the PNG file to write, required; its directory must exist.
- `--composition <id>`: the composition to render, by default the first one; it is rendered at its own canvas size.
- `--width <px>` and `--height <px>`: the size of the image, given together; the canvas is scaled to fit, and each side may be 1 to 8192 pixels with at most 16777216 pixels in total.
- `--json`: prints one JSON document with the keys `output` (the written path), `composition`, `time` (exact, as in `"5/2"`), `width`, `height` and `backend`, whose `name` is `vello_cpu` and `kind` is `cpu`.

Without `--json`, `frame` prints one line such as `wrote frame.png (1920x1080, backend vello_cpu on the CPU)`.

`init`, `validate`, `inspect`, `tree` and `frame` take `--json`, which makes them print exactly one JSON document on stdout, also on failure.
A failure is `{"errors": [..]}` (with `"valid": false` for `validate`), and each error has a `code`, a JSON Pointer `path`, a `node_id` (or `null`) and a `message`.
Without `--json`, problems are printed on stderr as `error[code] path (node "id"): message` lines.

`--time` is exact and never goes through a floating point number: it accepts an integer (`2`), a fraction (`1001/500`) or a decimal (`2.002`), and `1001/500` and `2.002` give the same output.
A negative time is written with an equals sign, as in `--time=-1`, so that it is not read as an option.
A time that cannot be parsed is a bad argument.

The CLI exits 0 on success, 1 when the project is invalid, a file cannot be read or written, or the evaluation fails (an unknown composition, or a time below 0 or at or after the composition's duration), and 2 for bad arguments.
`frame` also exits 1 when an image or font file the frame needs is missing or unreadable (`asset_unreadable`), when such a file does not decode (`asset_decode_failed`), when the requested size is outside the renderer limits (`limit_canvas_size`), when the scene cannot be rendered (`render_failed`), and when the PNG cannot be written (`io_error`), for example because the output directory does not exist.
A time outside the composition is `time_out_of_range` and an unknown composition id is `unknown_composition`.
`frame` writes the PNG to a temporary file beside the output and renames it into place only after rendering succeeded, so a failed `frame` leaves no output file behind.
Passing only one of `--width` and `--height` is a bad argument.

The format, its error codes and limits are described in `docs/MEDIA_IR.md`, and how time is stored and evaluated in `docs/TEMPORAL_MODEL.md`.

## Flagship

`examples/flagship.eido` is one composition, `flagship`, of 1920 by 1080 pixels at 30 frames per second, lasting exactly 10 seconds.
It has 300 frames, so the last frame starts at 299/30 seconds (about 9.967 s), and `--time 10` is already past the end.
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

## License

MIT, see `LICENSE`.
The bundled Inter fonts are under the SIL Open Font License 1.1, see `fixtures/fonts/Inter-LICENSE.txt`.
