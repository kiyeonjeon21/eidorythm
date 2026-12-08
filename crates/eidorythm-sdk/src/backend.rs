//! Choosing the backend that renders: the GPU, the CPU, or the GPU when one
//! is usable and the CPU otherwise.

use std::fmt;
use std::str::FromStr;

use eidorythm_render::{
    BackendInfo, CpuRenderer, DrawList, MAX_DIMENSION, MAX_PIXELS, RenderError, Renderer,
    RgbaImage, is_valid_size,
};
use eidorythm_scene::{Diagnostic, ErrorCode};

/// Which backend a render should use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BackendChoice {
    /// The GPU backend when a usable GPU exists, the CPU backend otherwise.
    #[default]
    Auto,
    /// The GPU backend, or an error when it cannot be used.
    Gpu,
    /// The CPU backend.
    Cpu,
}

impl BackendChoice {
    /// The name of the choice: `auto`, `gpu` or `cpu`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Gpu => "gpu",
            Self::Cpu => "cpu",
        }
    }
}

impl fmt::Display for BackendChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The error of parsing a [`BackendChoice`] from a name other than `auto`,
/// `gpu` or `cpu`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseBackendChoiceError(String);

impl fmt::Display for ParseBackendChoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown backend {:?}: expected auto, gpu or cpu", self.0)
    }
}

impl std::error::Error for ParseBackendChoiceError {}

impl FromStr for BackendChoice {
    type Err = ParseBackendChoiceError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "auto" => Ok(Self::Auto),
            "gpu" => Ok(Self::Gpu),
            "cpu" => Ok(Self::Cpu),
            _ => Err(ParseBackendChoiceError(s.to_owned())),
        }
    }
}

/// Checks that `width` x `height` is a canvas size every backend accepts.
///
/// # Errors
///
/// Returns [`ErrorCode::LimitCanvasSize`] for a zero side, a side larger than
/// [`MAX_DIMENSION`] or more than [`MAX_PIXELS`] pixels in total.
pub fn check_size(width: u32, height: u32) -> Result<(), Diagnostic> {
    if is_valid_size(width, height) {
        Ok(())
    } else {
        Err(Diagnostic::new(
            ErrorCode::LimitCanvasSize,
            "",
            format!(
                "cannot render a {width}x{height} frame: each side must be between 1 and {MAX_DIMENSION} pixels, with at most {MAX_PIXELS} pixels in total"
            ),
        ))
    }
}

/// The backend a render runs on, chosen once by [`Backend::select`].
///
/// It holds one renderer for its whole life, so a GPU backend creates its
/// device and Vello's pipelines once and reuses them for every frame. Nothing
/// switches backends after selection.
pub struct Backend {
    renderer: Box<dyn Renderer>,
}

impl fmt::Debug for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Backend")
            .field("info", &self.info())
            .finish_non_exhaustive()
    }
}

impl Backend {
    /// Checks the canvas size and then creates the backend `choice` asks for.
    ///
    /// The size is checked before any GPU work starts, so an oversized canvas
    /// never reaches the GPU. [`BackendChoice::Auto`] tries the GPU backend
    /// and uses the CPU backend when this build has no GPU support, no usable
    /// GPU adapter exists or Vello cannot start on it.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorCode::LimitCanvasSize`] when `width` x `height` is
    /// outside the renderer limits (see [`check_size`]), and
    /// [`ErrorCode::BackendUnavailable`] when [`BackendChoice::Gpu`] cannot be
    /// used, because this build lacks the `gpu` feature or the GPU cannot be
    /// opened.
    pub fn select(choice: BackendChoice, width: u32, height: u32) -> Result<Self, Diagnostic> {
        select_with(choice, width, height, open_gpu)
    }

    /// The backend that renders, such as `vello_cpu` on the CPU.
    #[must_use]
    pub fn info(&self) -> BackendInfo {
        self.renderer.backend()
    }

