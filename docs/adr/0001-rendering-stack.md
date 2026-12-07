# ADR 0001: Rendering stack

- Status: Accepted (tolerance and probe sections are completed together with the GPU backend)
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
| `serde_json` | (added with the probe) | (added with the probe) | | Probe JSON output |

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

`eidorythm-render` has a `gpu` feature, enabled by default, which is the only thing that enables the optional `vello` and `wgpu` dependencies.
`cargo tree -p eidorythm-render --no-default-features -e normal` contains no `wgpu` and no `vello` crate; only `vello_cpu` and its `vello_common` remain.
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

## CPU versus GPU tolerance

To be completed with the GPU backend: the measured maximum and mean channel differences, the thresholds the probe and the comparison test apply, and why the backends differ.

## Probe command

To be completed with the probe example: the exact command, its options and the JSON it prints.

## Consequences

- Upgrading any crate in the table means re-running `cargo tree -d` and keeping `wgpu`, `peniko`, `kurbo` and the font handle on one version each.
- Moving to `parley` 0.14 requires a toolchain of Rust 1.96 or newer, and removes the duplicate `skrifa`.
- A build without the `gpu` feature carries no GPU dependency and still renders every draw command on the CPU.
