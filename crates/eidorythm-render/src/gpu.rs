//! The GPU backend: Vello on wgpu, rendering offscreen with texture readback.
//!
//! Only compiled with the `gpu` cargo feature. It never creates a window or a
//! surface: the adapter is requested without a compatible surface, Vello draws
//! into an offscreen texture, and the texture is copied into a buffer the CPU
//! reads back.
//!
//! Vello on the GPU and `vello_cpu` approximate curves and stroke outlines
//! with different algorithms, each within a quarter of a pixel of the true
//! outline, so on their own they can place the same edge half a pixel apart.
//! This backend therefore hands Vello the line segments `vello_cpu` would
//! rasterize: it flattens fills, strokes, clips and glyph outlines with
//! `vello_common`, the crate `vello_cpu` flattens with, in device space. It
//! draws images with `vello_cpu` itself and lets Vello composite them (see
//! `draw_image`). What remains between the backends is how each computes
//! antialiasing coverage and rounds colors.

use std::fmt;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use kurbo::{BezPath, PathEl};
use peniko::{Blob, Fill, ImageAlphaType, ImageBrush, ImageFormat};
use skrifa::MetadataProvider as _;
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider as _;
use vello::{AaConfig, AaSupport, RenderParams, RendererOptions, Scene};
use vello_common::fearless_simd::Level;
use vello_common::flatten::{self, FlattenCtx, Line, Point};
use vello_common::geometry::RectU16;

use crate::draw::{Affine, DrawCommand, DrawList, GlyphRun, ImageData, Rect, Shape};
use crate::renderer::{
    BackendInfo, BackendKind, MAX_DIMENSION, MAX_PIXELS, RenderError, Renderer, RgbaImage, validate,
};

/// How long a render may keep the GPU busy before it fails.
///
/// The timeout only reports a hung submission: the process still cannot exit,
/// because dropping the wgpu device waits for the GPU.
const GPU_WAIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Side of the square tiles Vello's coarse stage works on, in pixels
/// (`TILE_WIDTH` and `TILE_HEIGHT` in `vello_shaders` 0.12.1).
const VELLO_TILE_SIZE: u64 = 16;
/// Words of Vello's per-tile command list reserved for every tile at the
/// start of the buffer (`PTCL_INITIAL_ALLOC` in `vello_shaders` 0.12.1).
const VELLO_PTCL_INITIAL_WORDS: u64 = 64;
/// Size of Vello's per-tile command list buffer, in words (`ptcl` in
/// `vello_encoding` 0.12.1 `BufferSizes::new`). It is fixed, not derived from
/// the canvas.
const VELLO_PTCL_WORDS: u64 = 1 << 23;

// A canvas whose tiles' initial slots overrun the command list buffer makes
// Vello read garbage commands, and the GPU submission never completes; a
// canvas whose slots fill it leaves no room for tiles that need more commands,
// and Vello silently skips the render. Check that the slots of the largest
// canvas the size limits accept leave at least a quarter of the buffer free
// (in fact about half). Partial tiles at the right and bottom edges count as
// whole tiles: (w + 15) * (h + 15) <= MAX_PIXELS + 15 * (w + h) + 225.
const _: () = {
    let max_side_sum = 2 * MAX_DIMENSION as u64;
    let max_padded_area =
        MAX_PIXELS + (VELLO_TILE_SIZE - 1) * max_side_sum + (VELLO_TILE_SIZE - 1).pow(2);
    let max_tiles = max_padded_area / (VELLO_TILE_SIZE * VELLO_TILE_SIZE);
    assert!(max_tiles * VELLO_PTCL_INITIAL_WORDS <= VELLO_PTCL_WORDS / 4 * 3);
};

/// The GPU adapter a [`GpuRenderer`] runs on, as reported by wgpu.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GpuAdapterInfo {
    /// The adapter name, such as `"Apple M5"`.
    pub name: String,
    /// The graphics API wgpu drives it through, such as `"Metal"` or
    /// `"Vulkan"`.
    pub backend: String,
    /// The kind of device, such as `"IntegratedGpu"` or `"DiscreteGpu"`.
    pub device_type: String,
}

/// Renders draw lists on a GPU with Vello, offscreen.
pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: vello::Renderer,
    adapter_info: GpuAdapterInfo,
    /// Device errors wgpu reports outside any call's return value, collected
    /// here instead of wgpu's default handler, which panics.
    errors: Arc<Mutex<Vec<String>>>,
}

impl fmt::Debug for GpuRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpuRenderer")
            .field("adapter_info", &self.adapter_info)
            .finish_non_exhaustive()
    }
}

