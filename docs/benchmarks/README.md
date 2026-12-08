# Recorded benchmark run

This directory holds one recorded run of `eidorythm benchmark --json` on the CPU backend.
[`flagship-cpu.json`](flagship-cpu.json) is the command's standard output, saved byte for byte.
Every performance number quoted in the project README comes from that file; this page names where, when and how it was measured.

## Recorded commit

The binary was built from commit 8ed5fe6d799737790a1b828e60a039c67e114fb4 with a clean working tree.
That commit contains the M8 fixes to the flagship fades, Demo E and Demo C, the `benchmark` command and the Criterion benchmarks.

## When and where

- Date: 2026-12-08, 17:57 KST.
- Machine: MacBook Air (model identifier Mac17,4).
- CPU: Apple M5, 10 cores (4 Super and 6 Efficiency), as `sysctl -n machdep.cpu.brand_string hw.ncpu` and `system_profiler SPHardwareDataType` report.
- Memory: 32 GB (`hw.memsize` 34359738368 bytes).
- OS: macOS 26.7.1, build 25G241 (`sw_vers`).
- Rust: `rustc 1.94.1 (e408947bf 2026-03-25)`.
- FFmpeg: `ffmpeg version 8.1 Copyright (c) 2000-2026 the FFmpeg developers`, the Homebrew build found on `PATH`.
- Build profile: release (`cargo build --release`, the workspace's default release profile).
- Backend: `vello_cpu` on the CPU; no GPU was opened.

The machine ran on battery power (`pmset -g batt`) with no other heavy process running.

## Commands

From the repository root, at the recorded commit:

```sh
git status --porcelain            # empty: the tree matches the commit
cargo build --release -p eidorythm-cli
target/release/eidorythm benchmark --json > /dev/null              # warm-up run, discarded
target/release/eidorythm benchmark --json > docs/benchmarks/flagship-cpu.json
```

The first run only warms the file cache and the CPU; the second run is the record.
Both use the defaults: the CPU backend, the flagship's own canvas size and the default sample counts the JSON lists under `workload`.

## What the workload is

The workload is built into the binary, so the command reads no file: the flagship project [`examples/flagship.eido`](../../examples/flagship.eido) and the edit batch [`examples/flagship-edit.json`](../../examples/flagship-edit.json), which changes the text of the intro title.
The sample frames are spread evenly over the whole composition, so they cover the intro, the chart and the end card.
Every time is wall-clock time measured with `std::time::Instant` around one phase, in milliseconds.

## The keys of the JSON

- `workload`: what was measured.
  `project` is the built-in project, `composition` its measured composition, `width` and `height` the canvas of every CPU frame in pixels, `frame_rate` the composition's frame rate, `frames` the number of sample frames and `edit_samples` the number of edit samples.
- `backend`: the backend every CPU measurement ran on, with its `name` and `kind`.
- `initialization`: measured once.
  `load_validate_ms` is parsing and validating the project text, `backend_ms` creating the CPU backend, `assets_ms` loading the image and font files the composition uses (the flagship declares none), and `total_ms` the sum of the three.
- `time_to_first_frame_ms`: from the start of initialization until the first sample frame is rendered in memory.
- `evaluation`: evaluating the composition at each sample time, without rendering.
- `render`: lowering and rasterizing each evaluated sample frame on the CPU, without evaluation or encoding.
  `frames_per_second` is `1000 / mean_ms`, the rendering rate alone.
- `encoding.png`: encoding each rendered sample frame as a PNG in memory, without writing a file.
- `encoding.mp4`: the sample frames piped to `ffmpeg` and encoded as H.264 into a temporary directory that is removed afterwards.
  `total_ms` is the whole pipeline from starting FFmpeg to the finished file, `render_ms` the part spent evaluating and rendering, and `encode_ms` the rest: converting and piping the frames and FFmpeg's encoding.
  Without FFmpeg it is `{"status": "skipped", "reason": ...}`.
- `incremental_edit`: on a fresh copy of the project (the copy is not timed), applying the edit batch, which validates the edited project, then evaluating it where the edited title is shown and rendering that frame.
  The summary keys are per sample totals; `apply_ms`, `evaluate_ms` and `render_ms` are the means of the three parts.
- `peak_rss_bytes`: the peak resident set size of the process at the end of the run, through `getrusage`.
- `gpu`: `{"status": "not_requested"}`, because the run did not ask for the GPU sample.

The phases with many samples (`evaluation`, `render`, `encoding.png` and `incremental_edit`) report `samples`, `mean_ms`, `median_ms`, `min_ms` and `max_ms`.
The median of an even count is the mean of the two middle samples.

## Reproducing

Check out the recorded commit (or a later one), then run the commands above on an otherwise idle machine and compare your JSON with [`flagship-cpu.json`](flagship-cpu.json).
Figures depend on the machine, its power and thermal state and the FFmpeg build, so expect differences on other hardware.
`eidorythm benchmark` without `--json` prints the same figures as text.

The JSON records one run of a few dozen frames, which is enough to show the size of each phase but not to detect small changes.
For statistically sampled estimates use the Criterion benchmarks, `cargo bench -p eidorythm-sdk --bench flagship`, which write their reports under `target/criterion`; their results are not recorded here.
