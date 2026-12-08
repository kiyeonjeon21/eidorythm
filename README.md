# Eidorythm

Eidorythm is at milestone M3: on top of the M1 foundations of a Rust media renderer and the M2 project file format and command-line tool, it evaluates a composition at an exact point in time.

## What exists

- `crates/eidorythm-time`: exact rational time with normalized integer timestamps, durations, half-open ranges, frame rates, frame and time conversion, decimal parsing without floats, and time remapping, all with checked arithmetic.
- `crates/eidorythm-render`: a backend-independent draw list, a `Renderer` trait, a CPU backend on `vello_cpu`, and an offscreen GPU backend on Vello and wgpu behind the `gpu` cargo feature (on by default).
- Text is shaped by Parley from the bundled Inter font in `fixtures/fonts`.
- A `probe` example renders one fixed scene on both backends and compares them.
- `crates/eidorythm-scene`: the `.eido` Media IR, a versioned JSON project format with assets, compositions and eight node kinds, strict loading, semantic validation with structured errors and resource limits, canonical lossless saving, and a JSON Schema generated from the data model.
- `crates/eidorythm-eval`: pure evaluation of a composition at an exact time, with linear, step and cubic Bezier easing, time offsets, repetition, half-open visibility intervals and nested compositions, resolving world transforms, accumulated opacity, draw order and visibility into one flat scene.
- `crates/eidorythm-cli`: the `eidorythm` command-line tool over `eidorythm-scene` and `eidorythm-eval`.
- Valid and deliberately broken example projects in `fixtures/projects`.

Neither backend opens a window.
Projects are evaluated at a point in time but not rendered yet, and the CLI does not use the GPU.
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
cargo run -p eidorythm-cli -- schema
```

- `init <dir>`: creates `<dir>` if needed and writes a small starter project to `<dir>/project.eido` in canonical form; an existing file is never overwritten.
- `validate <file>`: loads and checks a project and reports every problem found; with `--json` it prints `{"valid": .., "errors": [..]}`.
- `inspect <file>`: lists the assets and, for each composition, its canvas size, frame rate, duration, frame count and every node with its id and kind.
- `inspect <file> --time <t>`: evaluates a composition at time `<t>` in seconds and prints every node back to front with its visibility, accumulated opacity, world transform and resolved values; with `--json` the document is the evaluated scene with the keys `composition`, `time`, `width`, `height` and `nodes`.
- `--composition <id>`: chooses the composition `inspect --time` evaluates; it defaults to the first composition and requires `--time`.
- `tree <file>`: prints each composition and its nodes as an indented hierarchy, or as nested JSON with `--json`.
- `schema`: prints the JSON Schema of the `.eido` format.

`init`, `validate`, `inspect` and `tree` take `--json`, which makes them print exactly one JSON document on stdout, also on failure.
A failure is `{"errors": [..]}` (with `"valid": false` for `validate`), and each error has a `code`, a JSON Pointer `path`, a `node_id` (or `null`) and a `message`.
Without `--json`, problems are printed on stderr as `error[code] path (node "id"): message` lines.

`--time` is exact and never goes through a floating point number: it accepts an integer (`2`), a fraction (`1001/500`) or a decimal (`2.002`), and `1001/500` and `2.002` give the same output.
A negative time is written with an equals sign, as in `--time=-1`, so that it is not read as an option.
A time that cannot be parsed is a bad argument.

The CLI exits 0 on success, 1 when the project is invalid, a file cannot be read or written, or the evaluation fails (an unknown composition, or a time below 0 or at or after the composition's duration), and 2 for bad arguments.

The format, its error codes and limits are described in `docs/MEDIA_IR.md`, and how time is stored and evaluated in `docs/TEMPORAL_MODEL.md`.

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
The bundled Inter font is under the SIL Open Font License 1.1, see `fixtures/fonts/Inter-LICENSE.txt`.