impl GpuRenderer {
    /// The identity this backend reports.
    pub const BACKEND: BackendInfo = BackendInfo {
        name: "vello",
        kind: BackendKind::Gpu,
    };

    /// Acquires a GPU adapter and device and prepares Vello's pipelines.
    ///
    /// The device and Vello's renderer live as long as the returned value, so
    /// one `GpuRenderer` can render any number of frames.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::NoAdapter`] when no adapter exists or the adapter
    /// cannot open a device, and [`RenderError::Backend`] when Vello cannot
    /// build its pipelines on the device.
    pub fn new() -> Result<Self, RenderError> {
        let (device, queue, adapter_info) = open_device()?;

        let errors = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&errors);
        device.on_uncaptured_error(Arc::new(move |err: wgpu::Error| {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(err.to_string());
        }));

        let renderer = vello::Renderer::new(
            &device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: AaSupport::area_only(),
                num_init_threads: NonZeroUsize::new(1),
                pipeline_cache: None,
            },
        )
        .map_err(|err| RenderError::Backend(format!("Vello could not start: {err}")))?;

        let mut gpu = Self {
            device,
            queue,
            renderer,
            adapter_info,
            errors,
        };
        gpu.take_errors()?;
        Ok(gpu)
    }

    /// Reports the adapter a [`GpuRenderer::new`] would run on, without
    /// preparing Vello or rendering anything.
    ///
    /// It requests the adapter and opens a device the same way `new` does,
    /// then closes the device again before returning.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::NoAdapter`] when no adapter exists or the adapter
    /// cannot open a device.
    pub fn probe_adapter() -> Result<GpuAdapterInfo, RenderError> {
        let (_device, _queue, adapter_info) = open_device()?;
        Ok(adapter_info)
    }

    /// The adapter this renderer runs on.
    #[must_use]
    pub fn adapter_info(&self) -> &GpuAdapterInfo {
        &self.adapter_info
    }

    /// Fails with the device errors collected since the last call, if any.
    fn take_errors(&mut self) -> Result<(), RenderError> {
        let errors =
            std::mem::take(&mut *self.errors.lock().unwrap_or_else(PoisonError::into_inner));
        if errors.is_empty() {
            Ok(())
        } else {
            Err(RenderError::Backend(format!(
                "GPU device error: {}",
                errors.join("; ")
            )))
        }
    }

    /// Copies a rendered texture into a buffer and reads it back as tightly
    /// packed RGBA8 rows.
    fn read_back(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, RenderError> {
        let row_bytes = width
            .checked_mul(4)
            .ok_or(RenderError::InvalidSize { width, height })?;
        // Buffer copies need rows aligned to 256 bytes.
        let padded_row_bytes = row_bytes.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let size = u64::from(padded_row_bytes) * u64::from(height);
        let max_buffer_size = self.device.limits().max_buffer_size;
        if size > max_buffer_size {
            return Err(RenderError::Backend(format!(
                "a {width}x{height} readback needs {size} bytes, more than the adapter's buffer limit of {max_buffer_size}"
            )));
        }
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eidorythm readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("eidorythm readback"),
            });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        let submission = self.queue.submit([encoder.finish()]);

        let slice = buffer.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            // The receiver only goes away if this function already failed.
            let _ = sender.send(result);
        });
        // Bounded, so a submission that never completes fails this call
        // instead of blocking it forever.
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(GPU_WAIT_TIMEOUT),
            })
            .map_err(|err| match err {
                wgpu::PollError::Timeout => RenderError::Backend(format!(
                    "the GPU did not finish within {} s",
                    GPU_WAIT_TIMEOUT.as_secs()
                )),
                err => RenderError::Backend(format!("waiting for the GPU failed: {err}")),
            })?;
        // The wait ran the map callback, so its result is already there.
        receiver
            .try_recv()
            .map_err(|_| RenderError::Backend("the readback buffer was never mapped".to_owned()))?
            .map_err(|err| RenderError::Backend(format!("mapping the readback failed: {err}")))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|err| RenderError::Backend(format!("reading the readback failed: {err}")))?;
        // Strip the row padding. Both lengths are at most 4 * MAX_DIMENSION.
        let (row_bytes, padded_row_bytes) = (row_bytes as usize, padded_row_bytes as usize);
        let mut pixels = Vec::with_capacity(mapped.len());
        for row in mapped.chunks_exact(padded_row_bytes) {
            pixels.extend_from_slice(&row[..row_bytes]);
        }
        drop(mapped);
        buffer.unmap();
        Ok(pixels)
    }
}

