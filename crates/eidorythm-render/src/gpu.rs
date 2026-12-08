//! The GPU backend: Vello on wgpu, rendering offscreen with texture readback.
//!
//! Only compiled with the `gpu` cargo feature. It never creates a window or a
//! surface: the adapter is requested without a compatible surface, Vello draws
//! into an offscreen texture, and the texture is copied into a buffer the CPU
//! reads back.

use std::fmt;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use peniko::{Blob, Fill, ImageAlphaType, ImageBrush, ImageFormat};
use vello::{AaConfig, AaSupport, RenderParams, RendererOptions, Scene};

use crate::draw::{
    Affine, DrawCommand, DrawList, GlyphRun, ImageData, Rect, Shape, image_paint_transform,
    image_sampler,
};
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
                    let color = color.with_opacity(*opacity).to_peniko();
                    let transform = transform.to_kurbo();
                    match shape {
                        Shape::Rect(rect) => {
                            if !rect.is_empty() {
                                scene.fill(Fill::NonZero, transform, color, None, &rect.to_kurbo());
                            }
                        }
                        Shape::RoundedRect { .. } | Shape::Ellipse(_) | Shape::Path(_) => {
                            let path = shape.to_path();
                            if !path.is_empty() {
                                scene.fill(Fill::NonZero, transform, color, None, &path);
                            }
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
                    scene.stroke(
                        &kurbo::Stroke::new(*width),
                        transform.to_kurbo(),
                        color.with_opacity(*opacity).to_peniko(),
                        None,
                        &shape.to_path(),
                    );
                }
            }
            DrawCommand::PushClip { shape, transform } => push_clip(&mut scene, shape, *transform),
            DrawCommand::PopClip => scene.pop_layer(),
            DrawCommand::GlyphRun {
                run,
                transform,
                opacity,
            } => {
                if *opacity > 0.0 && transform.has_area() {
                    fill_glyphs(&mut scene, run, *transform, *opacity);
                }
            }
            DrawCommand::Image {
                image,
                dst,
                transform,
                opacity,
            } => {
                if *opacity > 0.0 && transform.has_area() {
                    draw_image(&mut scene, image, *dst, *transform, *opacity)?;
                }
            }
        }
    }
    Ok(scene)
}

fn push_clip(scene: &mut Scene, shape: &Shape, transform: Affine) {
    // An isolated clip layer, matching the CPU backend. A transform without
    // area leaves nothing inside the clip; Vello encodes an empty clip path as
    // a layer that hides everything until the matching pop.
    if transform.has_area() {
        scene.push_clip_layer(Fill::NonZero, transform.to_kurbo(), &shape.to_path());
    } else {
        scene.push_clip_layer(
            Fill::NonZero,
            kurbo::Affine::IDENTITY,
            &kurbo::BezPath::new(),
        );
    }
}

fn fill_glyphs(scene: &mut Scene, run: &GlyphRun, transform: Affine, opacity: f32) {
    scene
        .draw_glyphs(run.font.font_data())
        .transform(transform.to_kurbo())
        .font_size(run.font_size)
        // Unhinted, matching the CPU backend.
        .hint(false)
        .normalized_coords(&run.normalized_coords)
        .brush(run.color.with_opacity(opacity).to_peniko())
        .draw(
            Fill::NonZero,
            run.glyphs.iter().map(|g| vello::Glyph {
                id: g.id,
                x: g.x,
                y: g.y,
            }),
        );
}

fn draw_image(
    scene: &mut Scene,
    image: &ImageData,
    dst: Rect,
    transform: Affine,
    opacity: f32,
) -> Result<(), RenderError> {
    if dst.is_empty() {
        return Ok(());
    }
    // Vello packs images into one atlas texture of at most this size per side.
    if image.width() > MAX_DIMENSION || image.height() > MAX_DIMENSION {
        return Err(RenderError::Backend(format!(
            "image of {}x{} exceeds the GPU backend limit of {MAX_DIMENSION} pixels per side",
            image.width(),
            image.height(),
        )));
    }
    let brush = ImageBrush {
        image: peniko::ImageData {
            data: Blob::new(Arc::new(image.shared_pixels())),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: image.width(),
            height: image.height(),
        },
        // Vello multiplies every image pixel by the sampler's alpha.
        sampler: image_sampler().with_alpha(opacity),
    };
    scene.fill(
        Fill::NonZero,
        transform.to_kurbo(),
        &brush,
        Some(image_paint_transform(image, dst)),
        &dst.to_kurbo(),
    );
    Ok(())
}
