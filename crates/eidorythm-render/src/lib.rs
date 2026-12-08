//! Rendering for Eidorythm.
//!
//! A [`DrawList`] describes a frame with backend-independent [`DrawCommand`]s.
//! [`lower`] builds one from an evaluated scene and the images and fonts
//! [`load_assets`] read for it.
//! A [`Renderer`] turns it into an [`RgbaImage`]. [`CpuRenderer`] is always
//! available and is the reference every other backend is compared against.
//! With the `gpu` cargo feature (on by default), `GpuRenderer` renders the same
//! list offscreen with Vello on wgpu; [`tolerance`] states how far the two may
//! differ, and how far a CPU render may differ from its committed golden
//! image. `docs/RENDERING.md` describes the conventions below in full.
//!
//! Conventions, shared by every backend:
//!
//! - The origin is the top-left corner and `y` grows downward.
//! - Coordinates are in pixels.
//! - Input colors and output pixels are 8-bit sRGB with straight alpha;
//!   compositing happens on premultiplied values.
//! - Source-over is the only blend mode.
//! - Every drawn item has an [`Affine`] transform to the canvas and an opacity
//!   from 0 to 1 that multiplies its alpha; shapes ([`Shape`]) are filled with
//!   the non-zero rule and stroked centered on their outline (see
//!   [`DrawCommand`]).
//! - Text is shaped once by Parley from the bundled Inter fonts ([`text`]) and
//!   reaches every backend as identical, absolutely positioned glyph runs,
//!   drawn without hinting.
//!
//! ```
//! use eidorythm_render::{CpuRenderer, Renderer, probe_draw_list};
//!
//! let list = probe_draw_list(320, 240)?;
//! let image = CpuRenderer::new().render(&list, 320, 240)?;
//! assert_eq!((image.width, image.height), (320, 240));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod assets;
mod cpu;
mod diff;
mod draw;
#[cfg(feature = "gpu")]
mod gpu;
mod lower;
mod png;
mod renderer;
mod scene;
pub mod text;
pub mod tolerance;

pub use assets::{AssetError, Assets, MAX_ASSET_BYTES, PngDecodeError, decode_png, load_assets};
pub use cpu::CpuRenderer;
pub use diff::{DiffError, DiffStats, image_diff};
pub use draw::{
    Affine, Color, DrawCommand, DrawList, Font, Glyph, GlyphRun, ImageData, ImageDataError,
    PathElement, Rect, Shape,
};
#[cfg(feature = "gpu")]
pub use gpu::{GpuAdapterInfo, GpuRenderer};
pub use lower::{LowerError, color_from_ir, lower};
pub use png::{PngError, encode_png, write_png};
pub use renderer::{
    BackendInfo, BackendKind, MAX_DIMENSION, MAX_PIXELS, RenderError, Renderer, RgbaImage,
    is_valid_size,
};
pub use scene::{ProbeRegions, ProbeScene, SceneError, probe_draw_list, probe_scene};

/// Constants describing the probe scene.
pub mod probe {
    pub use crate::scene::{
        BACKGROUND, CLIPPED_COLOR, DESIGN_HEIGHT, DESIGN_WIDTH, ELLIPSE_COLOR, OVERLAP_A_COLOR,
        OVERLAP_B_COLOR, ROUNDED_RECT_COLOR, TEXT, TEXT_COLOR,
    };
}