impl Renderer for GpuRenderer {
    fn backend(&self) -> BackendInfo {
        Self::BACKEND
    }

    fn render(
        &mut self,
        list: &DrawList,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, RenderError> {
        validate(list, width, height)?;
        // The size limits are within what wgpu guarantees by default, but an
        // adapter may report less; refuse rather than submit invalid work.
        let max_side = self.device.limits().max_texture_dimension_2d;
        if width > max_side || height > max_side {
            return Err(RenderError::Backend(format!(
                "{width}x{height} exceeds the adapter's texture limit of {max_side} pixels per side"
            )));
        }
        let scene = build_scene(list, width, height)?;

        // The target texture, its view and the readback buffer (in
        // `read_back`) are locals of this call and are released when it
        // returns, so rendering many frames with one renderer holds only the
        // device, the queue and Vello's pipelines between frames.
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("eidorythm target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.renderer
            .render_to_texture(
                &self.device,
                &self.queue,
                &scene,
                &view,
                &RenderParams {
                    // Transparent, like the CPU backend's canvas; the draw list
                    // paints its own background.
                    base_color: peniko::Color::TRANSPARENT,
                    width,
                    height,
                    antialiasing_method: AaConfig::Area,
                },
            )
            .map_err(|err| RenderError::Backend(format!("Vello failed to render: {err}")))?;
        // A device error here means Vello's work was invalid; report it
        // instead of waiting on the readback.
        self.take_errors()?;
        let pixels = self.read_back(&texture, width, height);
        // Device errors explain a failed readback better than the readback's
        // own error, so report them first.
        self.take_errors()?;

        // Vello's final stage divides color by alpha before storing it, so the
        // texture already holds straight-alpha sRGB values, the same encoding
        // the CPU backend returns.
        Ok(RgbaImage {
            width,
            height,
            pixels: pixels?,
        })
    }
}

/// Requests a high-performance adapter without a surface and opens a device
/// on it.
fn open_device() -> Result<(wgpu::Device, wgpu::Queue, GpuAdapterInfo), RenderError> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        // Offscreen only: no surface, so no window.
        compatible_surface: None,
        ..Default::default()
    }))
    .map_err(|err| RenderError::NoAdapter(err.to_string()))?;
    let info = adapter.get_info();
    let adapter_info = GpuAdapterInfo {
        name: info.name.clone(),
        backend: format!("{:?}", info.backend),
        device_type: format!("{:?}", info.device_type),
    };

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("eidorythm"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .map_err(|err| {
        RenderError::NoAdapter(format!(
            "adapter {} could not open a device: {err}",
            adapter_info.name
        ))
    })?;
    Ok((device, queue, adapter_info))
}

/// Translates a validated draw list into a Vello scene, through the same
/// geometry, paint and skipping rules the CPU backend uses.
fn build_scene(list: &DrawList, width: u32, height: u32) -> Result<Scene, RenderError> {
    let mut scene = Scene::new();
    let mut flattener = Flattener::new(width, height);
    let canvas = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    for command in list.commands() {
        match command {
            DrawCommand::Background(color) => {
                scene.fill(
                    Fill::NonZero,
                    kurbo::Affine::IDENTITY,
                    color.to_peniko(),
                    None,
                    &canvas.to_kurbo(),
                );
            }
            DrawCommand::Fill {
                shape,
                transform,
                color,
                opacity,
            } => {
                if *opacity > 0.0 && transform.has_area() {
                    let path = shape.to_path();
                    if !path.is_empty() {
                        let color = color.with_opacity(*opacity).to_peniko();
                        let transform = transform.to_kurbo();
                        match flattener.fill(&path, transform) {
                            Some(polygon) => fill_polygon(&mut scene, &polygon, color),
                            None => scene.fill(Fill::NonZero, transform, color, None, &path),
                        }
                    }
                }
            }
            DrawCommand::Stroke {
                shape,
                width,
                transform,
                color,
                opacity,
            } => {
                if *opacity > 0.0 && *width > 0.0 && transform.has_area() {
                    let path = shape.to_path();
                    let style = kurbo::Stroke::new(*width);
                    let color = color.with_opacity(*opacity).to_peniko();
                    let transform = transform.to_kurbo();
                    match flattener.stroke(&path, &style, transform) {
                        Some(polygon) => fill_polygon(&mut scene, &polygon, color),
                        None => scene.stroke(&style, transform, color, None, &path),
                    }
                }
            }
            DrawCommand::PushClip { shape, transform } => {
                push_clip(&mut scene, &mut flattener, shape, *transform);
            }
            DrawCommand::PopClip => scene.pop_layer(),
            DrawCommand::GlyphRun {
                run,
                transform,
                opacity,
            } => {
                if *opacity > 0.0 && transform.has_area() {
                    fill_glyphs(&mut scene, &mut flattener, run, *transform, *opacity);
                }
            }
            DrawCommand::Image {
                image,
                dst,
                transform,
                opacity,
            } => {
                if *opacity > 0.0 && transform.has_area() {
                    draw_image(
                        &mut scene,
                        image,
                        *dst,
                        *transform,
                        *opacity,
                        (width, height),
                    )?;
                }
            }
        }
    }
    Ok(scene)
}