    /// Renders `list` onto a transparent `width` x `height` canvas.
    pub(crate) fn render(
        &mut self,
        list: &DrawList,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, RenderError> {
        self.renderer.render(list, width, height)
    }
}

/// What opening the GPU backend gave.
///
/// Each build's real opener constructs only some variants; the selection
/// tests construct all of them.
pub(crate) enum GpuOpen {
    /// A GPU renderer, ready to render.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    Ready(Box<dyn Renderer>),
    /// This build has no GPU backend.
    #[cfg_attr(feature = "gpu", allow(dead_code))]
    FeatureDisabled,
    /// The GPU backend cannot be used, for the reason given: no adapter, no
    /// device, or Vello could not start.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    Unavailable(String),
}

/// Opens the GPU backend of this build.
#[cfg(feature = "gpu")]
pub(crate) fn open_gpu() -> GpuOpen {
    match eidorythm_render::GpuRenderer::new() {
        Ok(gpu) => GpuOpen::Ready(Box::new(gpu)),
        Err(err) => GpuOpen::Unavailable(err.to_string()),
    }
}

/// Opens the GPU backend of this build, which has none.
#[cfg(not(feature = "gpu"))]
pub(crate) fn open_gpu() -> GpuOpen {
    GpuOpen::FeatureDisabled
}

/// [`Backend::select`] with the GPU opened by `open_gpu`, which is called at
/// most once and only after the size check passed.
pub(crate) fn select_with(
    choice: BackendChoice,
    width: u32,
    height: u32,
    open_gpu: impl FnOnce() -> GpuOpen,
) -> Result<Backend, Diagnostic> {
    check_size(width, height)?;
    let renderer: Box<dyn Renderer> = match choice {
        BackendChoice::Cpu => Box::new(CpuRenderer::new()),
        BackendChoice::Auto => match open_gpu() {
            GpuOpen::Ready(gpu) => gpu,
            GpuOpen::FeatureDisabled | GpuOpen::Unavailable(_) => Box::new(CpuRenderer::new()),
        },
        BackendChoice::Gpu => match open_gpu() {
            GpuOpen::Ready(gpu) => gpu,
            GpuOpen::FeatureDisabled => {
                return Err(backend_unavailable(
                    "this build of eidorythm was compiled without the `gpu` feature",
                ));
            }
            GpuOpen::Unavailable(reason) => return Err(backend_unavailable(&reason)),
        },
    };
    Ok(Backend { renderer })
}

/// The diagnostic for a GPU backend that was asked for and cannot be used.
fn backend_unavailable(reason: &str) -> Diagnostic {
    Diagnostic::new(
        ErrorCode::BackendUnavailable,
        "",
        format!("the GPU backend is unavailable: {reason}; the CPU backend is always available"),
    )
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use eidorythm_render::{BackendKind, Color, DrawCommand};

    use super::*;

    /// A stand-in GPU renderer: the CPU renderer reporting the GPU backend.
    struct FakeGpu(CpuRenderer);

    impl Renderer for FakeGpu {
        fn backend(&self) -> BackendInfo {
            BackendInfo {
                name: "vello",
                kind: BackendKind::Gpu,
            }
        }

        fn render(
            &mut self,
            list: &DrawList,
            width: u32,
            height: u32,
        ) -> Result<RgbaImage, RenderError> {
            self.0.render(list, width, height)
        }
    }

    /// Selects with an opener that records whether it was called.
    fn select(
        choice: BackendChoice,
        size: (u32, u32),
        open: fn() -> GpuOpen,
    ) -> (Result<Backend, Diagnostic>, bool) {
        let called = Cell::new(false);
        let result = select_with(choice, size.0, size.1, || {
            called.set(true);
            open()
        });
        (result, called.get())
    }

    fn ready() -> GpuOpen {
        GpuOpen::Ready(Box::new(FakeGpu(CpuRenderer::new())))
    }

    fn disabled() -> GpuOpen {
        GpuOpen::FeatureDisabled
    }

    fn no_adapter() -> GpuOpen {
        GpuOpen::Unavailable(RenderError::NoAdapter("no adapter found".to_owned()).to_string())
    }

    fn vello_failed() -> GpuOpen {
        GpuOpen::Unavailable(
            RenderError::Backend("Vello could not start: test".to_owned()).to_string(),
        )
    }

    #[test]
    fn choices_parse_and_print() {
        for choice in [BackendChoice::Auto, BackendChoice::Gpu, BackendChoice::Cpu] {
            assert_eq!(choice.as_str().parse::<BackendChoice>(), Ok(choice));
            assert_eq!(choice.to_string(), choice.as_str());
        }
        assert_eq!(BackendChoice::default(), BackendChoice::Auto);
        let err = "GPU".parse::<BackendChoice>().unwrap_err();
        assert!(err.to_string().contains("auto, gpu or cpu"), "{err}");
    }

    #[test]
    fn cpu_never_opens_the_gpu() {
        for open in [ready, disabled, no_adapter] {
            let (backend, called) = select(BackendChoice::Cpu, (64, 48), open);
            assert_eq!(backend.unwrap().info(), CpuRenderer::BACKEND);
            assert!(!called);
        }
    }

    #[test]
    fn auto_prefers_the_gpu() {
        let (backend, called) = select(BackendChoice::Auto, (64, 48), ready);
        assert!(called);
        let info = backend.unwrap().info();
        assert_eq!((info.name, info.kind), ("vello", BackendKind::Gpu));
    }

    #[test]
    fn auto_falls_back_to_the_cpu() {
        for open in [disabled, no_adapter, vello_failed] {
            let (backend, called) = select(BackendChoice::Auto, (64, 48), open);
            assert!(called);
            let mut backend = backend.unwrap();
            let info = backend.info();
            assert_eq!((info.name, info.kind), ("vello_cpu", BackendKind::Cpu));
            let list: DrawList = [DrawCommand::Background(Color::rgb(1, 2, 3))]
                .into_iter()
                .collect();
            let image = backend.render(&list, 4, 3).unwrap();
            assert_eq!(image.pixel(1, 1), Some([1, 2, 3, 255]));
        }
    }

    #[test]
    fn explicit_gpu_uses_the_gpu_or_fails() {
        let (backend, _) = select(BackendChoice::Gpu, (64, 48), ready);
        assert_eq!(backend.unwrap().info().kind, BackendKind::Gpu);

        let (backend, called) = select(BackendChoice::Gpu, (64, 48), disabled);
        assert!(called);
        let err = backend.unwrap_err();
        assert_eq!(err.code, ErrorCode::BackendUnavailable);
        assert!(err.message.contains("feature"), "{}", err.message);

        let (backend, _) = select(BackendChoice::Gpu, (64, 48), no_adapter);
        let err = backend.unwrap_err();
        assert_eq!(err.code, ErrorCode::BackendUnavailable);
        assert!(err.message.contains("adapter"), "{}", err.message);

        let (backend, _) = select(BackendChoice::Gpu, (64, 48), vello_failed);
        assert_eq!(backend.unwrap_err().code, ErrorCode::BackendUnavailable);
    }

    #[test]
    fn invalid_sizes_are_refused_before_the_gpu_is_opened() {
        for choice in [BackendChoice::Auto, BackendChoice::Gpu, BackendChoice::Cpu] {
            for size in [(6144, 6144), (0, 10), (MAX_DIMENSION + 1, 1), (4096, 4097)] {
                let (backend, called) = select(choice, size, ready);
                let err = backend.unwrap_err();
                assert_eq!(err.code, ErrorCode::LimitCanvasSize, "{choice} {size:?}");
                assert!(err.message.contains(&format!("{}x{}", size.0, size.1)));
                assert!(!called, "{choice} {size:?}");
            }
        }
        assert!(check_size(4096, 4096).is_ok());
        assert!(check_size(1, 1).is_ok());
    }
}
