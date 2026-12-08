//! The rendering environment of this machine and build.

use std::path::PathBuf;

use eidorythm_render::{BackendInfo, CpuRenderer, MAX_DIMENSION, MAX_PIXELS};

use crate::ffmpeg::{Ffmpeg, find_ffmpeg};

/// The GPU adapter the GPU backend would run on, as reported by wgpu.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GpuAdapter {
    /// The adapter name, such as `"Apple M5"`.
    pub name: String,
    /// The graphics API wgpu drives it through, such as `"Metal"`.
    pub backend: String,
    /// The kind of device, such as `"IntegratedGpu"`.
    pub device_type: String,
}

/// Whether the GPU backend can run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuStatus {
    /// A GPU adapter and device are available.
    Available(GpuAdapter),
    /// The GPU backend cannot run.
    Unavailable {
        /// Why: this build lacks the `gpu` feature, or no usable adapter
        /// exists.
        reason: String,
    },
}

/// An FFmpeg program found on `PATH`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FfmpegInfo {
    /// The path of the program, as found on `PATH`.
    pub path: PathBuf,
    /// The version it reports, such as `8.1`, if it could be read.
    pub version: Option<String>,
}

/// What this machine and build can render with, made by
/// [`describe_environment`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Environment {
    /// Whether the GPU backend can run, and on which adapter.
    pub gpu: GpuStatus,
    /// The backend [`BackendChoice::Auto`](crate::BackendChoice::Auto) picks
    /// now.
    pub selected: BackendInfo,
    /// The CPU backend, which is always available.
    pub cpu: BackendInfo,
    /// The FFmpeg program MP4 export uses, if one is on `PATH`.
    pub ffmpeg: Option<FfmpegInfo>,
    /// The largest width or height a frame may have, in pixels.
    pub max_dimension: u32,
    /// The most pixels a frame may have in total.
    pub max_pixels: u64,
}

/// Reports the rendering environment: the GPU adapter, the backends, FFmpeg
/// and the canvas limits.
///
/// With the `gpu` feature this asks wgpu for an adapter and opens and closes
/// a device, but renders nothing and does not start Vello. It runs
/// `ffmpeg -version` when FFmpeg is on `PATH`.
#[must_use]
pub fn describe_environment() -> Environment {
    describe_with(probe_gpu(), find_ffmpeg())
}

/// Probes the GPU adapter of this build.
#[cfg(feature = "gpu")]
fn probe_gpu() -> GpuStatus {
    match eidorythm_render::GpuRenderer::probe_adapter() {
        Ok(info) => GpuStatus::Available(GpuAdapter {
            name: info.name,
            backend: info.backend,
            device_type: info.device_type,
        }),
        Err(err) => GpuStatus::Unavailable {
            reason: err.to_string(),
        },
    }
}

/// Probes the GPU adapter of this build, which has no GPU backend.
#[cfg(not(feature = "gpu"))]
fn probe_gpu() -> GpuStatus {
    GpuStatus::Unavailable {
        reason: "this build of eidorythm was compiled without the `gpu` feature".to_owned(),
    }
}

/// The environment given the GPU status and the FFmpeg found.
fn describe_with(gpu: GpuStatus, ffmpeg: Option<Ffmpeg>) -> Environment {
    let selected = match gpu {
        GpuStatus::Available(_) => gpu_backend(),
        GpuStatus::Unavailable { .. } => CpuRenderer::BACKEND,
    };
    Environment {
        gpu,
        selected,
        cpu: CpuRenderer::BACKEND,
        ffmpeg: ffmpeg.map(|ffmpeg| FfmpegInfo {
            version: ffmpeg.version(),
            path: ffmpeg.path().to_owned(),
        }),
        max_dimension: MAX_DIMENSION,
        max_pixels: MAX_PIXELS,
    }
}

/// The identity of the GPU backend.
#[cfg(feature = "gpu")]
fn gpu_backend() -> BackendInfo {
    eidorythm_render::GpuRenderer::BACKEND
}

/// The identity of the GPU backend in a build without one, where no GPU is
/// ever reported available.
#[cfg(not(feature = "gpu"))]
fn gpu_backend() -> BackendInfo {
    CpuRenderer::BACKEND
}

#[cfg(test)]
mod tests {
    use eidorythm_render::BackendKind;

    use super::*;

    #[test]
    fn auto_selection_follows_the_gpu_status() {
        let adapter = GpuAdapter {
            name: "Test GPU".to_owned(),
            backend: "Metal".to_owned(),
            device_type: "IntegratedGpu".to_owned(),
        };
        let available = describe_with(GpuStatus::Available(adapter), None);
        if cfg!(feature = "gpu") {
            assert_eq!(available.selected.kind, BackendKind::Gpu);
            assert_eq!(available.selected.name, "vello");
        }
        assert_eq!(available.cpu, CpuRenderer::BACKEND);
        assert_eq!(available.ffmpeg, None);
        assert_eq!(
            (available.max_dimension, available.max_pixels),
            (8192, 16_777_216)
        );

        let unavailable = describe_with(
            GpuStatus::Unavailable {
                reason: "no usable GPU adapter: none".to_owned(),
            },
            None,
        );
        assert_eq!(unavailable.selected, CpuRenderer::BACKEND);
    }

    /// Without the feature, describing the environment touches no GPU.
    #[cfg(not(feature = "gpu"))]
    #[test]
    fn without_the_feature_the_gpu_is_unavailable() {
        let environment = describe_environment();
        match &environment.gpu {
            GpuStatus::Unavailable { reason } => assert!(reason.contains("feature"), "{reason}"),
            GpuStatus::Available(adapter) => panic!("{adapter:?}"),
        }
        assert_eq!(environment.selected, CpuRenderer::BACKEND);
        assert_eq!(environment.cpu, CpuRenderer::BACKEND);
    }
}