/// Fills a device-space polygon from [`Flattener`], unless it is empty.
fn fill_polygon(scene: &mut Scene, polygon: &BezPath, color: peniko::Color) {
    if !polygon.is_empty() {
        scene.fill(Fill::NonZero, kurbo::Affine::IDENTITY, color, None, polygon);
    }
}

fn push_clip(scene: &mut Scene, flattener: &mut Flattener, shape: &Shape, transform: Affine) {
    // An isolated clip layer, matching the CPU backend. A transform without
    // area leaves nothing inside the clip; Vello encodes an empty clip path as
    // a layer that hides everything until the matching pop, as it does for a
    // clip whose outline flattens to nothing.
    if transform.has_area() {
        let path = shape.to_path();
        let transform = transform.to_kurbo();
        match flattener.fill(&path, transform) {
            Some(polygon) => {
                scene.push_clip_layer(Fill::NonZero, kurbo::Affine::IDENTITY, &polygon);
            }
            None => scene.push_clip_layer(Fill::NonZero, transform, &path),
        }
    } else {
        scene.push_clip_layer(Fill::NonZero, kurbo::Affine::IDENTITY, &BezPath::new());
    }
}

fn fill_glyphs(
    scene: &mut Scene,
    flattener: &mut Flattener,
    run: &GlyphRun,
    transform: Affine,
    opacity: f32,
) {
    let color = run.color.with_opacity(opacity).to_peniko();
    let transform = transform.to_kurbo();
    let Some(outlines) = GlyphOutlines::new(run) else {
        // A font skrifa cannot read, or one with color or bitmap glyphs, which
        // are not outlines, is drawn by Vello itself.
        scene
            .draw_glyphs(run.font.font_data())
            .transform(transform)
            .font_size(run.font_size)
            // Unhinted, matching the CPU backend.
            .hint(false)
            .normalized_coords(&run.normalized_coords)
            .brush(color)
            .draw(
                Fill::NonZero,
                run.glyphs.iter().map(|g| vello::Glyph {
                    id: g.id,
                    x: g.x,
                    y: g.y,
                }),
            );
        return;
    };
    // One fill per glyph, as the CPU backend draws them, so overlapping glyphs
    // composite the same way.
    for glyph in &run.glyphs {
        let Some(outline) = outlines.outline(glyph.id) else {
            continue;
        };
        let glyph_transform = transform
            * kurbo::Affine::translate((f64::from(glyph.x), f64::from(glyph.y)))
            * kurbo::Affine::FLIP_Y
            * kurbo::Affine::scale(outlines.scale);
        match flattener.fill(&outline, glyph_transform) {
            Some(polygon) => fill_polygon(scene, &polygon, color),
            None => scene.fill(Fill::NonZero, glyph_transform, color, None, &outline),
        }
    }
}

/// The unhinted outlines of a run's glyphs in font units, read the way
/// `vello_cpu`'s glyph renderer reads them.
struct GlyphOutlines<'a> {
    outlines: skrifa::OutlineGlyphCollection<'a>,
    /// The size outlines are drawn at: one font unit per unit.
    units_per_em: f32,
    /// Font units to pixels at the run's font size.
    scale: f64,
    coords: Vec<NormalizedCoord>,
}

impl<'a> GlyphOutlines<'a> {
    /// The outlines of `run`'s font, or `None` when the font cannot be read
    /// or has color or bitmap glyphs, which the CPU backend draws as such.
    fn new(run: &'a GlyphRun) -> Option<Self> {
        let font = skrifa::FontRef::from_index(run.font.bytes(), run.font.index()).ok()?;
        if font.colr().is_ok() || !font.bitmap_strikes().is_empty() {
            return None;
        }
        let units_per_em = font.head().ok()?.units_per_em();
        if units_per_em == 0 {
            return None;
        }
        Some(Self {
            outlines: font.outline_glyphs(),
            units_per_em: f32::from(units_per_em),
            scale: f64::from(run.font_size) / f64::from(units_per_em),
            coords: run
                .normalized_coords
                .iter()
                .map(|&coord| NormalizedCoord::from_bits(coord))
                .collect(),
        })
    }

