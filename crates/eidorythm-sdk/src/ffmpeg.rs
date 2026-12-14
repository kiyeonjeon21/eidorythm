//! Finding the `ffmpeg` program and encoding MP4 video with it.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::thread::{self, JoinHandle};

use eidorythm_render::RgbaImage;
use eidorythm_scene::{Diagnostic, ErrorCode};

use crate::export::ExportPlan;
use crate::frame::temporary_path;
use crate::project::io_error;

/// The file name of the FFmpeg program.
const PROGRAM: &str = if cfg!(windows) {
    "ffmpeg.exe"
} else {
    "ffmpeg"
};

/// How many bytes of FFmpeg's stderr are kept for error messages: the last
/// ones, which hold the error.
const STDERR_TAIL_BYTES: usize = 4096;

/// An `ffmpeg` program found by [`find_ffmpeg`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ffmpeg {
    path: PathBuf,
}

impl Ffmpeg {
    /// The path of the program, as found on `PATH` (symbolic links are not
    /// resolved).
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The version FFmpeg reports, such as `8.1`: the third word of the first
    /// line `ffmpeg -version` prints. `None` when the program cannot be run or
    /// prints something else.
    #[must_use]
    pub fn version(&self) -> Option<String> {
        let output = Command::new(&self.path)
            .arg("-version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines()
            .next()?
            .split_whitespace()
            .nth(2)
            .map(str::to_owned)
    }
}

/// Finds the `ffmpeg` program on `PATH`: the first entry that holds an
/// executable regular file named `ffmpeg`.
///
/// Nothing outside `PATH` is searched; see [`find_ffmpeg_in`].
#[must_use]
pub fn find_ffmpeg() -> Option<Ffmpeg> {
    let paths = env::var_os("PATH")?;
    find_ffmpeg_in(env::split_paths(&paths))
}

/// Finds the `ffmpeg` program in the directories `paths`, in order: the first
/// one that holds an executable regular file (or a link to one) named
/// `ffmpeg`. The reported path is the directory joined with the name.
///
/// Empty entries are skipped rather than read as the current directory.
#[must_use]
pub fn find_ffmpeg_in<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> Option<Ffmpeg> {
    paths.into_iter().find_map(|dir| {
        let dir = dir.as_ref();
        if dir.as_os_str().is_empty() {
            return None;
        }
        let path = dir.join(PROGRAM);
        is_executable_file(&path).then_some(Ffmpeg { path })
    })
}

/// Whether `path` is, or links to, a regular file anyone may execute.
fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// The diagnostic for an MP4 export without FFmpeg.
#[must_use]
pub fn ffmpeg_not_found() -> Diagnostic {
    Diagnostic::new(
        ErrorCode::FfmpegNotFound,
        "",
        "FFmpeg is required for MP4 output, and no `ffmpeg` program was found on PATH; install FFmpeg, or write a PNG sequence to a directory, which needs no FFmpeg",
    )
}

/// Encodes the frames `render` produces as an MP4 at `output` with `ffmpeg`.
///
/// `render` gets a sink that takes one frame at a time and writes it to
/// FFmpeg's stdin. FFmpeg writes to a hidden temporary file next to `output`,
/// which is renamed onto `output` only once every frame was written, stdin
/// closed and FFmpeg exited with status 0. On any failure, and when `render`
/// returns an error because the caller cancelled the export, FFmpeg is killed
/// and waited for and the temporary file removed; `output` is never touched.
pub(crate) fn encode_mp4(
    ffmpeg: &Ffmpeg,
    plan: &ExportPlan,
    output: &Path,
    render: impl FnOnce(&mut dyn FnMut(&RgbaImage) -> Result<(), Diagnostic>) -> Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    let temporary = temporary_path(output)
        .map_err(|err| io_error(format!("cannot write {}: {err}", output.display())))?;
    let rate = plan.frame_rate().as_rational();
    let mut child = Command::new(ffmpeg.path())
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
        .arg("-s")
        .arg(format!("{}x{}", plan.width(), plan.height()))
        .arg("-r")
        .arg(format!("{}/{}", rate.numer(), rate.denom()))
        .args(["-i", "-", "-an"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&temporary)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            ffmpeg_failed(
                format!("cannot start {}: {err}", ffmpeg.path().display()),
                "",
            )
        })?;
    let mut encoder = Encoder {
        stdin: child.stdin.take(),
        stderr: child.stderr.take().map(spawn_tail_reader),
        child,
        temporary,
    };

    let mut rgb = Vec::new();
    let mut write_frame = |image: &RgbaImage| -> Result<(), Diagnostic> {
        composite_over_black(image, &mut rgb);
        let stdin = encoder
            .stdin
            .as_mut()
            .ok_or_else(|| ffmpeg_failed("FFmpeg has no stdin".to_owned(), ""))?;
        stdin
            .write_all(&rgb)
            .map_err(|err| ffmpeg_failed(format!("FFmpeg stopped accepting frames: {err}"), ""))
    };
    if let Err(diagnostic) = render(&mut write_frame) {
        return Err(encoder.abort(diagnostic));
    }

