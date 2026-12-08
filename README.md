# Eidorythm

Eidorythm is at milestone M1: the foundations of a Rust media renderer.

## What exists

- `crates/eidorythm-time`: exact rational time with normalized integer timestamps, durations, half-open ranges, frame rates, frame and time conversion, decimal parsing without floats, and time remapping, all with checked arithmetic.
- `crates/eidorythm-render`: a backend-independent draw list, a `Renderer` trait, a CPU backend on `vello_cpu`, and an offscreen GPU backend on Vello and wgpu behind the `gpu` cargo feature (on by default).
- Text is shaped by Parley from the bundled Inter font in `fixtures/fonts`.
- A `probe` example renders one fixed scene on both backends and compares them.

Neither backend opens a window.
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