    /// The outline of glyph `id`, or `None` when the font has none.
    fn outline(&self, id: u32) -> Option<BezPath> {
        let glyph = self.outlines.get(skrifa::GlyphId::new(id))?;
        let mut pen = PathPen(BezPath::new());
        glyph
            .draw(
                DrawSettings::unhinted(
                    Size::new(self.units_per_em),
                    LocationRef::new(&self.coords),
                ),
                &mut pen,
            )
            .ok()?;
        Some(pen.0)
    }
}

/// Collects a glyph outline into a path, unchanged.
struct PathPen(BezPath);

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x, y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to((cx0, cy0), (x, y));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to((cx0, cy0), (cx1, cy1), (x, y));
    }

    fn close(&mut self) {
        self.0.close_path();
    }
}

/// The flattening tolerance `vello_cpu` uses, in device pixels (`TOL` in
/// `vello_common` 0.5.0 `flatten.rs`).
const CPU_FLATTEN_TOLERANCE: f64 = 0.25;

/// The bounding box segments are culled against. `vello_common` drops a
/// segment that lies entirely above `y = 0`, below `y = 65535` or right of
/// `x = 65535`; the last two are far beyond any canvas, and the gaps all
/// three leave are bridged (see [`append_polygon`]).
const CULL_BOX: RectU16 = RectU16::new(0, 0, u16::MAX, u16::MAX);

/// Flattens outlines into device-space polygons with `vello_common`, the
/// flattening `vello_cpu` rasterizes, so Vello on the GPU fills the same line
/// segments as the CPU backend.
struct Flattener {
    level: Level,
    lines: Vec<Line>,
    flatten_ctx: FlattenCtx,
    stroke_ctx: kurbo::StrokeCtx,
    width: f64,
    height: f64,
}

impl Flattener {
    fn new(width: u32, height: u32) -> Self {
        Self {
            // The SIMD level `vello_cpu` flattens with by default.
            level: vello_cpu::RenderSettings::default().level,
            lines: Vec::new(),
            flatten_ctx: FlattenCtx::default(),
            stroke_ctx: kurbo::StrokeCtx::default(),
            width: f64::from(width),
            height: f64::from(height),
        }
    }

    /// The outline of `path` under `transform` as a device-space polygon, or
    /// `None` when culled segments could not be bridged without changing the
    /// canvas; the caller then lets Vello flatten `path` itself.
    fn fill(&mut self, path: &BezPath, transform: kurbo::Affine) -> Option<BezPath> {
        let mut polygon = BezPath::new();
        // One subpath at a time, so a culled run never joins two subpaths.
        // `vello_common` flattens each subpath on its own, so this changes no
        // segment.
        for subpath in subpaths(path.elements()) {
            flatten::fill(
                self.level,
                subpath.iter().copied(),
                transform,
                &mut self.lines,
                &mut self.flatten_ctx,
                CULL_BOX,
            );
            if !append_polygon(&self.lines, &mut polygon, self.width, self.height) {
                return None;
            }
        }
        Some(polygon)
    }

    /// The outline of `path` stroked with `style` under `transform`, expanded
    /// and flattened as `vello_cpu` does (`vello_common::flatten::stroke`), or
    /// `None` as for [`Flattener::fill`].
    fn stroke(
        &mut self,
        path: &BezPath,
        style: &kurbo::Stroke,
        transform: kurbo::Affine,
    ) -> Option<BezPath> {
        // The stroke is expanded in the path's own coordinates, so the
        // tolerance shrinks with the transform's scale, as in `vello_common`.
        let [a, _, _, d, _, _] = transform.as_coeffs();
        let tolerance = CPU_FLATTEN_TOLERANCE / a.abs().max(d.abs()).max(1.0);
        let mut stroke_ctx = std::mem::take(&mut self.stroke_ctx);
        flatten::expand_stroke(path.iter(), style, tolerance, &mut stroke_ctx);
        let polygon = self.fill(stroke_ctx.output(), transform);
        self.stroke_ctx = stroke_ctx;
        polygon
    }
}