    // Closing stdin tells FFmpeg the input ended.
    drop(encoder.stdin.take());
    let status = encoder.child.wait();
    let tail = encoder.take_tail();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => {
            let _ = fs::remove_file(&encoder.temporary);
            return Err(ffmpeg_failed(exit_message(status), &tail));
        }
        Err(err) => {
            let _ = fs::remove_file(&encoder.temporary);
            return Err(ffmpeg_failed(
                format!("cannot wait for FFmpeg: {err}"),
                &tail,
            ));
        }
    }
    fs::rename(&encoder.temporary, output).map_err(|err| {
        let _ = fs::remove_file(&encoder.temporary);
        io_error(format!("cannot write {}: {err}", output.display()))
    })
}

/// A running FFmpeg process and the file it writes.
struct Encoder {
    child: Child,
    stdin: Option<ChildStdin>,
    /// The thread collecting the end of FFmpeg's stderr.
    stderr: Option<JoinHandle<Vec<u8>>>,
    temporary: PathBuf,
}

impl Encoder {
    /// Stops FFmpeg after `diagnostic` ended the export, a failure or a
    /// cancellation, removes the temporary file and returns the diagnostic,
    /// with FFmpeg's stderr added to an FFmpeg failure only.
    fn abort(mut self, mut diagnostic: Diagnostic) -> Diagnostic {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        let tail = self.take_tail();
        let _ = fs::remove_file(&self.temporary);
        if diagnostic.code == ErrorCode::FfmpegFailed {
            diagnostic.message = with_tail(diagnostic.message, &tail);
        }
        diagnostic
    }

    /// The end of what FFmpeg wrote to stderr, once it closed stderr.
    fn take_tail(&mut self) -> String {
        let bytes = self
            .stderr
            .take()
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default();
        String::from_utf8_lossy(&bytes).trim().to_owned()
    }
}

/// Reads `stderr` to its end on a new thread, keeping the last
/// [`STDERR_TAIL_BYTES`] bytes, so FFmpeg never blocks on a full pipe.
fn spawn_tail_reader(mut stderr: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut tail = Vec::with_capacity(2 * STDERR_TAIL_BYTES);
        let mut buffer = [0; 1024];
        loop {
            match stderr.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    tail.extend_from_slice(&buffer[..read]);
                    if tail.len() > STDERR_TAIL_BYTES {
                        tail.drain(..tail.len() - STDERR_TAIL_BYTES);
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        tail
    })
}

/// Writes the pixels of `image` composited over opaque black as packed RGB
/// into `rgb`, replacing its contents: each channel becomes `c * a / 255`,
/// rounded to the nearest integer.
fn composite_over_black(image: &RgbaImage, rgb: &mut Vec<u8>) {
    rgb.clear();
    rgb.reserve(image.pixels.len() / 4 * 3);
    for pixel in image.pixels.chunks_exact(4) {
        let alpha = u32::from(pixel[3]);
        for &channel in &pixel[..3] {
            let value = (u32::from(channel) * alpha + 127) / 255;
            rgb.push(u8::try_from(value).unwrap_or(u8::MAX));
        }
    }
}

/// Describes an unsuccessful FFmpeg exit.
fn exit_message(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("FFmpeg exited with status {code}"),
        None => "FFmpeg was terminated by a signal".to_owned(),
    }
}

/// An [`ErrorCode::FfmpegFailed`] diagnostic with FFmpeg's stderr `tail`.
fn ffmpeg_failed(message: String, tail: &str) -> Diagnostic {
    Diagnostic::new(ErrorCode::FfmpegFailed, "", with_tail(message, tail))
}

/// `message`, followed by FFmpeg's stderr `tail` when there is one.
fn with_tail(message: String, tail: &str) -> String {
    if tail.is_empty() {
        message
    } else {
        format!("{message}; FFmpeg said: {tail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compositing_over_black_rounds_premultiplied_channels() {
        let image = RgbaImage {
            width: 3,
            height: 1,
            pixels: vec![200, 100, 50, 255, 200, 100, 50, 128, 255, 255, 255, 0],
        };
        let mut rgb = vec![9; 20];
        composite_over_black(&image, &mut rgb);
        // 200 * 128 / 255 = 100.39, 100 * 128 / 255 = 50.20, 50 * 128 / 255 = 25.10.
        assert_eq!(rgb, [200, 100, 50, 100, 50, 25, 0, 0, 0]);
        let half = RgbaImage {
            width: 1,
            height: 1,
            pixels: vec![255, 1, 3, 1],
        };
        composite_over_black(&half, &mut rgb);
        // 3 / 255 = 0.012 rounds to 0; 255 * 1 / 255 = 1.
        assert_eq!(rgb, [1, 0, 0]);
    }

    #[test]
    fn the_tail_keeps_the_last_bytes() {
        let input: Vec<u8> = (0..10_000u32)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        let tail = spawn_tail_reader(io::Cursor::new(input.clone()))
            .join()
            .unwrap();
        assert_eq!(tail, input[input.len() - STDERR_TAIL_BYTES..]);
    }

    #[test]
    fn not_found_names_ffmpeg_and_the_alternative() {
        let diagnostic = ffmpeg_not_found();
        assert_eq!(diagnostic.code, ErrorCode::FfmpegNotFound);
        assert!(diagnostic.message.contains("FFmpeg"));
        assert!(diagnostic.message.contains("PNG sequence"));
    }
}
