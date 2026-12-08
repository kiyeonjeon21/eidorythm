# ADR 0003: MP4 export through an external ffmpeg process with bounded buffering

- Status: Accepted
- Date: 2026-12-08

## Context

Eidorythm renders frames itself, but a video also needs a codec and a container.
Writing an H.264 encoder is out of scope, and the runtime must keep working where no encoder is installed.

Linking FFmpeg's libraries into the binary would need foreign function bindings, which means `unsafe` code that the workspace forbids (`unsafe_code = "forbid"`), a C toolchain and FFmpeg's development files on every build machine, and a license review of whatever FFmpeg build is linked or redistributed, since `libx264` is GPL-licensed.
Bundling an `ffmpeg` binary raises the same distribution question.

A video export also must not hold the whole video in memory: the flagship is 300 frames of 1920 by 1080, about 2.5 GB of RGBA pixels, and a composition may have up to `MAX_FRAMES` (216000) frames.

## Decision

### FFmpeg is a separate program the user installs

MP4 export runs the `ffmpeg` program as a child process.
It is not linked, bundled or downloaded.

- It is looked up only on `PATH`, as the first directory there holding an executable regular file named `ffmpeg` (`find_ffmpeg` and `find_ffmpeg_in` in `crates/eidorythm-sdk/src/ffmpeg.rs`); empty `PATH` entries are skipped rather than read as the current directory, and nothing outside `PATH` is searched.
- Without it, an MP4 export is `ffmpeg_not_found` before any frame is rendered, and nothing is written; the message points to the PNG sequence, which needs no FFmpeg.
- `eidorythm doctor` reports whether `ffmpeg` was found, its path and its version.

### The command line

The frames go to FFmpeg's stdin as raw video, and FFmpeg writes an MP4:

```text
ffmpeg -hide_banner -loglevel error -y
       -f rawvideo -pix_fmt rgb24 -s <W>x<H> -r <num>/<den> -i - -an
       -c:v libx264 -pix_fmt yuv420p -movflags +faststart -f mp4 <temporary file>
```

- Each RGBA frame is composited over opaque black into packed 8-bit RGB, each channel becoming `c * a / 255` rounded to the nearest integer, because the video has no alpha channel.
- The frame rate is passed as the exact fraction of the output frame rate, so 30000/1001 stays exact.
- `yuv420p` stores color at half resolution in both directions, so an odd width or height is `value_out_of_range` before anything is rendered.
- There is no audio track (`-an`), and the index is written at the front of the file (`+faststart`).

### The output appears only when encoding succeeded

FFmpeg writes to a hidden temporary file beside the output, `.<name>.<pid>.tmp`.
Only after every frame was written, stdin closed and FFmpeg exited with status 0 is the file renamed onto the output path.
If a frame cannot be rendered, FFmpeg stops accepting frames or exits with a failure status, FFmpeg is killed and waited for, the temporary file is removed, and an existing output file is left as it was.
An FFmpeg failure is `ffmpeg_failed`, and its message ends with the last lines FFmpeg wrote to stderr.

### Bounded buffering

- The backend is selected and the assets are loaded once; then each frame is evaluated, lowered, rendered, converted and written to FFmpeg's stdin before the next frame is evaluated.
  One rendered RGBA frame and one RGB conversion buffer, reused for every frame, are held at a time.
- Writing to stdin blocks while FFmpeg's pipe is full, so rendering can never run ahead of encoding and no queue of frames builds up.
- FFmpeg's stderr is drained on a separate thread that keeps only its last 4096 bytes (`STDERR_TAIL_BYTES`), so FFmpeg never blocks on a full stderr pipe and its log never grows without bound in memory.

PNG sequence export follows the same one-frame-at-a-time loop and writes each frame through a temporary file that is renamed into place.

## Consequences

- The runtime builds and renders with no FFmpeg anywhere; only MP4 output needs it, and its absence is a clear, structured error.
- Eidorythm redistributes no codec, so the codec's license is between the user and the FFmpeg build they installed.
- The encoder settings are fixed: H.264 through `libx264`, `yuv420p`, FFmpeg's default quality for `libx264`, no audio.
  An FFmpeg build without `libx264` fails with `ffmpeg_failed`, and its stderr says why.
- Memory use of an export does not grow with its length.
- Starting a process and copying frames through a pipe costs time per export and per frame; `eidorythm benchmark` reports this cost as `encoding.mp4.encode_ms`, apart from rendering (see [ADR 0005](0005-benchmark-methodology.md)).
- A different encoder, hardware encoding, audio or other containers would be new decisions; the frame sink interface of `encode_mp4` (one frame at a time) is the seam where they would attach.