/// Splits path elements before every move, into subpaths.
fn subpaths(elements: &[PathEl]) -> impl Iterator<Item = &[PathEl]> {
    let mut rest = elements;
    std::iter::from_fn(move || {
        let tail = rest.get(1..)?;
        let end = tail
            .iter()
            .position(|element| matches!(element, PathEl::MoveTo(_)))
            .map_or(rest.len(), |index| index + 1);
        let (subpath, next) = rest.split_at(end);
        rest = next;
        Some(subpath)
    })
}

/// Appends the segments `vello_common` flattened one subpath into to
/// `polygon`, as one closed polygon.
///
/// Where `vello_common` culled segments outside [`CULL_BOX`], the next segment
/// does not start where the last one ended, and the gap is bridged with a
/// straight line. A bridge replaces a run of culled segments, so it leaves
/// the winding number of every canvas point unchanged as long as neither the
/// bridge nor the run enters the region left of the canvas's right edge
/// between its top and bottom, where every ray from a canvas point to the
/// left runs. Culled segments never enter it, so this returns `false` only
/// when a bridge would.
fn append_polygon(lines: &[Line], polygon: &mut BezPath, width: f64, height: f64) -> bool {
    let Some(first) = lines.first() else {
        return true;
    };
    let point = |p: Point| (f64::from(p.x), f64::from(p.y));
    let start = first.p0;
    let mut current = start;
    polygon.move_to(point(start));
    for line in lines {
        if line.p0 != current {
            if !bridge_is_outside(point(current), point(line.p0), width, height) {
                return false;
            }
            polygon.line_to(point(line.p0));
        }
        polygon.line_to(point(line.p1));
        current = line.p1;
    }
    if current != start {
        if !bridge_is_outside(point(current), point(start), width, height) {
            return false;
        }
        polygon.line_to(point(start));
    }
    true
}

/// Whether the segment from `a` to `b` stays out of the region
/// `x < width, 0 <= y <= height`.
fn bridge_is_outside(a: (f64, f64), b: (f64, f64), width: f64, height: f64) -> bool {
    let ((ax, ay), (bx, by)) = (a, b);
    if (ay < 0.0 && by < 0.0) || (ay > height && by > height) {
        return true;
    }
    // The part of the segment with 0 <= y <= height, as a parameter range.
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let dy = by - ay;
    if dy != 0.0 {
        let (enter, leave) = ((0.0 - ay) / dy, (height - ay) / dy);
        t0 = t0.max(enter.min(leave));
        t1 = t1.min(enter.max(leave));
    }
    if t0 > t1 {
        return true;
    }
    let x_at = |t: f64| ax + (bx - ax) * t;
    x_at(t0).min(x_at(t1)) >= width
}

/// Draws an image the way the CPU backend draws it, then lets Vello
/// composite the result.
///
/// `vello_cpu` samples, scales and covers image pixels in 8-bit steps that
/// round up, while Vello on the GPU computes them in floats; on a translucent,
/// bilinearly sampled image the two differ by up to 3 levels on nearly every
/// pixel. So the image is drawn with `vello_cpu` onto a transparent tile that
/// covers its pixels on the canvas, exactly as the CPU backend draws it, and
/// Vello composites that tile pixel for pixel.
fn draw_image(
    scene: &mut Scene,
    image: &ImageData,
    dst: Rect,
    transform: Affine,
    opacity: f32,
    canvas: (u32, u32),
) -> Result<(), RenderError> {
    if dst.is_empty() {
        return Ok(());
    }
    let transform = transform.to_kurbo();
    // The canvas pixels the image can touch.
    let bounds = transform.transform_rect_bbox(dst.to_kurbo());
    let (x0, x1) = pixel_span(bounds.x0, bounds.x1, canvas.0);
    let (y0, y1) = pixel_span(bounds.y0, bounds.y1, canvas.1);
    if x0 >= x1 || y0 >= y1 {
        return Ok(());
    }
    // Within the canvas, so both sides are at most MAX_DIMENSION pixels.
    let tile_side = |side: u32| {
        u16::try_from(side).map_err(|_| {
            RenderError::Backend(format!("an image tile of {side} pixels is out of range"))
        })
    };
    let (width, height) = (tile_side(x1 - x0)?, tile_side(y1 - y0)?);
    let (x0, y0, x1, y1) = (f64::from(x0), f64::from(y0), f64::from(x1), f64::from(y1));
    let mut ctx = vello_cpu::RenderContext::new(width, height);
    ctx.set_fill_rule(Fill::NonZero);
    ctx.set_transform(kurbo::Affine::translate((-x0, -y0)) * transform);
    crate::cpu::draw_image(&mut ctx, image, dst, opacity)?;
    ctx.flush();
    let mut tile = vello_cpu::Pixmap::new(width, height);
    ctx.render(&mut tile, &mut vello_cpu::Resources::default());

    let brush = ImageBrush {
        image: peniko::ImageData {
            data: Blob::new(Arc::new(
                tile.take_rgba8(ImageAlphaType::AlphaPremultiplied),
            )),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width: u32::from(width),
            height: u32::from(height),
        },
        // One tile pixel per canvas pixel, so nearest sampling reads each
        // pixel exactly.
        sampler: peniko::ImageSampler::new().with_quality(peniko::ImageQuality::Low),
    };
    scene.fill(
        Fill::NonZero,
        kurbo::Affine::IDENTITY,
        &brush,
        Some(kurbo::Affine::translate((x0, y0))),
        &kurbo::Rect::new(x0, y0, x1, y1),
    );
    Ok(())
}

/// The pixels `floor(start)..ceil(end)` along one side of the canvas, clamped
/// to `0..limit`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "both ends are clamped to [0, limit] before the cast"
)]
fn pixel_span(start: f64, end: f64, limit: u32) -> (u32, u32) {
    let limit = f64::from(limit);
    (
        start.floor().clamp(0.0, limit) as u32,
        end.ceil().clamp(0.0, limit) as u32,
    )
}

#[cfg(test)]
mod tests {
    use kurbo::Shape as _;
    use skrifa::MetadataProvider as _;

    use super::*;
    use crate::draw::{Color, Font, Glyph};
    use crate::text::INTER_REGULAR_TTF;

    /// Whether `polygon` and `path` under `transform` agree on which canvas
    /// points they cover, at every point of a grid on `width` x `height` that
    /// is farther than a pixel from both outlines.
    fn covers_like(
        polygon: &BezPath,
        path: &BezPath,
        transform: kurbo::Affine,
        width: u32,
        height: u32,
    ) -> bool {
        let path = transform * path.clone();
        let mut checked = 0;
        for y in 0..height {
            for x in 0..width {
                let point = kurbo::Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                let near = |outline: &BezPath| {
                    outline.segments().any(|segment| {
                        use kurbo::ParamCurveNearest as _;
                        segment.nearest(point, 1e-6).distance_sq < 1.0
                    })
                };
                if near(polygon) || near(&path) {
                    continue;
                }
                checked += 1;
                if (polygon.winding(point) != 0) != (path.winding(point) != 0) {
                    return false;
                }
            }
        }
        checked > 0
    }

    #[test]
    fn subpaths_split_before_every_move() {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((1.0, 0.0));
        path.close_path();
        path.move_to((5.0, 5.0));
        path.line_to((6.0, 5.0));
        path.line_to((6.0, 6.0));
        let lengths: Vec<usize> = subpaths(path.elements()).map(<[PathEl]>::len).collect();
        assert_eq!(lengths, [3, 3]);
        assert_eq!(subpaths(&[]).count(), 0);
    }

    #[test]
    fn an_outline_inside_the_canvas_becomes_one_closed_polygon() {
        let mut flattener = Flattener::new(64, 48);
        let rect = kurbo::Rect::new(10.0, 10.0, 30.0, 20.0).to_path(0.1);
        let transform = kurbo::Affine::translate((2.0, 3.0));
        let polygon = flattener.fill(&rect, transform).unwrap();
        assert!((polygon.area().abs() - 200.0).abs() < 1e-9);
        assert_eq!(
            polygon.elements().first(),
            Some(&PathEl::MoveTo((12.0, 13.0).into()))
        );
        assert_eq!(
            polygon.elements().last(),
            Some(&PathEl::LineTo((12.0, 13.0).into()))
        );

        let ellipse = kurbo::Ellipse::new((32.0, 24.0), (20.0, 12.0), 0.3).to_path(0.1);
        let polygon = flattener.fill(&ellipse, kurbo::Affine::IDENTITY).unwrap();
        assert!(covers_like(
            &polygon,
            &ellipse,
            kurbo::Affine::IDENTITY,
            64,
            48
        ));
    }

    #[test]
    fn segments_culled_above_the_canvas_are_bridged_above_it() {
        let mut flattener = Flattener::new(64, 48);
        // The top of the circle lies above the canvas, where `vello_common`
        // drops its segments.
        let circle = kurbo::Circle::new((32.0, -10.0), 20.0).to_path(0.1);
        flatten::fill(
            flattener.level,
            circle.iter(),
            kurbo::Affine::IDENTITY,
            &mut flattener.lines,
            &mut flattener.flatten_ctx,
            CULL_BOX,
        );
        let lines = &flattener.lines;
        let gap = lines.windows(2).any(|pair| pair[0].p1 != pair[1].p0)
            || lines.first().map(|line| line.p0) != lines.last().map(|line| line.p1);
        assert!(gap, "no segment was culled");
        let polygon = flattener.fill(&circle, kurbo::Affine::IDENTITY).unwrap();
        assert!(covers_like(
            &polygon,
            &circle,
            kurbo::Affine::IDENTITY,
            64,
            48
        ));

        // A straight top edge above the canvas is bridged back exactly.
        let rect = kurbo::Rect::new(10.0, -20.0, 30.0, 20.0).to_path(0.1);
        let polygon = flattener.fill(&rect, kurbo::Affine::IDENTITY).unwrap();
        assert!((polygon.area().abs() - 800.0).abs() < 1e-9);
    }

    #[test]
    fn strokes_are_expanded_into_the_band_around_the_outline() {
        let mut flattener = Flattener::new(64, 48);
        let rect = kurbo::Rect::new(10.0, 10.0, 50.0, 40.0).to_path(0.1);
        let polygon = flattener
            .stroke(&rect, &kurbo::Stroke::new(4.0), kurbo::Affine::IDENTITY)
            .unwrap();
        for inside in [(10.0, 25.0), (30.0, 9.0), (51.5, 30.0)] {
            assert_ne!(polygon.winding(inside.into()), 0, "{inside:?}");
        }
        for outside in [(30.0, 25.0), (7.0, 25.0), (30.0, 43.0)] {
            assert_eq!(polygon.winding(outside.into()), 0, "{outside:?}");
        }
    }

    #[test]
    fn a_bridge_that_would_cross_the_canvas_falls_back() {
        // Above the canvas, then far right of it: the run vello_common culls
        // goes around the canvas, and a straight bridge would cut through it.
        let mut path = BezPath::new();
        path.move_to((5.0, 5.0));
        path.line_to((5.0, -1.0));
        path.line_to((70_000.0, -1.0));
        path.line_to((70_000.0, 70_000.0));
        path.close_path();
        let mut flattener = Flattener::new(64, 48);
        assert_eq!(flattener.fill(&path, kurbo::Affine::IDENTITY), None);
    }

    #[test]
    fn a_bridge_is_outside_only_when_it_misses_the_region_left_of_the_canvas() {
        let outside = |a, b| bridge_is_outside(a, b, 100.0, 100.0);
        assert!(outside((50.0, -10.0), (-500.0, -1.0)));
        assert!(outside((50.0, 110.0), (-500.0, 200.0)));
        assert!(outside((150.0, -10.0), (200.0, 50.0)));
        assert!(outside((100.0, 0.0), (100.0, 100.0)));
        assert!(!outside((50.0, -10.0), (200.0, 50.0)));
        assert!(!outside((-5.0, 50.0), (-5.0, 60.0)));
        assert!(!outside((-500.0, -10.0), (-500.0, 110.0)));
    }

    #[test]
    fn glyph_outlines_are_read_from_the_font() {
        let font = Font::from_static(INTER_REGULAR_TTF, 0);
        let id = skrifa::FontRef::new(INTER_REGULAR_TTF)
            .unwrap()
            .charmap()
            .map('H')
            .unwrap()
            .to_u32();
        let run = GlyphRun {
            font,
            font_size: 32.0,
            normalized_coords: Vec::new(),
            color: Color::rgb(0, 0, 0),
            glyphs: vec![Glyph { id, x: 0.0, y: 0.0 }],
        };
        let outlines = GlyphOutlines::new(&run).unwrap();
        assert!((outlines.scale - 32.0 / f64::from(outlines.units_per_em)).abs() < 1e-12);
        let outline = outlines.outline(id).unwrap();
        // In font units, y up: the H stands on the baseline.
        let bounds = outline.bounding_box();
        assert!(bounds.y0 >= -1.0 && bounds.y1 > 1000.0, "{bounds:?}");
        assert_eq!(outlines.outline(u32::from(u16::MAX)), None);
    }

    #[test]
    fn pixel_spans_round_outward_and_stay_on_the_canvas() {
        assert_eq!(pixel_span(1.5, 3.2, 10), (1, 4));
        assert_eq!(pixel_span(-4.0, 12.5, 10), (0, 10));
        assert_eq!(pixel_span(11.0, 20.0, 10), (10, 10));
        assert_eq!(pixel_span(2.0, 2.0, 10), (2, 2));
    }
}
